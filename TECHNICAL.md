# MT5 Execution Engine — Technical Documentation

## Deployment Architecture

Two supported topologies:

### Topology A: WSL + Windows (recommended for Windows users)

```
┌─ Windows (Host) ──────────────────────────────────────────┐
│                                                           │
│  MetaTrader 5 Terminal (native)                           │
│       ▲                                                   │
│       │ MetaTrader5 C++ API                               │
│       │                                                   │
│  ┌────┴──────────────────────────────────┐               │
│  │ Python Sidecar (mt5_sidecar.py)       │               │
│  │ Runtime: mt5-sidecar\Scripts\python   │               │
│  │ Deps: MetaTrader5==5.0.5735          │               │
│  │ IPC: stdin/stdout newline-delim JSON  │               │
│  └────┬──────────────────────────────────┘               │
│       │                                                   │
│  ┌────┴──────────────────────────────────┐               │
│  │ MT5 Execution Engine (Rust .exe)      │               │
│  │ Built: x86_64-pc-windows-gnu          │               │
│  │ Watcher: notify crate (ReadDirectory)  │               │
│  │ Watched: C:\Users\<user>\.tradingagents\logs\         │
│  └────┬──────────────────────────────────┘               │
│       │                                                   │
│  C:\Users\<user>\.tradingagents\logs\ ← shared folder    │
│       ▲                                                   │
├───────┼───────────────────────────────────────────────────┤
│       │ WSL filesystem = /mnt/c/Users/<user>/             │
│  ┌────┴──────────────────────────────────┐               │
│  │ TradingAgents (Python, LangGraph)     │               │
│  │ Writes: JSON state logs               │               │
│  │ TRADINGAGENTS_RESULTS_DIR=/mnt/c/...  │               │
│  └───────────────────────────────────────┘               │
└───────────────────────────────────────────────────────────┘
```

### Topology B: Linux-native (for dedicated servers)

```
┌─ Linux ───────────────────────────────────────────────────┐
│                                                           │
│  MetaTrader 5 (via Wine)                                  │
│       ▲                                                   │
│  Python Sidecar ──► MetaTrader5 package                   │
│       ▲                                                   │
│  MT5 Execution Engine (Rust, x86_64-unknown-linux-gnu)    │
│       ▲                                                   │
│  ~/.tradingagents/logs/ ← TradingAgents writes here       │
└───────────────────────────────────────────────────────────┘
```

### Key differences

