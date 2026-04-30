use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};

use anyhow::{Context, bail};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tracing::{debug, info};

use crate::config::Mt5Config;
use crate::order::OrderDirection;
use crate::position::Position;

/// JSON-RPC request sent to the Python sidecar.
#[derive(Debug, Serialize)]
struct RpcRequest {
    method: String,
    params: Value,
    id: u64,
}

/// Raw JSON-RPC response from the sidecar.
#[derive(Debug, Deserialize)]
struct RpcResponse {
    #[allow(dead_code)]
    id: u64,
    #[serde(default)]
    result: Value,
    #[serde(default)]
    error: Option<RpcError>,
}

#[derive(Debug, Deserialize)]
struct RpcError {
    message: String,
}

/// Manages communication with the Python MT5 sidecar via stdin/stdout JSON-RPC.
pub struct MT5Connector {
    config: Mt5Config,
    stdin: Option<ChildStdin>,
    reader: Option<BufReader<std::process::ChildStdout>>,
    child: Option<Child>,
    request_id: u64,
    connected: bool,
}

// We send commands across a mutex-protected connector.
// This is fine for our throughput (a few orders per minute max).

impl MT5Connector {
    pub fn new(config: Mt5Config) -> Self {
        Self {
            config,
            stdin: None,
            reader: None,
            child: None,
            request_id: 0,
            connected: false,
        }
    }

    /// Launch the Python sidecar process and perform the MT5 handshake.
    pub fn connect(&mut self) -> anyhow::Result<()> {
        if self.connected {
            return Ok(());
        }

        let sidecar = shellexpand::tilde(&self.config.sidecar_path).to_string();

        info!("Launching MT5 sidecar: {} {}", self.config.python_bin, sidecar);

        let mut child = Command::new(&self.config.python_bin)
            .arg(&sidecar)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .with_context(|| format!("Failed to spawn Python sidecar: {} {}", self.config.python_bin, sidecar))?;

        let stdin = child.stdin.take().context("Failed to capture sidecar stdin")?;
        let stdout = child.stdout.take().context("Failed to capture sidecar stdout")?;
        let reader = BufReader::new(stdout);

        self.stdin = Some(stdin);
        self.reader = Some(reader);
        self.child = Some(child);
        self.connected = true;

        // Initialise MT5 connection.
        let params = serde_json::json!({
            "login": self.config.mt5_login,
            "password": self.config.mt5_password,
            "server": self.config.mt5_server,
        });
        let resp = self.call("connect", params)?;

        if resp.error.is_some() {
            self.connected = false;
            bail!("MT5 sidecar connection failed: {}", resp.error.unwrap().message);
        }

        info!("MT5 sidecar connected successfully: {}", resp.result);
        Ok(())
    }

    /// Send a market or limit order to MT5.
    pub fn send_order(
        &mut self,
        ticker: &str,
        direction: OrderDirection,
        volume: Decimal,
        entry_price: Option<Decimal>,
        stop_loss: Option<Decimal>,
        take_profit: Option<Decimal>,
        comment: &str,
    ) -> anyhow::Result<(u64, Decimal)> {
        let order_type = match direction {
            OrderDirection::Buy => "Buy",
            OrderDirection::Sell => "Sell",
        };

        let params = serde_json::json!({
            "symbol": ticker,
            "action": order_type,
            "volume": volume.to_string(),
            "price": entry_price.map(|p| p.to_string()),
            "sl": stop_loss.map(|p| p.to_string()),
            "tp": take_profit.map(|p| p.to_string()),
            "comment": comment,
        });

        let resp = self.call("send_order", params)?;

        if let Some(err) = resp.error {
            bail!("MT5 order rejected: {}", err.message);
        }

        let ticket = resp.result["ticket"]
            .as_u64()
            .context("MT5 response missing ticket number")?;
        let fill_price: Decimal = resp.result["fill_price"]
            .as_str()
            .and_then(|s| Decimal::from_str_exact(s).ok())
            .unwrap_or_default();

        Ok((ticket, fill_price))
    }

