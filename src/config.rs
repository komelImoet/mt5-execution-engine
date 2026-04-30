use std::path::PathBuf;

use anyhow::Context;
use serde::{Deserialize, Serialize};

use crate::decision::Rating;

/// Top-level configuration for the MT5 execution engine.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub watcher: WatcherConfig,
    pub mt5: Mt5Config,
    pub risk: RiskConfig,
    pub execution: ExecutionConfig,
    pub logging: LoggingConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WatcherConfig {
    /// Directory where TradingAgents writes JSON state logs.
    pub log_dir: String,
    /// Debounce window for file events in milliseconds.
    pub debounce_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Mt5Config {
    /// Path to the Python sidecar script.
    pub sidecar_path: String,
    /// Python interpreter binary name.
    pub python_bin: String,
    /// MT5 account login (0 = use terminal's current login).
    pub mt5_login: u64,
    pub mt5_password: String,
    pub mt5_server: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RiskConfig {
    /// Max % of equity for a single ticker position.
    pub max_position_pct: f64,
    /// Max % of equity across all open positions.
    pub max_total_exposure_pct: f64,
    /// Minimum rating for order execution.
    pub min_rating: String,
    /// Require stop-loss on every order.
    pub require_stop_loss: bool,
    /// Fallback stop-loss % from entry when decision omits one.
    pub default_stop_loss_pct: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutionConfig {
    pub max_slippage_pct: f64,
    pub retry_attempts: u32,
    pub retry_delay_ms: u64,
    pub position_poll_interval_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoggingConfig {
    pub level: String,
    pub json_format: bool,
    pub log_dir: String,
}

impl Config {
    /// Load configuration from a TOML file, with sensible defaults for missing sections.
    pub fn load(path: &str) -> anyhow::Result<Self> {
        let expanded = shellexpand::tilde(path).to_string();
        let content = std::fs::read_to_string(&expanded)
            .with_context(|| format!("Config file not found: {expanded}"))?;
        let mut cfg: Config = toml::from_str(&content)?;
        cfg.normalise()?;
        Ok(cfg)
    }

    /// Load default configuration (embedded `config/default.toml`).
    pub fn load_default() -> anyhow::Result<Self> {
        let default_toml = include_str!("../config/default.toml");
        let mut cfg: Config = toml::from_str(default_toml)?;
        cfg.normalise()?;
        Ok(cfg)
    }

    /// Expand paths, validate ranges, and apply internal defaults.
    fn normalise(&mut self) -> anyhow::Result<()> {
        // Expand ~ in paths
        self.watcher.log_dir = shellexpand::tilde(&self.watcher.log_dir).to_string();
        self.logging.log_dir = shellexpand::tilde(&self.logging.log_dir).to_string();

        // Validate percentages
        if self.risk.max_position_pct <= 0.0 || self.risk.max_position_pct > 100.0 {
            anyhow::bail!("risk.max_position_pct must be in (0, 100]");
        }
        if self.risk.max_total_exposure_pct <= 0.0 || self.risk.max_total_exposure_pct > 100.0 {
            anyhow::bail!("risk.max_total_exposure_pct must be in (0, 100]");
        }

        Ok(())
    }

    /// Resolve the watcher log_dir to an absolute path, creating it if needed.
    pub fn watcher_log_dir(&self) -> PathBuf {
        let p = PathBuf::from(&self.watcher.log_dir);
        std::fs::create_dir_all(&p).ok();
        p
    }

    /// Parse the configured minimum rating threshold.
    pub fn min_rating(&self) -> Rating {
        Rating::parse(&self.risk.min_rating).unwrap_or(Rating::Hold)
    }
}
