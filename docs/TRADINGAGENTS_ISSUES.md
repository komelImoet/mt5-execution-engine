# GitHub Issues — TradingAgents Repo

Issues to create on the TradingAgents repository (TauricResearch/TradingAgents).

---

## [Feature] Non-Interactive / Headless CLI Mode

**Labels**: `enhancement`, `cli`

**Summary**: Add CLI flags to bypass interactive prompts. Required for automation (scheduler, CI/CD, MT5 bridge).

**Proposed API**:
```bash
tradingagents analyze \
  --ticker XAUUSD \
  --date 2026-04-30 \
  --provider deepseek \
  --quick-model "deepseek-v3.2" \
  --deep-model "deepseek-v3.2-thinking" \
  --depth shallow \
  --language English \
  --analysts market,fundamentals
```

If all required flags are present, skip the interactive questionnaire entirely.

**Acceptance Criteria**:
- [ ] CLI accepts `--ticker`, `--date`, `--provider`, `--quick-model`, `--deep-model`, `--depth`, `--language`, `--analysts`
- [ ] When all required flags are present, no prompts are displayed
- [ ] Exit code 0 on success, non-zero on failure
- [ ] JSON state log still written (already patched)
- [ ] Works with `--checkpoint` flag

---

## [Feature] CLI Flag: Auto-Save Report

**Labels**: `enhancement`, `cli`

**Summary**: Add `--save-report <path>` and `--no-display` flags to skip post-analysis prompts.

**Proposed API**:
```bash
tradingagents analyze --ticker XAUUSD --date 2026-04-30 --save-report /path/to/output --no-display
```

**Acceptance Criteria**:
- [ ] `--save-report <path>` auto-saves without prompting
- [ ] `--no-display` skips the "Display full report?" prompt
- [ ] Both work with headless mode

---

## [Bug] `load_dotenv()` Should Use Absolute Path

**Labels**: `bug`, `cli`

**Summary**: `load_dotenv()` in `cli/main.py` searches for `.env` in the current working directory. If the user runs `tradingagents` from a different directory, environment variables are not loaded.

**Fix**: Use `Path(__file__).resolve().parent.parent` to locate the repo root, and load `.env` from there regardless of CWD.

**Already patched locally** — submitting as a PR.

---

## [Feature] Write JSON State Log After CLI Analysis

**Labels**: `enhancement`

**Summary**: The CLI currently streams the LangGraph directly without calling `_log_state()` or `store_decision()`. This means the JSON state log — the primary artifact consumed by external integrations — is never written when using the CLI.

**Fix**: After analysis stream completes, call:
```python
graph.curr_state = final_state
graph.ticker = selections["ticker"]
graph._log_state(selections["analysis_date"], final_state)
graph.memory_log.store_decision(...)
```

**Already patched locally** — submitting as a PR.

---

## [Feature] MT5 Bridge Documentation

**Labels**: `documentation`

**Summary**: Add `docs/MT5_BRIDGE.md` documenting:
- The JSON state log format consumed by external execution engines
- Environment variables for configuring output paths
- Quick-test tool usage

The bridge engine is a separate project (mt5-execution-engine).
