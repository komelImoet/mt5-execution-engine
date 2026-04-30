use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// 5-tier rating scale shared across TradingAgents decisions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Rating {
    /// Most bullish — strong conviction buy.
    Buy,
    /// Moderately bullish — accumulate on dips.
    Overweight,
    /// Balanced — no directional edge.
    Hold,
    /// Moderately bearish — reduce exposure.
    Underweight,
    /// Most bearish — exit or short.
    Sell,
}

impl Rating {
    /// Parse from the canonical forms output by TradingAgents.
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_lowercase().as_str() {
            "buy" => Some(Self::Buy),
            "overweight" => Some(Self::Overweight),
            "hold" => Some(Self::Hold),
            "underweight" => Some(Self::Underweight),
            "sell" => Some(Self::Sell),
            _ => None,
        }
    }

    /// Whether this rating represents a bullish stance (actionable long entry).
    pub fn is_bullish(&self) -> bool {
        matches!(self, Self::Buy | Self::Overweight)
    }

    /// Whether this rating represents a bearish stance (actionable exit / short).
    pub fn is_bearish(&self) -> bool {
        matches!(self, Self::Sell | Self::Underweight)
    }

    /// Whether this rating is neutral (no action warranted).
    pub fn is_neutral(&self) -> bool {
        matches!(self, Self::Hold)
    }
}

/// 3-tier directional action from the Trader agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TraderAction {
    Buy,
    Hold,
    Sell,
}

/// A normalised trading decision extracted from TradingAgents output.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Decision {
    /// Ticker symbol (e.g. "NVDA", "AAPL").
    pub ticker: String,
    /// The analysis / trade date assigned by TradingAgents.
    pub trade_date: NaiveDate,
    /// Final rating from the Portfolio Manager.
    pub rating: Rating,
    /// Directional action from the Trader proposal.
    pub action: TraderAction,
    /// Optional entry price target.
    pub entry_price: Option<Decimal>,
    /// Optional stop-loss price.
    pub stop_loss: Option<Decimal>,
    /// Optional profit target price.
    pub price_target: Option<Decimal>,
    /// Sizing guidance text (e.g. "5% of portfolio").
    pub position_sizing: Option<String>,
    /// Recommended holding period (e.g. "3-6 months").
    pub time_horizon: Option<String>,
    /// Portfolio Manager's executive summary (2-4 sentences of action plan).
    pub executive_summary: String,
    /// Portfolio Manager's investment thesis (detailed reasoning).
    pub investment_thesis: String,
    /// Full path to the source JSON file for audit trail.
    pub source_path: PathBuf,
}
