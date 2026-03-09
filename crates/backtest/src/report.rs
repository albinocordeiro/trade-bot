use chrono::{DateTime, Utc};
use tradebot_domain::{PaperPosition, RiskSnapshot, SignalSide};

#[derive(Clone, Debug, PartialEq)]
pub struct BacktestMetrics {
    pub processed_bars: usize,
    pub generated_signals: usize,
    pub blocked_signals: usize,
    pub executed_orders: usize,
    pub closed_trades: usize,
    pub realized_pnl: f64,
    pub unrealized_pnl: f64,
    pub max_drawdown: f64,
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
pub struct BacktestReport {
    pub metrics: BacktestMetrics,
    pub latest_risk: RiskSnapshot,
    pub open_position: Option<PaperPosition>,
    pub recommendations: Vec<ExecutedRecommendation>,
}
