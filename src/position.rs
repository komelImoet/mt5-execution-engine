use std::collections::HashMap;
use std::time::Instant;

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use tracing::info;

/// Snapshot of an open position in MT5.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Position {
    /// MT5 ticket number.
    pub ticket: u64,
    pub ticker: String,
    /// Buy or Sell.
    pub direction: String,
    /// Position volume in lots.
    pub volume: Decimal,
    /// Average entry price.
    pub open_price: Decimal,
    /// Current bid/ask (mark price).
    pub current_price: Decimal,
    /// Current stop-loss level.
    pub sl: Option<Decimal>,
    /// Current take-profit level.
    pub tp: Option<Decimal>,
    /// Unrealised profit/loss in account currency.
    pub unrealised_pnl: Decimal,
    /// Commission + swap charged so far.
    pub commission: Decimal,
    /// When the position was opened.
    pub open_time: String,
    /// Notional value = volume * contract_size * open_price.
    pub notional: Decimal,
}

/// Tracks current MT5 positions and their changes over time.
pub struct PositionTracker {
    positions: HashMap<u64, Position>,
    last_sync: Option<Instant>,
    /// Total equity from the last account sync.
    account_equity: Decimal,
    /// Total balance from the last account sync.
    account_balance: Decimal,
}

impl PositionTracker {
    pub fn new(equity: Decimal, balance: Decimal) -> Self {
        Self {
            positions: HashMap::new(),
            last_sync: None,
            account_equity: equity,
            account_balance: balance,
        }
    }

    /// Replace the entire position set with a fresh snapshot from MT5.
    pub fn sync_positions(&mut self, incoming: Vec<Position>) {
        self.positions.clear();
        for pos in incoming {
            self.positions.insert(pos.ticket, pos);
        }
        self.last_sync = Some(Instant::now());
        info!(
            "Synced {} open positions from MT5 (equity={})",
            self.positions.len(),
            self.account_equity.round_dp(2)
        );
    }

    /// Update account-level metrics.
    pub fn sync_account(&mut self, equity: Decimal, balance: Decimal) {
        self.account_equity = equity;
        self.account_balance = balance;
    }

    pub fn equity(&self) -> Decimal {
        self.account_equity
    }

    pub fn balance(&self) -> Decimal {
        self.account_balance
    }

    /// Return all open positions.
    pub fn all(&self) -> impl Iterator<Item = &Position> {
        self.positions.values()
    }

    /// Check if there's an open position for a given ticker.
    pub fn has_position(&self, ticker: &str) -> bool {
        self.positions
            .values()
            .any(|p| p.ticker.eq_ignore_ascii_case(ticker))
    }

    /// Total notional value of all open positions.
    pub fn total_exposure(&self) -> Decimal {
        self.positions.values().map(|p| p.notional).sum()
    }

    /// Total unrealised PnL across all positions.
    pub fn total_unrealised_pnl(&self) -> Decimal {
        self.positions.values().map(|p| p.unrealised_pnl).sum()
    }

    /// List of (ticker, notional) pairs for risk manager sync.
    pub fn exposure_by_ticker(&self) -> Vec<(String, Decimal)> {
        let mut map: HashMap<String, Decimal> = HashMap::new();
        for pos in self.positions.values() {
            *map.entry(pos.ticker.clone()).or_default() += pos.notional;
        }
        map.into_iter().collect()
    }
}
