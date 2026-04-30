# MASTER PLAN — Autonomous AI Trading Pipeline

**Goal**: A fully autonomous trading system: AI analysis → execution → monitoring → adaptive risk control, running 24/7 with minimal human intervention.

---

## Architecture Vision (End State)

```
┌─────────────────────────────────────────────────────────────────────┐
│                        SCHEDULER / ORCHESTRATOR                     │
│  Cron-like, runs 24/7. Decides WHEN to analyse each ticker.         │
│  Triggers based on: market open, news events, time intervals.       │
└──────────────────────────────┬──────────────────────────────────────┘
                               │ trigger
┌──────────────────────────────▼──────────────────────────────────────┐
│                     TRADINGAGENTS (Analysis)                        │
│  Multi-agent LLM framework. Produces:                               │
│  - Rating (Buy/Overweight/Hold/Underweight/Sell)                    │
│  - Entry price, stop loss, take profit                             │
│  - Executive summary, investment thesis                            │
│  Output: JSON state file → shared folder                           │
└──────────────────────────────┬──────────────────────────────────────┘
                               │ JSON file
┌──────────────────────────────▼──────────────────────────────────────┐
│                 MT5 EXECUTION ENGINE (Rust)                         │
│  Watches folder → parses decision → risk check → executes on MT5   │
│  Runs on Windows (native MT5 connection)                            │
└──────────────────────────────┬──────────────────────────────────────┘
                               │ order
┌──────────────────────────────▼──────────────────────────────────────┐
│                     METATRADER 5                                    │
│  Order execution, position management, price feeds                  │
│  EA (Expert Advisor) for 24/7 monitoring                           │
└──────────────────────────────┬──────────────────────────────────────┘
                               │ position updates, alerts
┌──────────────────────────────▼──────────────────────────────────────┐
│                      MONITORING LAYER                               │
│  - Telegram bot: notifications, confirmations, alerts              │
│  - Dashboard: PnL, positions, decision log                         │
│  - Emergency stop: manual override via Telegram                    │
└─────────────────────────────────────────────────────────────────────┘
```

---

## Phase 1: Core Pipeline (COMPLETED)

**Status**: DONE

| Component | Description | Status |
|-----------|-------------|--------|
| TradingAgents → JSON output | Patched CLI to write JSON state log after analysis | ✅ |
| MT5 Execution Engine | Rust binary: file watcher, parser, risk manager, MT5 connector | ✅ |
| Python MT5 Sidecar | JSON-RPC bridge: executes orders, syncs positions | ✅ |
| File-size-aware watcher | Re-processes same ticker+date if file content changed | ✅ |
| Filling mode auto-detect | Sidecar queries symbol's supported filling modes | ✅ |
| Notional → lots conversion | Engine sends notional, sidecar converts to MT5 lots | ✅ |
| Risk management | Max position %, max exposure %, stop-loss enforcement | ✅ |
| Cross-compilation WSL→Win | `x86_64-pc-windows-gnu` via `mingw-w64-gcc` | ✅ |
| Live order execution | Confirmed: XAUUSD Sell ticket #1873755563 filled | ✅ |

---

## Phase 2: Reliability & Safety (NOW)

**Goal**: Make the pipeline production-grade. Prevent dumb mistakes from costing real money.

### 2.1 Circuit Breaker / Kill Switch
- **What**: Telegram bot that can disable execution with one message (`/stop`, `/start`)
- **Why**: If market goes crazy or bug detected, you need to stop IMMEDIATELY without finding the terminal
- **How**: Lightweight Telegram bot polls a file flag (`kill_switch.txt`). Engine checks flag before each order.

### 2.2 Telegram Notifications
- **What**: Engine sends Telegram message on:
  - Order submitted (ticker, direction, volume, price, SL, TP)
  - Order filled / rejected
  - Stop loss hit / take profit hit
  - Daily PnL summary
  - Error alerts (sidecar crash, MT5 disconnect)
- **Why**: You can't stare at the engine terminal 24/7. Phone notifications are essential.

### 2.3 Max Daily Loss Limit
- **What**: Configurable max loss per day (e.g., 5% of equity). Engine tracks realized PnL and stops executing if limit hit.
- **Why**: Even with AI, a bad streak can wipe an account. Hard limits prevent this.

### 2.4 Order Cooldown
- **What**: Minimum time between orders for the same ticker (e.g., 4 hours).
- **Why**: TradingAgents might be re-run accidentally. Prevents duplicate orders in quick succession.

### 2.5 Price Gap Protection
- **What**: If current price deviates >X% from the decision's entry price, skip execution.
- **Why**: If you analysed yesterday but execute today at a very different price, the SL/TP levels are wrong.

---

## Phase 3: Scheduler & Automation

**Goal**: No manual `tradingagents` command needed. System runs on a schedule.

### 3.1 Multi-Ticker Scheduler
- **What**: YAML/TOML config listing tickers and their analysis schedules.
  ```yaml
  tickers:
    - symbol: XAUUSD
      sessions: [london, nyse]  # analyse during these sessions
      interval: 4h              # re-analyse every 4 hours
    - symbol: NVDA
      sessions: [nyse]
      interval: 1d
  ```
