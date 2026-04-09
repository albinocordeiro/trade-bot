mod bar_aggregation;
mod candlestick_chart;
mod paper_trading_tab;
mod render;
mod render_leaderboard;
mod render_optimization;
mod render_paper;
mod render_runs;
mod render_settings;
mod render_signal_feed;
mod render_support;
mod replay;
mod replay_compare;
mod run_comparison;
mod settings_tab;
mod signal_feed;
mod strategy_catalog;
mod strategy_form;
mod strategy_leaderboard;
mod strategy_optimization;
mod trades_tab;

pub use paper_trading_tab::{
    PaperTradingAccountSummary, PaperTradingGatewayStatusKind, PaperTradingGatewaySummary,
};
pub use replay::{PlaybackSettings, run_replay_dashboard};
pub use replay_compare::{ReplayCompareOverlay, ReplaySignalMarker};
pub use strategy_catalog::{
    built_in_replay_strategy_kinds, default_replay_strategy_config,
    manifest_for_replay_strategy_config, next_replay_strategy_kind,
    replay_strategy_config_from_manifest, strategy_config_detail_lines,
    strategy_config_overview_lines, strategy_trade_management,
};
pub use strategy_form::{ChartTimeframe, ReplayStrategyConfig};
pub use strategy_optimization::{
    OptimizationCandidate, OptimizationCandidateBudget, OptimizationFloatRange,
    OptimizationGenerationPoint, OptimizationIntegerRange, OptimizationMode, OptimizationObjective,
    OptimizationOutcome, OptimizationProgress, OptimizationSearchSpace,
    OptimizationSessionSnapshot, OptimizationSessionStatus, OptimizationSignalPreview,
    OptimizationTradePreview, OptimizationWindow, ReplayOptimizer,
};