| Aspect | WSL+Windows | Linux-native |
|--------|------------|--------------|
| Rust target | `x86_64-pc-windows-gnu` (cross-compiled) | `x86_64-unknown-linux-gnu` (native) |
| File watcher | `notify` (ReadDirectoryChangesW) | `notify` (inotify) |
| MT5 connection | Native Windows C++ API | Wine + MetaTrader5 package |
| Python binary | `C:\Users\...\mt5-sidecar\Scripts\python.exe` | System Python or venv |
| Shared folder | WSL `/mnt/c/` ↔ Windows `C:\` | Same filesystem |
| Path separator | `C:\Users\...` (backslash in config) | `/home/...` (forward slash) |

---

## Cross-Compilation: WSL → Windows

The engine binary for Windows is **cross-compiled from WSL** using the GNU ABI target (avoids requiring Visual Studio Build Tools on Windows).

### Toolchain setup

```bash
# In WSL:
pacman -S mingw-w64-gcc          # cross-linker
curl --proto '=https' -sSf https://sh.rustup.rs | sh -s -- -y
source ~/.cargo/env
rustup target add x86_64-pc-windows-gnu
```

### Build command

```bash
source ~/.cargo/env
cargo build --release --target x86_64-pc-windows-gnu
# Binary at: target/x86_64-pc-windows-gnu/release/mt5-execution-engine.exe
```

### Why GNU, not MSVC

The MSVC target requires `link.exe` from Visual Studio Build Tools (~6 GB). The GNU
target links via `x86_64-w64-mingw32-gcc` from `mingw-w64-gcc` (~50 MB in Arch). The
GNU ABI binary runs identically on Windows — MT5 and the Python sidecar don't care
which linker produced the `.exe`.

### Why not build natively on Windows

Rust was installed on Windows via `rustup-init.exe` (MSVC target) during setup, but
the MSVC linker wasn't available. Switching Windows Rust to `stable-x86_64-pc-windows-gnu`
also failed because `dlltool.exe` (part of MinGW) wasn't on the Windows PATH. Cross-
compiling from WSL — where we control the full toolchain via `pacman` — proved more reliable.

If you later install MinGW or Visual Studio on Windows, you can build natively:

```cmd
:: Windows Command Prompt
cd C:\Users\Akhmfz\mt5-execution-engine
C:\Users\Akhmfz\.cargo\bin\cargo.exe build --release
```

---

## Module Data Flow (Real Trace)

This is the actual log output from an end-to-end test (WSL→Windows dry-run):

```
watcher         INFO  File watcher started on: C:\Users\Akhmfz\.tradingagents\logs
watcher         INFO  New decision file detected: ...\full_states_log_2026-04-30.json
watcher         INFO  Parsed decision: NVDA | 2026-04-30 | Buy | entry=950.00 | sl=880.00 | tp=1200.00
main            INFO  Processing decision: NVDA | 2026-04-30 | Buy
main            INFO  Risk check PASSED for NVDA
main            INFO  DRY RUN — would have sent order: NVDA Buy sl=880.00 tp=1200.00
```

Step-by-step walkthrough:

### Step 1: `watcher.rs` — File detection

The `notify` crate's `RecommendedWatcher` uses `ReadDirectoryChangesW` on Windows
(inotify on Linux). Events arrive on a `std::sync::mpsc::Receiver` — a blocking channel.
Since tokio's `select!` requires futures, we bridge the two worlds:

```
OS thread (spawn_blocking)          async task (tokio)
─────────────────────────          ────────────────────
notify_rx.recv_timeout(500ms)      
  │                                 
  ├─► event_tx.try_send(path) ──► event_rx.recv()
  │                                  │
  └─ loop ←── shutdown check         ├─ debounce check
                                      ├─ handle_new_file()
                                      │    ├─ parse_decision_file()
                                      │    └─ tx.send(decision)
                                      └─ loop
```

The `run_notify_loop()` function runs on a dedicated OS thread via `tokio::task::spawn_blocking`.
It uses `recv_timeout(500ms)` to check the shutdown token periodically without busy-waiting.
Events are forwarded via `try_send` — if the async bridge channel is full, events are
dropped (the watcher processes files within 100ms, so backpressure is irrelevant at our
throughput of one file per minute).

On startup, `scan_existing()` walks the log directory tree and marks all existing
`full_states_log_*.json` files as processed. This prevents re-executing old decisions
if the engine restarts.

### Step 2: `parser.rs` — JSON + markdown extraction

The parser handles two data sources:

1. **JSON structure** — `serde_json` deserialises the TradingAgents state file into
   `TradingAgentsState`. Field name aliases handle the discrepancy between
   `trader_investment_plan` (JSON key) and `trader_investment_decision` (struct field).

2. **Markdown fields** — Regex extraction from `final_trade_decision` and
   `trader_investment_plan`. The regexes are tolerant of:
   - Markdown bold (`**Rating**: Buy` and `Rating: **Buy**`)
   - Optional `$` signs before numbers
   - Colon or hyphen separators
   - Newlines after field values

The two-pass rating parser mirrors TradingAgents' own `parse_rating()` in
`tradingagents/agents/utils/rating.py`:
- Pass 1: Look for `**Rating**: X` label → exact match
- Pass 2: Scan for any known rating word in the text
- Fallback: Return `Hold`

Entry price, stop loss, and position sizing are extracted from the **trader proposal**
first (concrete numbers), falling back to the **final decision** (which may fold them
into prose).

### Step 3: `risk.rs` — Pre-execution validation

`RiskManager::evaluate()` gates every decision through five checks:

1. **Rating threshold** — `min_rating` in config (default: Hold). Ratings at or below
   the threshold are skipped unless they're Buy or Sell.
2. **Neutral filter** — Hold is always skipped (no directional action).
3. **Duplicate prevention** — Only one position per ticker. The `open_tickers` set is
   synced from MT5 on every poll cycle.
4. **Stop-loss enforcement** — If the decision lacks a stop-loss, the risk manager
   computes a default: `entry_price * (1 - default_stop_loss_pct)`. If there's no
   entry price either, the decision is rejected.
5. **Exposure limits** — `max_position_notional()` and `remaining_exposure()` are
   computed from actual MT5 equity. The volume calculation (in `compute_volume()`)
   uses these caps.

### Step 4: `connector.rs` — JSON-RPC to Python sidecar

The connector spawns `python_bin` as a child process with piped stdin/stdout. Each
RPC call:

```
Rust                                   Python (child process)
────                                    ─────────────────────
writeln!(stdin, json) ──────────────► sys.stdin.readline()
stdin.flush()                         json.loads(line)
                                      │
