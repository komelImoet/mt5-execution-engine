use std::sync::Arc;

use clap::Parser;
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use tokio::sync::{Mutex, mpsc};
use tokio_util::sync::CancellationToken;
use tracing::{error, info, warn};

use mt5_execution_engine::config::Config;
use mt5_execution_engine::connector::MT5Connector;
use mt5_execution_engine::decision::{Decision, TraderAction};
use mt5_execution_engine::order::{OrderDirection, OrderManager};
use mt5_execution_engine::position::PositionTracker;
use mt5_execution_engine::risk::{RiskDecision, RiskManager};
use mt5_execution_engine::telegram::TelegramBot;
use mt5_execution_engine::watcher::DecisionWatcher;

/// MT5 Execution Engine — real-time trade execution bridge for TradingAgents.
#[derive(Parser, Debug)]
#[command(name = "mt5-execution-engine")]
#[command(version, about, long_about = None)]
struct Cli {
    /// Path to the TOML configuration file.
    #[arg(short, long, default_value = "config/default.toml")]
    config: String,

    /// Dry-run mode: parse decisions and run risk checks, but don't send orders to MT5.
    #[arg(long)]
    dry_run: bool,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();

    // Load configuration
    let cfg = Config::load(&cli.config)
        .or_else(|_| {
            warn!("Config file not found, using defaults.");
            Config::load_default()
        })?;

    // Initialise logging
    mt5_execution_engine::logging::init_logging(
        &cfg.logging.level,
        cfg.logging.json_format,
        &cfg.logging.log_dir,
    )?;

    info!("MT5 Execution Engine v{} starting", env!("CARGO_PKG_VERSION"));
    info!("Config: watcher={} risk.min_rating={}", cfg.watcher.log_dir, cfg.risk.min_rating);
    if cli.dry_run {
        info!("DRY RUN MODE — orders will be validated but NOT sent to MT5.");
    }

    // Shared state
    let risk_manager = Arc::new(Mutex::new(RiskManager::new(&cfg)));
    let order_manager = Arc::new(Mutex::new(OrderManager::new(
        cfg.execution.retry_attempts,
        cfg.execution.retry_delay_ms,
    )));
    let position_tracker = Arc::new(Mutex::new(PositionTracker::new(dec!(0), dec!(0))));
    let shutdown = CancellationToken::new();

    // Telegram notifier
    let telegram = Arc::new(TelegramBot::from_env());
    if telegram.send_health("Engine starting...").is_err() {
        warn!("Initial Telegram health check failed (token may not be configured)");
    }

    // Connect to MT5 (skip in dry-run mode)
    let connector: Option<Arc<Mutex<MT5Connector>>> = if !cli.dry_run {
        let mut conn = MT5Connector::new(cfg.mt5.clone());
        match conn.connect() {
            Ok(_) => {
                info!("MT5 connected. Syncing initial account state...");
                match conn.get_account_info() {
                    Ok((equity, balance)) => {
                        let mut pt = position_tracker.lock().await;
                        pt.sync_account(equity, balance);
                    }
                    Err(e) => warn!("Could not fetch initial account info: {e}"),
                }
                match conn.get_positions() {
                    Ok(positions) => {
                        let mut pt = position_tracker.lock().await;
                        pt.sync_positions(positions);
                    }
                    Err(e) => warn!("Could not fetch initial positions: {e}"),
                }
                // Sync risk manager with current state
                {
                    let pt = position_tracker.lock().await;
                    let mut rm = risk_manager.lock().await;
                    rm.sync_account(pt.equity(), &pt.exposure_by_ticker());
                }
                Some(Arc::new(Mutex::new(conn)))
            }
            Err(e) => {
                error!("Failed to connect to MT5: {e}");
                error!("Continuing without MT5 — engine will watch files but not execute.");
                None
            }
        }
    } else {
        None
    };

    // Channel for decisions: watcher → processor
    let (tx, mut rx) = mpsc::channel::<Decision>(64);

    // Spawn the file watcher
    let watcher = DecisionWatcher::new(
        cfg.watcher_log_dir(),
        cfg.watcher.debounce_ms,
    );
    let watch_shutdown = shutdown.clone();
    let watcher_handle = tokio::spawn(async move {
        if let Err(e) = watcher.watch(tx, watch_shutdown).await {
            error!("Watcher failed: {e}");
        }
    });

