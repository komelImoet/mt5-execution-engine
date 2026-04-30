use std::collections::HashSet;
use std::path::{Path, PathBuf};

use anyhow::Context;
use chrono::NaiveDate;
use regex::Regex;
use rust_decimal::Decimal;
use serde::Deserialize;

use crate::decision::{Decision, Rating, TraderAction};

/// Raw JSON structure matching TradingAgents full_states_log_*.json format.
#[derive(Debug, Deserialize)]
struct TradingAgentsState {
    company_of_interest: String,
    trade_date: String,
    final_trade_decision: String,
    #[serde(alias = "trader_investment_decision")]
    #[serde(alias = "trader_investment_plan")]
    trader_investment_decision: Option<String>,
    #[serde(rename = "investment_plan")]
    investment_plan: Option<String>,
    market_report: Option<String>,
    sentiment_report: Option<String>,
    news_report: Option<String>,
    fundamentals_report: Option<String>,
}

/// Parse a TradingAgents JSON state file into a normalised Decision.
pub fn parse_decision_file(path: &Path) -> anyhow::Result<Decision> {
    let content = std::fs::read_to_string(path)
        .with_context(|| format!("Failed to read decision file: {}", path.display()))?;

    let state: TradingAgentsState = serde_json::from_str(&content)
        .with_context(|| format!("Failed to parse JSON from: {}", path.display()))?;

    let trade_date = NaiveDate::parse_from_str(&state.trade_date, "%Y-%m-%d")
        .with_context(|| format!("Invalid trade_date format: {}", state.trade_date))?;

    let decision_text = &state.final_trade_decision;
    let trader_text = state.trader_investment_decision.as_deref().unwrap_or("");

    // Extract structured fields from both texts.
    let rating = parse_rating(decision_text);
    let action = parse_trader_action(state.trader_investment_decision.as_deref(), &rating);
    // Parse numeric fields from both the trader proposal and the final decision,
    // preferring the trader's concrete numbers when available.
    let entry_price = parse_optional_decimal(trader_text, "Entry Price")
        .or_else(|| parse_optional_decimal(decision_text, "Entry Price"));
    let stop_loss = parse_optional_decimal(trader_text, "Stop Loss")
        .or_else(|| parse_optional_decimal(decision_text, "Stop Loss"));
    let price_target = parse_optional_decimal(decision_text, "Price Target")
        .or_else(|| parse_optional_decimal(trader_text, "Price Target"));
    let position_sizing = extract_field(trader_text, "Position Sizing")
        .or_else(|| extract_field(decision_text, "Position Sizing"));
    let time_horizon = extract_field(decision_text, "Time Horizon")
        .or_else(|| extract_field(trader_text, "Time Horizon"));
    let executive_summary = extract_field(decision_text, "Executive Summary")
        .unwrap_or_default();
    let investment_thesis = extract_field(decision_text, "Investment Thesis")
        .unwrap_or_default();

    Ok(Decision {
        ticker: state.company_of_interest,
        trade_date,
        rating,
        action,
        entry_price,
        stop_loss,
        price_target,
        position_sizing,
        time_horizon,
        executive_summary,
        investment_thesis,
        source_path: path.to_path_buf(),
    })
}

/// Parse the 5-tier rating from the markdown decision text.
///
/// Two-pass strategy (mirrors Python `parse_rating`):
/// 1. Look for an explicit "**Rating**: X" label.
/// 2. Fall back to the first rating word found anywhere in the text.
/// 3. Default to Hold if nothing is found.
fn parse_rating(text: &str) -> Rating {
    // Build a regex tolerant of markdown bold: `**Rating**:`, `Rating:`, `Rating -`
    let rating_label_re =
        Regex::new(r"(?i)\*{0,2}Rating\*{0,2}\s*[:\-]\s*\*{0,2}(\w+)").unwrap();

    // Pass 1: explicit label
    for line in text.lines() {
        if let Some(caps) = rating_label_re.captures(line) {
            if let Some(r) = Rating::parse(&caps[1]) {
                return r;
            }
        }
    }

    // Pass 2: scan for any rating word
    let known = ["buy", "overweight", "hold", "underweight", "sell"];
    for line in text.lines() {
        for word in line.split_whitespace() {
            let clean = word.trim_matches(|c: char| c == '*' || c == ':' || c == '.' || c == ',');
            if known.contains(&clean.to_lowercase().as_str()) {
                return Rating::parse(clean).unwrap_or(Rating::Hold);
            }
        }
    }

    Rating::Hold
}

