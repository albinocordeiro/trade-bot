use anyhow::Result;
use chrono::{DateTime, Utc};
use tradebot_domain::{PaperPosition, TradingEnvironment, TradingProvider};
use tradebot_engine::{ExecutionSink, LiveDataSource};

/// Snapshot the app can persist or render without knowing provider-specific wire formats.
#[derive(Clone, Debug, PartialEq)]
pub struct TradingAccountSnapshot {
    pub provider: TradingProvider,
    pub environment: TradingEnvironment,
    pub captured_at: DateTime<Utc>,
    pub account_id: Option<String>,
    pub connected: bool,
    pub cash_balance: Option<f64>,
    pub net_liquidation_value: Option<f64>,
    pub realized_pnl: Option<f64>,
    pub unrealized_pnl: Option<f64>,
    pub positions: Vec<PaperPosition>,
}

/// A live-capable provider session extends the existing engine ports with account sync.
///
/// `ExecutionSink` and `LiveDataSource` remain the core broker-agnostic seams. This trait layers
/// provider session/account concerns on top so replay/backtest code does not need to know about
/// gateway connections, account identifiers, or venue-specific session lifecycle.
pub trait TradingSession: LiveDataSource + ExecutionSink {
    fn provider(&self) -> TradingProvider;
    fn environment(&self) -> TradingEnvironment;
    fn sync_account(&mut self) -> Result<TradingAccountSnapshot>;
}
