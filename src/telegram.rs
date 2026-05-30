use std::env;

use anyhow::Context;
use serde::Serialize;

use crate::decision::{Decision, Rating, TraderAction};
use crate::order::OrderDirection;
use crate::risk::RiskDecision;

const TG_API: &str = "https://api.telegram.org/bot{token}/sendMessage";

#[derive(Debug, Clone)]
pub struct TelegramBot {
    token: String,
    chat_id: String,
    enabled: bool,
}

impl TelegramBot {
    pub fn from_env() -> Self {
        let token = env::var("TELEGRAM_BOT_TOKEN").unwrap_or_default();
        let chat_id = env::var("TELEGRAM_CHAT_ID").unwrap_or_default();
        let enabled = !token.is_empty() && !chat_id.is_empty();
        Self { token, chat_id, enabled }
    }

    pub fn new(token: String, chat_id: String) -> Self {
        let enabled = !token.is_empty() && !chat_id.is_empty();
        Self { token, chat_id, enabled }
    }

    pub fn send(&self, text: &str) -> anyhow::Result<()> {
        if !self.enabled {
            return Ok(());
        }
        let url = TG_API.replace("{token}", &self.token);
        let body = TgBody { chat_id: &self.chat_id, text, parse_mode: "HTML" };
        let client = reqwest::blocking::Client::new();
        let resp = client
            .post(&url)
            .json(&body)
            .timeout(std::time::Duration::from_secs(10))
            .send()
            .context("Telegram API request failed")?;
        if !resp.status().is_success() {
            let status = resp.status();
            let body_text = resp.text().unwrap_or_default();
            anyhow::bail!("Telegram API error {}: {}", status, body_text);
        }
        Ok(())
    }

    pub fn send_decision(&self, d: &Decision) -> anyhow::Result<()> {
        let rating_icon = match d.rating {
            Rating::Buy => "🟢",
            Rating::Overweight => "🔵",
            Rating::Hold => "🟡",
            Rating::Underweight => "🟠",
            Rating::Sell => "🔴",
        };
        let action_str = match d.action {
            TraderAction::Buy => "Buy",
            TraderAction::Sell => "Sell",
            TraderAction::Hold => "Hold",
        };

        let mut lines = vec![
            format!("<b>Decision Received</b>"),
            format!("━━━━━━━━━━━━━━━━━━"),
            format!("{} <b>Rating:</b> {:?}", rating_icon, d.rating),
            format!("<b>Action:</b> {}", action_str),
            format!("<b>Ticker:</b> {}", d.ticker),
            format!("<b>Date:</b> {}", d.trade_date),
        ];
        if let Some(ref ep) = d.entry_price {
            lines.push(format!("<b>Entry:</b> {}", ep));
        }
        if let Some(ref sl) = d.stop_loss {
            lines.push(format!("<b>Stop Loss:</b> {}", sl));
        }
        if let Some(ref tp) = d.price_target {
            lines.push(format!("<b>Price Target:</b> {}", tp));
        }
        if !d.executive_summary.is_empty() {
            lines.push(format!("<b>Summary:</b> {}", d.executive_summary));
        }
        self.send(&lines.join("\n"))
    }

    pub fn send_risk_decision(&self, ticker: &str, result: &RiskDecision) -> anyhow::Result<()> {
        match result {
            RiskDecision::Approved => self.send(&format!(
                "✅ <b>Risk Check PASSED</b>\n━━━━━━━━━━━━━━━━━━\n<b>Ticker:</b> {}",
                ticker
            )),
            RiskDecision::Rejected(reason) => self.send(&format!(
                "❌ <b>Risk Check REJECTED</b>\n━━━━━━━━━━━━━━━━━━\n<b>Ticker:</b> {}\n<b>Reason:</b> {}",
                ticker, reason
            )),
        }
    }

    pub fn send_order_filled(
        &self,
        ticker: &str,
        ticket: u64,
        fill_price: &str,
        direction: OrderDirection,
    ) -> anyhow::Result<()> {
        let dir_str = match direction {
            OrderDirection::Buy => "Buy",
            OrderDirection::Sell => "Sell",
        };
        self.send(&format!(
            "📈 <b>Order FILLED</b>\n━━━━━━━━━━━━━━━━━━\n<b>Ticker:</b> {}\n<b>Direction:</b> {}\n<b>Ticket:</b> #{}\n<b>Fill Price:</b> {}",
            ticker, dir_str, ticket, fill_price
        ))
    }

    pub fn send_order_failed(&self, ticker: &str, error: &str) -> anyhow::Result<()> {
        self.send(&format!(
            "⚠️ <b>Order FAILED</b>\n━━━━━━━━━━━━━━━━━━\n<b>Ticker:</b> {}\n<b>Error:</b> {}",
            ticker, error
        ))
    }

    pub fn send_position_summary(
        &self,
        open_positions: usize,
        equity: &str,
        balance: &str,
        exposure: &str,
    ) -> anyhow::Result<()> {
        self.send(&format!(
            "📊 <b>Position Summary</b>\n━━━━━━━━━━━━━━━━━━\n<b>Open Positions:</b> {}\n<b>Equity:</b> {}\n<b>Balance:</b> {}\n<b>Exposure:</b> {}",
            open_positions, equity, balance, exposure
        ))
    }

    pub fn send_health(&self, status: &str) -> anyhow::Result<()> {
        self.send(&format!(
            "💚 <b>Engine Health</b>\n━━━━━━━━━━━━━━━━━━\n<b>Status:</b> {}",
            status
        ))
    }

    pub fn send_info(&self, title: &str, body: &str) -> anyhow::Result<()> {
        self.send(&format!(
            "ℹ️ <b>{}</b>\n━━━━━━━━━━━━━━━━━━\n{}",
            title, body
        ))
    }

    pub fn send_error(&self, component: &str, message: &str) -> anyhow::Result<()> {
        self.send(&format!(
            "🚨 <b>Engine Error</b>\n━━━━━━━━━━━━━━━━━━\n<b>Component:</b> {}\n<b>Error:</b> {}",
            component, message
        ))
    }
}

#[derive(Serialize)]
struct TgBody<'a> {
    chat_id: &'a str,
    text: &'a str,
    parse_mode: &'a str,
}
