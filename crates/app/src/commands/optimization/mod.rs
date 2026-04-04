use crate::optimizer_strategy;
use anyhow::{Result, bail};
use chrono::{DateTime, Datelike, TimeZone, Utc};
use std::{cmp::Ordering, collections::BTreeSet, path::PathBuf, time::Instant};
use tradebot_backtest::{BacktestConfig, BacktestReport};
use tradebot_data::{DatabentoHistoricalSource, ImportedBar};
use tradebot_domain::{Bar, ContractRoot, RiskSnapshot, SimulationSettings, Timeframe};
use tradebot_engine::{HistoricalDataRequest, QuarterlyRollPolicy};
use tradebot_storage::{
    BacktestRunMetadata, OptimizedStrategyResultRecord, OptimizerGenerationRecord,
    SqliteRepository, StoredMarketBar,
};
use tradebot_strategy_sdk::{Strategy, StrategyRegistry};
use tradebot_tui::{
    OptimizationCandidate, OptimizationFloatRange, OptimizationGenerationPoint, OptimizationMode,
    OptimizationObjective, OptimizationSearchSpace, OptimizationSessionSnapshot,
    OptimizationSessionStatus, OptimizationSignalPreview, OptimizationTradePreview,
    OptimizationWindow, ReplayOptimizer, ReplaySignalMarker, ReplayStrategyConfig,
    strategy_trade_management,
};

use super::shared::{
    build_manifest_replay, serialize_strategy_manifest, strategy_manifest_for_config,
    with_simulation_settings,
};

mod eval;
mod persistence;

const OPTIMIZATION_KEEP_COUNT: usize = 5;
const OPTIMIZATION_STAGE_TWO_MIN_SURVIVORS: usize = 25;
const OPTIMIZATION_STAGE_TWO_MAX_SURVIVORS: usize = 1000;
const DEFAULT_TEST_WINDOW_MONTHS: usize = 3;
const MIN_EXIT_REWARD_TO_RISK_RATIO: f64 = 0.75;
const MAX_EXIT_REWARD_TO_RISK_RATIO: f64 = 5.0;
const MIN_PROMOTION_STABILITY_SCORE: f64 = 55.0;

#[derive(Clone, Debug)]
pub(super) struct RawStrategySummary {
    pub(super) raw_signal_count: usize,
    pub(super) recent_signals: Vec<OptimizationSignalPreview>,
    pub(super) markers: Vec<ReplaySignalMarker>,
}

#[derive(Clone, Debug)]
struct ValidationStabilitySummary {
    slice_count: usize,
    supporting_slices: usize,
    weak_slices: usize,
    stability_score: f64,
    best_slice_value: f64,
    worst_slice_value: f64,
}

#[derive(Clone, Debug)]
struct EvaluatedCandidate {
    candidate_index: usize,
    config: ReplayStrategyConfig,
    optimization_report: BacktestReport,
    optimization_raw_strategy: RawStrategySummary,
    training_objective_value: f64,
    validation_report: BacktestReport,
    validation_raw_strategy: RawStrategySummary,
    validation_objective_value: f64,
    validation_score: f64,
    validation_stability: ValidationStabilitySummary,
    test_report: BacktestReport,
    test_raw_strategy: RawStrategySummary,
    test_objective_value: f64,
    training_rank: usize,
}

#[derive(Clone, Debug)]
struct WalkForwardWindow {
    request: HistoricalDataRequest,
    bars: Vec<Bar>,
    window: OptimizationWindow,
    start_index: usize,
    end_index_exclusive: usize,
}

#[derive(Clone, Copy, Debug)]
struct TrainingObjectiveSummary {
    candidate_index: usize,
    objective_value: f64,
}

#[derive(Clone, Debug)]
struct GenerationSurvivor {
    candidate_index: usize,
    config: ReplayStrategyConfig,
}

mod controller;

pub(crate) use controller::EvolutionOptimizerController;

pub(super) fn replay_window_slice(
    bars: &[Bar],
    request: &HistoricalDataRequest,
    window: Option<&OptimizationWindow>,
) -> (Vec<Bar>, HistoricalDataRequest) {
    eval::replay_window_slice(bars, request, window)
}

pub(super) fn collect_raw_strategy_signals(
    bars: &[Bar],
    roll_days_before_expiry: u64,
    max_contracts: i32,
    daily_loss_limit: f64,
    strategy_config: ReplayStrategyConfig,
) -> RawStrategySummary {
    eval::collect_raw_strategy_signals(
        bars,
        roll_days_before_expiry,
        max_contracts,
        daily_loss_limit,
        strategy_config,
    )
}

pub(super) fn seed_fixture_data(
    root: ContractRoot,
    timeframe: Timeframe,
    repository: &SqliteRepository,
) -> Result<usize> {
    persistence::seed_fixture_data(root, timeframe, repository)
}

pub(super) fn persist_imported_bars(
    repository: &SqliteRepository,
    imported_bars: Vec<ImportedBar>,
) -> Result<usize> {
    persistence::persist_imported_bars(repository, imported_bars)
}

pub(super) fn fixture_start() -> DateTime<Utc> {
    persistence::fixture_start()
}

pub(super) fn fixture_end() -> DateTime<Utc> {
    persistence::fixture_end()
}

#[cfg(test)]
mod test_support;
#[cfg(test)]
mod tests;