    /// Fetch current open positions from MT5.
    pub fn get_positions(&mut self) -> anyhow::Result<Vec<Position>> {
        let resp = self.call("get_positions", serde_json::json!({}))?;

        if let Some(err) = resp.error {
            bail!("Failed to fetch positions: {}", err.message);
        }

        let positions: Vec<RawPosition> = serde_json::from_value(resp.result)
            .context("Failed to parse position data from sidecar")?;

        Ok(positions.into_iter().map(|rp| Position {
            ticket: rp.ticket,
            ticker: rp.symbol,
            direction: rp.direction,
            volume: Decimal::from_str_exact(&rp.volume).unwrap_or_default(),
            open_price: Decimal::from_str_exact(&rp.open_price).unwrap_or_default(),
            current_price: Decimal::from_str_exact(&rp.current_price).unwrap_or_default(),
            sl: rp.sl.and_then(|s| Decimal::from_str_exact(&s).ok()),
            tp: rp.tp.and_then(|s| Decimal::from_str_exact(&s).ok()),
            unrealised_pnl: Decimal::from_str_exact(&rp.unrealised_pnl).unwrap_or_default(),
            commission: Decimal::from_str_exact(&rp.commission).unwrap_or_default(),
            open_time: rp.open_time,
            notional: Decimal::from_str_exact(&rp.notional).unwrap_or_default(),
        }).collect())
    }

    /// Fetch account information from MT5.
    pub fn get_account_info(&mut self) -> anyhow::Result<(Decimal, Decimal)> {
        let resp = self.call("get_account_info", serde_json::json!({}))?;
        if let Some(err) = resp.error {
            bail!("Failed to fetch account info: {}", err.message);
        }
        let equity = resp.result["equity"]
            .as_str()
            .and_then(|s| Decimal::from_str_exact(s).ok())
            .context("Missing equity")?;
        let balance = resp.result["balance"]
            .as_str()
            .and_then(|s| Decimal::from_str_exact(s).ok())
            .context("Missing balance")?;
        Ok((equity, balance))
    }

    /// Close a position by ticket number.
    pub fn close_position(&mut self, ticket: u64) -> anyhow::Result<()> {
        let resp = self.call("close_position", serde_json::json!({"ticket": ticket}))?;
        if let Some(err) = resp.error {
            bail!("Failed to close position {}: {}", ticket, err.message);
        }
        info!("Position {ticket} closed.");
        Ok(())
    }

    /// Health check — ping the sidecar.
    pub fn health_check(&mut self) -> bool {
        match self.call("ping", serde_json::json!({})) {
            Ok(resp) => resp.error.is_none(),
            Err(_) => false,
        }
    }

    /// Shut down the sidecar cleanly.
    pub fn shutdown(&mut self) {
        let _ = self.call("shutdown", serde_json::json!({}));
        if let Some(ref mut child) = self.child {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.connected = false;
        info!("MT5 sidecar shut down.");
    }

    // ------------------------------------------------------------------
    // Internal helpers
    // ------------------------------------------------------------------

    fn call(&mut self, method: &str, params: Value) -> anyhow::Result<RpcResponse> {
        let id = self.request_id;
        self.request_id += 1;

        let req = RpcRequest {
            method: method.to_string(),
            params,
            id,
        };

        let json = serde_json::to_string(&req)?;

        // Write request
        {
            let stdin = self.stdin.as_mut().context("Sidecar stdin not connected")?;
            writeln!(stdin, "{json}")?;
            stdin.flush()?;
        }

        // Read response
        let reader = self.reader.as_mut().context("Sidecar stdout not connected")?;
        let mut line = String::new();
        reader.read_line(&mut line)?;

        debug!("Sidecar <- {json}");
        debug!("Sidecar -> {line}");

        Ok(serde_json::from_str(line.trim())?)
    }
}

impl Drop for MT5Connector {
    fn drop(&mut self) {
        if self.connected {
            self.shutdown();
        }
    }
}

/// Raw position struct matching the sidecar's JSON output.
#[derive(Debug, Deserialize)]
struct RawPosition {
    ticket: u64,
    symbol: String,
    direction: String,
    volume: String,
    open_price: String,
    current_price: String,
    sl: Option<String>,
    tp: Option<String>,
    unrealised_pnl: String,
    commission: String,
    open_time: String,
    notional: String,
}