BufReader::read_line(&mut line) ◄─── sys.stdout.write(resp + "\n")
                                      sys.stdout.flush()
serde_json::from_str(line)
```

The protocol is synchronous (request → response, no pipelining). At our throughput
of one decision per minute, this is more than sufficient.

### Step 5: `order.rs` + `position.rs` — State tracking

- **OrderManager** creates an `Order` record before sending to MT5, then updates it
  with the ticket number and fill price after execution.
- **PositionTracker** maintains a mirror of MT5's open positions, refreshed on every
  poll cycle (default 5s). The risk manager reads from this to enforce exposure limits.

---

## Python Sidecar Protocol

### Transport

Newline-delimited JSON over stdin/stdout. One request → one response, strictly
sequential. The sidecar is a long-lived child process — it connects to MT5 once on
startup and holds the session.

### Methods

| Method | Params | Returns |
|--------|--------|---------|
| `connect` | `login?: int, password?: str, server?: str` | Connection status |
| `send_order` | `symbol, action(Buy/Sell), volume, price?, sl?, tp?, comment?` | `{ticket, fill_price, volume}` |
| `get_positions` | — | Array of `{ticket, symbol, direction, volume, open_price, current_price, sl, tp, unrealised_pnl, commission, open_time, notional}` |
| `get_account_info` | — | `{login, server, balance, equity, margin, free_margin}` |
| `close_position` | `ticket: int` | `{ticket, fill_price, closed_ticket}` |
| `ping` | — | `"pong"` |
| `shutdown` | — | `"ok"` (sidecar calls `mt5.shutdown()` and exits) |

### Numeric encoding

All prices and volumes are transmitted as **strings** (`"950.25"`) to avoid JSON
floating-point precision loss. Rust parses them into `rust_decimal::Decimal` (96-bit
fixed-point). MT5's internal precision is preserved.

---

## Configuration Reference

### WSL+Windows deployment (`config/default.toml`)

```toml
[watcher]
log_dir = "C:\\Users\\Akhmfz\\.tradingagents\\logs"    # ← double backslash for TOML
debounce_ms = 1000

[mt5]
sidecar_path = "C:\\Users\\Akhmfz\\mt5-execution-engine\\sidecar\\mt5_sidecar.py"
python_bin = "C:\\Users\\Akhmfz\\mt5-sidecar\\Scripts\\python.exe"
mt5_login = 0                                           # 0 = attach to running terminal
mt5_password = ""
mt5_server = ""

[risk]
max_position_pct = 10.0
max_total_exposure_pct = 50.0
min_rating = "Hold"
require_stop_loss = true
default_stop_loss_pct = 5.0

[execution]
max_slippage_pct = 0.5
retry_attempts = 3
retry_delay_ms = 1000
position_poll_interval_ms = 5000

