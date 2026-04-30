use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use anyhow::Context;
use notify::{Config, Event, RecommendedWatcher, RecursiveMode, Watcher};
use tokio::sync::mpsc;
use tracing::{debug, error, info, warn};

use crate::decision::Decision;
use crate::parser;

/// Cross-platform file system watcher that monitors the TradingAgents log
/// directory for new decision files and emits parsed Decisions through a channel.
pub struct DecisionWatcher {
    log_dir: PathBuf,
    debounce: Duration,
}

impl DecisionWatcher {
    pub fn new(log_dir: PathBuf, debounce_ms: u64) -> Self {
        Self {
            log_dir,
            debounce: Duration::from_millis(debounce_ms),
        }
    }

    /// Start watching for new decision files.
    ///
    /// Runs until the provided `shutdown` token is triggered.
    /// The core notify event loop runs on a blocking thread; events are
    /// bridged to the async world via the provided `tx` channel.
    pub async fn watch(
        &self,
        tx: mpsc::Sender<Decision>,
        shutdown: tokio_util::sync::CancellationToken,
    ) -> anyhow::Result<()> {
        let log_dir = self.log_dir.clone();
        let debounce = self.debounce;

        let (event_tx, mut event_rx) = mpsc::channel::<PathBuf>(128);

        // Bridge: forward events from the inner channel to the decision channel.
        let bridge_tx = tx.clone();
        let bridge_handle = tokio::spawn(async move {
            // Track files by (canonical_path, last_modified) to allow re-processing
            // when the same ticker+date is re-analysed or re-injected.
            let mut processed: HashMap<PathBuf, SystemTime> = HashMap::new();
            let mut last_event: Option<Instant> = None;
            let mut pending_file: Option<PathBuf> = None;

            // Pre-scan existing files.
            scan_existing(&log_dir, &mut processed);

            while let Some(path) = event_rx.recv().await {
                // Debounce
                let now = Instant::now();
                if let Some(ref pending) = pending_file {
                    if path == *pending {
                        if let Some(last) = last_event {
                            if now - last < debounce {
                                debug!("Debouncing duplicate event for: {}", path.display());
                                last_event = Some(now);
                                continue;
                            }
                        }
                    }
                }

                pending_file = Some(path.clone());
                last_event = Some(now);

                tokio::time::sleep(Duration::from_millis(100)).await;

                match handle_new_file(&path, &mut processed, &bridge_tx).await {
                    Ok(_) => {}
                    Err(e) => warn!("Failed to process {}: {e}", path.display()),
                }
            }
        });

        // Blocking notify event loop runs on a dedicated OS thread.
        let watch_dir = self.log_dir.clone();
        let watch_result = tokio::task::spawn_blocking(move || {
            run_notify_loop(&watch_dir, event_tx, shutdown)
        })
        .await?;

        // If notify loop exits, signal the bridge to finish.
        drop(tx);
        let _ = bridge_handle.await;

        watch_result
    }
}

fn is_decision_file(path: &Path) -> bool {
    path.is_file()
        && path
            .file_name()
            .and_then(|n| n.to_str())
            .map(|n| n.starts_with("full_states_log_") && n.ends_with(".json"))
            .unwrap_or(false)
}

async fn handle_new_file(
    path: &Path,
    processed: &mut HashMap<PathBuf, SystemTime>,
    tx: &mpsc::Sender<Decision>,
) -> anyhow::Result<()> {
    let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());

    let meta = std::fs::metadata(&canonical);
    let current_modified = meta.as_ref().ok().and_then(|m| m.modified().ok());
    let current_size = meta.map(|m| m.len()).unwrap_or(0);

    // Skip if modified time hasn't changed.
    if let Some(&last_modified) = processed.get(&canonical) {
        if Some(last_modified) == current_modified && current_size > 0 {
            debug!(
                "Already processed (same mtime): {}",
                canonical.display()
            );
            return Ok(());
        }
        info!(
            "File changed, re-processing: {} ({} bytes)",
            canonical.display(),
            current_size
        );
    } else {
        info!("New decision file detected: {}", canonical.display());
    }

    let decision = parser::parse_decision_file(&canonical)?;
    info!(
        "Parsed decision: {} | {} | {:?} | entry={:?} | sl={:?} | tp={:?}",
        decision.ticker,
        decision.trade_date,
        decision.rating,
        decision.entry_price,
        decision.stop_loss,
        decision.price_target
    );

    if let Some(mtime) = current_modified {
        processed.insert(canonical.clone(), mtime);
    }
    tx.send(decision).await?;

    Ok(())
}

fn scan_existing(dir: &Path, processed: &mut HashMap<PathBuf, SystemTime>) {
    let dir = if dir.is_dir() { dir } else { return };
    let mut count = 0;
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if let Ok(sub_entries) = std::fs::read_dir(&path) {
                    for sub in sub_entries.flatten() {
                        let sub_path = sub.path();
                        if sub_path.is_dir()
                            && sub_path.file_name().map_or(false, |n| {
                                n == "TradingAgentsStrategy_logs"
                            })
                        {
                            if let Ok(log_entries) = std::fs::read_dir(&sub_path) {
                                for log in log_entries.flatten() {
                                    let log_path = log.path();
                                    if is_decision_file(&log_path) {
                                        let canonical =
                                            log_path.canonicalize().unwrap_or_else(|_| log_path.clone());
                                        let mtime = std::fs::metadata(&log_path)
                                            .ok()
                                            .and_then(|m| m.modified().ok());
                                        if let Some(mt) = mtime {
                                            processed.insert(canonical, mt);
                                        }
                                        count += 1;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    info!("Pre-marked {count} existing decision files as processed.");
}

/// Blocking notify event loop. Runs on a dedicated OS thread via spawn_blocking.
fn run_notify_loop(
    log_dir: &Path,
    event_tx: mpsc::Sender<PathBuf>,
    shutdown: tokio_util::sync::CancellationToken,
) -> anyhow::Result<()> {
    let (notify_tx, notify_rx) = std::sync::mpsc::channel::<notify::Result<Event>>();
    let config = Config::default();
    let mut watcher = RecommendedWatcher::new(notify_tx, config)
        .context("Failed to create file system watcher")?;

    // Watch recursively.
    watcher
        .watch(log_dir, RecursiveMode::Recursive)
        .with_context(|| format!("Failed to watch: {}", log_dir.display()))?;

    info!("File watcher started on: {}", log_dir.display());

    loop {
        // Check shutdown before blocking on recv.
        if shutdown.is_cancelled() {
            info!("Notify loop shutting down.");
            break;
        }

        // recv_timeout lets us check shutdown periodically.
        match notify_rx.recv_timeout(Duration::from_millis(500)) {
            Ok(Ok(event)) => {
                for path in &event.paths {
                    if is_decision_file(path) {
                        // Non-blocking send: if the bridge is full, drop the event.
                        let _ = event_tx.try_send(path.clone());
                    }
                }
            }
            Ok(Err(e)) => {
                error!("Notify error: {e}");
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                // No events — just loop back to check shutdown.
                continue;
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                warn!("Notify internal channel disconnected.");
                break;
            }
        }
    }

    Ok(())
}
