# GitHub Issues — mt5-execution-engine

Copy each section into a new GitHub Issue. Label with the tag shown.

---

## [Phase 2] Telegram Bot + Notifications

**Labels**: `enhancement`, `phase-2`, `priority-high`

**Summary**: Add a Telegram bot that sends notifications on key events and accepts commands.

**Tasks**:
- [ ] Create Telegram bot via BotFather, get token and chat ID
- [ ] Add `[telegram]` section to `config/default.toml` (token, chat_id, enabled)
- [ ] Implement `telegram.rs` module: send message function
- [ ] Wire notifications into main loop:
  - [ ] Order submitted (ticker, direction, volume, price, SL, TP)
  - [ ] Order filled / rejected
  - [ ] Stop loss or take profit hit (detected via position polling)
  - [ ] Daily PnL summary (scheduled via cron-like timer)
  - [ ] Error alerts (MT5 disconnect, sidecar crash)
- [ ] Add `/status` command: reply with current positions, equity, PnL
- [ ] Add `/stop` command: set kill switch flag
- [ ] Add `/start` command: clear kill switch flag

**Depends on**: nothing

---

## [Phase 2] Kill Switch

**Labels**: `enhancement`, `phase-2`, `priority-critical`

**Summary**: Emergency stop mechanism. A flag file that, when present, prevents any new order execution.

**Tasks**:
- [ ] Define kill switch file path (`~/.tradingagents/kill_switch` or configurable)
- [ ] RiskManager checks flag file before every order
- [ ] If flag present → reject ALL orders with reason "Kill switch active"
- [ ] Telegram `/stop` writes flag, `/start` removes it
- [ ] Engine logs warning every 30s while kill switch is active

**Depends on**: Telegram bot (for remote trigger)

---

## [Phase 2] Max Daily Loss Limit

**Labels**: `enhancement`, `phase-2`, `priority-high`

**Summary**: Track realized PnL per day. Stop executing if loss exceeds configured limit.

