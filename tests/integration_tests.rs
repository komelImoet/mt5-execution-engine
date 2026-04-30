use mt5_execution_engine::decision::{Rating, TraderAction};
use mt5_execution_engine::parser;
use std::path::PathBuf;

#[test]
fn test_parse_sample_nvda_buy_decision() {
    let path = PathBuf::from("tests/fixtures/sample_nvda_buy.json");
    let decision = parser::parse_decision_file(&path).expect("Failed to parse fixture");

    assert_eq!(decision.ticker, "NVDA");
    assert_eq!(decision.trade_date.to_string(), "2026-04-30");
    assert_eq!(decision.rating, Rating::Buy);
    assert_eq!(decision.action, TraderAction::Buy);

    // Entry price from trader plan
    assert!(decision.entry_price.is_some());
    assert_eq!(decision.entry_price.unwrap().to_string(), "950.00");

    // Stop loss from trader plan
    assert!(decision.stop_loss.is_some());
    assert_eq!(decision.stop_loss.unwrap().to_string(), "880.00");

    // Price target from final decision
    assert!(decision.price_target.is_some());
    assert_eq!(decision.price_target.unwrap().to_string(), "1200.00");

    // Position sizing
    assert!(decision.position_sizing.is_some());
    assert!(decision.position_sizing.unwrap().contains("8%"));

    // Time horizon
    assert!(decision.time_horizon.is_some());
    assert_eq!(decision.time_horizon.unwrap(), "3-6 months");

    // Executive summary and investment thesis should be non-empty
    assert!(!decision.executive_summary.is_empty());
    assert!(decision.executive_summary.contains("$950"));
    assert!(!decision.investment_thesis.is_empty());
    assert!(decision.investment_thesis.contains("AI"));
}
