#!/usr/bin/env python3
"""
Quick-test tool: inject a fake TradingAgents decision JSON directly into the
watched folder to trigger live MT5 execution without waiting for an 8-minute
analysis run.

Usage:
  python quick_test.py XAUUSD Buy  4650 4710 4900
  python quick_test.py XAUUSD Sell 4650 4710 --

Args: <TICKER> <Buy|Sell> <entry> <stop_loss> <take_profit>
  Use -- or 0 for "no take profit"
"""

import sys, os, json
from datetime import datetime
from pathlib import Path

TICKER = sys.argv[1].upper() if len(sys.argv) > 1 else "XAUUSD"
ACTION = sys.argv[2].capitalize() if len(sys.argv) > 2 else "Buy"
ENTRY = float(sys.argv[3]) if len(sys.argv) > 3 else 4650.0
STOP = float(sys.argv[4]) if len(sys.argv) > 4 else 4700.0
TP_ARG = sys.argv[5] if len(sys.argv) > 5 else "--"
TP = float(TP_ARG) if TP_ARG not in ("--", "0", "") else None

assert ACTION in ("Buy", "Sell"), f"Action must be Buy or Sell, got {ACTION}"
assert ENTRY > 0
assert STOP > 0

# Where TradingAgents writes results (shared folder)
LOGS = Path(os.getenv("TRADINGAGENTS_RESULTS_DIR", os.path.expanduser("~/.tradingagents/logs")))
DATE = datetime.now().strftime("%Y-%m-%d")
OUT_DIR = LOGS / TICKER / "TradingAgentsStrategy_logs"
OUT_DIR.mkdir(parents=True, exist_ok=True)
OUT_PATH = OUT_DIR / f"full_states_log_{DATE}.json"

RATING = "Buy" if ACTION == "Buy" else "Sell"
RATING_LINE = f"**Rating**: {RATING}"

tp_line = f"\n\n**Price Target**: {TP}" if TP else ""

FINAL_DECISION = f"""{RATING_LINE}

**Executive Summary**: Quick-test signal for {TICKER}. Entry at {ENTRY}, stop at {STOP}.{tp_line}

**Investment Thesis**: Manual test injection — verify live MT5 execution pipeline."""

TRADER_PLAN = f"""**Action**: {ACTION}

**Reasoning**: Quick-test signal — manual injection for pipeline verification.

**Entry Price**: {ENTRY}

**Stop Loss**: {STOP}

**Position Sizing**: 5% of portfolio

FINAL TRANSACTION PROPOSAL: **{ACTION.upper()}**"""

state = {
    "_injected_at": datetime.now().isoformat(),  # unique per injection → different file size
    "company_of_interest": TICKER,
    "trade_date": DATE,
    "final_trade_decision": FINAL_DECISION,
    "trader_investment_plan": TRADER_PLAN,
    "market_report": f"Quick-test market report for {TICKER}.",
    "sentiment_report": "Quick-test sentiment.",
    "news_report": "Quick-test news.",
    "fundamentals_report": "Quick-test fundamentals.",
    "investment_debate_state": {
        "bull_history": "",
        "bear_history": "",
        "history": "",
        "current_response": "",
        "judge_decision": "",
    },
    "investment_plan": "",
    "risk_debate_state": {
        "aggressive_history": "",
        "conservative_history": "",
        "neutral_history": "",
        "history": "",
        "judge_decision": "",
    },
}

with open(OUT_PATH, "w") as f:
    json.dump(state, f, indent=4)

print(f"✓ Injected: {OUT_PATH}")
print(f"  Ticker: {TICKER}")
print(f"  Action: {ACTION}")
print(f"  Entry:  {ENTRY}")
print(f"  Stop:   {STOP}")
print(f"  TP:     {TP or '—'}")
print(f"  Rating: {RATING}")
print(f"\nCheck your engine window — should detect within 2 seconds.")