**Tasks**:
- [ ] Add `[risk] max_daily_loss_pct = 5.0` to config
- [ ] Track realized PnL from MT5 position history (or engine's own order tracking)
- [ ] Reset daily PnL counter at configured time (e.g., midnight UTC)
- [ ] If daily loss exceeds limit → reject all orders with reason
- [ ] Send Telegram alert when limit is hit

**Depends on**: nothing

---

## [Phase 2] Order Cooldown

**Labels**: `enhancement`, `phase-2`, `priority-medium`

**Summary**: Minimum cooldown between orders for the same ticker.

**Tasks**:
- [ ] Add `[execution] order_cooldown_minutes = 240` to config
- [ ] Track last order timestamp per ticker in OrderManager
- [ ] RiskManager rejects orders within cooldown window
- [ ] Cooldown override: if rating is Sell (emergency exit), bypass cooldown

**Depends on**: nothing

---

## [Phase 2] Price Gap Protection

**Labels**: `enhancement`, `phase-2`, `priority-medium`

**Summary**: Skip execution if current price deviates too far from the decision's entry price.

**Tasks**:
- [ ] Add `[execution] max_price_gap_pct = 2.0` to config
- [ ] Fetch current bid/ask from MT5 before sending order
- [ ] If `|current_price - entry_price| / entry_price > max_price_gap_pct` → reject with reason
- [ ] Log the gap for review

**Depends on**: nothing

---

## [Phase 3] TradingAgents Headless Mode

**Labels**: `enhancement`, `phase-3`, `priority-critical`

**Summary**: Make `tradingagents` run non-interactively via CLI flags so it can be called by the scheduler.

**Tasks**:
- [ ] Add CLI flags: `--ticker`, `--date`, `--provider`, `--depth`, `--language`, `--analysts`
- [ ] If all required flags are provided, skip interactive prompts
- [ ] Return exit code 0 on success, non-zero on failure
- [ ] Write JSON state log regardless of interactive mode (already done)
- [ ] Test: `tradingagents --ticker XAUUSD --date 2026-04-30 --provider deepseek --depth shallow --analysts market,fundamentals`

**Depends on**: nothing (can be done in TradingAgents repo)

---

## [Phase 3] Multi-Ticker Scheduler

**Labels**: `enhancement`, `phase-3`, `priority-high`

**Summary**: A scheduler that triggers TradingAgents analyses on configured intervals per ticker.

**Tasks**:
- [ ] Add `[scheduler]` section to config: list of `{ticker, interval, sessions}`
- [ ] Implement `scheduler.rs`: tokio-based timer loop
- [ ] Spawn TradingAgents via WSL bridge: `wsl -e tradingagents --ticker X --date Y ...`
- [ ] Respect session windows (e.g., only during London/NY hours)
- [ ] Track in-progress analyses to prevent overlapping runs
- [ ] On completion, engine naturally picks up the JSON output

**Depends on**: TradingAgents Headless Mode

---

## [Phase 4] Trailing Stop Loss

**Labels**: `enhancement`, `phase-4`, `priority-high`

**Summary**: Automatically move stop loss as the position moves in profit.

**Tasks**:
- [ ] Add `[risk] trailing_stop_pct = 2.0` to config (distance from current price)
- [ ] Position polling loop: for each open position, check if price has moved favourably
- [ ] If `|current_price - entry_price| > trailing_distance` → modify SL via sidecar
- [ ] Only move SL in profitable direction (never widen)
- [ ] Telegram notification on SL modification

**Depends on**: Telegram bot (for notifications)

---

## [Phase 4] Adaptive Position Sizing

**Labels**: `enhancement`, `phase-4`, `priority-high`

**Summary**: Adjust position size based on recent win rate and market volatility.

**Tasks**:
- [ ] Track win rate: last N decisions, what % were profitable
- [ ] Fetch ATR from MT5 (or TradingAgents data) for volatility
- [ ] Size formula: `base_size * win_rate_factor * volatility_factor`
  - Win rate > 60% → 1.2x
  - Win rate < 40% → 0.5x
  - High ATR → 0.7x
  - Low ATR → 1.0x
- [ ] Configurable parameter ranges
- [ ] Log sizing decisions for review

**Depends on**: Decision Backtesting (Phase 5) for win rate data

---

## [Phase 5] Performance Dashboard

**Labels**: `enhancement`, `phase-5`, `priority-medium`

**Summary**: Web dashboard showing trading performance over time.

**Tasks**:
- [ ] SQLite database: store orders, positions, PnL snapshots
- [ ] Backend: minimal HTTP server in Rust (or separate Python Flask)
- [ ] Frontend: single HTML page with:
  - [ ] Equity curve (Chart.js)
  - [ ] Win rate by ticker
  - [ ] Win rate by rating
  - [ ] Current positions
  - [ ] Recent decision log
- [ ] Auto-refresh every 30s

**Depends on**: nothing (can start anytime)

---

## [Phase 5] Decision Backtesting

**Labels**: `enhancement`, `phase-5`, `priority-medium`

**Summary**: Replay past decisions against actual outcomes to measure AI performance.

**Tasks**:
- [ ] Parse `trading_memory.md` for all past decisions with outcomes
- [ ] Compute metrics:
  - [ ] Win rate by ticker, by rating, by provider
  - [ ] Average return per decision
  - [ ] Sharpe ratio
  - [ ] Max drawdown
- [ ] Generate periodic report (daily/weekly)
- [ ] Feed results back into adaptive position sizing

**Depends on**: nothing (memory log already exists)

---

## [Phase 4] Correlation Check

**Labels**: `enhancement`, `phase-4`, `priority-low`

**Summary**: Check correlation between existing positions and new order before execution.

**Tasks**:
- [ ] Define correlation groups in config (e.g., `[XAUUSD, XAGUSD]`, `[US30, NASDAQ]`)
- [ ] RiskManager: if opening new position in a group, check if any ticker in that group already has an open position
- [ ] If yes → reduce size or skip

**Depends on**: nothing

---

## [Phase 4] News Blackout

**Labels**: `enhancement`, `phase-4`, `priority-low`

**Summary**: Pause execution around high-impact news events.

**Tasks**:
- [ ] Integrate economic calendar API (ForexFactory scraper or TradingEconomics API)
- [ ] Define blackout window (e.g., 15 min before/after)
- [ ] Scheduler: skip trigger if within blackout window for any relevant currency

**Depends on**: nothing

---

## [Infra] Windows Auto-Start

**Labels**: `enhancement`, `infra`, `priority-medium`

**Summary**: Auto-start engine when Windows boots.

**Tasks**:
- [ ] Create `.bat` launcher script
- [ ] Add to Windows Startup folder (or Task Scheduler)
- [ ] Add health check watchdog: if engine dies, restart

**Depends on**: nothing