    // Spawn the position polling loop (sync with MT5 periodically)
    let poll_shutdown = shutdown.clone();
    let poll_connector = connector.clone();
    let poll_pt = position_tracker.clone();
    let poll_rm = risk_manager.clone();
    let poll_tg = telegram.clone();
    let poll_interval = cfg.execution.position_poll_interval_ms;
    let poll_handle = tokio::spawn(async move {
        let mut last_summary = std::time::Instant::now();
        let summary_interval = std::time::Duration::from_secs(3600); // every hour
        let mut health_ok = true;

        loop {
            tokio::select! {
                _ = poll_shutdown.cancelled() => break,
                _ = tokio::time::sleep(std::time::Duration::from_millis(poll_interval)) => {}
            }

            if let Some(ref conn) = poll_connector {
                let mut conn = conn.lock().await;

                // Sync account info
                if let Ok((equity, balance)) = conn.get_account_info() {
                    let mut pt = poll_pt.lock().await;
                    pt.sync_account(equity, balance);
                }

                // Sync positions
                if let Ok(positions) = conn.get_positions() {
                    let num_positions = positions.len();
                    let mut pt = poll_pt.lock().await;
                    pt.sync_positions(positions);

                    let mut rm = poll_rm.lock().await;
                    rm.sync_account(pt.equity(), &pt.exposure_by_ticker());

                    // Send periodic summary
                    if last_summary.elapsed() >= summary_interval {
                        let (eq, bal) = (pt.equity(), pt.balance());
                        let exposure_str = format!("{}", pt.total_exposure());
                        let _ = poll_tg.send_position_summary(
                            num_positions,
                            &format!("{:.2}", eq),
                            &format!("{:.2}", bal),
                            &exposure_str,
                        );
                        last_summary = std::time::Instant::now();
                    }
                }

                // Health check
                let healthy = conn.health_check();
                if !healthy && health_ok {
                    health_ok = false;
                    let _ = poll_tg.send_error("MT5", "Health check failed");
                    warn!("MT5 health check failed — will retry on next poll.");
                } else if healthy && !health_ok {
                    health_ok = true;
                    let _ = poll_tg.send_health("MT5 reconnected");
                    info!("MT5 health restored.");
                }
            }
        }
    });

