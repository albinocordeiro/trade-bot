use crate::TradeQualityMetrics;
use chrono::{DateTime, Utc};
use tradebot_domain::{PaperPosition, PositionSide, RiskSnapshot, SignalSide};

#[derive(Clone, Debug, PartialEq)]
pub struct BacktestMetrics {
    pub processed_bars: usize,
    pub generated_signals: usize,
    pub blocked_signals: usize,
    pub executed_orders: usize,
    pub closed_trades: usize,
    pub gross_realized_pnl: f64,
    pub realized_pnl: f64,
    pub unrealized_pnl: f64,
    pub commissions_paid: f64,
    pub max_drawdown: f64,
    pub trade_quality: TradeQualityMetrics,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExecutedRecommendation {
    pub generated_at: DateTime<Utc>,
    pub contract: String,
    pub side: SignalSide,
    pub allowed: bool,
    pub notes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExecutedTrade {
    pub entry_time: DateTime<Utc>,
    pub exit_time: DateTime<Utc>,
    pub contract: String,
    pub side: PositionSide,
    pub quantity: i32,
    pub entry_price: f64,
    pub exit_price: f64,
    pub gross_realized_pnl: f64,
    pub commissions_paid: f64,
    pub realized_pnl: f64,
    pub exit_reason: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BacktestReport {
    pub metrics: BacktestMetrics,
    pub latest_risk: RiskSnapshot,
    pub open_position: Option<PaperPosition>,
    pub recommendations: Vec<ExecutedRecommendation>,
    pub trades: Vec<ExecutedTrade>,
}
