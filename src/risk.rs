use std::collections::HashSet;

use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use tracing::info;

use crate::config::Config;
use crate::decision::{Decision, Rating};

/// Pre-execution risk validation result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RiskDecision {
    /// Order is approved for execution.
    Approved,
    /// Order rejected for a specific reason.
    Rejected(String),
}

/// Tracks risk state and validates decisions before execution.
pub struct RiskManager {
    /// Max position size as fraction of equity (e.g. 0.10 = 10%).
    max_position_pct: f64,
    /// Max total exposure as fraction of equity.
    max_total_exposure_pct: f64,
    /// Minimum rating that warrants action.
    min_rating: Rating,
    /// Require stop-loss on every order.
    require_stop_loss: bool,
    /// Default stop-loss distance from entry (fraction, e.g. 0.05 = 5%).
    default_stop_loss_pct: f64,
    /// Tickers that currently have an open position.
    open_tickers: HashSet<String>,
    /// Current account equity (updated via MT5 polling).
    account_equity: Decimal,
    /// Total notional value of all open positions.
    total_exposure: Decimal,
}

impl RiskManager {
    pub fn new(config: &Config) -> Self {
        Self {
            max_position_pct: config.risk.max_position_pct / 100.0,
            max_total_exposure_pct: config.risk.max_total_exposure_pct / 100.0,
            min_rating: config.min_rating(),
            require_stop_loss: config.risk.require_stop_loss,
            default_stop_loss_pct: config.risk.default_stop_loss_pct / 100.0,
            open_tickers: HashSet::new(),
            account_equity: dec!(10000), // sensible default until MT5 syncs
            total_exposure: dec!(0),
        }
    }

    /// Update account state from MT5 snapshot.
    pub fn sync_account(&mut self, equity: Decimal, open_positions: &[(String, Decimal)]) {
        self.account_equity = equity;
        self.open_tickers.clear();
        self.total_exposure = dec!(0);
        for (ticker, notional) in open_positions {
            self.open_tickers.insert(ticker.clone());
            self.total_exposure += notional;
        }
    }

    /// Validate a decision and return whether it should be executed.
    pub fn evaluate(&self, decision: &Decision) -> RiskDecision {
        // 1. Rating filter
        if decision.rating <= self.min_rating && decision.rating != Rating::Buy
            && decision.rating != Rating::Sell
        {
            if decision.rating.is_neutral() {
                return RiskDecision::Rejected(format!(
                    "Rating {} is at or below minimum {} — skipping",
                    rating_str(decision.rating),
                    rating_str(self.min_rating)
                ));
            }
        }

        // 2. Skip non-actionable ratings
        if decision.rating.is_neutral() {
            return RiskDecision::Rejected(
                "Hold rating — no directional action to take".into()
            );
        }

        // 3. Duplicate prevention
        if self.open_tickers.contains(&decision.ticker) {
            return RiskDecision::Rejected(format!(
                "Position already open for {} — skipping duplicate",
                decision.ticker
            ));
        }

        // 4. Stop-loss enforcement
        if self.require_stop_loss && decision.stop_loss.is_none() {
            // When the decision has an entry price, we can compute a default SL.
            if let Some(entry) = decision.entry_price {
                let sl = entry * (dec!(1) - Decimal::from_f64_retain(self.default_stop_loss_pct).unwrap());
                info!(
                    "No stop-loss in decision for {} — using default SL at {} ({:.1}% from entry)",
                    decision.ticker,
                    sl.round_dp(2),
                    self.default_stop_loss_pct * 100.0
                );
            } else {
                return RiskDecision::Rejected(format!(
                    "Stop-loss required but missing for {} and no entry price to compute default",
                    decision.ticker
                ));
            }
        }

        // 5. Exposure checks (will be refined with actual position sizing)
        // These are gating checks — the precise volume is computed at order time.

        RiskDecision::Approved
    }

    /// Compute the maximum position notional for a given ticker based on current equity.
    pub fn max_position_notional(&self) -> Decimal {
        self.account_equity * Decimal::from_f64_retain(self.max_position_pct).unwrap()
    }

    /// Compute remaining available exposure before hitting the total cap.
    pub fn remaining_exposure(&self) -> Decimal {
        let cap = self.account_equity * Decimal::from_f64_retain(self.max_total_exposure_pct).unwrap();
        let remaining = cap - self.total_exposure;
        if remaining < dec!(0) {
            dec!(0)
        } else {
            remaining
        }
    }

    /// Compute stop-loss price, falling back to default if not in decision.
    pub fn effective_stop_loss(&self, decision: &Decision) -> Option<Decimal> {
        if let Some(sl) = decision.stop_loss {
            return Some(sl);
        }
        // Compute default from entry price
        decision.entry_price.map(|entry| {
            entry * (dec!(1) - Decimal::from_f64_retain(self.default_stop_loss_pct).unwrap())
        })
    }
}

fn rating_str(r: Rating) -> &'static str {
    match r {
        Rating::Buy => "Buy",
        Rating::Overweight => "Overweight",
        Rating::Hold => "Hold",
        Rating::Underweight => "Underweight",
        Rating::Sell => "Sell",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;
    use std::path::PathBuf;

    fn make_decision(rating: Rating, ticker: &str, sl: Option<Decimal>) -> Decision {
        Decision {
            ticker: ticker.to_string(),
            trade_date: NaiveDate::from_ymd_opt(2026, 4, 30).unwrap(),
            rating,
            action: crate::decision::TraderAction::Buy,
            entry_price: Some(dec!(150)),
            stop_loss: sl,
            price_target: Some(dec!(180)),
            position_sizing: None,
            time_horizon: None,
            executive_summary: "Test.".into(),
            investment_thesis: "Test thesis.".into(),
            source_path: PathBuf::from("/tmp/test.json"),
        }
    }

    #[test]
    fn test_hold_is_rejected() {
        let rm = RiskManager::new(&crate::config::Config::load_default().unwrap());
        let d = make_decision(Rating::Hold, "NVDA", Some(dec!(140)));
        assert!(matches!(rm.evaluate(&d), RiskDecision::Rejected(_)));
    }

    #[test]
    fn test_buy_approved_with_stop_loss() {
        let rm = RiskManager::new(&crate::config::Config::load_default().unwrap());
        let d = make_decision(Rating::Buy, "NVDA", Some(dec!(140)));
        assert_eq!(rm.evaluate(&d), RiskDecision::Approved);
    }

    #[test]
    fn test_duplicate_ticker_rejected() {
        let mut rm = RiskManager::new(&crate::config::Config::load_default().unwrap());
        rm.sync_account(dec!(10000), &[("NVDA".into(), dec!(500))]);
        let d = make_decision(Rating::Buy, "NVDA", Some(dec!(140)));
        assert!(matches!(rm.evaluate(&d), RiskDecision::Rejected(_)));
    }

    #[test]
    fn test_effective_sl_fallback() {
        let rm = RiskManager::new(&crate::config::Config::load_default().unwrap());
        let d = make_decision(Rating::Buy, "AAPL", None); // entry = 150
        let sl = rm.effective_stop_loss(&d).unwrap();
        // 5% below entry = 150 * 0.95 = 142.50
        assert_eq!(sl.round_dp(2), dec!(142.50));
    }
}
