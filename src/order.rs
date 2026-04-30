use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::time::Instant;

/// The lifecycle of an order pushed to MT5.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderState {
    /// Created locally, awaiting risk check.
    Pending,
    /// Submitted to MT5, awaiting confirmation.
    Submitted,
    /// Filled completely.
    Filled,
    /// Partially filled (remaining volume still working).
    Partial,
    /// Rejected by MT5 or risk manager.
    Rejected,
    /// Closed / exited.
    Closed,
}

/// Tracks the full lifecycle of a single order from decision to closure.
#[derive(Debug, Clone)]
pub struct Order {
    /// Local order ID (UUID).
    pub id: String,
    /// MT5 ticket number (assigned after submission).
    pub mt5_ticket: Option<u64>,
    /// Source TradingAgents decision file path.
    pub source_file: String,
    pub ticker: String,
    pub trade_date: String,
    pub direction: OrderDirection,
    pub volume: Decimal,
    pub entry_price: Option<Decimal>,
    pub stop_loss: Option<Decimal>,
    pub take_profit: Option<Decimal>,
    pub state: OrderState,
    pub fill_price: Option<Decimal>,
    pub commission: Option<Decimal>,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub status_message: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OrderDirection {
    Buy,
    Sell,
}

/// Manages order lifecycle and state transitions.
pub struct OrderManager {
    orders: Vec<Order>,
    max_retries: u32,
    retry_delay_ms: u64,
}

impl OrderManager {
    pub fn new(max_retries: u32, retry_delay_ms: u64) -> Self {
        Self {
            orders: Vec::new(),
            max_retries,
            retry_delay_ms,
        }
    }

    /// Create a new pending order from key parameters.
    pub fn create_order(
        &mut self,
        source_file: &str,
        ticker: &str,
        trade_date: &str,
        direction: OrderDirection,
        volume: Decimal,
        entry_price: Option<Decimal>,
        stop_loss: Option<Decimal>,
        take_profit: Option<Decimal>,
    ) -> &Order {
        let order = Order {
            id: uuid_v7(),
            mt5_ticket: None,
            source_file: source_file.to_string(),
            ticker: ticker.to_string(),
            trade_date: trade_date.to_string(),
            direction,
            volume,
            entry_price,
            stop_loss,
            take_profit,
            state: OrderState::Pending,
            fill_price: None,
            commission: None,
            created_at: Instant::now(),
            updated_at: Instant::now(),
            status_message: None,
        };
        self.orders.push(order);
        self.orders.last().unwrap()
    }

    /// Transition an order to Submitted state.
    pub fn mark_submitted(&mut self, order_id: &str) {
        if let Some(o) = self.find_mut(order_id) {
            o.state = OrderState::Submitted;
            o.updated_at = Instant::now();
        }
    }

    /// Transition an order to Filled state with execution details.
    pub fn mark_filled(
        &mut self,
        order_id: &str,
        mt5_ticket: u64,
        fill_price: Decimal,
        commission: Option<Decimal>,
    ) {
        if let Some(o) = self.find_mut(order_id) {
            o.state = OrderState::Filled;
            o.mt5_ticket = Some(mt5_ticket);
            o.fill_price = Some(fill_price);
            o.commission = commission;
            o.updated_at = Instant::now();
        }
    }

    /// Mark an order as rejected with a reason.
    pub fn mark_rejected(&mut self, order_id: &str, reason: &str) {
        if let Some(o) = self.find_mut(order_id) {
            o.state = OrderState::Rejected;
            o.status_message = Some(reason.to_string());
            o.updated_at = Instant::now();
        }
    }

    /// Mark an order as closed.
    pub fn mark_closed(&mut self, order_id: &str) {
        if let Some(o) = self.find_mut(order_id) {
            o.state = OrderState::Closed;
            o.updated_at = Instant::now();
        }
    }

    /// Get all orders, newest first.
    pub fn all_orders(&self) -> &[Order] {
        &self.orders
    }

    /// Get open orders (Pending, Submitted, Filled, Partial).
    pub fn open_orders(&self) -> Vec<&Order> {
        self.orders
            .iter()
            .filter(|o| {
                matches!(
                    o.state,
                    OrderState::Pending | OrderState::Submitted | OrderState::Filled | OrderState::Partial
                )
            })
            .collect()
    }

    /// Find an order by local ID.
    pub fn find(&self, order_id: &str) -> Option<&Order> {
        self.orders.iter().find(|o| o.id == order_id)
    }

    fn find_mut(&mut self, order_id: &str) -> Option<&mut Order> {
        self.orders.iter_mut().find(|o| o.id == order_id)
    }

    /// Number of retry attempts remaining for a given order context.
    pub fn max_retries(&self) -> u32 {
        self.max_retries
    }

    /// Base delay between retries in milliseconds.
    pub fn retry_delay_ms(&self) -> u64 {
        self.retry_delay_ms
    }
}

fn uuid_v7() -> String {
    uuid::Uuid::new_v4().to_string()
}
