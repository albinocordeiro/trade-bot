mod bar_aggregation;
mod candlestick_chart;
mod render;
mod replay;
mod replay_compare;
mod run_comparison;
mod settings_tab;
mod signal_feed;
mod strategy_form;
mod strategy_optimization;
mod trades_tab;

pub use replay::{PlaybackSettings, run_replay_dashboard};
pub use replay_compare::{ReplayCompareOverlay, ReplaySignalMarker};
pub use strategy_form::ChartTimeframe;
pub use strategy_optimization::{
    OptimizationCandidate, OptimizationFloatRange, OptimizationIntegerRange, OptimizationMode,
    OptimizationObjective, OptimizationOutcome, OptimizationProgress, OptimizationSearchSpace,
    OptimizationSignalPreview, OptimizationTradePreview, OptimizationWindow,
};
