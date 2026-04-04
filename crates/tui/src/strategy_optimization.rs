use chrono::{DateTime, NaiveTime, Utc};
use crossterm::event::KeyCode;
use serde::{Deserialize, Serialize};
use tradebot_domain::SimulationSettings;
use tradebot_storage::StoredRunSummary;
use tradebot_strategy_sdk::{
    FairValueGapConfig, FairValueGapEntryModel, MovingAverageCrossoverConfig,
    OpeningBoxRejectionConfig,
};

use crate::{strategy_form::ReplayStrategyConfig, strategy_trade_management};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum OptimizationMode {
    StrategyOnly,
    ExecutionAware,
}

impl OptimizationMode {
    pub const ALL: [OptimizationMode; 2] =
        [OptimizationMode::StrategyOnly, OptimizationMode::ExecutionAware];

    pub fn label(self) -> &'static str {
        match self {
            Self::StrategyOnly => "Strategy-only",
            Self::ExecutionAware => "Execution-aware",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::StrategyOnly => {
                "Ranks candidates from raw strategy signals so you can pick one to inspect visually on the chart."
            }
            Self::ExecutionAware => {
                "Ranks candidates after guard blocking so you can see how current execution rules affect them."
            }
        }
    }

    fn next(self) -> Self {
        let index = Self::ALL.iter().position(|candidate| *candidate == self).unwrap_or(0);
        Self::ALL[(index + 1) % Self::ALL.len()]
    }

    fn previous(self) -> Self {
        let index = Self::ALL.iter().position(|candidate| *candidate == self).unwrap_or(0);
        Self::ALL[(index + Self::ALL.len() - 1) % Self::ALL.len()]
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum OptimizationObjective {
    MostSignals,
    HighestValidationNetPnl,
    BestValidationPnlToDrawdown,
    HighestValidationSuccessRate,
}

impl OptimizationObjective {
    pub const ALL: [OptimizationObjective; 4] = [
        OptimizationObjective::MostSignals,
        OptimizationObjective::HighestValidationNetPnl,
        OptimizationObjective::BestValidationPnlToDrawdown,
        OptimizationObjective::HighestValidationSuccessRate,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::MostSignals => "Most total signals",
            Self::HighestValidationNetPnl => "Highest validation net PnL",
            Self::BestValidationPnlToDrawdown => "Best validation PnL / drawdown",
            Self::HighestValidationSuccessRate => "Highest validation success rate",
        }
    }

    pub fn description(self, mode: OptimizationMode) -> &'static str {
        match (mode, self) {
            (OptimizationMode::StrategyOnly, Self::MostSignals) => {
                "Ranks candidates by the largest number of raw strategy signals."
            }
            (OptimizationMode::StrategyOnly, Self::HighestValidationNetPnl) => {
                "Not used in Strategy-only mode. Switch to Execution-aware to rank by validation net profit."
            }
            (OptimizationMode::StrategyOnly, Self::BestValidationPnlToDrawdown) => {
                "Not used in Strategy-only mode. Switch to Execution-aware to rank by validation profit relative to drawdown."
            }
            (OptimizationMode::StrategyOnly, Self::HighestValidationSuccessRate) => {
                "Not used in Strategy-only mode. Switch to Execution-aware to rank by validation trade success."
            }
            (OptimizationMode::ExecutionAware, Self::MostSignals) => {
                "Ranks candidates by the largest number of validation-window signals under the current execution rules. Because exits only matter indirectly here, stop-loss and take-profit values can drift toward fast-closing or asymmetric shapes. Use a PnL-based objective when you want exits optimized for profitability."
            }
            (OptimizationMode::ExecutionAware, Self::HighestValidationNetPnl) => {
                "Ranks candidates by the highest validation-window net profit after simulated costs."
            }
            (OptimizationMode::ExecutionAware, Self::BestValidationPnlToDrawdown) => {
                "Ranks candidates by validation net profit divided by max drawdown, favoring smoother equity curves."
            }
            (OptimizationMode::ExecutionAware, Self::HighestValidationSuccessRate) => {
                "Ranks candidates by the highest win rate on closed validation-window trades."
            }
        }
    }

    fn next(self) -> Self {
        let index = Self::ALL.iter().position(|candidate| *candidate == self).unwrap_or(0);
        Self::ALL[(index + 1) % Self::ALL.len()]
    }

    fn previous(self) -> Self {
        let index = Self::ALL.iter().position(|candidate| *candidate == self).unwrap_or(0);
        Self::ALL[(index + Self::ALL.len() - 1) % Self::ALL.len()]
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum OptimizationCandidateBudget {
    Ten,
    Hundred,
    Thousand,
    TenThousand,
    OneHundredThousand,
    OneMillion,
}

impl OptimizationCandidateBudget {
    pub const ALL: [OptimizationCandidateBudget; 6] = [
        OptimizationCandidateBudget::Ten,
        OptimizationCandidateBudget::Hundred,
        OptimizationCandidateBudget::Thousand,
        OptimizationCandidateBudget::TenThousand,
        OptimizationCandidateBudget::OneHundredThousand,
        OptimizationCandidateBudget::OneMillion,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Ten => "10",
            Self::Hundred => "100",
            Self::Thousand => "1000",
            Self::TenThousand => "10000",
            Self::OneHundredThousand => "100000",
            Self::OneMillion => "1000000",
        }
    }

    pub fn count(self) -> usize {
        match self {
            Self::Ten => 10,
            Self::Hundred => 100,
            Self::Thousand => 1000,
            Self::TenThousand => 10000,
            Self::OneHundredThousand => 100_000,
            Self::OneMillion => 1_000_000,
        }
    }

    fn next(self) -> Self {
        let index = Self::ALL.iter().position(|candidate| *candidate == self).unwrap_or(0);
        Self::ALL[(index + 1) % Self::ALL.len()]
    }

    fn previous(self) -> Self {
        let index = Self::ALL.iter().position(|candidate| *candidate == self).unwrap_or(0);
        Self::ALL[(index + Self::ALL.len() - 1) % Self::ALL.len()]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct OptimizationFloatRange {
    pub min: f64,
    pub max: f64,
    pub guess: f64,
}

impl OptimizationFloatRange {
    pub fn normalized(self) -> (f64, f64) {
        let min = self.min.min(self.max);
        let max = self.min.max(self.max);

        (min, max.max(min))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct OptimizationIntegerRange {
    pub min: usize,
    pub max: usize,
    pub guess: usize,
}

impl OptimizationIntegerRange {
    pub fn normalized(self) -> (usize, usize) {
        let min = self.min.min(self.max).max(1);
        let max = self.min.max(self.max).max(min);

        (min, max)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct OptimizationSearchSpace {
    pub strategy_config: ReplayStrategyConfig,
    pub mode: OptimizationMode,
    pub objective: OptimizationObjective,
    pub candidate_budget: OptimizationCandidateBudget,
    pub walk_forward_training_percent: usize,
    pub validation_slice_count: usize,
    pub min_validation_closed_trades: usize,
    pub entry_model: FairValueGapEntryModel,
    pub setup_timeframe_minutes: usize,
    pub confirmation_timeframe_minutes: usize,
    pub entry_window_start_et: NaiveTime,
    pub entry_window_end_et: NaiveTime,
    pub min_gap_points: OptimizationFloatRange,
    pub min_displacement_points: OptimizationFloatRange,
    pub max_gap_age_bars: OptimizationIntegerRange,
    pub entry_level_ratio: OptimizationFloatRange,
    pub opening_box_breakout_buffer_points: OptimizationFloatRange,
    pub opening_box_midpoint_tolerance_points: OptimizationFloatRange,
    pub opening_box_rejection_confirmation_buffer_points: OptimizationFloatRange,
    pub opening_box_min_rejection_body_points: OptimizationFloatRange,
    pub opening_box_rejection_wick_buffer_points: OptimizationFloatRange,
    pub opening_box_max_retest_bars: OptimizationIntegerRange,
    pub short_window: OptimizationIntegerRange,
    pub long_window: OptimizationIntegerRange,
    pub stop_loss_points: OptimizationFloatRange,
    pub reward_multiple: OptimizationFloatRange,
}

impl OptimizationSearchSpace {
    pub fn initial_guess_config(self) -> ReplayStrategyConfig {
        match self.strategy_config {
            ReplayStrategyConfig::FairValueGap(_) => {
                ReplayStrategyConfig::FairValueGap(FairValueGapConfig {
                    entry_model: self.entry_model,
                    min_gap_points: self.min_gap_points.guess.max(0.0),
                    min_displacement_points: self.min_displacement_points.guess.max(0.0),
                    max_gap_age_bars: self.max_gap_age_bars.guess.max(1),
                    entry_level_ratio: self.entry_level_ratio.guess.clamp(0.0, 1.0),
                    trade_management: tradebot_strategy_sdk::TradeManagementConfig {
                        stop_loss_points: self.stop_loss_points.guess.max(0.0),
                        reward_multiple: self.reward_multiple.guess.max(0.0),
                    },
                    setup_timeframe_minutes: self.setup_timeframe_minutes.max(1),
                    confirmation_timeframe_minutes: self
                        .confirmation_timeframe_minutes
                        .max(1)
                        .min(self.setup_timeframe_minutes.max(1)),
                    entry_window_start_et: self.entry_window_start_et,
                    entry_window_end_et: self.entry_window_end_et,
                })
            }
            ReplayStrategyConfig::MovingAverageCrossover(_) => {
                ReplayStrategyConfig::MovingAverageCrossover(MovingAverageCrossoverConfig {
                    short_window: self.short_window.guess.max(1),
                    long_window: self.long_window.guess.max(self.short_window.guess.max(1) + 1),
                    trade_management: tradebot_strategy_sdk::TradeManagementConfig {
                        stop_loss_points: self.stop_loss_points.guess.max(0.0),
                        reward_multiple: self.reward_multiple.guess.max(0.0),
                    },
                })
            }
            ReplayStrategyConfig::OpeningBoxRejection(config) => {
                ReplayStrategyConfig::OpeningBoxRejection(OpeningBoxRejectionConfig {
                    breakout_buffer_points: self.opening_box_breakout_buffer_points.guess.max(0.0),
                    midpoint_tolerance_points: self
                        .opening_box_midpoint_tolerance_points
                        .guess
                        .max(0.0),
                    rejection_confirmation_buffer_points: self
                        .opening_box_rejection_confirmation_buffer_points
                        .guess
                        .max(0.0),
                    minimum_rejection_body_points: self
                        .opening_box_min_rejection_body_points
                        .guess
                        .max(0.0),
                    rejection_wick_buffer_points: self
                        .opening_box_rejection_wick_buffer_points
                        .guess
                        .max(0.0),
                    max_retest_bars: self.opening_box_max_retest_bars.guess.max(1),
                    minimum_reward_to_risk: config.minimum_reward_to_risk.max(2.0),
                })
            }
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
struct RawOptimizationSearchSpace {
    strategy_config: ReplayStrategyConfig,
    mode: OptimizationMode,
    objective: OptimizationObjective,
    candidate_budget: OptimizationCandidateBudget,
    walk_forward_training_percent: usize,
    validation_slice_count: usize,
    min_validation_closed_trades: usize,
    entry_model: FairValueGapEntryModel,
    setup_timeframe_minutes: usize,
    confirmation_timeframe_minutes: usize,
    entry_window_start_et: NaiveTime,
    entry_window_end_et: NaiveTime,
    min_gap_points: OptimizationFloatRange,
    min_displacement_points: OptimizationFloatRange,
    max_gap_age_bars: OptimizationIntegerRange,
    entry_level_ratio: OptimizationFloatRange,
    opening_box_breakout_buffer_points: Option<OptimizationFloatRange>,
    opening_box_midpoint_tolerance_points: Option<OptimizationFloatRange>,
    opening_box_rejection_confirmation_buffer_points: Option<OptimizationFloatRange>,
    opening_box_min_rejection_body_points: Option<OptimizationFloatRange>,
    opening_box_rejection_wick_buffer_points: Option<OptimizationFloatRange>,
    opening_box_max_retest_bars: Option<OptimizationIntegerRange>,
    short_window: OptimizationIntegerRange,
    long_window: OptimizationIntegerRange,
    stop_loss_points: OptimizationFloatRange,
    reward_multiple: Option<OptimizationFloatRange>,
    take_profit_points: Option<OptimizationFloatRange>,
}

impl<'de> Deserialize<'de> for OptimizationSearchSpace {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = RawOptimizationSearchSpace::deserialize(deserializer)?;
        let opening_box_defaults = OpeningBoxRejectionConfig::default();
        let reward_multiple = raw.reward_multiple.unwrap_or_else(|| {
            raw.take_profit_points
                .map(|take_profit_points| {
                    legacy_reward_multiple_range(raw.stop_loss_points, take_profit_points)
                })
                .unwrap_or(OptimizationFloatRange {
                    min: 0.75,
                    max: 3.0,
                    guess: tradebot_strategy_sdk::TradeManagementConfig::default().reward_multiple,
                })
        });

        Ok(Self {
            strategy_config: raw.strategy_config,
            mode: raw.mode,
            objective: raw.objective,
            candidate_budget: raw.candidate_budget,
            walk_forward_training_percent: raw.walk_forward_training_percent,
            validation_slice_count: raw.validation_slice_count,
            min_validation_closed_trades: raw.min_validation_closed_trades,
            entry_model: raw.entry_model,
            setup_timeframe_minutes: raw.setup_timeframe_minutes,
            confirmation_timeframe_minutes: raw.confirmation_timeframe_minutes,
            entry_window_start_et: raw.entry_window_start_et,
            entry_window_end_et: raw.entry_window_end_et,
            min_gap_points: raw.min_gap_points,
            min_displacement_points: raw.min_displacement_points,
            max_gap_age_bars: raw.max_gap_age_bars,
            entry_level_ratio: raw.entry_level_ratio,
            opening_box_breakout_buffer_points: raw.opening_box_breakout_buffer_points.unwrap_or(
                OptimizationFloatRange {
                    min: 0.0,
                    max: 1.0,
                    guess: opening_box_defaults.breakout_buffer_points,
                },
            ),
            opening_box_midpoint_tolerance_points: raw
                .opening_box_midpoint_tolerance_points
                .unwrap_or(OptimizationFloatRange {
                    min: 0.0,
                    max: 1.5,
                    guess: opening_box_defaults.midpoint_tolerance_points,
                }),
            opening_box_rejection_confirmation_buffer_points: raw
                .opening_box_rejection_confirmation_buffer_points
                .unwrap_or(OptimizationFloatRange {
                    min: 0.0,
                    max: 1.0,
                    guess: opening_box_defaults.rejection_confirmation_buffer_points,
                }),
            opening_box_min_rejection_body_points: raw
                .opening_box_min_rejection_body_points
                .unwrap_or(OptimizationFloatRange {
                    min: 0.0,
                    max: 2.0,
                    guess: opening_box_defaults.minimum_rejection_body_points,
                }),
            opening_box_rejection_wick_buffer_points: raw
                .opening_box_rejection_wick_buffer_points
                .unwrap_or(OptimizationFloatRange {
                    min: 0.0,
                    max: 1.0,
                    guess: opening_box_defaults.rejection_wick_buffer_points,
                }),
            opening_box_max_retest_bars: raw.opening_box_max_retest_bars.unwrap_or(
                OptimizationIntegerRange {
                    min: 4,
                    max: 40,
                    guess: opening_box_defaults.max_retest_bars,
                },
            ),
            short_window: raw.short_window,
            long_window: raw.long_window,
            stop_loss_points: raw.stop_loss_points,
            reward_multiple,
        })
    }
}

fn legacy_reward_multiple_range(
    stop_loss_points: OptimizationFloatRange,
    take_profit_points: OptimizationFloatRange,
) -> OptimizationFloatRange {
    let default_guess = tradebot_strategy_sdk::TradeManagementConfig::default().reward_multiple;
    let (stop_min, stop_max) = stop_loss_points.normalized();
    let (target_min, target_max) = take_profit_points.normalized();
    let min = if stop_max > f64::EPSILON { (target_min.max(0.0) / stop_max).max(0.0) } else { 0.0 };
    let max = if stop_min > f64::EPSILON {
        (target_max.max(0.0) / stop_min).max(min)
    } else if stop_max > f64::EPSILON {
        (target_max.max(0.0) / stop_max).max(min)
    } else {
        default_guess.max(min)
    };
    let guess = if stop_loss_points.guess > f64::EPSILON {
        (take_profit_points.guess.max(0.0) / stop_loss_points.guess).clamp(min, max.max(min))
    } else {
        default_guess.clamp(min, max.max(min))
    };

    OptimizationFloatRange { min, max: max.max(min), guess }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OptimizationTradePreview {
    pub entry_time: String,
    pub contract: String,
    pub side: String,
    pub realized_pnl: f64,
    pub exit_reason: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OptimizationSignalPreview {
    pub generated_at: String,
    pub side: String,
    pub rationale: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OptimizationWindow {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub label: String,
    #[serde(default)]
    pub start_index: usize,
    #[serde(default)]
    pub end_index_exclusive: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OptimizationCandidate {
    pub training_rank: usize,
    pub config: ReplayStrategyConfig,
    pub score: f64,
    pub validation_score: f64,
    pub objective_value: f64,
    pub validation_objective_value: f64,
    pub realized_pnl: f64,
    pub gross_realized_pnl: f64,
    pub commissions_paid: f64,
    pub max_drawdown: f64,
    pub closed_trades: usize,
    pub generated_signals: usize,
    pub blocked_signals: usize,
    pub win_rate: f64,
    pub payoff_ratio: f64,
    pub profit_factor: f64,
    pub expectancy: f64,
    pub average_trade_net_pnl: f64,
    pub saved_run_name: String,
    pub validation_run_name: String,
    pub test_run_name: String,
    pub dominant_blocker: Option<String>,
    pub raw_signal_count: usize,
    pub validation_raw_signal_count: usize,
    pub test_raw_signal_count: usize,
    pub recent_signals: Vec<OptimizationSignalPreview>,
    pub validation_recent_signals: Vec<OptimizationSignalPreview>,
    pub test_recent_signals: Vec<OptimizationSignalPreview>,
    pub trade_preview: Vec<OptimizationTradePreview>,
    pub validation_trade_preview: Vec<OptimizationTradePreview>,
    pub test_trade_preview: Vec<OptimizationTradePreview>,
    pub validation_realized_pnl: f64,
    pub validation_gross_realized_pnl: f64,
    pub validation_commissions_paid: f64,
    pub validation_max_drawdown: f64,
    pub validation_closed_trades: usize,
    pub validation_generated_signals: usize,
    pub validation_blocked_signals: usize,
    pub validation_win_rate: f64,
    pub validation_payoff_ratio: f64,
    pub validation_profit_factor: f64,
    pub validation_expectancy: f64,
    pub validation_average_trade_net_pnl: f64,
    pub validation_dominant_blocker: Option<String>,
    pub validation_slice_count: usize,
    pub validation_supporting_slices: usize,
    pub validation_weak_slices: usize,
    pub validation_stability_score: f64,
    pub validation_best_slice_value: f64,
    pub validation_worst_slice_value: f64,
    pub min_validation_closed_trades: usize,
    pub validation_trade_floor_met: bool,
    pub test_objective_value: f64,
    pub test_realized_pnl: f64,
    pub test_gross_realized_pnl: f64,
    pub test_commissions_paid: f64,
    pub test_max_drawdown: f64,
    pub test_closed_trades: usize,
    pub test_generated_signals: usize,
    pub test_blocked_signals: usize,
    pub test_win_rate: f64,
    pub test_payoff_ratio: f64,
    pub test_profit_factor: f64,
    pub test_expectancy: f64,
    pub test_average_trade_net_pnl: f64,
    pub test_dominant_blocker: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OptimizationOutcome {
    pub mode: OptimizationMode,
    pub objective: OptimizationObjective,
    pub optimization_window: OptimizationWindow,
    pub validation_window: OptimizationWindow,
    pub test_window: OptimizationWindow,
    pub candidates: Vec<OptimizationCandidate>,
    pub saved_runs: Vec<StoredRunSummary>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OptimizationProgress {
    pub completed_candidates: usize,
    pub total_candidates: usize,
    pub status: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum OptimizationSessionStatus {
    Running,
    Paused,
    Completed,
}

impl OptimizationSessionStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Paused => "paused",
            Self::Completed => "completed",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OptimizationGenerationPoint {
    pub generation: usize,
    pub best_validation_score: f64,
    pub median_validation_score: f64,
    pub best_validation_objective: f64,
    pub incumbent_validation_score: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OptimizationSessionSnapshot {
    #[serde(default)]
    pub session_key: String,
    pub status: OptimizationSessionStatus,
    pub root: String,
    pub timeframe: String,
    pub request_start: DateTime<Utc>,
    pub request_end: DateTime<Utc>,
    pub search_space: OptimizationSearchSpace,
    pub simulation_settings: SimulationSettings,
    pub optimization_window: OptimizationWindow,
    pub validation_window: OptimizationWindow,
    pub test_window: OptimizationWindow,
    pub generation: usize,
    pub generation_budget: usize,
    pub generation_progress: usize,
    pub total_evaluations: usize,
    pub evaluations_per_second: f64,
    pub survivor_budget: usize,
    pub current_phase: String,
    pub latest_status: String,
    pub incumbent: Option<OptimizationCandidate>,
    pub elite_candidates: Vec<OptimizationCandidate>,
    pub convergence: Vec<OptimizationGenerationPoint>,
}

pub trait ReplayOptimizer {
    fn snapshot(&self) -> Option<OptimizationSessionSnapshot>;

    fn start_or_resume(
        &mut self,
        search_space: OptimizationSearchSpace,
        simulation_settings: SimulationSettings,
    ) -> anyhow::Result<OptimizationSessionSnapshot>;

    fn pause(&mut self) -> anyhow::Result<OptimizationSessionSnapshot>;

    fn step(&mut self) -> anyhow::Result<Option<OptimizationSessionSnapshot>>;
}

pub(crate) const MIN_EXIT_REWARD_TO_RISK_RATIO: f64 = 0.75;
pub(crate) const MAX_EXIT_REWARD_TO_RISK_RATIO: f64 = 5.0;
pub(crate) const MIN_PROMOTION_STABILITY_SCORE: f64 = 55.0;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum OptimizationCandidateStatus {
    InvalidExitGeometry,
    PromotionReady,
    ThinEvidence,
    Unstable,
    FailsHeldOutTest,
    NeedsReview,
}

impl OptimizationCandidateStatus {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::InvalidExitGeometry => "invalid-exit-geometry",
            Self::PromotionReady => "promotion-ready",
            Self::ThinEvidence => "thin-evidence",
            Self::Unstable => "unstable",
            Self::FailsHeldOutTest => "fails-held-out-test",
            Self::NeedsReview => "needs-review",
        }
    }
}

pub(crate) fn candidate_exit_ratio(candidate: &OptimizationCandidate) -> Option<f64> {
    let trade_management = strategy_trade_management(candidate.config);

    if trade_management.stop_loss_points <= f64::EPSILON
        || trade_management.reward_multiple() <= f64::EPSILON
    {
        None
    } else {
        Some(trade_management.reward_multiple())
    }
}

pub(crate) fn candidate_promotion_ready(candidate: &OptimizationCandidate) -> bool {
    candidate.validation_trade_floor_met
        && candidate.validation_stability_score >= MIN_PROMOTION_STABILITY_SCORE
        && candidate.validation_realized_pnl > 0.0
        && candidate.validation_closed_trades > 0
        && candidate.validation_profit_factor > 1.0
        && candidate.validation_expectancy > 0.0
        && candidate.test_closed_trades > 0
        && candidate.test_realized_pnl > 0.0
        && candidate.test_profit_factor > 1.0
        && candidate.test_expectancy > 0.0
        && candidate_exit_ratio(candidate).is_some_and(|ratio| {
            (MIN_EXIT_REWARD_TO_RISK_RATIO..=MAX_EXIT_REWARD_TO_RISK_RATIO).contains(&ratio)
        })
}

pub(crate) fn candidate_status(candidate: &OptimizationCandidate) -> OptimizationCandidateStatus {
    if candidate_exit_ratio(candidate).is_none() {
        OptimizationCandidateStatus::InvalidExitGeometry
    } else if candidate_promotion_ready(candidate) {
        OptimizationCandidateStatus::PromotionReady
    } else if !candidate.validation_trade_floor_met || candidate.test_closed_trades == 0 {
        OptimizationCandidateStatus::ThinEvidence
    } else if candidate.validation_stability_score < MIN_PROMOTION_STABILITY_SCORE {
        OptimizationCandidateStatus::Unstable
    } else if candidate.test_realized_pnl <= 0.0
        || candidate.test_profit_factor <= 1.0
        || candidate.test_expectancy <= 0.0
    {
        OptimizationCandidateStatus::FailsHeldOutTest
    } else {
        OptimizationCandidateStatus::NeedsReview
    }
}

pub(crate) fn candidate_status_label(candidate: &OptimizationCandidate) -> &'static str {
    candidate_status(candidate).label()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum AppliedReplayFocus {
    Test,
    Training,
    Validation,
}

impl AppliedReplayFocus {
    fn toggle(self) -> Self {
        match self {
            Self::Test => Self::Validation,
            Self::Validation => Self::Training,
            Self::Training => Self::Test,
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Test => "test",
            Self::Training => "training",
            Self::Validation => "validation",
        }
    }
}

pub(crate) const MIN_EXIT_REWARD_TO_RISK_RATIO: f64 = 0.75;
pub(crate) const MAX_EXIT_REWARD_TO_RISK_RATIO: f64 = 5.0;
pub(crate) const MIN_PROMOTION_STABILITY_SCORE: f64 = 55.0;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum OptimizationCandidateStatus {
    PromotionReady,
    NeedsReview,
    ThinEvidence,
    Unstable,
    FailsHeldOutTest,
    InvalidExitGeometry,
}

impl OptimizationCandidateStatus {
    pub(crate) const ALL: [OptimizationCandidateStatus; 6] = [
        OptimizationCandidateStatus::PromotionReady,
        OptimizationCandidateStatus::NeedsReview,
        OptimizationCandidateStatus::ThinEvidence,
        OptimizationCandidateStatus::Unstable,
        OptimizationCandidateStatus::FailsHeldOutTest,
        OptimizationCandidateStatus::InvalidExitGeometry,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::PromotionReady => "promotion-ready",
            Self::NeedsReview => "needs-review",
            Self::ThinEvidence => "thin-evidence",
            Self::Unstable => "unstable",
            Self::FailsHeldOutTest => "fails-held-out-test",
            Self::InvalidExitGeometry => "invalid-exit-geometry",
        }
    }

    fn decision_bucket(self) -> u8 {
        match self {
            Self::InvalidExitGeometry => 0,
            Self::ThinEvidence | Self::FailsHeldOutTest => 1,
            Self::Unstable => 2,
            Self::NeedsReview => 3,
            Self::PromotionReady => 4,
        }
    }
}

pub(crate) fn candidate_exit_ratio(candidate: &OptimizationCandidate) -> Option<f64> {
    let trade_management = strategy_trade_management(candidate.config);

    if trade_management.stop_loss_points <= f64::EPSILON
        || trade_management.reward_multiple() <= f64::EPSILON
    {
        None
    } else {
        Some(trade_management.reward_multiple())
    }
}

pub(crate) fn candidate_promotion_ready(candidate: &OptimizationCandidate) -> bool {
    candidate.validation_trade_floor_met
        && candidate.validation_stability_score >= MIN_PROMOTION_STABILITY_SCORE
        && candidate.validation_realized_pnl > 0.0
        && candidate.validation_closed_trades > 0
        && candidate.validation_profit_factor > 1.0
        && candidate.validation_expectancy > 0.0
        && candidate.test_closed_trades > 0
        && candidate.test_realized_pnl > 0.0
        && candidate.test_profit_factor > 1.0
        && candidate.test_expectancy > 0.0
        && candidate_exit_ratio(candidate).is_some_and(|ratio| {
            (MIN_EXIT_REWARD_TO_RISK_RATIO..=MAX_EXIT_REWARD_TO_RISK_RATIO).contains(&ratio)
        })
}

pub(crate) fn optimization_candidate_status(
    candidate: &OptimizationCandidate,
) -> OptimizationCandidateStatus {
    if candidate_exit_ratio(candidate).is_none() {
        OptimizationCandidateStatus::InvalidExitGeometry
    } else if candidate_promotion_ready(candidate) {
        OptimizationCandidateStatus::PromotionReady
    } else if !candidate.validation_trade_floor_met || candidate.test_closed_trades == 0 {
        OptimizationCandidateStatus::ThinEvidence
    } else if candidate.validation_stability_score < MIN_PROMOTION_STABILITY_SCORE {
        OptimizationCandidateStatus::Unstable
    } else if candidate.test_realized_pnl <= 0.0
        || candidate.test_profit_factor <= 1.0
        || candidate.test_expectancy <= 0.0
    {
        OptimizationCandidateStatus::FailsHeldOutTest
    } else {
        OptimizationCandidateStatus::NeedsReview
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum OptimizationArchiveFilter {
    All,
    PromotionReady,
    NeedsReview,
    ThinEvidence,
    Unstable,
    FailsHeldOutTest,
    InvalidExitGeometry,
}

impl OptimizationArchiveFilter {
    const ALL: [OptimizationArchiveFilter; 7] = [
        OptimizationArchiveFilter::All,
        OptimizationArchiveFilter::PromotionReady,
        OptimizationArchiveFilter::NeedsReview,
        OptimizationArchiveFilter::ThinEvidence,
        OptimizationArchiveFilter::Unstable,
        OptimizationArchiveFilter::FailsHeldOutTest,
        OptimizationArchiveFilter::InvalidExitGeometry,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::All => "all statuses",
            Self::PromotionReady => "promotion ready",
            Self::NeedsReview => "needs review",
            Self::ThinEvidence => "thin evidence",
            Self::Unstable => "unstable",
            Self::FailsHeldOutTest => "fails held-out test",
            Self::InvalidExitGeometry => "invalid exit geometry",
        }
    }

    fn next(self) -> Self {
        let index = Self::ALL.iter().position(|candidate| *candidate == self).unwrap_or(0);
        Self::ALL[(index + 1) % Self::ALL.len()]
    }

    fn matches(self, candidate: &OptimizationCandidate) -> bool {
        match self.status() {
            Some(status) => optimization_candidate_status(candidate) == status,
            None => true,
        }
    }

    fn status(self) -> Option<OptimizationCandidateStatus> {
        match self {
            Self::All => None,
            Self::PromotionReady => Some(OptimizationCandidateStatus::PromotionReady),
            Self::NeedsReview => Some(OptimizationCandidateStatus::NeedsReview),
            Self::ThinEvidence => Some(OptimizationCandidateStatus::ThinEvidence),
            Self::Unstable => Some(OptimizationCandidateStatus::Unstable),
            Self::FailsHeldOutTest => Some(OptimizationCandidateStatus::FailsHeldOutTest),
            Self::InvalidExitGeometry => Some(OptimizationCandidateStatus::InvalidExitGeometry),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum OptimizationArchiveSort {
    DecisionPriority,
    ValidationScore,
    TestObjective,
    Stability,
    ValidationTrades,
}

impl OptimizationArchiveSort {
    const ALL: [OptimizationArchiveSort; 5] = [
        OptimizationArchiveSort::DecisionPriority,
        OptimizationArchiveSort::ValidationScore,
        OptimizationArchiveSort::TestObjective,
        OptimizationArchiveSort::Stability,
        OptimizationArchiveSort::ValidationTrades,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::DecisionPriority => "decision priority",
            Self::ValidationScore => "validation score",
            Self::TestObjective => "held-out test objective",
            Self::Stability => "stability",
            Self::ValidationTrades => "validation trades",
        }
    }

    fn next(self) -> Self {
        let index = Self::ALL.iter().position(|candidate| *candidate == self).unwrap_or(0);
        Self::ALL[(index + 1) % Self::ALL.len()]
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum OptimizationArchiveFilter {
    All,
    PromotionReady,
    NeedsReview,
    ThinEvidence,
    Unstable,
    FailsHeldOutTest,
    InvalidExitGeometry,
}

impl OptimizationArchiveFilter {
    const ALL: [OptimizationArchiveFilter; 7] = [
        OptimizationArchiveFilter::All,
        OptimizationArchiveFilter::PromotionReady,
        OptimizationArchiveFilter::NeedsReview,
        OptimizationArchiveFilter::ThinEvidence,
        OptimizationArchiveFilter::Unstable,
        OptimizationArchiveFilter::FailsHeldOutTest,
        OptimizationArchiveFilter::InvalidExitGeometry,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::All => "all status buckets",
            Self::PromotionReady => "promotion-ready",
            Self::NeedsReview => "needs-review",
            Self::ThinEvidence => "thin-evidence",
            Self::Unstable => "unstable",
            Self::FailsHeldOutTest => "fails-held-out-test",
            Self::InvalidExitGeometry => "invalid-exit-geometry",
        }
    }

    fn next(self) -> Self {
        let index = Self::ALL.iter().position(|candidate| *candidate == self).unwrap_or(0);
        Self::ALL[(index + 1) % Self::ALL.len()]
    }

    fn includes(self, candidate: &OptimizationCandidate) -> bool {
        match self {
            Self::All => true,
            Self::PromotionReady => {
                candidate_status(candidate) == OptimizationCandidateStatus::PromotionReady
            }
            Self::NeedsReview => {
                candidate_status(candidate) == OptimizationCandidateStatus::NeedsReview
            }
            Self::ThinEvidence => {
                candidate_status(candidate) == OptimizationCandidateStatus::ThinEvidence
            }
            Self::Unstable => candidate_status(candidate) == OptimizationCandidateStatus::Unstable,
            Self::FailsHeldOutTest => {
                candidate_status(candidate) == OptimizationCandidateStatus::FailsHeldOutTest
            }
            Self::InvalidExitGeometry => {
                candidate_status(candidate) == OptimizationCandidateStatus::InvalidExitGeometry
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum OptimizationField {
    Mode,
    Objective,
    CandidateBudget,
    WalkForwardTrainingPercent,
    ValidationSliceCount,
    MinValidationClosedTrades,
    ShortWindowMin,
    ShortWindowMax,
    ShortWindowGuess,
    LongWindowMin,
    LongWindowMax,
    LongWindowGuess,
    MinGapMin,
    MinGapMax,
    MinGapGuess,
    MinDisplacementMin,
    MinDisplacementMax,
    MinDisplacementGuess,
    MaxGapAgeMin,
    MaxGapAgeMax,
    MaxGapAgeGuess,
    EntryRatioMin,
    EntryRatioMax,
    EntryRatioGuess,
    OpeningBoxBreakoutBufferMin,
    OpeningBoxBreakoutBufferMax,
    OpeningBoxBreakoutBufferGuess,
    OpeningBoxMidpointToleranceMin,
    OpeningBoxMidpointToleranceMax,
    OpeningBoxMidpointToleranceGuess,
    OpeningBoxReclaimBufferMin,
    OpeningBoxReclaimBufferMax,
    OpeningBoxReclaimBufferGuess,
    OpeningBoxMinBodyMin,
    OpeningBoxMinBodyMax,
    OpeningBoxMinBodyGuess,
    OpeningBoxWickBufferMin,
    OpeningBoxWickBufferMax,
    OpeningBoxWickBufferGuess,
    OpeningBoxRetestBarsMin,
    OpeningBoxRetestBarsMax,
    OpeningBoxRetestBarsGuess,
    StopLossMin,
    StopLossMax,
    StopLossGuess,
    RewardMultipleMin,
    RewardMultipleMax,
    RewardMultipleGuess,
    OptimizeButton,
    ReplayIncumbentButton,
}

impl OptimizationField {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Mode => "Optimization mode",
            Self::Objective => "Optimization objective",
            Self::CandidateBudget => "Generation budget",
            Self::WalkForwardTrainingPercent => "Training split (%)",
            Self::ValidationSliceCount => "Validation slices",
            Self::MinValidationClosedTrades => "Min validation trades",
            Self::ShortWindowMin => "Short window range start",
            Self::ShortWindowMax => "Short window range end",
            Self::ShortWindowGuess => "Short window initial guess",
            Self::LongWindowMin => "Long window range start",
            Self::LongWindowMax => "Long window range end",
            Self::LongWindowGuess => "Long window initial guess",
            Self::MinGapMin => "Min gap range start",
            Self::MinGapMax => "Min gap range end",
            Self::MinGapGuess => "Min gap initial guess",
            Self::MinDisplacementMin => "Min displacement range start",
            Self::MinDisplacementMax => "Min displacement range end",
            Self::MinDisplacementGuess => "Min displacement initial guess",
            Self::MaxGapAgeMin => "Max gap age range start",
            Self::MaxGapAgeMax => "Max gap age range end",
            Self::MaxGapAgeGuess => "Max gap age initial guess",
            Self::EntryRatioMin => "Entry ratio range start",
            Self::EntryRatioMax => "Entry ratio range end",
            Self::EntryRatioGuess => "Entry ratio initial guess",
            Self::OpeningBoxBreakoutBufferMin => "Breakout buffer range start",
            Self::OpeningBoxBreakoutBufferMax => "Breakout buffer range end",
            Self::OpeningBoxBreakoutBufferGuess => "Breakout buffer initial guess",
            Self::OpeningBoxMidpointToleranceMin => "Midpoint tolerance range start",
            Self::OpeningBoxMidpointToleranceMax => "Midpoint tolerance range end",
            Self::OpeningBoxMidpointToleranceGuess => "Midpoint tolerance initial guess",
            Self::OpeningBoxReclaimBufferMin => "Reclaim buffer range start",
            Self::OpeningBoxReclaimBufferMax => "Reclaim buffer range end",
            Self::OpeningBoxReclaimBufferGuess => "Reclaim buffer initial guess",
            Self::OpeningBoxMinBodyMin => "Min rejection body range start",
            Self::OpeningBoxMinBodyMax => "Min rejection body range end",
            Self::OpeningBoxMinBodyGuess => "Min rejection body initial guess",
            Self::OpeningBoxWickBufferMin => "Rejection wick buffer range start",
            Self::OpeningBoxWickBufferMax => "Rejection wick buffer range end",
            Self::OpeningBoxWickBufferGuess => "Rejection wick buffer initial guess",
            Self::OpeningBoxRetestBarsMin => "Max retest bars range start",
            Self::OpeningBoxRetestBarsMax => "Max retest bars range end",
            Self::OpeningBoxRetestBarsGuess => "Max retest bars initial guess",
            Self::StopLossMin => "Stop loss range start",
            Self::StopLossMax => "Stop loss range end",
            Self::StopLossGuess => "Stop loss initial guess",
            Self::RewardMultipleMin => "Reward multiple range start",
            Self::RewardMultipleMax => "Reward multiple range end",
            Self::RewardMultipleGuess => "Reward multiple initial guess",
            Self::OptimizeButton => "Optimize",
            Self::ReplayIncumbentButton => "Replay incumbent",
        }
    }

    pub(crate) fn help_text(
        self,
        mode: OptimizationMode,
        objective: OptimizationObjective,
    ) -> &'static str {
        match self {
            Self::Mode => mode.description(),
            Self::Objective => objective.description(mode),
            Self::CandidateBudget => {
                "How many candidate parameter sets each evolutionary generation evaluates before breeding the next one."
            }
            Self::WalkForwardTrainingPercent => {
                "Percent of the pre-test data reserved for training before the disjoint validation window ranks survivors."
            }
            Self::ValidationSliceCount => {
                "How many consecutive slices the holdout window is broken into when judging stability."
            }
            Self::MinValidationClosedTrades => {
                "Minimum number of closed validation trades required before an execution-aware candidate is treated as trustworthy."
            }
            Self::ShortWindowMin | Self::ShortWindowMax | Self::ShortWindowGuess => {
                "Faster moving-average lookback. Keep it shorter than the long window so the crossover remains meaningful."
            }
            Self::LongWindowMin | Self::LongWindowMax | Self::LongWindowGuess => {
                "Slower moving-average lookback. The optimizer will clamp it to stay above the short window."
            }
            Self::MinGapMin | Self::MinGapMax | Self::MinGapGuess => {
                "Minimum gap size required to treat a three-candle imbalance as tradeable."
            }
            Self::MinDisplacementMin | Self::MinDisplacementMax | Self::MinDisplacementGuess => {
                "Minimum middle-candle body size required to count as displacement."
            }
            Self::MaxGapAgeMin | Self::MaxGapAgeMax | Self::MaxGapAgeGuess => {
                "How many bars an untouched fair value gap can stay valid before it expires."
            }
            Self::EntryRatioMin | Self::EntryRatioMax | Self::EntryRatioGuess => {
                "Where the replay enters inside the gap: 0.0 near edge, 0.5 midpoint, 1.0 far edge."
            }
            Self::OpeningBoxBreakoutBufferMin
            | Self::OpeningBoxBreakoutBufferMax
            | Self::OpeningBoxBreakoutBufferGuess => {
                "Close distance beyond the 08:00-08:15 ET box required before the setup is considered a breakout."
            }
            Self::OpeningBoxMidpointToleranceMin
            | Self::OpeningBoxMidpointToleranceMax
            | Self::OpeningBoxMidpointToleranceGuess => {
                "Touch allowance around the opening-box midpoint when waiting for the retest."
            }
            Self::OpeningBoxReclaimBufferMin
            | Self::OpeningBoxReclaimBufferMax
            | Self::OpeningBoxReclaimBufferGuess => {
                "How far the rejection candle must close back beyond the midpoint before the reclaim counts as valid."
            }
            Self::OpeningBoxMinBodyMin
            | Self::OpeningBoxMinBodyMax
            | Self::OpeningBoxMinBodyGuess => {
                "Minimum candle body size in the breakout direction on the rejection bar. Larger values filter weaker midpoint rejections."
            }
            Self::OpeningBoxWickBufferMin
            | Self::OpeningBoxWickBufferMax
            | Self::OpeningBoxWickBufferGuess => {
                "Extra stop buffer beyond the rejection wick after the midpoint retest."
            }
            Self::OpeningBoxRetestBarsMin
            | Self::OpeningBoxRetestBarsMax
            | Self::OpeningBoxRetestBarsGuess => {
                "How many bars the strategy waits for a midpoint retest before the setup expires."
            }
            Self::StopLossMin | Self::StopLossMax | Self::StopLossGuess => {
                "Strategy-owned stop distance in points. The optimizer persists exits as stop plus reward multiple, then derives the internal take-profit only when placing or simulating orders."
            }
            Self::RewardMultipleMin | Self::RewardMultipleMax | Self::RewardMultipleGuess => {
                "Target distance expressed as a multiple of the stop. The optimizer keeps this multiple inside a health band so exits do not drift into pathological shapes."
            }
            Self::OptimizeButton => {
                "Starts a new evolutionary search or resumes the paused one. If you changed objective or ranges since the last pause, the optimizer starts fresh and only reuses the current winner/archive as breeding seeds."
            }
            Self::ReplayIncumbentButton => {
                "Loads the current best validation-ranked candidate into Replay so you can inspect it on the held-out test window."
            }
        }
    }

    fn accepts_decimal(self) -> bool {
        !matches!(
            self,
            Self::Mode
                | Self::Objective
                | Self::CandidateBudget
                | Self::WalkForwardTrainingPercent
                | Self::ValidationSliceCount
                | Self::MinValidationClosedTrades
                | Self::ShortWindowMin
                | Self::ShortWindowMax
                | Self::ShortWindowGuess
                | Self::LongWindowMin
                | Self::LongWindowMax
                | Self::LongWindowGuess
                | Self::MaxGapAgeMin
                | Self::MaxGapAgeMax
                | Self::MaxGapAgeGuess
                | Self::OpeningBoxRetestBarsMin
                | Self::OpeningBoxRetestBarsMax
                | Self::OpeningBoxRetestBarsGuess
                | Self::OptimizeButton
                | Self::ReplayIncumbentButton
        )
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct OptimizationFieldView {
    pub(crate) field: OptimizationField,
    pub(crate) value: String,
    pub(crate) selected: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum OptimizationAction {
    None,
    Redraw,
    StartOrResume(OptimizationSearchSpace),
    PauseOptimization,
    ApplyOptimizedCandidate(OptimizationCandidate),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum OptimizationPanelFocus {
    Form,
    Session,
    Archive,
    Incumbent,
}

impl OptimizationPanelFocus {
    const ALL: [OptimizationPanelFocus; 4] = [
        OptimizationPanelFocus::Form,
        OptimizationPanelFocus::Session,
        OptimizationPanelFocus::Archive,
        OptimizationPanelFocus::Incumbent,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Form => "form",
            Self::Session => "session",
            Self::Archive => "archive",
            Self::Incumbent => "incumbent",
        }
    }

    fn next(self) -> Self {
        let index = Self::ALL.iter().position(|candidate| *candidate == self).unwrap_or(0);
        Self::ALL[(index + 1) % Self::ALL.len()]
    }

    fn previous(self) -> Self {
        let index = Self::ALL.iter().position(|candidate| *candidate == self).unwrap_or(0);
        Self::ALL[(index + Self::ALL.len() - 1) % Self::ALL.len()]
    }
}

#[derive(Clone, Debug)]
pub(crate) struct StrategyOptimizationState {
    strategy_config: ReplayStrategyConfig,
    mode: OptimizationMode,
    objective: OptimizationObjective,
    candidate_budget: OptimizationCandidateBudget,
    walk_forward_training_percent: usize,
    validation_slice_count: usize,
    min_validation_closed_trades: usize,
    entry_model: FairValueGapEntryModel,
    setup_timeframe_minutes: usize,
    confirmation_timeframe_minutes: usize,
    entry_window_start_et: NaiveTime,
    entry_window_end_et: NaiveTime,
    min_gap_points: OptimizationFloatRange,
    min_displacement_points: OptimizationFloatRange,
    max_gap_age_bars: OptimizationIntegerRange,
    entry_level_ratio: OptimizationFloatRange,
    opening_box_breakout_buffer_points: OptimizationFloatRange,
    opening_box_midpoint_tolerance_points: OptimizationFloatRange,
    opening_box_rejection_confirmation_buffer_points: OptimizationFloatRange,
    opening_box_min_rejection_body_points: OptimizationFloatRange,
    opening_box_rejection_wick_buffer_points: OptimizationFloatRange,
    opening_box_max_retest_bars: OptimizationIntegerRange,
    short_window: OptimizationIntegerRange,
    long_window: OptimizationIntegerRange,
    stop_loss_points: OptimizationFloatRange,
    reward_multiple: OptimizationFloatRange,
    selected_field: OptimizationField,
    focused_panel: OptimizationPanelFocus,
    edit_buffer: Option<String>,
    status_message: Option<String>,
    optimizer_session: Option<OptimizationSessionSnapshot>,
    applied_candidate: Option<OptimizationCandidate>,
    applied_replay_focus: AppliedReplayFocus,
    archive_filter: OptimizationArchiveFilter,
    archive_sort: OptimizationArchiveSort,
    archive_filter: OptimizationArchiveFilter,
    selected_archive_index: usize,
    session_scroll_offset: usize,
    archive_scroll_offset: usize,
    incumbent_scroll_offset: usize,
}

impl StrategyOptimizationState {
    pub(crate) fn new(config: ReplayStrategyConfig) -> Self {
        let defaults = FairValueGapConfig::default();
        let opening_box_defaults = OpeningBoxRejectionConfig::default();
        let mut state = Self {
            strategy_config: config,
            mode: OptimizationMode::StrategyOnly,
            objective: OptimizationObjective::MostSignals,
            candidate_budget: OptimizationCandidateBudget::Thousand,
            walk_forward_training_percent: 70,
            validation_slice_count: 3,
            min_validation_closed_trades: 5,
            entry_model: defaults.entry_model,
            setup_timeframe_minutes: defaults.setup_timeframe_minutes.max(1),
            confirmation_timeframe_minutes: defaults.confirmation_timeframe_minutes.max(1),
            entry_window_start_et: defaults.entry_window_start_et,
            entry_window_end_et: defaults.entry_window_end_et,
            min_gap_points: OptimizationFloatRange {
                min: 1.0,
                max: 3.0,
                guess: defaults.min_gap_points,
            },
            min_displacement_points: OptimizationFloatRange {
                min: 2.0,
                max: 6.0,
                guess: defaults.min_displacement_points,
            },
            max_gap_age_bars: OptimizationIntegerRange {
                min: 6,
                max: 24,
                guess: defaults.max_gap_age_bars,
            },
            entry_level_ratio: OptimizationFloatRange {
                min: 0.0,
                max: 1.0,
                guess: defaults.entry_level_ratio,
            },
            opening_box_breakout_buffer_points: OptimizationFloatRange {
                min: 0.0,
                max: 1.0,
                guess: opening_box_defaults.breakout_buffer_points,
            },
            opening_box_midpoint_tolerance_points: OptimizationFloatRange {
                min: 0.0,
                max: 1.5,
                guess: opening_box_defaults.midpoint_tolerance_points,
            },
            opening_box_rejection_confirmation_buffer_points: OptimizationFloatRange {
                min: 0.0,
                max: 1.0,
                guess: opening_box_defaults.rejection_confirmation_buffer_points,
            },
            opening_box_min_rejection_body_points: OptimizationFloatRange {
                min: 0.0,
                max: 2.0,
                guess: opening_box_defaults.minimum_rejection_body_points,
            },
            opening_box_rejection_wick_buffer_points: OptimizationFloatRange {
                min: 0.0,
                max: 1.0,
                guess: opening_box_defaults.rejection_wick_buffer_points,
            },
            opening_box_max_retest_bars: OptimizationIntegerRange {
                min: 4,
                max: 40,
                guess: opening_box_defaults.max_retest_bars,
            },
            short_window: OptimizationIntegerRange { min: 2, max: 12, guess: 5 },
            long_window: OptimizationIntegerRange { min: 5, max: 30, guess: 12 },
            stop_loss_points: OptimizationFloatRange { min: 4.0, max: 16.0, guess: 8.0 },
            reward_multiple: OptimizationFloatRange { min: 0.75, max: 3.0, guess: 1.5 },
            selected_field: OptimizationField::Mode,
            focused_panel: OptimizationPanelFocus::Form,
            edit_buffer: None,
            status_message: None,
            optimizer_session: None,
            applied_candidate: None,
            applied_replay_focus: AppliedReplayFocus::Test,
            archive_filter: OptimizationArchiveFilter::All,
            archive_sort: OptimizationArchiveSort::DecisionPriority,
            archive_filter: OptimizationArchiveFilter::All,
            selected_archive_index: 0,
            session_scroll_offset: 0,
            archive_scroll_offset: 0,
            incumbent_scroll_offset: 0,
        };
        state.load_strategy_defaults(config);
        state
    }

    pub(crate) fn strategy_config(&self) -> ReplayStrategyConfig {
        self.strategy_config
    }

    pub(crate) fn is_editing(&self) -> bool {
        self.edit_buffer.is_some()
    }

    pub(crate) fn is_running(&self) -> bool {
        self.optimizer_session
            .as_ref()
            .is_some_and(|session| session.status == OptimizationSessionStatus::Running)
    }

    pub(crate) fn status_message(&self) -> Option<&str> {
        self.status_message.as_deref().or_else(|| {
            self.optimizer_session.as_ref().map(|session| session.latest_status.as_str())
        })
    }

    pub(crate) fn field_views(&self) -> Vec<OptimizationFieldView> {
        self.visible_fields()
            .into_iter()
            .map(|field| OptimizationFieldView {
                field,
                value: self.field_value(field),
                selected: field == self.selected_field,
            })
            .collect()
    }

    pub(crate) fn selected_field(&self) -> OptimizationField {
        self.selected_field
    }

    pub(crate) fn focused_panel(&self) -> OptimizationPanelFocus {
        self.focused_panel
    }

    pub(crate) fn selected_field_help(&self) -> &'static str {
        self.selected_field.help_text(self.mode, self.objective)
    }

    pub(crate) fn mode(&self) -> OptimizationMode {
        self.mode
    }

    pub(crate) fn objective(&self) -> OptimizationObjective {
        self.objective
    }

    pub(crate) fn optimized_candidates(&self) -> &[OptimizationCandidate] {
        self.optimizer_session
            .as_ref()
            .map(|session| session.elite_candidates.as_slice())
            .unwrap_or(&[])
    }

    pub(crate) fn sorted_candidates(&self) -> Vec<&OptimizationCandidate> {
        let mut candidates = self
            .optimized_candidates()
            .iter()
            .filter(|candidate| self.archive_filter.matches(candidate))
            .collect::<Vec<_>>();
        candidates.sort_by(|left, right| self.compare_candidates(left, right));
        candidates.retain(|candidate| self.archive_filter.matches(candidate));
        candidates
    }

    pub(crate) fn visible_candidates_with_rank(&self) -> Vec<(usize, &OptimizationCandidate)> {
        self.sorted_candidates()
            .into_iter()
            .enumerate()
            .filter(|(_, candidate)| self.archive_filter.includes(candidate))
            .collect()
    }

    pub(crate) fn selected_archive_index(&self) -> usize {
        self.selected_archive_index
    }

    pub(crate) fn selected_candidate(&self) -> Option<&OptimizationCandidate> {
        self.visible_candidates_with_rank()
            .get(self.selected_archive_index)
            .map(|(_, candidate)| *candidate)
    }

    pub(crate) fn selected_candidate_rank(&self) -> Option<usize> {
        self.visible_candidates_with_rank()
            .get(self.selected_archive_index)
            .map(|(rank, _)| rank + 1)
    }

    pub(crate) fn incumbent_candidate(&self) -> Option<&OptimizationCandidate> {
        self.optimizer_session.as_ref().and_then(|session| session.incumbent.as_ref())
    }

    pub(crate) fn optimizer_session(&self) -> Option<&OptimizationSessionSnapshot> {
        self.optimizer_session.as_ref()
    }

    pub(crate) fn applied_candidate(&self) -> Option<&OptimizationCandidate> {
        self.applied_candidate.as_ref()
    }

    pub(crate) fn clear_applied_candidate(&mut self) {
        self.applied_candidate = None;
        self.applied_replay_focus = AppliedReplayFocus::Test;
    }

    pub(crate) fn optimization_window_label(&self) -> &str {
        self.optimizer_session
            .as_ref()
            .map(|session| session.optimization_window.label.as_str())
            .unwrap_or("Training window not set yet.")
    }

    pub(crate) fn validation_window_label(&self) -> &str {
        self.optimizer_session
            .as_ref()
            .map(|session| session.validation_window.label.as_str())
            .unwrap_or("Validation window not set yet.")
    }

    pub(crate) fn test_window_label(&self) -> &str {
        self.optimizer_session
            .as_ref()
            .map(|session| session.test_window.label.as_str())
            .unwrap_or("Test window not set yet.")
    }

    pub(crate) fn applied_replay_focus(&self) -> AppliedReplayFocus {
        self.applied_replay_focus
    }

    pub(crate) fn archive_sort(&self) -> OptimizationArchiveSort {
        self.archive_sort
    }

    pub(crate) fn archive_filter(&self) -> OptimizationArchiveFilter {
        self.archive_filter
    }

    pub(crate) fn total_candidate_count(&self) -> usize {
        self.optimized_candidates().len()
    }

    pub(crate) fn visible_candidate_count(&self) -> usize {
        self.visible_candidates_with_rank().len()
    }

    pub(crate) fn active_replay_window(&self) -> Option<&OptimizationWindow> {
        match self.applied_replay_focus {
            AppliedReplayFocus::Test => {
                self.optimizer_session.as_ref().map(|session| &session.test_window)
            }
            AppliedReplayFocus::Training => {
                self.optimizer_session.as_ref().map(|session| &session.optimization_window)
            }
            AppliedReplayFocus::Validation => {
                self.optimizer_session.as_ref().map(|session| &session.validation_window)
            }
        }
    }

    pub(crate) fn toggle_applied_replay_focus(&mut self) -> bool {
        if self.applied_candidate.is_none() {
            return false;
        }

        self.applied_replay_focus = self.applied_replay_focus.toggle();
        self.status_message = Some(format!(
            "Replay is now focused on the {} window.",
            self.applied_replay_focus.label()
        ));
        true
    }

    pub(crate) fn search_space(&self) -> OptimizationSearchSpace {
        OptimizationSearchSpace {
            strategy_config: self.strategy_config,
            mode: self.mode,
            objective: self.objective,
            candidate_budget: self.candidate_budget,
            walk_forward_training_percent: self.walk_forward_training_percent.clamp(10, 90),
            validation_slice_count: self.validation_slice_count.clamp(2, 6),
            min_validation_closed_trades: self.min_validation_closed_trades,
            entry_model: self.entry_model,
            setup_timeframe_minutes: self.setup_timeframe_minutes,
            confirmation_timeframe_minutes: self
                .confirmation_timeframe_minutes
                .min(self.setup_timeframe_minutes),
            entry_window_start_et: self.entry_window_start_et,
            entry_window_end_et: self.entry_window_end_et,
            min_gap_points: self.min_gap_points,
            min_displacement_points: self.min_displacement_points,
            max_gap_age_bars: self.max_gap_age_bars,
            entry_level_ratio: self.entry_level_ratio,
            opening_box_breakout_buffer_points: self.opening_box_breakout_buffer_points,
            opening_box_midpoint_tolerance_points: self.opening_box_midpoint_tolerance_points,
            opening_box_rejection_confirmation_buffer_points: self
                .opening_box_rejection_confirmation_buffer_points,
            opening_box_min_rejection_body_points: self.opening_box_min_rejection_body_points,
            opening_box_rejection_wick_buffer_points: self.opening_box_rejection_wick_buffer_points,
            opening_box_max_retest_bars: self.opening_box_max_retest_bars,
            short_window: self.short_window,
            long_window: self.long_window,
            stop_loss_points: self.stop_loss_points,
            reward_multiple: self.reward_multiple,
        }
    }

    pub(crate) fn load_optimizer_session(&mut self, snapshot: OptimizationSessionSnapshot) {
        self.restore_search_space(snapshot.search_space);
        self.status_message = None;
        self.optimizer_session = Some(snapshot);
        self.reset_panel_scroll();
        self.set_selected_archive_index(
            self.selected_archive_index
                .min(self.visible_archive_candidate_count().saturating_sub(1)),
        );
    }

    pub(crate) fn set_error(&mut self, error: impl Into<String>) {
        self.status_message = Some(error.into());
    }

    pub(crate) fn apply_optimized_candidate(&mut self, candidate: OptimizationCandidate) {
        let config = candidate.config;
        self.applied_candidate = Some(candidate);
        self.applied_replay_focus = AppliedReplayFocus::Test;
        self.load_strategy_defaults(config);
        self.status_message = Some(
            "Loaded the selected optimized candidate into Strategy and reset replay.".to_string(),
        );
    }

    pub(crate) fn replace_strategy(&mut self, config: ReplayStrategyConfig) {
        self.clear_applied_candidate();
        self.optimizer_session = None;
        self.load_strategy_defaults(config);
        self.reset_panel_scroll();
        self.status_message = Some(
            "Strategy changed. The optimizer will start a fresh search from the new form values."
                .to_string(),
        );
    }

    pub(crate) fn synchronize_strategy(&mut self, config: ReplayStrategyConfig) {
        self.clear_applied_candidate();
        self.optimizer_session = None;
        self.load_strategy_defaults(config);
        self.reset_panel_scroll();
        self.status_message = Some(
            "Strategy values changed. The next optimization run will seed from the updated form."
                .to_string(),
        );
    }

    pub(crate) fn has_incumbent(&self) -> bool {
        self.incumbent_candidate().is_some()
    }

    pub(crate) fn form_scroll_offset(&self, visible_height: usize) -> usize {
        let selected_index = self
            .visible_fields()
            .iter()
            .position(|candidate| *candidate == self.selected_field)
            .unwrap_or(0);
        selected_index.saturating_sub(visible_height.saturating_sub(2))
    }

    pub(crate) fn panel_scroll_offset(&self, panel: OptimizationPanelFocus) -> usize {
        match panel {
            OptimizationPanelFocus::Form => 0,
            OptimizationPanelFocus::Session => self.session_scroll_offset,
            OptimizationPanelFocus::Archive => self.archive_scroll_offset,
            OptimizationPanelFocus::Incumbent => self.incumbent_scroll_offset,
        }
    }

    pub(crate) fn handle_key(&mut self, key_code: KeyCode) -> OptimizationAction {
        if self.is_editing() {
            return self.handle_edit_key(key_code);
        }

        match key_code {
            KeyCode::Char('[') => {
                self.focused_panel = self.focused_panel.previous();
                self.status_message = Some(format!(
                    "Focused the {} panel for scrolling.",
                    self.focused_panel.label()
                ));
                OptimizationAction::Redraw
            }
            KeyCode::Char(']') => {
                self.focused_panel = self.focused_panel.next();
                self.status_message = Some(format!(
                    "Focused the {} panel for scrolling.",
                    self.focused_panel.label()
                ));
                OptimizationAction::Redraw
            }
            KeyCode::Char('s') => {
                if self.is_running() {
                    self.status_message =
                        Some("Pausing optimizer after the current candidate.".to_string());
                    OptimizationAction::PauseOptimization
                } else {
                    self.status_message = Some(format!(
                        "Starting evolutionary search with {} evaluations per generation.",
                        self.candidate_budget.count()
                    ));
                    OptimizationAction::StartOrResume(self.search_space())
                }
            }
            KeyCode::Char('o') => {
                self.archive_sort = self.archive_sort.next();
                self.set_selected_archive_index(0);
                self.status_message =
                    Some(format!("Archive sort changed to {}.", self.archive_sort.label()));
                OptimizationAction::Redraw
            }
            KeyCode::Char('f') => {
                self.archive_filter = self.archive_filter.next();
                self.set_selected_archive_index(0);
                self.status_message = Some(format!(
                    "Archive filter changed to {}.",
                    self.archive_filter.label()
                ));
                OptimizationAction::Redraw
            }
            KeyCode::Up | KeyCode::Char('k') => {
                if self.focused_panel == OptimizationPanelFocus::Form {
                    self.selected_field = self.previous_visible_field();
                } else if self.focused_panel == OptimizationPanelFocus::Archive {
                    self.move_archive_selection_up(1);
                } else {
                    self.scroll_focused_panel_up(1);
                }
                OptimizationAction::Redraw
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if self.focused_panel == OptimizationPanelFocus::Form {
                    self.selected_field = self.next_visible_field();
                } else if self.focused_panel == OptimizationPanelFocus::Archive {
                    self.move_archive_selection_down(1);
                } else {
                    self.scroll_focused_panel_down(1);
                }
                OptimizationAction::Redraw
            }
            KeyCode::PageUp => {
                if self.focused_panel == OptimizationPanelFocus::Form {
                    self.selected_field = self.previous_visible_field();
                } else if self.focused_panel == OptimizationPanelFocus::Archive {
                    self.move_archive_selection_up(5);
                } else {
                    self.scroll_focused_panel_up(8);
                }
                OptimizationAction::Redraw
            }
            KeyCode::PageDown => {
                if self.focused_panel == OptimizationPanelFocus::Form {
                    self.selected_field = self.next_visible_field();
                } else if self.focused_panel == OptimizationPanelFocus::Archive {
                    self.move_archive_selection_down(5);
                } else {
                    self.scroll_focused_panel_down(8);
                }
                OptimizationAction::Redraw
            }
            KeyCode::Left if self.selected_field == OptimizationField::Mode => {
                self.mode = self.mode.previous();
                self.status_message = Some("Changed optimization mode.".to_string());
                OptimizationAction::Redraw
            }
            KeyCode::Right if self.selected_field == OptimizationField::Mode => {
                self.mode = self.mode.next();
                self.status_message = Some("Changed optimization mode.".to_string());
                OptimizationAction::Redraw
            }
            KeyCode::Left if self.selected_field == OptimizationField::Objective => {
                self.objective = self.objective.previous();
                self.status_message = Some("Changed optimization objective.".to_string());
                OptimizationAction::Redraw
            }
            KeyCode::Right if self.selected_field == OptimizationField::Objective => {
                self.objective = self.objective.next();
                self.status_message = Some("Changed optimization objective.".to_string());
                OptimizationAction::Redraw
            }
            KeyCode::Left if self.selected_field == OptimizationField::CandidateBudget => {
                self.candidate_budget = self.candidate_budget.previous();
                self.status_message = Some("Changed optimization candidate budget.".to_string());
                OptimizationAction::Redraw
            }
            KeyCode::Right if self.selected_field == OptimizationField::CandidateBudget => {
                self.candidate_budget = self.candidate_budget.next();
                self.status_message = Some("Changed optimization candidate budget.".to_string());
                OptimizationAction::Redraw
            }
            KeyCode::Left
                if self.selected_field == OptimizationField::WalkForwardTrainingPercent =>
            {
                self.walk_forward_training_percent =
                    self.walk_forward_training_percent.saturating_sub(5).clamp(10, 90);
                self.status_message = Some("Changed walk-forward training split.".to_string());
                OptimizationAction::Redraw
            }
            KeyCode::Right
                if self.selected_field == OptimizationField::WalkForwardTrainingPercent =>
            {
                self.walk_forward_training_percent =
                    self.walk_forward_training_percent.saturating_add(5).clamp(10, 90);
                self.status_message = Some("Changed walk-forward training split.".to_string());
                OptimizationAction::Redraw
            }
            KeyCode::Left if self.selected_field == OptimizationField::ValidationSliceCount => {
                self.validation_slice_count =
                    self.validation_slice_count.saturating_sub(1).clamp(2, 6);
                self.status_message = Some("Changed validation slice count.".to_string());
                OptimizationAction::Redraw
            }
            KeyCode::Right if self.selected_field == OptimizationField::ValidationSliceCount => {
                self.validation_slice_count =
                    self.validation_slice_count.saturating_add(1).clamp(2, 6);
                self.status_message = Some("Changed validation slice count.".to_string());
                OptimizationAction::Redraw
            }
            KeyCode::Left
                if self.selected_field == OptimizationField::MinValidationClosedTrades =>
            {
                self.min_validation_closed_trades =
                    self.min_validation_closed_trades.saturating_sub(1);
                self.status_message = Some("Changed minimum validation trade count.".to_string());
                OptimizationAction::Redraw
            }
            KeyCode::Right
                if self.selected_field == OptimizationField::MinValidationClosedTrades =>
            {
                self.min_validation_closed_trades =
                    self.min_validation_closed_trades.saturating_add(1);
                self.status_message = Some("Changed minimum validation trade count.".to_string());
                OptimizationAction::Redraw
            }
            KeyCode::Enter | KeyCode::Char('e') => {
                if self.focused_panel == OptimizationPanelFocus::Archive {
                    let Some(candidate) = self.selected_candidate().cloned() else {
                        self.status_message =
                            Some("No optimized candidate is available to replay yet.".to_string());
                        return OptimizationAction::Redraw;
                    };
                    if self.is_running() {
                        self.status_message = Some(
                            "Pause the optimizer before replaying the selected archive candidate."
                                .to_string(),
                        );
                        OptimizationAction::Redraw
                    } else {
                        OptimizationAction::ApplyOptimizedCandidate(candidate)
                    }
                } else if self.selected_field == OptimizationField::OptimizeButton {
                    self.status_message = Some(format!(
                        "Starting '{}' evolutionary search. Press s to pause and replay the incumbent.",
                        self.mode.label()
                    ));
                    OptimizationAction::StartOrResume(self.search_space())
                } else if self.selected_field == OptimizationField::ReplayIncumbentButton {
                    let Some(candidate) = self.incumbent_candidate().cloned() else {
                        self.status_message =
                            Some("No incumbent is available to replay yet.".to_string());
                        return OptimizationAction::Redraw;
                    };
                    if self.is_running() {
                        self.status_message = Some(
                            "Pause the optimizer before replaying the current incumbent."
                                .to_string(),
                        );
                        OptimizationAction::Redraw
                    } else {
                        OptimizationAction::ApplyOptimizedCandidate(candidate)
                    }
                } else if self.selected_field == OptimizationField::Mode {
                    self.mode = self.mode.next();
                    self.status_message = Some("Changed optimization mode.".to_string());
                    OptimizationAction::Redraw
                } else if self.selected_field == OptimizationField::Objective {
                    self.objective = self.objective.next();
                    self.status_message = Some("Changed optimization objective.".to_string());
                    OptimizationAction::Redraw
                } else if self.selected_field == OptimizationField::CandidateBudget {
                    self.candidate_budget = self.candidate_budget.next();
                    self.status_message =
                        Some("Changed optimization candidate budget.".to_string());
                    OptimizationAction::Redraw
                } else if self.selected_field == OptimizationField::WalkForwardTrainingPercent {
                    self.walk_forward_training_percent =
                        self.walk_forward_training_percent.saturating_add(5).clamp(10, 90);
                    self.status_message = Some("Changed walk-forward training split.".to_string());
                    OptimizationAction::Redraw
                } else if self.selected_field == OptimizationField::ValidationSliceCount {
                    self.validation_slice_count =
                        self.validation_slice_count.saturating_add(1).clamp(2, 6);
                    self.status_message = Some("Changed validation slice count.".to_string());
                    OptimizationAction::Redraw
                } else if self.selected_field == OptimizationField::MinValidationClosedTrades {
                    self.min_validation_closed_trades =
                        self.min_validation_closed_trades.saturating_add(1);
                    self.status_message =
                        Some("Changed minimum validation trade count.".to_string());
                    OptimizationAction::Redraw
                } else if self.selected_field == OptimizationField::ReplayIncumbentButton {
                    let Some(candidate) = self.incumbent_candidate().cloned() else {
                        self.status_message =
                            Some("No incumbent is available to replay yet.".to_string());
                        return OptimizationAction::Redraw;
                    };
                    if self.is_running() {
                        self.status_message = Some(
                            "Pause the optimizer before replaying the current incumbent."
                                .to_string(),
                        );
                        OptimizationAction::Redraw
                    } else {
                        OptimizationAction::ApplyOptimizedCandidate(candidate)
                    }
                } else {
                    self.edit_buffer = Some(String::new());
                    self.status_message = Some(
                        "Editing optimization field. Enter applies the typed value.".to_string(),
                    );
                    OptimizationAction::Redraw
                }
            }
            _ => OptimizationAction::None,
        }
    }

    fn handle_edit_key(&mut self, key_code: KeyCode) -> OptimizationAction {
        match key_code {
            KeyCode::Esc => {
                self.edit_buffer = None;
                self.status_message = Some("Canceled optimization field edit.".to_string());
                OptimizationAction::Redraw
            }
            KeyCode::Backspace => {
                if let Some(buffer) = &mut self.edit_buffer {
                    buffer.pop();
                }
                OptimizationAction::Redraw
            }
            KeyCode::Enter => self.apply_edit_buffer(),
            KeyCode::Char(character) if self.accepts_character(character) => {
                if let Some(buffer) = &mut self.edit_buffer {
                    buffer.push(character);
                }
                OptimizationAction::Redraw
            }
            _ => OptimizationAction::None,
        }
    }

    fn reset_panel_scroll(&mut self) {
        self.session_scroll_offset = 0;
        self.archive_scroll_offset = 0;
        self.incumbent_scroll_offset = 0;
    }

    fn visible_archive_candidate_count(&self) -> usize {
        self.optimized_candidates()
            .iter()
            .filter(|candidate| self.archive_filter.matches(candidate))
            .count()
    }

    fn set_selected_archive_index(&mut self, index: usize) {
        let max_index = self.visible_candidate_count().saturating_sub(1);
        self.selected_archive_index = index.min(max_index);
        self.archive_scroll_offset = self.selected_archive_index.saturating_mul(5);
    }

    fn move_archive_selection_up(&mut self, amount: usize) {
        self.set_selected_archive_index(self.selected_archive_index.saturating_sub(amount));
    }

    fn move_archive_selection_down(&mut self, amount: usize) {
        self.set_selected_archive_index(self.selected_archive_index.saturating_add(amount));
    }

    fn cycle_archive_filter(&mut self) {
        let selected_candidate = self.selected_candidate().cloned();
        self.archive_filter = self.archive_filter.next();
        if let Some(selected_candidate) = selected_candidate {
            if let Some(index) = self
                .sorted_candidates()
                .iter()
                .position(|candidate| **candidate == selected_candidate)
            {
                self.set_selected_archive_index(index);
            } else {
                self.set_selected_archive_index(0);
            }
        } else {
            self.set_selected_archive_index(0);
        }
        let visible = self.sorted_candidates().len();
        let total = self.optimized_candidates().len();
        self.status_message = Some(format!(
            "Archive filter changed to {} (showing {visible}/{total}).",
            self.archive_filter.label()
        ));
    }

    fn compare_candidates(
        &self,
        left: &OptimizationCandidate,
        right: &OptimizationCandidate,
    ) -> std::cmp::Ordering {
        use std::cmp::Ordering;

        match self.archive_sort {
            OptimizationArchiveSort::DecisionPriority => self
                .decision_priority_tuple(right)
                .cmp(&self.decision_priority_tuple(left))
                .then_with(|| {
                    right
                        .validation_score
                        .partial_cmp(&left.validation_score)
                        .unwrap_or(Ordering::Equal)
                }),
            OptimizationArchiveSort::ValidationScore => right
                .validation_score
                .partial_cmp(&left.validation_score)
                .unwrap_or(Ordering::Equal)
                .then_with(|| {
                    right
                        .validation_objective_value
                        .partial_cmp(&left.validation_objective_value)
                        .unwrap_or(Ordering::Equal)
                }),
            OptimizationArchiveSort::TestObjective => right
                .test_objective_value
                .partial_cmp(&left.test_objective_value)
                .unwrap_or(Ordering::Equal)
                .then_with(|| {
                    right
                        .validation_score
                        .partial_cmp(&left.validation_score)
                        .unwrap_or(Ordering::Equal)
                }),
            OptimizationArchiveSort::Stability => right
                .validation_stability_score
                .partial_cmp(&left.validation_stability_score)
                .unwrap_or(Ordering::Equal)
                .then_with(|| {
                    right.validation_supporting_slices.cmp(&left.validation_supporting_slices)
                })
                .then_with(|| {
                    right
                        .validation_score
                        .partial_cmp(&left.validation_score)
                        .unwrap_or(Ordering::Equal)
                }),
            OptimizationArchiveSort::ValidationTrades => {
                right.validation_closed_trades.cmp(&left.validation_closed_trades).then_with(|| {
                    right
                        .validation_score
                        .partial_cmp(&left.validation_score)
                        .unwrap_or(Ordering::Equal)
                })
            }
        }
    }

    fn decision_priority_tuple(&self, candidate: &OptimizationCandidate) -> (u8, usize, bool, i64) {
        let trade_management = strategy_trade_management(candidate.config);
        let exit_ratio = trade_management.reward_multiple();
        let valid_exit_geometry =
            trade_management.stop_loss_points > f64::EPSILON && exit_ratio > f64::EPSILON;
        let promotion_ready = candidate_promotion_ready(candidate);
        let thin_evidence =
            !candidate.validation_trade_floor_met || candidate.test_closed_trades == 0;
        let unstable = candidate.validation_stability_score < MIN_PROMOTION_STABILITY_SCORE;
        let held_out_failure = candidate.test_realized_pnl <= 0.0
            || candidate.test_profit_factor <= 1.0
            || candidate.test_expectancy <= 0.0;

        let bucket = if !valid_exit_geometry {
            0
        } else if promotion_ready {
            4
        } else if thin_evidence {
            1
        } else if unstable {
            2
        } else if held_out_failure {
            1
        } else {
            3
        };

        (
            bucket,
            candidate.validation_closed_trades,
            promotion_ready,
            (candidate.validation_score * 100.0) as i64,
        )
    }

    fn scroll_focused_panel_up(&mut self, amount: usize) {
        match self.focused_panel {
            OptimizationPanelFocus::Form => {}
            OptimizationPanelFocus::Session => {
                self.session_scroll_offset = self.session_scroll_offset.saturating_sub(amount);
            }
            OptimizationPanelFocus::Archive => {
                self.archive_scroll_offset = self.archive_scroll_offset.saturating_sub(amount);
            }
            OptimizationPanelFocus::Incumbent => {
                self.incumbent_scroll_offset = self.incumbent_scroll_offset.saturating_sub(amount);
            }
        }
    }

    fn scroll_focused_panel_down(&mut self, amount: usize) {
        match self.focused_panel {
            OptimizationPanelFocus::Form => {}
            OptimizationPanelFocus::Session => {
                self.session_scroll_offset = self.session_scroll_offset.saturating_add(amount);
            }
            OptimizationPanelFocus::Archive => {
                self.archive_scroll_offset = self.archive_scroll_offset.saturating_add(amount);
            }
            OptimizationPanelFocus::Incumbent => {
                self.incumbent_scroll_offset = self.incumbent_scroll_offset.saturating_add(amount);
            }
        }
    }

    fn apply_edit_buffer(&mut self) -> OptimizationAction {
        let Some(buffer) = self.edit_buffer.take() else {
            return OptimizationAction::None;
        };
        let trimmed = buffer.trim();
        if trimmed.is_empty() {
            self.status_message = Some("Field value cannot be empty.".to_string());
            return OptimizationAction::Redraw;
        }

        let result: Result<(), String> = match self.selected_field {
            OptimizationField::Mode
            | OptimizationField::Objective
            | OptimizationField::CandidateBudget => Ok(()),
            OptimizationField::WalkForwardTrainingPercent => parse_usize(trimmed).map(|value| {
                self.walk_forward_training_percent = value.clamp(10, 90);
            }),
            OptimizationField::ValidationSliceCount => parse_usize(trimmed).map(|value| {
                self.validation_slice_count = value.clamp(2, 6);
            }),
            OptimizationField::MinValidationClosedTrades => parse_usize(trimmed).map(|value| {
                self.min_validation_closed_trades = value;
            }),
            OptimizationField::ShortWindowMin => parse_usize(trimmed).map(|value| {
                self.short_window.min = value.max(1);
            }),
            OptimizationField::ShortWindowMax => parse_usize(trimmed).map(|value| {
                self.short_window.max = value.max(1);
            }),
            OptimizationField::ShortWindowGuess => parse_usize(trimmed).map(|value| {
                self.short_window.guess = value.max(1);
            }),
            OptimizationField::LongWindowMin => parse_usize(trimmed).map(|value| {
                self.long_window.min = value.max(1);
            }),
            OptimizationField::LongWindowMax => parse_usize(trimmed).map(|value| {
                self.long_window.max = value.max(1);
            }),
            OptimizationField::LongWindowGuess => parse_usize(trimmed).map(|value| {
                self.long_window.guess = value.max(1);
            }),
            OptimizationField::MinGapMin => parse_float(trimmed).map(|value| {
                self.min_gap_points.min = value.max(0.0);
            }),
            OptimizationField::MinGapMax => parse_float(trimmed).map(|value| {
                self.min_gap_points.max = value.max(0.0);
            }),
            OptimizationField::MinGapGuess => parse_float(trimmed).map(|value| {
                self.min_gap_points.guess = value.max(0.0);
            }),
            OptimizationField::MinDisplacementMin => parse_float(trimmed).map(|value| {
                self.min_displacement_points.min = value.max(0.0);
            }),
            OptimizationField::MinDisplacementMax => parse_float(trimmed).map(|value| {
                self.min_displacement_points.max = value.max(0.0);
            }),
            OptimizationField::MinDisplacementGuess => parse_float(trimmed).map(|value| {
                self.min_displacement_points.guess = value.max(0.0);
            }),
            OptimizationField::MaxGapAgeMin => parse_usize(trimmed).map(|value| {
                self.max_gap_age_bars.min = value.max(1);
            }),
            OptimizationField::MaxGapAgeMax => parse_usize(trimmed).map(|value| {
                self.max_gap_age_bars.max = value.max(1);
            }),
            OptimizationField::MaxGapAgeGuess => parse_usize(trimmed).map(|value| {
                self.max_gap_age_bars.guess = value.max(1);
            }),
            OptimizationField::EntryRatioMin => parse_float(trimmed).map(|value| {
                self.entry_level_ratio.min = value.clamp(0.0, 1.0);
            }),
            OptimizationField::EntryRatioMax => parse_float(trimmed).map(|value| {
                self.entry_level_ratio.max = value.clamp(0.0, 1.0);
            }),
            OptimizationField::EntryRatioGuess => parse_float(trimmed).map(|value| {
                self.entry_level_ratio.guess = value.clamp(0.0, 1.0);
            }),
            OptimizationField::OpeningBoxBreakoutBufferMin => parse_float(trimmed).map(|value| {
                self.opening_box_breakout_buffer_points.min = value.max(0.0);
            }),
            OptimizationField::OpeningBoxBreakoutBufferMax => parse_float(trimmed).map(|value| {
                self.opening_box_breakout_buffer_points.max = value.max(0.0);
            }),
            OptimizationField::OpeningBoxBreakoutBufferGuess => parse_float(trimmed).map(|value| {
                self.opening_box_breakout_buffer_points.guess = value.max(0.0);
            }),
            OptimizationField::OpeningBoxMidpointToleranceMin => {
                parse_float(trimmed).map(|value| {
                    self.opening_box_midpoint_tolerance_points.min = value.max(0.0);
                })
            }
            OptimizationField::OpeningBoxMidpointToleranceMax => {
                parse_float(trimmed).map(|value| {
                    self.opening_box_midpoint_tolerance_points.max = value.max(0.0);
                })
            }
            OptimizationField::OpeningBoxMidpointToleranceGuess => {
                parse_float(trimmed).map(|value| {
                    self.opening_box_midpoint_tolerance_points.guess = value.max(0.0);
                })
            }
            OptimizationField::OpeningBoxReclaimBufferMin => parse_float(trimmed).map(|value| {
                self.opening_box_rejection_confirmation_buffer_points.min = value.max(0.0);
            }),
            OptimizationField::OpeningBoxReclaimBufferMax => parse_float(trimmed).map(|value| {
                self.opening_box_rejection_confirmation_buffer_points.max = value.max(0.0);
            }),
            OptimizationField::OpeningBoxReclaimBufferGuess => parse_float(trimmed).map(|value| {
                self.opening_box_rejection_confirmation_buffer_points.guess = value.max(0.0);
            }),
            OptimizationField::OpeningBoxMinBodyMin => parse_float(trimmed).map(|value| {
                self.opening_box_min_rejection_body_points.min = value.max(0.0);
            }),
            OptimizationField::OpeningBoxMinBodyMax => parse_float(trimmed).map(|value| {
                self.opening_box_min_rejection_body_points.max = value.max(0.0);
            }),
            OptimizationField::OpeningBoxMinBodyGuess => parse_float(trimmed).map(|value| {
                self.opening_box_min_rejection_body_points.guess = value.max(0.0);
            }),
            OptimizationField::OpeningBoxWickBufferMin => parse_float(trimmed).map(|value| {
                self.opening_box_rejection_wick_buffer_points.min = value.max(0.0);
            }),
            OptimizationField::OpeningBoxWickBufferMax => parse_float(trimmed).map(|value| {
                self.opening_box_rejection_wick_buffer_points.max = value.max(0.0);
            }),
            OptimizationField::OpeningBoxWickBufferGuess => parse_float(trimmed).map(|value| {
                self.opening_box_rejection_wick_buffer_points.guess = value.max(0.0);
            }),
            OptimizationField::OpeningBoxRetestBarsMin => parse_usize(trimmed).map(|value| {
                self.opening_box_max_retest_bars.min = value.max(1);
            }),
            OptimizationField::OpeningBoxRetestBarsMax => parse_usize(trimmed).map(|value| {
                self.opening_box_max_retest_bars.max = value.max(1);
            }),
            OptimizationField::OpeningBoxRetestBarsGuess => parse_usize(trimmed).map(|value| {
                self.opening_box_max_retest_bars.guess = value.max(1);
            }),
            OptimizationField::StopLossMin => parse_float(trimmed).map(|value| {
                self.stop_loss_points.min = value.max(0.0);
            }),
            OptimizationField::StopLossMax => parse_float(trimmed).map(|value| {
                self.stop_loss_points.max = value.max(0.0);
            }),
            OptimizationField::StopLossGuess => parse_float(trimmed).map(|value| {
                self.stop_loss_points.guess = value.max(0.0);
            }),
            OptimizationField::RewardMultipleMin => parse_float(trimmed).map(|value| {
                self.reward_multiple.min = value.max(0.0);
            }),
            OptimizationField::RewardMultipleMax => parse_float(trimmed).map(|value| {
                self.reward_multiple.max = value.max(0.0);
            }),
            OptimizationField::RewardMultipleGuess => parse_float(trimmed).map(|value| {
                self.reward_multiple.guess = value.max(0.0);
            }),
            OptimizationField::OptimizeButton | OptimizationField::ReplayIncumbentButton => Ok(()),
        };

        match result {
            Ok(()) => {
                self.status_message = Some("Updated optimization form value.".to_string());
                OptimizationAction::Redraw
            }
            Err(_) => {
                self.status_message =
                    Some("Invalid value for the selected optimization field.".to_string());
                OptimizationAction::Redraw
            }
        }
    }

    fn field_value(&self, field: OptimizationField) -> String {
        if field == self.selected_field {
            if let Some(buffer) = &self.edit_buffer {
                return buffer.clone();
            }
        }

        match field {
            OptimizationField::Mode => self.mode.label().to_string(),
            OptimizationField::Objective => self.objective.label().to_string(),
            OptimizationField::CandidateBudget => self.candidate_budget.label().to_string(),
            OptimizationField::WalkForwardTrainingPercent => {
                self.walk_forward_training_percent.to_string()
            }
            OptimizationField::ValidationSliceCount => self.validation_slice_count.to_string(),
            OptimizationField::MinValidationClosedTrades => {
                self.min_validation_closed_trades.to_string()
            }
            OptimizationField::ShortWindowMin => self.short_window.min.to_string(),
            OptimizationField::ShortWindowMax => self.short_window.max.to_string(),
            OptimizationField::ShortWindowGuess => self.short_window.guess.to_string(),
            OptimizationField::LongWindowMin => self.long_window.min.to_string(),
            OptimizationField::LongWindowMax => self.long_window.max.to_string(),
            OptimizationField::LongWindowGuess => self.long_window.guess.to_string(),
            OptimizationField::MinGapMin => format!("{:.2}", self.min_gap_points.min),
            OptimizationField::MinGapMax => format!("{:.2}", self.min_gap_points.max),
            OptimizationField::MinGapGuess => format!("{:.2}", self.min_gap_points.guess),
            OptimizationField::MinDisplacementMin => {
                format!("{:.2}", self.min_displacement_points.min)
            }
            OptimizationField::MinDisplacementMax => {
                format!("{:.2}", self.min_displacement_points.max)
            }
            OptimizationField::MinDisplacementGuess => {
                format!("{:.2}", self.min_displacement_points.guess)
            }
            OptimizationField::MaxGapAgeMin => self.max_gap_age_bars.min.to_string(),
            OptimizationField::MaxGapAgeMax => self.max_gap_age_bars.max.to_string(),
            OptimizationField::MaxGapAgeGuess => self.max_gap_age_bars.guess.to_string(),
            OptimizationField::EntryRatioMin => format!("{:.2}", self.entry_level_ratio.min),
            OptimizationField::EntryRatioMax => format!("{:.2}", self.entry_level_ratio.max),
            OptimizationField::EntryRatioGuess => format!("{:.2}", self.entry_level_ratio.guess),
            OptimizationField::OpeningBoxBreakoutBufferMin => {
                format!("{:.2}", self.opening_box_breakout_buffer_points.min)
            }
            OptimizationField::OpeningBoxBreakoutBufferMax => {
                format!("{:.2}", self.opening_box_breakout_buffer_points.max)
            }
            OptimizationField::OpeningBoxBreakoutBufferGuess => {
                format!("{:.2}", self.opening_box_breakout_buffer_points.guess)
            }
            OptimizationField::OpeningBoxMidpointToleranceMin => {
                format!("{:.2}", self.opening_box_midpoint_tolerance_points.min)
            }
            OptimizationField::OpeningBoxMidpointToleranceMax => {
                format!("{:.2}", self.opening_box_midpoint_tolerance_points.max)
            }
            OptimizationField::OpeningBoxMidpointToleranceGuess => {
                format!("{:.2}", self.opening_box_midpoint_tolerance_points.guess)
            }
            OptimizationField::OpeningBoxReclaimBufferMin => {
                format!("{:.2}", self.opening_box_rejection_confirmation_buffer_points.min)
            }
            OptimizationField::OpeningBoxReclaimBufferMax => {
                format!("{:.2}", self.opening_box_rejection_confirmation_buffer_points.max)
            }
            OptimizationField::OpeningBoxReclaimBufferGuess => {
                format!("{:.2}", self.opening_box_rejection_confirmation_buffer_points.guess)
            }
            OptimizationField::OpeningBoxMinBodyMin => {
                format!("{:.2}", self.opening_box_min_rejection_body_points.min)
            }
            OptimizationField::OpeningBoxMinBodyMax => {
                format!("{:.2}", self.opening_box_min_rejection_body_points.max)
            }
            OptimizationField::OpeningBoxMinBodyGuess => {
                format!("{:.2}", self.opening_box_min_rejection_body_points.guess)
            }
            OptimizationField::OpeningBoxWickBufferMin => {
                format!("{:.2}", self.opening_box_rejection_wick_buffer_points.min)
            }
            OptimizationField::OpeningBoxWickBufferMax => {
                format!("{:.2}", self.opening_box_rejection_wick_buffer_points.max)
            }
            OptimizationField::OpeningBoxWickBufferGuess => {
                format!("{:.2}", self.opening_box_rejection_wick_buffer_points.guess)
            }
            OptimizationField::OpeningBoxRetestBarsMin => {
                self.opening_box_max_retest_bars.min.to_string()
            }
            OptimizationField::OpeningBoxRetestBarsMax => {
                self.opening_box_max_retest_bars.max.to_string()
            }
            OptimizationField::OpeningBoxRetestBarsGuess => {
                self.opening_box_max_retest_bars.guess.to_string()
            }
            OptimizationField::StopLossMin => format!("{:.2}", self.stop_loss_points.min),
            OptimizationField::StopLossMax => format!("{:.2}", self.stop_loss_points.max),
            OptimizationField::StopLossGuess => format!("{:.2}", self.stop_loss_points.guess),
            OptimizationField::RewardMultipleMin => format!("{:.2}", self.reward_multiple.min),
            OptimizationField::RewardMultipleMax => format!("{:.2}", self.reward_multiple.max),
            OptimizationField::RewardMultipleGuess => format!("{:.2}", self.reward_multiple.guess),
            OptimizationField::OptimizeButton => {
                if self.is_running() {
                    "[ pause with s ]".to_string()
                } else {
                    "[ optimize / resume ]".to_string()
                }
            }
            OptimizationField::ReplayIncumbentButton => {
                if self.has_incumbent() {
                    "[ replay incumbent ]".to_string()
                } else {
                    "[ replay incumbent unavailable ]".to_string()
                }
            }
        }
    }

    fn accepts_character(&self, character: char) -> bool {
        if !character.is_ascii_digit() {
            return character == '.'
                && self.selected_field.accepts_decimal()
                && self.edit_buffer.as_ref().is_some_and(|buffer| !buffer.contains('.'));
        }

        true
    }

    fn visible_fields(&self) -> Vec<OptimizationField> {
        let mut fields = vec![
            OptimizationField::Mode,
            OptimizationField::Objective,
            OptimizationField::CandidateBudget,
            OptimizationField::WalkForwardTrainingPercent,
            OptimizationField::ValidationSliceCount,
            OptimizationField::MinValidationClosedTrades,
        ];

        match self.strategy_config {
            ReplayStrategyConfig::FairValueGap(_) => fields.extend([
                OptimizationField::MinGapMin,
                OptimizationField::MinGapMax,
                OptimizationField::MinGapGuess,
                OptimizationField::MinDisplacementMin,
                OptimizationField::MinDisplacementMax,
                OptimizationField::MinDisplacementGuess,
                OptimizationField::MaxGapAgeMin,
                OptimizationField::MaxGapAgeMax,
                OptimizationField::MaxGapAgeGuess,
                OptimizationField::EntryRatioMin,
                OptimizationField::EntryRatioMax,
                OptimizationField::EntryRatioGuess,
            ]),
            ReplayStrategyConfig::OpeningBoxRejection(_) => fields.extend([
                OptimizationField::OpeningBoxBreakoutBufferMin,
                OptimizationField::OpeningBoxBreakoutBufferMax,
                OptimizationField::OpeningBoxBreakoutBufferGuess,
                OptimizationField::OpeningBoxMidpointToleranceMin,
                OptimizationField::OpeningBoxMidpointToleranceMax,
                OptimizationField::OpeningBoxMidpointToleranceGuess,
                OptimizationField::OpeningBoxReclaimBufferMin,
                OptimizationField::OpeningBoxReclaimBufferMax,
                OptimizationField::OpeningBoxReclaimBufferGuess,
                OptimizationField::OpeningBoxMinBodyMin,
                OptimizationField::OpeningBoxMinBodyMax,
                OptimizationField::OpeningBoxMinBodyGuess,
                OptimizationField::OpeningBoxWickBufferMin,
                OptimizationField::OpeningBoxWickBufferMax,
                OptimizationField::OpeningBoxWickBufferGuess,
                OptimizationField::OpeningBoxRetestBarsMin,
                OptimizationField::OpeningBoxRetestBarsMax,
                OptimizationField::OpeningBoxRetestBarsGuess,
            ]),
            ReplayStrategyConfig::MovingAverageCrossover(_) => fields.extend([
                OptimizationField::ShortWindowMin,
                OptimizationField::ShortWindowMax,
                OptimizationField::ShortWindowGuess,
                OptimizationField::LongWindowMin,
                OptimizationField::LongWindowMax,
                OptimizationField::LongWindowGuess,
            ]),
        }

        if !matches!(self.strategy_config, ReplayStrategyConfig::OpeningBoxRejection(_)) {
            fields.extend([
                OptimizationField::StopLossMin,
                OptimizationField::StopLossMax,
                OptimizationField::StopLossGuess,
                OptimizationField::RewardMultipleMin,
                OptimizationField::RewardMultipleMax,
                OptimizationField::RewardMultipleGuess,
            ]);
        }

        fields
            .extend([OptimizationField::OptimizeButton, OptimizationField::ReplayIncumbentButton]);
        fields
    }

    fn next_visible_field(&self) -> OptimizationField {
        let visible = self.visible_fields();
        let index =
            visible.iter().position(|candidate| *candidate == self.selected_field).unwrap_or(0);
        visible[(index + 1) % visible.len()]
    }

    fn previous_visible_field(&self) -> OptimizationField {
        let visible = self.visible_fields();
        let index =
            visible.iter().position(|candidate| *candidate == self.selected_field).unwrap_or(0);
        visible[(index + visible.len() - 1) % visible.len()]
    }

    fn restore_search_space(&mut self, search_space: OptimizationSearchSpace) {
        self.strategy_config = search_space.strategy_config;
        self.mode = search_space.mode;
        self.objective = search_space.objective;
        self.candidate_budget = search_space.candidate_budget;
        self.walk_forward_training_percent =
            search_space.walk_forward_training_percent.clamp(10, 90);
        self.validation_slice_count = search_space.validation_slice_count.clamp(2, 6);
        self.min_validation_closed_trades = search_space.min_validation_closed_trades;
        self.entry_model = search_space.entry_model;
        self.setup_timeframe_minutes = search_space.setup_timeframe_minutes.max(1);
        self.confirmation_timeframe_minutes =
            search_space.confirmation_timeframe_minutes.max(1).min(self.setup_timeframe_minutes);
        self.entry_window_start_et = search_space.entry_window_start_et;
        self.entry_window_end_et = search_space.entry_window_end_et;
        self.min_gap_points = search_space.min_gap_points;
        self.min_displacement_points = search_space.min_displacement_points;
        self.max_gap_age_bars = search_space.max_gap_age_bars;
        self.entry_level_ratio = search_space.entry_level_ratio;
        self.opening_box_breakout_buffer_points = search_space.opening_box_breakout_buffer_points;
        self.opening_box_midpoint_tolerance_points =
            search_space.opening_box_midpoint_tolerance_points;
        self.opening_box_rejection_confirmation_buffer_points =
            search_space.opening_box_rejection_confirmation_buffer_points;
        self.opening_box_min_rejection_body_points =
            search_space.opening_box_min_rejection_body_points;
        self.opening_box_rejection_wick_buffer_points =
            search_space.opening_box_rejection_wick_buffer_points;
        self.opening_box_max_retest_bars = search_space.opening_box_max_retest_bars;
        self.short_window = search_space.short_window;
        self.long_window = search_space.long_window;
        self.stop_loss_points = search_space.stop_loss_points;
        self.reward_multiple = search_space.reward_multiple;

        if !self.visible_fields().contains(&self.selected_field) {
            self.selected_field = OptimizationField::Mode;
        }
    }

    fn load_strategy_defaults(&mut self, config: ReplayStrategyConfig) {
        self.strategy_config = config;
        match config {
            ReplayStrategyConfig::FairValueGap(config) => {
                self.entry_model = config.entry_model;
                self.setup_timeframe_minutes = config.setup_timeframe_minutes.max(1);
                self.confirmation_timeframe_minutes =
                    config.confirmation_timeframe_minutes.max(1).min(self.setup_timeframe_minutes);
                self.entry_window_start_et = config.entry_window_start_et;
                self.entry_window_end_et = config.entry_window_end_et;
                self.min_gap_points = OptimizationFloatRange {
                    min: (config.min_gap_points * 0.5).max(0.0),
                    max: (config.min_gap_points * 1.5).max(config.min_gap_points + 0.5),
                    guess: config.min_gap_points,
                };
                self.min_displacement_points = OptimizationFloatRange {
                    min: (config.min_displacement_points * 0.5).max(0.0),
                    max: (config.min_displacement_points * 1.5)
                        .max(config.min_displacement_points + 0.5),
                    guess: config.min_displacement_points,
                };
                self.max_gap_age_bars = OptimizationIntegerRange {
                    min: (config.max_gap_age_bars / 2).max(1),
                    max: (config.max_gap_age_bars.saturating_mul(2))
                        .max(config.max_gap_age_bars + 1),
                    guess: config.max_gap_age_bars,
                };
                self.entry_level_ratio = OptimizationFloatRange {
                    min: 0.0,
                    max: 1.0,
                    guess: config.entry_level_ratio.clamp(0.0, 1.0),
                };
                self.stop_loss_points = OptimizationFloatRange {
                    min: (config.trade_management.stop_loss_points * 0.5).max(0.0),
                    max: (config.trade_management.stop_loss_points * 1.5)
                        .max(config.trade_management.stop_loss_points + 0.5),
                    guess: config.trade_management.stop_loss_points,
                };
                self.reward_multiple = OptimizationFloatRange {
                    min: (config.trade_management.reward_multiple() * 0.5).max(0.0),
                    max: (config.trade_management.reward_multiple() * 1.5)
                        .max(config.trade_management.reward_multiple() + 0.25),
                    guess: config.trade_management.reward_multiple(),
                };
                self.selected_field = if matches!(
                    self.selected_field,
                    OptimizationField::ShortWindowMin
                        | OptimizationField::ShortWindowMax
                        | OptimizationField::ShortWindowGuess
                        | OptimizationField::OpeningBoxBreakoutBufferMin
                        | OptimizationField::OpeningBoxBreakoutBufferMax
                        | OptimizationField::OpeningBoxBreakoutBufferGuess
                        | OptimizationField::OpeningBoxMidpointToleranceMin
                        | OptimizationField::OpeningBoxMidpointToleranceMax
                        | OptimizationField::OpeningBoxMidpointToleranceGuess
                        | OptimizationField::OpeningBoxReclaimBufferMin
                        | OptimizationField::OpeningBoxReclaimBufferMax
                        | OptimizationField::OpeningBoxReclaimBufferGuess
                        | OptimizationField::OpeningBoxMinBodyMin
                        | OptimizationField::OpeningBoxMinBodyMax
                        | OptimizationField::OpeningBoxMinBodyGuess
                        | OptimizationField::OpeningBoxWickBufferMin
                        | OptimizationField::OpeningBoxWickBufferMax
                        | OptimizationField::OpeningBoxWickBufferGuess
                        | OptimizationField::OpeningBoxRetestBarsMin
                        | OptimizationField::OpeningBoxRetestBarsMax
                        | OptimizationField::OpeningBoxRetestBarsGuess
                        | OptimizationField::LongWindowMin
                        | OptimizationField::LongWindowMax
                        | OptimizationField::LongWindowGuess
                ) {
                    OptimizationField::Mode
                } else {
                    self.selected_field
                };
            }
            ReplayStrategyConfig::OpeningBoxRejection(config) => {
                self.opening_box_breakout_buffer_points = OptimizationFloatRange {
                    min: 0.0,
                    max: (config.breakout_buffer_points * 4.0)
                        .max(config.breakout_buffer_points + 0.5)
                        .max(1.5),
                    guess: config.breakout_buffer_points,
                };
                self.opening_box_midpoint_tolerance_points = OptimizationFloatRange {
                    min: 0.0,
                    max: (config.midpoint_tolerance_points * 2.0)
                        .max(config.midpoint_tolerance_points + 0.25)
                        .max(1.0),
                    guess: config.midpoint_tolerance_points,
                };
                self.opening_box_rejection_confirmation_buffer_points = OptimizationFloatRange {
                    min: 0.0,
                    max: (config.rejection_confirmation_buffer_points * 4.0)
                        .max(config.rejection_confirmation_buffer_points + 0.25)
                        .max(1.0),
                    guess: config.rejection_confirmation_buffer_points,
                };
                self.opening_box_min_rejection_body_points = OptimizationFloatRange {
                    min: 0.0,
                    max: (config.minimum_rejection_body_points * 4.0)
                        .max(config.minimum_rejection_body_points + 0.5)
                        .max(2.0),
                    guess: config.minimum_rejection_body_points,
                };
                self.opening_box_rejection_wick_buffer_points = OptimizationFloatRange {
                    min: 0.0,
                    max: (config.rejection_wick_buffer_points * 6.0)
                        .max(config.rejection_wick_buffer_points + 0.5)
                        .max(2.0),
                    guess: config.rejection_wick_buffer_points,
                };
                self.opening_box_max_retest_bars = OptimizationIntegerRange {
                    min: 1,
                    max: (config.max_retest_bars.saturating_mul(2)).max(24),
                    guess: config.max_retest_bars.max(1),
                };
                self.selected_field = if self.visible_fields().contains(&self.selected_field) {
                    self.selected_field
                } else {
                    OptimizationField::Mode
                };
            }
            ReplayStrategyConfig::MovingAverageCrossover(config) => {
                self.short_window = OptimizationIntegerRange {
                    min: (config.short_window / 2).max(1),
                    max: (config.short_window.saturating_mul(2)).max(config.short_window + 1),
                    guess: config.short_window,
                };
                self.long_window = OptimizationIntegerRange {
                    min: (config.long_window / 2).max(config.short_window + 1),
                    max: (config.long_window.saturating_mul(2)).max(config.long_window + 1),
                    guess: config.long_window.max(config.short_window + 1),
                };
                self.stop_loss_points = OptimizationFloatRange {
                    min: (config.trade_management.stop_loss_points * 0.5).max(0.0),
                    max: (config.trade_management.stop_loss_points * 1.5)
                        .max(config.trade_management.stop_loss_points + 0.5),
                    guess: config.trade_management.stop_loss_points,
                };
                self.reward_multiple = OptimizationFloatRange {
                    min: (config.trade_management.reward_multiple() * 0.5).max(0.0),
                    max: (config.trade_management.reward_multiple() * 1.5)
                        .max(config.trade_management.reward_multiple() + 0.25),
                    guess: config.trade_management.reward_multiple(),
                };
                self.selected_field = if self.visible_fields().contains(&self.selected_field) {
                    self.selected_field
                } else {
                    OptimizationField::Mode
                };
            }
        }
    }
}

pub(crate) fn candidate_status(candidate: &OptimizationCandidate) -> OptimizationCandidateStatus {
    if candidate_exit_ratio(candidate).is_none() {
        OptimizationCandidateStatus::InvalidExitGeometry
    } else if candidate_promotion_ready(candidate) {
        OptimizationCandidateStatus::PromotionReady
    } else if !candidate.validation_trade_floor_met || candidate.test_closed_trades == 0 {
        OptimizationCandidateStatus::ThinEvidence
    } else if candidate.validation_stability_score < MIN_PROMOTION_STABILITY_SCORE {
        OptimizationCandidateStatus::Unstable
    } else if candidate.test_realized_pnl <= 0.0
        || candidate.test_profit_factor <= 1.0
        || candidate.test_expectancy <= 0.0
    {
        OptimizationCandidateStatus::FailsHeldOutTest
    } else {
        OptimizationCandidateStatus::NeedsReview
    }
}

pub(crate) fn candidate_exit_ratio(candidate: &OptimizationCandidate) -> Option<f64> {
    let trade_management = strategy_trade_management(candidate.config);

    if trade_management.stop_loss_points <= f64::EPSILON
        || trade_management.reward_multiple() <= f64::EPSILON
    {
        None
    } else {
        Some(trade_management.reward_multiple())
    }
}

pub(crate) fn candidate_promotion_ready(candidate: &OptimizationCandidate) -> bool {
    candidate.validation_trade_floor_met
        && candidate.validation_stability_score >= MIN_PROMOTION_STABILITY_SCORE
        && candidate.validation_realized_pnl > 0.0
        && candidate.validation_closed_trades > 0
        && candidate.validation_profit_factor > 1.0
        && candidate.validation_expectancy > 0.0
        && candidate.test_closed_trades > 0
        && candidate.test_realized_pnl > 0.0
        && candidate.test_profit_factor > 1.0
        && candidate.test_expectancy > 0.0
        && candidate_exit_ratio(candidate).is_some_and(|ratio| {
            (MIN_EXIT_REWARD_TO_RISK_RATIO..=MAX_EXIT_REWARD_TO_RISK_RATIO).contains(&ratio)
        })
}

fn parse_float(raw: &str) -> Result<f64, String> {
    raw.parse::<f64>().map_err(|_| "invalid float".to_string())
}

fn parse_usize(raw: &str) -> Result<usize, String> {
    raw.parse::<usize>().map_err(|_| "invalid integer".to_string())
}

#[cfg(test)]
mod tests {
    use super::{
        OptimizationAction, OptimizationArchiveFilter, OptimizationArchiveSort,
        OptimizationCandidate,
        OptimizationCandidateBudget, OptimizationField, OptimizationGenerationPoint,
        OptimizationMode, OptimizationObjective, OptimizationPanelFocus,
        OptimizationSessionSnapshot, OptimizationSessionStatus, OptimizationSignalPreview,
        OptimizationTradePreview, OptimizationWindow, StrategyOptimizationState,
        candidate_status_label,
    };
    use crate::strategy_form::ReplayStrategyConfig;
    use chrono::{TimeZone, Utc};
    use crossterm::event::KeyCode;
    use tradebot_domain::SimulationSettings;
    use tradebot_strategy_sdk::{
        FairValueGapConfig, FairValueGapEntryModel, MovingAverageCrossoverConfig,
    };

    #[test]
    fn optimize_button_returns_search_space_with_mode_and_objective() {
        let mut state = StrategyOptimizationState::new(ReplayStrategyConfig::FairValueGap(
            FairValueGapConfig::default(),
        ));

        state.selected_field = OptimizationField::Mode;
        state.handle_key(KeyCode::Enter);
        assert_eq!(state.mode(), OptimizationMode::ExecutionAware);
        state.selected_field = OptimizationField::Objective;
        state.handle_key(KeyCode::Right);
        assert_eq!(state.objective(), OptimizationObjective::HighestValidationNetPnl);

        state.selected_field = OptimizationField::WalkForwardTrainingPercent;
        state.handle_key(KeyCode::Enter);
        state.selected_field = OptimizationField::ValidationSliceCount;
        state.handle_key(KeyCode::Enter);
        state.selected_field = OptimizationField::MinValidationClosedTrades;
        state.handle_key(KeyCode::Enter);

        state.selected_field = OptimizationField::OptimizeButton;

        match state.handle_key(KeyCode::Enter) {
            OptimizationAction::StartOrResume(search_space) => {
                assert_eq!(search_space.mode, OptimizationMode::ExecutionAware);
                assert_eq!(search_space.objective, OptimizationObjective::HighestValidationNetPnl);
                assert_eq!(search_space.candidate_budget, OptimizationCandidateBudget::Thousand);
                assert_eq!(search_space.walk_forward_training_percent, 75);
                assert_eq!(search_space.validation_slice_count, 4);
                assert_eq!(search_space.min_validation_closed_trades, 6);
                assert_eq!(search_space.entry_model, FairValueGapEntryModel::StandardRetest);
                assert_eq!(search_space.setup_timeframe_minutes, 1);
                assert_eq!(search_space.confirmation_timeframe_minutes, 1);
                assert_eq!(
                    search_space.entry_window_start_et,
                    chrono::NaiveTime::from_hms_opt(9, 30, 0).unwrap()
                );
                assert_eq!(
                    search_space.entry_window_end_et,
                    chrono::NaiveTime::from_hms_opt(11, 0, 0).unwrap()
                );
                assert!(search_space.min_gap_points.guess >= 0.0);
                assert!(search_space.max_gap_age_bars.guess >= 1);
            }
            other => panic!("unexpected action: {other:?}"),
        }
    }

    #[test]
    fn replay_incumbent_button_applies_current_incumbent() {
        let mut state = StrategyOptimizationState::new(ReplayStrategyConfig::FairValueGap(
            FairValueGapConfig::default(),
        ));
        state.load_optimizer_session(sample_session(OptimizationSessionStatus::Paused));
        state.selected_field = OptimizationField::ReplayIncumbentButton;

        match state.handle_key(KeyCode::Enter) {
            OptimizationAction::ApplyOptimizedCandidate(candidate) => {
                match candidate.config {
                    ReplayStrategyConfig::FairValueGap(config) => {
                        assert_eq!(config.min_gap_points, 3.5);
                        assert_eq!(config.entry_model, FairValueGapEntryModel::InverseRetest);
                    }
                    _ => panic!("expected fair value gap candidate"),
                }
                state.apply_optimized_candidate(candidate);
                assert!(state.applied_candidate().is_some());
            }
            other => panic!("unexpected action: {other:?}"),
        }
    }

    #[test]
    fn applied_candidate_defaults_to_test_and_cycles_windows() {
        let mut state = StrategyOptimizationState::new(ReplayStrategyConfig::FairValueGap(
            FairValueGapConfig::default(),
        ));
        state.load_optimizer_session(sample_session(OptimizationSessionStatus::Paused));

        state.selected_field = OptimizationField::ReplayIncumbentButton;
        let candidate = match state.handle_key(KeyCode::Enter) {
            OptimizationAction::ApplyOptimizedCandidate(candidate) => candidate,
            other => panic!("unexpected action: {other:?}"),
        };
        state.apply_optimized_candidate(candidate);
        assert_eq!(state.applied_replay_focus().label(), "test");
        assert_eq!(state.active_replay_window().map(|window| window.label.as_str()), Some("test"));

        assert!(state.toggle_applied_replay_focus());
        assert_eq!(state.applied_replay_focus().label(), "validation");
        assert_eq!(
            state.active_replay_window().map(|window| window.label.as_str()),
            Some("validate")
        );

        assert!(state.toggle_applied_replay_focus());
        assert_eq!(state.applied_replay_focus().label(), "training");
        assert_eq!(state.active_replay_window().map(|window| window.label.as_str()), Some("train"));

        assert!(state.toggle_applied_replay_focus());
        assert_eq!(state.applied_replay_focus().label(), "test");
        assert_eq!(state.active_replay_window().map(|window| window.label.as_str()), Some("test"));
    }

    #[test]
    fn archive_focus_moves_selection_and_replays_selected_candidate() {
        let mut state = StrategyOptimizationState::new(ReplayStrategyConfig::FairValueGap(
            FairValueGapConfig::default(),
        ));
        let mut session = sample_session(OptimizationSessionStatus::Paused);
        let candidate_a = session.elite_candidates[0].clone();
        let mut candidate_b = candidate_a.clone();
        if let ReplayStrategyConfig::FairValueGap(mut cfg) = candidate_b.config {
            cfg.min_gap_points = 6.0;
            cfg.entry_model = FairValueGapEntryModel::StandardRetest;
            candidate_b.config = ReplayStrategyConfig::FairValueGap(cfg);
        }
        candidate_b.validation_score = 50.0;
        session.elite_candidates = vec![candidate_a, candidate_b];
        state.load_optimizer_session(session);
        state.focused_panel = OptimizationPanelFocus::Archive;

        assert_eq!(state.selected_archive_index(), 0);
        assert!(matches!(state.handle_key(KeyCode::Down), OptimizationAction::Redraw));
        assert_eq!(state.selected_archive_index(), 1);

        match state.handle_key(KeyCode::Enter) {
            OptimizationAction::ApplyOptimizedCandidate(candidate) => match candidate.config {
                ReplayStrategyConfig::FairValueGap(config) => {
                    assert_eq!(config.min_gap_points, 3.5);
                    assert_eq!(config.entry_model, FairValueGapEntryModel::InverseRetest);
                }
                _ => panic!("expected fair value gap candidate"),
            },
            other => panic!("unexpected action: {other:?}"),
        }
    }

    #[test]
    fn running_session_turns_s_into_pause_action() {
        let mut state = StrategyOptimizationState::new(ReplayStrategyConfig::FairValueGap(
            FairValueGapConfig::default(),
        ));
        state.load_optimizer_session(sample_session(OptimizationSessionStatus::Running));

        assert!(matches!(
            state.handle_key(KeyCode::Char('s')),
            OptimizationAction::PauseOptimization
        ));
    }

    #[test]
    fn moving_average_optimization_builds_crossover_candidates() {
        let mut state = StrategyOptimizationState::new(
            ReplayStrategyConfig::MovingAverageCrossover(MovingAverageCrossoverConfig {
                short_window: 9,
                long_window: 21,
                trade_management: tradebot_strategy_sdk::TradeManagementConfig::default(),
            }),
        );
        state.selected_field = OptimizationField::OptimizeButton;

        match state.handle_key(KeyCode::Enter) {
            OptimizationAction::StartOrResume(search_space) => {
                assert!(matches!(
                    search_space.initial_guess_config(),
                    ReplayStrategyConfig::MovingAverageCrossover(_)
                ));
            }
            other => panic!("unexpected action: {other:?}"),
        }
    }

    #[test]
    fn candidate_budget_defaults_to_one_thousand_and_cycles() {
        let mut state = StrategyOptimizationState::new(ReplayStrategyConfig::FairValueGap(
            FairValueGapConfig::default(),
        ));

        assert_eq!(state.search_space().candidate_budget, OptimizationCandidateBudget::Thousand);

        state.selected_field = OptimizationField::CandidateBudget;
        state.handle_key(KeyCode::Right);
        assert_eq!(state.search_space().candidate_budget, OptimizationCandidateBudget::TenThousand);

        state.handle_key(KeyCode::Left);
        assert_eq!(state.search_space().candidate_budget, OptimizationCandidateBudget::Thousand);
    }

    #[test]
    fn archive_sort_cycles_with_o_and_reorders_candidates() {
        let mut state = StrategyOptimizationState::new(ReplayStrategyConfig::FairValueGap(
            FairValueGapConfig::default(),
        ));
        let mut session = sample_session(OptimizationSessionStatus::Paused);
        let mut candidate_a = session.elite_candidates[0].clone();
        let mut candidate_b = candidate_a.clone();
        candidate_a.validation_score = 5.0;
        candidate_a.test_objective_value = 30.0;
        candidate_a.validation_stability_score = 20.0;
        candidate_a.validation_closed_trades = 3;
        candidate_a.validation_trade_floor_met = false;
        candidate_a.test_closed_trades = 0;
        if let ReplayStrategyConfig::FairValueGap(mut cfg) = candidate_a.config {
            cfg.min_gap_points = 1.0;
            candidate_a.config = ReplayStrategyConfig::FairValueGap(cfg);
        }

        candidate_b.validation_score = 20.0;
        candidate_b.test_objective_value = 10.0;
        candidate_b.validation_stability_score = 90.0;
        candidate_b.validation_closed_trades = 9;
        candidate_b.validation_trade_floor_met = true;
        candidate_b.test_closed_trades = 8;
        candidate_b.test_realized_pnl = 5.0;
        if let ReplayStrategyConfig::FairValueGap(mut cfg) = candidate_b.config {
            cfg.min_gap_points = 2.0;
            candidate_b.config = ReplayStrategyConfig::FairValueGap(cfg);
        }

        session.elite_candidates = vec![candidate_a, candidate_b];
        state.load_optimizer_session(session);

        assert_eq!(state.archive_sort(), OptimizationArchiveSort::DecisionPriority);
        let first_default = state
            .sorted_candidates()
            .first()
            .map(|candidate| candidate.validation_score)
            .unwrap_or_default();
        assert_eq!(first_default, 20.0);

        assert!(matches!(state.handle_key(KeyCode::Char('o')), OptimizationAction::Redraw));
        assert_eq!(state.archive_sort(), OptimizationArchiveSort::ValidationScore);

        assert!(matches!(state.handle_key(KeyCode::Char('o')), OptimizationAction::Redraw));
        assert_eq!(state.archive_sort(), OptimizationArchiveSort::TestObjective);
        let first_test = state
            .sorted_candidates()
            .first()
            .map(|candidate| candidate.test_objective_value)
            .unwrap_or_default();
        assert_eq!(first_test, 30.0);
    }

    #[test]
    fn archive_filter_cycles_status_buckets_and_updates_visible_candidates() {
        let mut state = StrategyOptimizationState::new(ReplayStrategyConfig::FairValueGap(
            FairValueGapConfig::default(),
        ));
        let mut session = sample_session(OptimizationSessionStatus::Paused);

        let mut promotion_ready = session.elite_candidates[0].clone();
        promotion_ready.validation_score = 30.0;
        promotion_ready.validation_realized_pnl = 15.0;
        promotion_ready.validation_closed_trades = 8;
        promotion_ready.validation_trade_floor_met = true;
        promotion_ready.validation_profit_factor = 1.8;
        promotion_ready.validation_expectancy = 2.5;
        promotion_ready.validation_stability_score = 85.0;
        promotion_ready.test_closed_trades = 5;
        promotion_ready.test_realized_pnl = 7.0;
        promotion_ready.test_profit_factor = 1.4;
        promotion_ready.test_expectancy = 1.2;
        if let ReplayStrategyConfig::FairValueGap(mut cfg) = promotion_ready.config {
            cfg.min_gap_points = 2.0;
            promotion_ready.config = ReplayStrategyConfig::FairValueGap(cfg);
        }

        let mut needs_review = promotion_ready.clone();
        needs_review.validation_score = 20.0;
        needs_review.validation_realized_pnl = 0.0;
        if let ReplayStrategyConfig::FairValueGap(mut cfg) = needs_review.config {
            cfg.min_gap_points = 3.0;
            needs_review.config = ReplayStrategyConfig::FairValueGap(cfg);
        }

        let mut thin_evidence = session.elite_candidates[0].clone();
        thin_evidence.validation_score = 10.0;
        if let ReplayStrategyConfig::FairValueGap(mut cfg) = thin_evidence.config {
            cfg.min_gap_points = 4.0;
            thin_evidence.config = ReplayStrategyConfig::FairValueGap(cfg);
        }

        session.elite_candidates = vec![promotion_ready, needs_review, thin_evidence];
        state.load_optimizer_session(session);

        assert_eq!(state.archive_filter(), OptimizationArchiveFilter::All);
        assert_eq!(state.sorted_candidates().len(), 3);

        assert!(matches!(state.handle_key(KeyCode::Char('f')), OptimizationAction::Redraw));
        assert_eq!(
            state.archive_filter(),
            OptimizationArchiveFilter::Status(super::OptimizationCandidateStatus::PromotionReady)
        );
        assert_eq!(state.sorted_candidates().len(), 1);
        assert_eq!(
            state.selected_candidate().map(|candidate| candidate.validation_score),
            Some(30.0)
        );

        assert!(matches!(state.handle_key(KeyCode::Char('f')), OptimizationAction::Redraw));
        assert_eq!(
            state.archive_filter(),
            OptimizationArchiveFilter::Status(super::OptimizationCandidateStatus::NeedsReview)
        );
        assert_eq!(state.sorted_candidates().len(), 1);
        assert_eq!(
            state.selected_candidate().map(|candidate| candidate.validation_score),
            Some(20.0)
        );

        assert!(matches!(state.handle_key(KeyCode::Char('f')), OptimizationAction::Redraw));
        assert_eq!(
            state.archive_filter(),
            OptimizationArchiveFilter::Status(super::OptimizationCandidateStatus::ThinEvidence)
        );
        assert_eq!(state.sorted_candidates().len(), 1);
        assert_eq!(
            state.selected_candidate().map(|candidate| candidate.validation_score),
            Some(10.0)
        );
    }

    #[test]
    fn archive_filter_handles_empty_buckets_without_leaving_a_selected_candidate() {
        let mut state = StrategyOptimizationState::new(ReplayStrategyConfig::FairValueGap(
            FairValueGapConfig::default(),
        ));
        state.load_optimizer_session(sample_session(OptimizationSessionStatus::Paused));

        assert!(matches!(state.handle_key(KeyCode::Char('f')), OptimizationAction::Redraw));
        assert_eq!(
            state.archive_filter(),
            OptimizationArchiveFilter::Status(super::OptimizationCandidateStatus::PromotionReady)
        );
        assert!(state.sorted_candidates().is_empty());
        assert!(state.selected_candidate().is_none());
        assert_eq!(
            state.status_message(),
            Some("Archive filter changed to promotion-ready (showing 0/1).")
        );
    }

    #[test]
    fn loading_optimizer_session_preserves_exact_search_ranges() {
        let mut state = StrategyOptimizationState::new(ReplayStrategyConfig::FairValueGap(
            FairValueGapConfig::default(),
        ));
        let mut session = sample_session(OptimizationSessionStatus::Paused);
        session.search_space.min_gap_points =
            super::OptimizationFloatRange { min: 0.6, max: 1.81, guess: 1.21 };
        session.search_space.min_displacement_points =
            super::OptimizationFloatRange { min: 1.61, max: 4.82, guess: 3.21 };
        session.search_space.max_gap_age_bars =
            super::OptimizationIntegerRange { min: 35, max: 140, guess: 70 };
        session.search_space.entry_level_ratio =
            super::OptimizationFloatRange { min: 0.0, max: 1.0, guess: 0.76 };
        session.search_space.stop_loss_points =
            super::OptimizationFloatRange { min: 10.34, max: 35.03, guess: 20.69 };
        session.search_space.reward_multiple =
            super::OptimizationFloatRange { min: 0.75, max: 1.25, guess: 0.92 };

        state.load_optimizer_session(session.clone());

        let restored = state.search_space();
        assert_eq!(restored.min_gap_points, session.search_space.min_gap_points);
        assert_eq!(restored.min_displacement_points, session.search_space.min_displacement_points);
        assert_eq!(restored.max_gap_age_bars, session.search_space.max_gap_age_bars);
        assert_eq!(restored.entry_level_ratio, session.search_space.entry_level_ratio);
        assert_eq!(restored.stop_loss_points, session.search_space.stop_loss_points);
        assert_eq!(restored.reward_multiple, session.search_space.reward_multiple);
    }

    #[test]
    fn legacy_take_profit_search_ranges_deserialize_into_reward_multiple_ranges() {
        let search_space = StrategyOptimizationState::new(ReplayStrategyConfig::FairValueGap(
            FairValueGapConfig::default(),
        ))
        .search_space();
        let mut payload =
            serde_json::to_value(search_space).expect("search space should serialize");
        let object =
            payload.as_object_mut().expect("serialized search space should be a JSON object");
        object.remove("reward_multiple");
        object.insert(
            "take_profit_points".to_string(),
            serde_json::json!({
                "min": 6.0,
                "max": 18.0,
                "guess": 12.0
            }),
        );

        let restored: super::OptimizationSearchSpace =
            serde_json::from_value(payload).expect("legacy take-profit ranges should deserialize");

        assert_eq!(restored.reward_multiple.guess, 1.5);
        assert_eq!(restored.reward_multiple.min, 0.5);
        assert_eq!(restored.reward_multiple.max, 4.5);
    }

    #[test]
    fn bracket_keys_cycle_panel_focus() {
        let mut state = StrategyOptimizationState::new(ReplayStrategyConfig::FairValueGap(
            FairValueGapConfig::default(),
        ));

        assert_eq!(state.focused_panel(), OptimizationPanelFocus::Form);

        state.handle_key(KeyCode::Char(']'));
        assert_eq!(state.focused_panel(), OptimizationPanelFocus::Session);

        state.handle_key(KeyCode::Char(']'));
        assert_eq!(state.focused_panel(), OptimizationPanelFocus::Archive);

        state.handle_key(KeyCode::Char(']'));
        assert_eq!(state.focused_panel(), OptimizationPanelFocus::Incumbent);

        state.handle_key(KeyCode::Char(']'));
        assert_eq!(state.focused_panel(), OptimizationPanelFocus::Form);

        state.handle_key(KeyCode::Char('['));
        assert_eq!(state.focused_panel(), OptimizationPanelFocus::Incumbent);
    }

    #[test]
    fn non_form_focus_scrolls_instead_of_changing_field_selection() {
        let mut state = StrategyOptimizationState::new(ReplayStrategyConfig::FairValueGap(
            FairValueGapConfig::default(),
        ));
        state.load_optimizer_session(sample_session(OptimizationSessionStatus::Paused));
        let selected_field = state.selected_field();

        state.handle_key(KeyCode::Char(']'));
        assert_eq!(state.focused_panel(), OptimizationPanelFocus::Session);

        state.handle_key(KeyCode::Down);
        assert_eq!(state.selected_field(), selected_field);
        assert_eq!(state.panel_scroll_offset(OptimizationPanelFocus::Session), 1);

        state.handle_key(KeyCode::PageDown);
        assert_eq!(state.panel_scroll_offset(OptimizationPanelFocus::Session), 9);
    }

    #[test]
    fn form_focus_keeps_arrow_navigation_on_fields() {
        let mut state = StrategyOptimizationState::new(ReplayStrategyConfig::FairValueGap(
            FairValueGapConfig::default(),
        ));

        assert_eq!(state.focused_panel(), OptimizationPanelFocus::Form);
        assert_eq!(state.selected_field(), OptimizationField::Mode);

        state.handle_key(KeyCode::Down);
        assert_eq!(state.selected_field(), OptimizationField::Objective);
        assert_eq!(state.panel_scroll_offset(OptimizationPanelFocus::Session), 0);
    }

    fn sample_session(status: OptimizationSessionStatus) -> OptimizationSessionSnapshot {
        let candidate = OptimizationCandidate {
            training_rank: 1,
            config: ReplayStrategyConfig::FairValueGap(FairValueGapConfig {
                entry_model: FairValueGapEntryModel::InverseRetest,
                min_gap_points: 3.5,
                min_displacement_points: 7.0,
                max_gap_age_bars: 12,
                entry_level_ratio: 0.25,
                setup_timeframe_minutes: 5,
                confirmation_timeframe_minutes: 1,
                entry_window_start_et: chrono::NaiveTime::from_hms_opt(9, 30, 0).unwrap(),
                entry_window_end_et: chrono::NaiveTime::from_hms_opt(11, 0, 0).unwrap(),
                trade_management: tradebot_strategy_sdk::TradeManagementConfig::default(),
            }),
            score: 42.0,
            validation_score: 21.0,
            objective_value: 42.0,
            validation_objective_value: 18.0,
            realized_pnl: 0.0,
            gross_realized_pnl: 0.0,
            commissions_paid: 0.0,
            max_drawdown: 0.0,
            closed_trades: 0,
            generated_signals: 5,
            blocked_signals: 5,
            win_rate: 0.0,
            payoff_ratio: 0.0,
            profit_factor: 0.0,
            expectancy: 0.0,
            average_trade_net_pnl: 0.0,
            saved_run_name: String::new(),
            validation_run_name: String::new(),
            test_run_name: String::new(),
            dominant_blocker: Some("flatten deadline reached".to_string()),
            raw_signal_count: 8,
            validation_raw_signal_count: 3,
            test_raw_signal_count: 4,
            recent_signals: vec![OptimizationSignalPreview {
                generated_at: "2026-03-09 14:00".to_string(),
                side: "Long".to_string(),
                rationale: "fvg_retest".to_string(),
            }],
            validation_recent_signals: vec![OptimizationSignalPreview {
                generated_at: "2026-03-10 10:00".to_string(),
                side: "Short".to_string(),
                rationale: "fvg_retest".to_string(),
            }],
            test_recent_signals: vec![OptimizationSignalPreview {
                generated_at: "2026-03-11 10:00".to_string(),
                side: "Long".to_string(),
                rationale: "fvg_retest".to_string(),
            }],
            trade_preview: vec![OptimizationTradePreview {
                entry_time: "2026-03-09 14:00".to_string(),
                contract: "MESH26".to_string(),
                side: "Long".to_string(),
                realized_pnl: 18.0,
                exit_reason: "take profit".to_string(),
            }],
            validation_trade_preview: vec![OptimizationTradePreview {
                entry_time: "2026-03-10 10:00".to_string(),
                contract: "MESH26".to_string(),
                side: "Short".to_string(),
                realized_pnl: -6.0,
                exit_reason: "stop loss".to_string(),
            }],
            test_trade_preview: vec![OptimizationTradePreview {
                entry_time: "2026-03-11 10:00".to_string(),
                contract: "MESH26".to_string(),
                side: "Long".to_string(),
                realized_pnl: 9.0,
                exit_reason: "take profit".to_string(),
            }],
            validation_realized_pnl: 0.0,
            validation_gross_realized_pnl: 0.0,
            validation_commissions_paid: 0.0,
            validation_max_drawdown: 0.0,
            validation_closed_trades: 0,
            validation_generated_signals: 2,
            validation_blocked_signals: 2,
            validation_win_rate: 0.0,
            validation_payoff_ratio: 0.0,
            validation_profit_factor: 0.0,
            validation_expectancy: 0.0,
            validation_average_trade_net_pnl: 0.0,
            validation_dominant_blocker: Some("flatten deadline reached".to_string()),
            validation_slice_count: 3,
            validation_supporting_slices: 1,
            validation_weak_slices: 2,
            validation_stability_score: 41.0,
            validation_best_slice_value: 2.0,
            validation_worst_slice_value: 0.0,
            min_validation_closed_trades: 5,
            validation_trade_floor_met: false,
            test_objective_value: 6.0,
            test_realized_pnl: 9.0,
            test_gross_realized_pnl: 9.0,
            test_commissions_paid: 0.0,
            test_max_drawdown: 1.0,
            test_closed_trades: 1,
            test_generated_signals: 2,
            test_blocked_signals: 1,
            test_win_rate: 100.0,
            test_payoff_ratio: 1.5,
            test_profit_factor: 1.5,
            test_expectancy: 9.0,
            test_average_trade_net_pnl: 9.0,
            test_dominant_blocker: None,
        };

        OptimizationSessionSnapshot {
            session_key: "sample-session".to_string(),
            status,
            root: "MES".to_string(),
            timeframe: "1m".to_string(),
            request_start: Utc.with_ymd_and_hms(2026, 3, 1, 9, 30, 0).unwrap(),
            request_end: Utc.with_ymd_and_hms(2026, 3, 31, 15, 59, 0).unwrap(),
            search_space: StrategyOptimizationState::new(ReplayStrategyConfig::FairValueGap(
                FairValueGapConfig::default(),
            ))
            .search_space(),
            simulation_settings: SimulationSettings::default(),
            optimization_window: OptimizationWindow {
                start: Utc.with_ymd_and_hms(2026, 3, 1, 9, 30, 0).unwrap(),
                end: Utc.with_ymd_and_hms(2026, 3, 7, 15, 59, 0).unwrap(),
                label: "train".to_string(),
                start_index: 0,
                end_index_exclusive: 100,
            },
            validation_window: OptimizationWindow {
                start: Utc.with_ymd_and_hms(2026, 3, 8, 9, 30, 0).unwrap(),
                end: Utc.with_ymd_and_hms(2026, 3, 9, 15, 59, 0).unwrap(),
                label: "validate".to_string(),
                start_index: 100,
                end_index_exclusive: 140,
            },
            test_window: OptimizationWindow {
                start: Utc.with_ymd_and_hms(2026, 3, 10, 9, 30, 0).unwrap(),
                end: Utc.with_ymd_and_hms(2026, 3, 31, 15, 59, 0).unwrap(),
                label: "test".to_string(),
                start_index: 140,
                end_index_exclusive: 300,
            },
            generation: 4,
            generation_budget: 1000,
            generation_progress: 320,
            total_evaluations: 4320,
            evaluations_per_second: 18.5,
            survivor_budget: 31,
            current_phase: "generation_validation".to_string(),
            latest_status: "Generation 4 fully evaluated 10/31 survivors.".to_string(),
            incumbent: Some(candidate.clone()),
            elite_candidates: vec![candidate],
            convergence: vec![OptimizationGenerationPoint {
                generation: 4,
                best_validation_score: 21.0,
                median_validation_score: 12.0,
                best_validation_objective: 18.0,
                incumbent_validation_score: 21.0,
            }],
        }
    }

    fn sample_candidate_with_status(
        status: OptimizationCandidateStatus,
        validation_score: f64,
        min_gap_points: f64,
    ) -> OptimizationCandidate {
        let mut candidate =
            sample_session(OptimizationSessionStatus::Paused).elite_candidates.remove(0);
        if let ReplayStrategyConfig::FairValueGap(mut cfg) = candidate.config {
            cfg.min_gap_points = min_gap_points;
            candidate.config = ReplayStrategyConfig::FairValueGap(cfg);
        }

        candidate.training_rank = min_gap_points.round() as usize;
        candidate.score = validation_score - 2.0;
        candidate.validation_score = validation_score;
        candidate.objective_value = validation_score - 3.0;
        candidate.validation_objective_value = validation_score - 1.0;
        candidate.realized_pnl = 12.0;
        candidate.max_drawdown = 2.0;
        candidate.closed_trades = 10;
        candidate.generated_signals = 12;
        candidate.blocked_signals = 2;
        candidate.win_rate = 60.0;
        candidate.payoff_ratio = 1.5;
        candidate.profit_factor = 1.4;
        candidate.expectancy = 1.1;
        candidate.average_trade_net_pnl = 1.2;
        candidate.dominant_blocker = None;
        candidate.raw_signal_count = 12;
        candidate.validation_raw_signal_count = 11;
        candidate.validation_realized_pnl = 18.0;
        candidate.validation_max_drawdown = 3.0;
        candidate.validation_closed_trades = 8;
        candidate.validation_generated_signals = 11;
        candidate.validation_blocked_signals = 1;
        candidate.validation_win_rate = 58.0;
        candidate.validation_payoff_ratio = 1.4;
        candidate.validation_profit_factor = 1.3;
        candidate.validation_expectancy = 1.0;
        candidate.validation_average_trade_net_pnl = 1.5;
        candidate.validation_dominant_blocker = None;
        candidate.validation_slice_count = 3;
        candidate.validation_supporting_slices = 3;
        candidate.validation_weak_slices = 0;
        candidate.validation_stability_score = 80.0;
        candidate.validation_best_slice_value = validation_score;
        candidate.validation_worst_slice_value = validation_score - 4.0;
        candidate.min_validation_closed_trades = 5;
        candidate.validation_trade_floor_met = true;
        candidate.test_objective_value = validation_score - 0.5;
        candidate.test_realized_pnl = 12.0;
        candidate.test_max_drawdown = 2.0;
        candidate.test_closed_trades = 6;
        candidate.test_generated_signals = 10;
        candidate.test_blocked_signals = 1;
        candidate.test_win_rate = 57.0;
        candidate.test_payoff_ratio = 1.3;
        candidate.test_profit_factor = 1.2;
        candidate.test_expectancy = 0.9;
        candidate.test_average_trade_net_pnl = 1.4;
        candidate.test_dominant_blocker = None;

        match status {
            OptimizationCandidateStatus::PromotionReady => {}
            OptimizationCandidateStatus::NeedsReview => {
                candidate.validation_realized_pnl = 0.0;
            }
            OptimizationCandidateStatus::ThinEvidence => {
                candidate.validation_trade_floor_met = false;
                candidate.validation_closed_trades = 2;
            }
            OptimizationCandidateStatus::Unstable => {
                candidate.validation_stability_score = 20.0;
            }
            OptimizationCandidateStatus::FailsHeldOutTest => {
                candidate.test_realized_pnl = -1.0;
            }
            OptimizationCandidateStatus::InvalidExitGeometry => {
                if let ReplayStrategyConfig::FairValueGap(mut cfg) = candidate.config {
                    cfg.trade_management.stop_loss_points = 0.0;
                    candidate.config = ReplayStrategyConfig::FairValueGap(cfg);
                }
            }
        }

        assert_eq!(optimization_candidate_status(&candidate), status);
        candidate
    }
}