    // Main processing loop: consume decisions from the watcher
    let _process_shutdown = shutdown.clone();
    let process_connector = connector.clone();
    let process_tg = telegram.clone();
    let process_handle = tokio::spawn(async move {
        while let Some(decision) = rx.recv().await {
            info!(
                "Processing decision: {} | {} | {:?}",
                decision.ticker, decision.trade_date, decision.rating
            );

            // 0. Notify: decision received
            let _ = process_tg.send_decision(&decision);

            // 1. Risk check
            let risk_result = {
                let rm = risk_manager.lock().await;
                rm.evaluate(&decision)
            };

            let _ = process_tg.send_risk_decision(&decision.ticker, &risk_result);

            match risk_result {
                RiskDecision::Rejected(reason) => {
                    warn!(
                        "Decision REJECTED by risk manager: {} — {}",
                        decision.ticker, reason
                    );
                    continue;
                }
                RiskDecision::Approved => {
                    info!("Risk check PASSED for {}", decision.ticker);
                }
            }

            // 2. Determine order parameters
            let direction = match decision.action {
                TraderAction::Buy => OrderDirection::Buy,
                TraderAction::Sell => OrderDirection::Sell,
                TraderAction::Hold => {
                    warn!("Trader action is Hold — nothing to execute.");
                    continue;
                }
            };

            let sl = {
                let rm = risk_manager.lock().await;
                rm.effective_stop_loss(&decision)
            };

            // 3. Compute volume from position sizing guidance or use a default.
            let volume = compute_volume(&decision, &risk_manager, &position_tracker).await;

            // 4. Log the order locally
            let order_id = {
                let mut om = order_manager.lock().await;
                let src = decision.source_path.to_string_lossy().to_string();
                let dt = decision.trade_date.to_string();
                let o = om.create_order(
                    &src,
                    &decision.ticker,
                    &dt,
                    direction,
                    volume,
                    decision.entry_price,
                    sl,
                    decision.price_target,
                );
                o.id.clone()
            };

            // 5. Send to MT5 (skip in dry-run)
            if let Some(ref conn) = process_connector {
                let mut conn = conn.lock().await;
                match conn.send_order(
                    &decision.ticker,
                    direction,
                    volume,
                    decision.entry_price,
                    sl,
                    decision.price_target,
                    &format!("TA-{}", &decision.ticker[..std::cmp::min(5, decision.ticker.len())]),
                ) {
                    Ok((ticket, fill_price)) => {
                        info!(
                            "Order FILLED: {} | ticket={} | fill={}",
                            decision.ticker, ticket, fill_price
                        );
                        let mut om = order_manager.lock().await;
                        om.mark_filled(&order_id, ticket, fill_price, None);

                        let _ = process_tg.send_order_filled(
                            &decision.ticker,
                            ticket,
                            &format!("{:.2}", fill_price),
                            direction,
                        );

                        // Refresh position tracker immediately
                        if let Ok(positions) = conn.get_positions() {
                            let mut pt = position_tracker.lock().await;
                            pt.sync_positions(positions);
                        }
                    }
                    Err(e) => {
                        error!("Order FAILED for {}: {e}", decision.ticker);
                        let mut om = order_manager.lock().await;
                        om.mark_rejected(&order_id, &format!("{e}"));

                        let _ = process_tg.send_order_failed(&decision.ticker, &format!("{e}"));
                    }
                }
            } else {
                info!(
                    "DRY RUN — would have sent order: {} {:?} vol={} sl={:?} tp={:?}",
                    decision.ticker, direction, volume, sl, decision.price_target
                );
                let _ = process_tg.send_info(
                    "DRY RUN",
                    &format!(
                        "{} | {:?} | vol={} | sl={:?} | tp={:?}",
                        decision.ticker, direction, volume, sl, decision.price_target
                    ),
                );
            }
        }
    });

    // Wait for shutdown signal (Ctrl+C)
    tokio::signal::ctrl_c().await?;
    info!("Shutting down...");
    shutdown.cancel();

    // Wait for all tasks to finish
    let _ = tokio::join!(watcher_handle, poll_handle, process_handle);

    // Cleanup MT5 connection
    if let Some(conn) = connector {
        let mut conn = conn.lock().await;
        conn.shutdown();
    }

    info!("MT5 Execution Engine stopped.");
    Ok(())
}

/// Compute order volume (lots) from the decision's position sizing guidance
/// or fall back to a sensible default.
async fn compute_volume(
    decision: &Decision,
    risk_manager: &Arc<Mutex<RiskManager>>,
    position_tracker: &Arc<Mutex<PositionTracker>>,
) -> Decimal {
    // If the decision includes position sizing like "5% of portfolio",
    // try to extract the percentage.
    if let Some(ref sizing) = decision.position_sizing {
        // Simple heuristic: look for a percentage in the sizing text.
        for word in sizing.split_whitespace() {
            if let Some(pct_str) = word.strip_suffix('%') {
                if let Ok(pct) = pct_str.parse::<f64>() {
                    let equity = {
                        let pt = position_tracker.lock().await;
                        pt.equity()
                    };
                    let max_notional = {
                        let rm = risk_manager.lock().await;
                        let max_pos = rm.max_position_notional();
                        let remaining = rm.remaining_exposure();
                        if remaining < max_pos { remaining } else { max_pos }
                    };
                    let target = equity * Decimal::from_f64_retain(pct / 100.0).unwrap();
                    let notional = if target < max_notional { target } else { max_notional };
                    return notional.round_dp(2);
                }
            }
        }
    }

    // Fallback: default to 5% position sizing
    let equity = {
        let pt = position_tracker.lock().await;
        pt.equity()
    };
    let default_pct = dec!(0.05);
    let target = equity * default_pct;
    let max_notional = {
        let rm = risk_manager.lock().await;
        rm.max_position_notional()
    };
    let notional = if target < max_notional { target } else { max_notional };
    notional.round_dp(2)
}
