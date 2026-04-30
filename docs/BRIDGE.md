# MT5 Bridge Integration — TradingAgents Documentation

This document explains how TradingAgents integrates with the MT5 Execution Engine for
live trade execution.

---

## Overview

TradingAgents is a **research framework**. It analyses markets and produces trading
decisions, but does NOT execute them. The MT5 Execution Engine bridges this gap:

```
TradingAgents (WSL/Linux)     →  writes JSON state log
MT5 Execution Engine (Windows) →  reads JSON → executes on MT5
```

Both communicate through a shared folder (WSL `/mnt/c/` mount = Windows `C:\` drive).

---

## What Changed in TradingAgents

### Patch: `cli/main.py`

The CLI (`tradingagents` command) previously streamed the LangGraph directly but
never wrote the JSON state file that the engine needs. Two lines were added after the
analysis completes:

```python
# After analysis stream finishes:
graph.curr_state = final_state
graph.ticker = selections["ticker"]
graph._log_state(selections["analysis_date"], final_state)
graph.memory_log.store_decision(
    ticker=selections["ticker"],
    trade_date=selections["analysis_date"],
    final_trade_decision=final_state["final_trade_decision"],
)
```

This writes `full_states_log_<DATE>.json` to `results_dir/<TICKER>/TradingAgentsStrategy_logs/`
— the exact format the engine's file watcher expects.

### Patch: `.env` loading

The `load_dotenv()` call was changed from a relative path (depends on CWD) to an
absolute path (always finds `.env` in the TradingAgents repo root):

```python
_env_dir = Path(__file__).resolve().parent.parent  # TradingAgents repo root
load_dotenv(_env_dir / ".env")
load_dotenv(_env_dir / ".env.enterprise", override=False)
```

---

## Environment Variables

Add these to your `.env` file:

```bash
TRADINGAGENTS_RESULTS_DIR=/mnt/c/Users/<user>/.tradingagents/logs
TRADINGAGENTS_CACHE_DIR=/mnt/c/Users/<user>/.tradingagents/cache
TRADINGAGENTS_MEMORY_LOG_PATH=/mnt/c/Users/<user>/.tradingagents/memory/trading_memory.md
```

Replace `<user>` with your Windows username.

On Linux-native setups (no WSL):
```bash
TRADINGAGENTS_RESULTS_DIR=~/.tradingagents/logs
TRADINGAGENTS_CACHE_DIR=~/.tradingagents/cache
TRADINGAGENTS_MEMORY_LOG_PATH=~/.tradingagents/memory/trading_memory.md
```

---

## Output Format

The engine expects JSON files matching this schema:

```json
{
    "company_of_interest": "XAUUSD",
    "trade_date": "2026-04-30",
    "final_trade_decision": "**Rating**: Buy\n\n**Executive Summary**: ...\n\n**Investment Thesis**: ...",
    "trader_investment_plan": "**Action**: Buy\n\n**Entry Price**: 4650.00\n\n**Stop Loss**: 4710.00\n...",
    "market_report": "...",
    "sentiment_report": "...",
    "news_report": "...",
    "fundamentals_report": "...",
    "investment_debate_state": {...},
    "risk_debate_state": {...}
}
```

Key fields the engine parses from markdown:
- `**Rating**: Buy|Overweight|Hold|Underweight|Sell`
- `**Entry Price**: <number>`
- `**Stop Loss**: <number>`
- `**Price Target**: <number>`
- `**Position Sizing**: <text>`
- `**Time Horizon**: <text>`
- `FINAL TRANSACTION PROPOSAL: **BUY|SELL|HOLD**`

---

## Quick Test Without Full Analysis

Use the quick-test tool to inject a fake decision directly:

```bash
python sidecar/quick_test.py XAUUSD Buy 4650 4710 4900
#                          ^ticker ^dir ^entry ^sl  ^tp
```

This writes a valid JSON to the watched folder. The engine detects, parses, and
executes within 2 seconds — useful for testing pipeline logic without waiting
8 minutes for a full LLM analysis.

---

## See Also

- `MASTER_PLAN.md` — Full roadmap: scheduler, Telegram alerts, adaptive sizing, dashboard
- `SETUP.md` — Non-technical setup guide
- `TECHNICAL.md` — Developer reference: architecture, protocol, cross-compilation