/// Parse TraderAction from the trader investment plan text, falling back to the rating.
fn parse_trader_action(trader_text: Option<&str>, rating: &Rating) -> TraderAction {
    if let Some(text) = trader_text {
        let action_re = Regex::new(r"(?i)FINAL TRANSACTION PROPOSAL:\s*\*{0,2}(\w+)").unwrap();
        if let Some(caps) = action_re.captures(text) {
            return match caps[1].to_uppercase().as_str() {
                "BUY" => TraderAction::Buy,
                "SELL" => TraderAction::Sell,
                _ => TraderAction::Hold,
            };
        }
    }

    // Fallback: derive from rating
    match rating {
        Rating::Buy | Rating::Overweight => TraderAction::Buy,
        Rating::Sell | Rating::Underweight => TraderAction::Sell,
        Rating::Hold => TraderAction::Hold,
    }
}

/// Extract an optional decimal value for a given field label from markdown text.
///
/// Matches patterns like `**Entry Price**: 192.50` or `Entry Price: 192.50`.
fn parse_optional_decimal(text: &str, field: &str) -> Option<Decimal> {
    let pattern = format!(r"(?i)\*{{0,2}}{}\*{{0,2}}\s*:\s*\$?(\d+\.?\d*)", regex::escape(field));
    let re = Regex::new(&pattern).ok()?;
    let caps = re.captures(text)?;
    Decimal::from_str_exact(&caps[1]).ok()
}

/// Extract the text value for a given field label from markdown.
fn extract_field(text: &str, field: &str) -> Option<String> {
    let pattern = format!(r"(?i)\*{{0,2}}{}\*{{0,2}}\s*:\s*(.+?)(?:\n|$)", regex::escape(field));
    let re = Regex::new(&pattern).ok()?;
    let caps = re.captures(text)?;
    Some(caps[1].trim().to_string())
}

/// Track which files have been processed to avoid duplicate execution.
pub struct ProcessedTracker {
    processed: HashSet<PathBuf>,
}

impl ProcessedTracker {
    pub fn new() -> Self {
        Self {
            processed: HashSet::new(),
        }
    }

    /// Returns true if the file was already processed.
    pub fn is_processed(&self, path: &Path) -> bool {
        self.processed.contains(path)
    }

    /// Mark a file as processed.
    pub fn mark_processed(&mut self, path: &Path) {
        self.processed.insert(path.to_path_buf());
    }

    /// Prune entries for files that no longer exist on disk.
    pub fn prune_stale(&mut self) {
        self.processed.retain(|p| p.exists());
    }
}

impl Default for ProcessedTracker {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_rating_buy() {
        assert_eq!(
            parse_rating("**Rating**: Buy\nEnter at $190."),
            Rating::Buy
        );
    }

    #[test]
    fn test_parse_rating_overweight() {
        assert_eq!(
            parse_rating("Rating: Overweight\nBuild position."),
            Rating::Overweight
        );
    }

    #[test]
    fn test_parse_rating_bold_value() {
        assert_eq!(
            parse_rating("Rating: **Sell**\nExit immediately."),
            Rating::Sell
        );
    }

    #[test]
    fn test_parse_rating_fallback() {
        assert_eq!(
            parse_rating("The buy thesis is weak. Recommend exiting."),
            Rating::Buy
        );
    }

    #[test]
    fn test_parse_rating_default_hold() {
        assert_eq!(
            parse_rating("No clear signal in either direction."),
            Rating::Hold
        );
    }

    #[test]
    fn test_parse_rating_label_wins_over_prose() {
        let text = "The sell thesis is weak.\nRating: Buy\nHold is not justified.";
        assert_eq!(parse_rating(text), Rating::Buy);
    }

    #[test]
    fn test_parse_optional_decimal() {
        let text = "**Entry Price**: 192.50\n**Stop Loss**: $180.00";
        assert_eq!(
            parse_optional_decimal(text, "Entry Price"),
            Decimal::from_str_exact("192.50").ok()
        );
        assert_eq!(
            parse_optional_decimal(text, "Stop Loss"),
            Decimal::from_str_exact("180.00").ok()
        );
    }

    #[test]
    fn test_parse_trader_action_from_text() {
        let text = "FINAL TRANSACTION PROPOSAL: **BUY**";
        assert_eq!(
            parse_trader_action(Some(text), &Rating::Hold),
            TraderAction::Buy
        );
    }
}
