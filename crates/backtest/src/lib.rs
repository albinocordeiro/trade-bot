mod replay;
mod report;
mod service;
mod trade_quality;

pub use replay::{BacktestReplay, ReplayEvent};
pub use report::{BacktestMetrics, BacktestReport, ExecutedRecommendation, ExecutedTrade};
pub use service::{BacktestConfig, BacktestService};
pub use trade_quality::{TradeQualityMetrics, analyze_executed_trades, analyze_realized_pnls};