[logging]
level = "info"
json_format = false
log_dir = ""                                            # empty = stdout only
```

### WSL environment variables (in `~/.bashrc`)

```bash
export TRADINGAGENTS_RESULTS_DIR="/mnt/c/Users/Akhmfz/.tradingagents/logs"
export TRADINGAGENTS_CACHE_DIR="/mnt/c/Users/Akhmfz/.tradingagents/cache"
export TRADINGAGENTS_MEMORY_LOG_PATH="/mnt/c/Users/Akhmfz/.tradingagents/memory/trading_memory.md"
```

These point TradingAgents' output to the same physical folder that the Windows engine
watches — the WSL `/mnt/c/` mount is the Windows `C:\` drive.

### Path handling note

The `shellexpand` crate expands `~` in config paths on Linux, but on Windows the
tilde has no meaning. For the Windows deployment, all paths are **absolute** with the
drive letter. The engine does NOT attempt to create the watched directory — it must
exist before startup.

---

## Dependencies (Cargo.toml)

| Crate | Version | Purpose |
|-------|---------|---------|
| `tokio` | 1.x (full) | Async runtime, channels, timers |
| `notify` | 8.x | Cross-platform file system watcher |
| `serde` / `serde_json` | 1.x | JSON parsing (decisions, sidecar IPC) |
| `toml` | 0.8 | Configuration file parsing |
| `rust_decimal` | 1.x | Precise financial arithmetic (96-bit fixed-point) |
| `chrono` | 0.4 | Date parsing (trading dates) |
| `regex` | 1.x | Markdown field extraction from decision text |
| `clap` | 4.x | CLI argument parsing (`--dry-run`, `--config`) |
| `tracing` / `tracing-subscriber` | 0.1 / 0.3 | Structured logging |
| `anyhow` | 1.x | Error propagation |
| `uuid` | 1.x | Order ID generation |
| `shellexpand` | 3.x | Tilde expansion in paths |
| `tokio-util` | 0.7 | CancellationToken for graceful shutdown |
| `dashmap` | 6.x | (Reserved for concurrent position tracking) |

### Why `notify` instead of `inotify`

The original implementation used `inotify` (Linux-only). Switching to `notify`
enables cross-platform support:
- **Linux**: `notify` wraps `inotify` internally
- **Windows**: `notify` wraps `ReadDirectoryChangesW`
- **macOS**: `notify` wraps `FSEvents`

The trade-off is that `notify`'s event loop is blocking (not async), requiring
the `spawn_blocking` bridge pattern described in Step 1 above.

---

## Building & Development

### WSL → Windows cross-compile (one-time setup)

```bash
sudo pacman -S mingw-w64-gcc
curl --proto '=https' -sSf https://sh.rustup.rs | sh -s -- -y
source ~/.cargo/env
rustup target add x86_64-pc-windows-gnu
```

### Build commands

```bash
# Linux-native (WSL)
source ~/.cargo/env && cargo build --release

# Cross-compile for Windows
source ~/.cargo/env && cargo build --release --target x86_64-pc-windows-gnu

# Run tests (13 total)
cargo test
cargo test -- --nocapture
```

### Test summary (13/13 passing)

```
parser::tests::test_parse_rating_buy                        ok
parser::tests::test_parse_rating_overweight                 ok
parser::tests::test_parse_rating_bold_value                 ok
parser::tests::test_parse_rating_fallback                   ok
parser::tests::test_parse_rating_default_hold               ok
parser::tests::test_parse_rating_label_wins_over_prose      ok
parser::tests::test_parse_optional_decimal                  ok
parser::tests::test_parse_trader_action_from_text           ok
risk::tests::test_hold_is_rejected                          ok
risk::tests::test_buy_approved_with_stop_loss               ok
risk::tests::test_duplicate_ticker_rejected                 ok
risk::tests::test_effective_sl_fallback                     ok
integration_tests::test_parse_sample_nvda_buy_decision      ok
```

---

## Adding a New Broker

The sidecar boundary is the portability layer. To support a broker that doesn't use
MT5 (e.g., Interactive Brokers, Alpaca, Binance):

1. Write a new sidecar implementing the same 7-method JSON-RPC protocol
2. Update `config/default.toml` → `mt5.sidecar_path` to point to the new script
3. No changes to the Rust engine — the protocol is stable

The Rust engine only sees the JSON-RPC interface. It doesn't import, link to, or
depend on any broker API directly.