- **Why**: Gold and stocks have different active hours.

### 3.2 Session-Aware Triggering
- **What**: Only trigger analysis during active trading sessions.
- **How**: Check current time against configured session windows before launching analysis.

### 3.3 WSL Bridge Daemon
- **What**: Lightweight daemon in WSL that receives trigger commands from Windows engine and launches `tradingagents analyze --ticker X --date Y` with CLI arguments (non-interactive mode).
- **Why**: Currently `tradingagents` is interactive. Need a headless mode.

### 3.4 TradingAgents Headless Mode
- **What**: `tradingagents analyze --ticker XAUUSD --date 2026-04-30 --provider deepseek --depth shallow` runs non-interactively.
- **Why**: Required for automation. No human to press Enter on the prompts.

---

## Phase 4: Advanced Risk & Adaptation

### 4.1 Adaptive Position Sizing
- **What**: Position size adjusts based on recent win rate and volatility.
  - Win streak → gradually increase size (up to cap)
  - Loss streak → halve size until recovery
  - High VIX/ATR → reduce size
- **Why**: Kelly criterion in practice. Size up when edge confirmed, size down when uncertain.

### 4.2 Trailing Stop Loss
- **What**: After position is in profit, engine updates SL to lock in gains.
- **How**: Sidecar calls `mt5.order_modify()` or `position_modify()` to move SL as price moves favourably.

### 4.3 Correlation Check
- **What**: Before opening a new position, check correlation with existing positions.
  - If already long XAUUSD, don't go long XAGUSD (silver correlates with gold).
  - If already short US30, long NASDAQ might be directional overlap.
- **Why**: Avoid accidentally doubling exposure to the same risk factor.

### 4.4 News Blackout
- **What**: Pause execution 15 minutes before/after high-impact news (NFP, FOMC, CPI).
- **How**: Economic calendar API (e.g., ForexFactory, TradingEconomics) → filter by impact level.

---

## Phase 5: Analytics & Continuous Improvement

### 5.1 Performance Dashboard
- **What**: Simple web dashboard showing:
  - Equity curve
  - Win rate by ticker, by rating, by session
  - Drawdown periods
  - Decision quality: how often does Buy/Overweight → profit?
- **How**: SQLite database + minimal web UI (or Grafana if you want fancy).

### 5.2 Decision Backtesting
- **What**: Replay past TradingAgents decisions against actual price data. Quantify: was the AI right?
- **Why**: The memory log already stores decisions with outcomes. Aggregate this to measure AI performance.

### 5.3 Model Rotation
- **What**: If provider A consistently outperforms provider B for a specific ticker, auto-switch.
- **Why**: Different LLMs have different strengths. DeepSeek might be better at gold, GPT at tech stocks.

---

## Implementation Priority (Recommended Order)

| # | Task | Effort | Impact | Phase |
|---|------|--------|--------|-------|
| 1 | Telegram notifications | Small | High | 2 |
| 2 | Kill switch via Telegram | Small | Critical | 2 |
| 3 | Max daily loss limit | Small | High | 2 |
| 4 | Price gap protection | Small | Medium | 2 |
| 5 | Order cooldown | Small | Medium | 2 |
| 6 | Headless TradingAgents CLI | Medium | Critical | 3 |
| 7 | Multi-ticker scheduler | Medium | High | 3 |
| 8 | Session-aware triggering | Small | Medium | 3 |
| 9 | Trailing stop loss | Medium | High | 4 |
| 10 | Adaptive position sizing | Medium | High | 4 |
| 11 | Performance dashboard | Large | Medium | 5 |
| 12 | Decision backtesting | Medium | Medium | 5 |
| 13 | Correlation check | Medium | Medium | 4 |
| 14 | News blackout | Medium | Low | 4 |
| 15 | Model rotation | Large | Low | 5 |

---

## Risk & Mitigation

| Risk | Mitigation |
|------|-----------|
| AI hallucinates a bad decision | Risk manager gates: max position %, stop-loss enforcement, rating filter |
| MT5 disconnects | Health check every 5s, Telegram alert on disconnect |
| Rapid-fire duplicate orders | Order cooldown (Phase 2.4), file-size dedup (Phase 1) |
| Market gap makes SL/TP invalid | Price gap protection (Phase 2.5) |
| Bug causes oversized position | Max position % hard cap in risk manager |
| WSL crashes / Windows restarts | Engine auto-starts via Windows Task Scheduler |
| API rate limit / cost | Token counter in TradingAgents, budget alert |

---

## Quick Wins (Do This Week)

1. **Telegram bot** — 50 lines of Python. Biggest QoL improvement.
2. **Kill switch** — trivial file-flag check. Prevents catastrophic scenarios.
3. **Headless mode** — makes everything automatable.
4. **Windows autorun** — put `mt5-execution-engine.exe` in Startup folder so it survives reboots.

---

> **Last updated**: 2026-04-30
> **Current phase**: Phase 1 complete, Phase 2 in progress
