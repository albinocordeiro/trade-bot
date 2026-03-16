use chrono::{DateTime, NaiveTime, Utc};
use crossterm::event::KeyCode;
use tradebot_storage::StoredRunSummary;
use tradebot_strategy_sdk::{FairValueGapConfig, FairValueGapEntryModel};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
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
                "Ranks candidates by the largest number of validation-window signals under the current execution rules."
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

#[derive(Clone, Copy, Debug, PartialEq)]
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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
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

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OptimizationSearchSpace {
    pub mode: OptimizationMode,
    pub objective: OptimizationObjective,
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
}

impl OptimizationSearchSpace {
    pub fn initial_guess_config(self) -> FairValueGapConfig {
        FairValueGapConfig {
            entry_model: self.entry_model,
            min_gap_points: self.min_gap_points.guess.max(0.0),
            min_displacement_points: self.min_displacement_points.guess.max(0.0),
            max_gap_age_bars: self.max_gap_age_bars.guess.max(1),
            entry_level_ratio: self.entry_level_ratio.guess.clamp(0.0, 1.0),
            setup_timeframe_minutes: self.setup_timeframe_minutes.max(1),
            confirmation_timeframe_minutes: self
                .confirmation_timeframe_minutes
                .max(1)
                .min(self.setup_timeframe_minutes.max(1)),
            entry_window_start_et: self.entry_window_start_et,
            entry_window_end_et: self.entry_window_end_et,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct OptimizationTradePreview {
    pub entry_time: String,
    pub contract: String,
    pub side: String,
    pub realized_pnl: f64,
    pub exit_reason: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OptimizationSignalPreview {
    pub generated_at: String,
    pub side: String,
    pub rationale: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OptimizationWindow {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OptimizationCandidate {
    pub training_rank: usize,
    pub config: FairValueGapConfig,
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
    pub dominant_blocker: Option<String>,
    pub raw_signal_count: usize,
    pub validation_raw_signal_count: usize,
    pub recent_signals: Vec<OptimizationSignalPreview>,
    pub validation_recent_signals: Vec<OptimizationSignalPreview>,
    pub trade_preview: Vec<OptimizationTradePreview>,
    pub validation_trade_preview: Vec<OptimizationTradePreview>,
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
}

#[derive(Clone, Debug, PartialEq)]
pub struct OptimizationOutcome {
    pub mode: OptimizationMode,
    pub objective: OptimizationObjective,
    pub optimization_window: OptimizationWindow,
    pub validation_window: OptimizationWindow,
    pub candidates: Vec<OptimizationCandidate>,
    pub saved_runs: Vec<StoredRunSummary>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OptimizationProgress {
    pub completed_candidates: usize,
    pub total_candidates: usize,
    pub status: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum AppliedReplayFocus {
    Training,
    Validation,
}

impl AppliedReplayFocus {
    fn toggle(self) -> Self {
        match self {
            Self::Training => Self::Validation,
            Self::Validation => Self::Training,
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Training => "training",
            Self::Validation => "validation",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum OptimizationField {
    Mode,
    Objective,
    WalkForwardTrainingPercent,
    ValidationSliceCount,
    MinValidationClosedTrades,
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
    OptimizeButton,
}

impl OptimizationField {
    const ALL: [OptimizationField; 18] = [
        Self::Mode,
        Self::Objective,
        Self::WalkForwardTrainingPercent,
        Self::ValidationSliceCount,
        Self::MinValidationClosedTrades,
        Self::MinGapMin,
        Self::MinGapMax,
        Self::MinGapGuess,
        Self::MinDisplacementMin,
        Self::MinDisplacementMax,
        Self::MinDisplacementGuess,
        Self::MaxGapAgeMin,
        Self::MaxGapAgeMax,
        Self::MaxGapAgeGuess,
        Self::EntryRatioMin,
        Self::EntryRatioMax,
        Self::EntryRatioGuess,
        Self::OptimizeButton,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Mode => "Optimization mode",
            Self::Objective => "Optimization objective",
            Self::WalkForwardTrainingPercent => "Training split (%)",
            Self::ValidationSliceCount => "Validation slices",
            Self::MinValidationClosedTrades => "Min validation trades",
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
            Self::OptimizeButton => "Optimize",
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
            Self::WalkForwardTrainingPercent => {
                "Percent of the selected replay range used to rank candidates before validating them on the remaining bars."
            }
            Self::ValidationSliceCount => {
                "How many consecutive slices the holdout window is broken into when judging stability."
            }
            Self::MinValidationClosedTrades => {
                "Minimum number of closed validation trades required before an execution-aware candidate is treated as trustworthy."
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
            Self::OptimizeButton => {
                "Runs a provisional search, ranks candidates, and lets you replay one on the chart for visual review."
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

    fn accepts_decimal(self) -> bool {
        !matches!(
            self,
            Self::Mode
                | Self::Objective
                | Self::WalkForwardTrainingPercent
                | Self::ValidationSliceCount
                | Self::MinValidationClosedTrades
                | Self::MaxGapAgeMin
                | Self::MaxGapAgeMax
                | Self::MaxGapAgeGuess
                | Self::OptimizeButton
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
    RunOptimization(OptimizationSearchSpace),
    ApplyOptimizedConfig(FairValueGapConfig),
}

#[derive(Clone, Debug)]
pub(crate) struct StrategyOptimizationState {
    mode: OptimizationMode,
    objective: OptimizationObjective,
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
    selected_field: OptimizationField,
    edit_buffer: Option<String>,
    status_message: Option<String>,
    optimization_window: Option<OptimizationWindow>,
    validation_window: Option<OptimizationWindow>,
    optimized_candidates: Vec<OptimizationCandidate>,
    selected_candidate: usize,
    running_progress: Option<OptimizationProgress>,
    applied_candidate: Option<OptimizationCandidate>,
    applied_replay_focus: AppliedReplayFocus,
}

impl StrategyOptimizationState {
    pub(crate) fn new(config: FairValueGapConfig) -> Self {
        Self {
            mode: OptimizationMode::StrategyOnly,
            objective: OptimizationObjective::MostSignals,
            walk_forward_training_percent: 70,
            validation_slice_count: 3,
            min_validation_closed_trades: 5,
            entry_model: config.entry_model,
            setup_timeframe_minutes: config.setup_timeframe_minutes.max(1),
            confirmation_timeframe_minutes: config
                .confirmation_timeframe_minutes
                .max(1)
                .min(config.setup_timeframe_minutes.max(1)),
            entry_window_start_et: config.entry_window_start_et,
            entry_window_end_et: config.entry_window_end_et,
            min_gap_points: OptimizationFloatRange {
                min: (config.min_gap_points * 0.5).max(0.0),
                max: (config.min_gap_points * 1.5).max(config.min_gap_points + 0.5),
                guess: config.min_gap_points,
            },
            min_displacement_points: OptimizationFloatRange {
                min: (config.min_displacement_points * 0.5).max(0.0),
                max: (config.min_displacement_points * 1.5)
                    .max(config.min_displacement_points + 0.5),
                guess: config.min_displacement_points,
            },
            max_gap_age_bars: OptimizationIntegerRange {
                min: (config.max_gap_age_bars / 2).max(1),
                max: (config.max_gap_age_bars.saturating_mul(2)).max(config.max_gap_age_bars + 1),
                guess: config.max_gap_age_bars,
            },
            entry_level_ratio: OptimizationFloatRange {
                min: 0.0,
                max: 1.0,
                guess: config.entry_level_ratio.clamp(0.0, 1.0),
            },
            selected_field: OptimizationField::Mode,
            edit_buffer: None,
            status_message: None,
            optimization_window: None,
            validation_window: None,
            optimized_candidates: Vec::new(),
            selected_candidate: 0,
            running_progress: None,
            applied_candidate: None,
            applied_replay_focus: AppliedReplayFocus::Validation,
        }
    }

    pub(crate) fn is_editing(&self) -> bool {
        self.edit_buffer.is_some()
    }

    pub(crate) fn has_modal(&self) -> bool {
        !self.optimized_candidates.is_empty()
    }

    pub(crate) fn is_running(&self) -> bool {
        self.running_progress.is_some()
    }

    pub(crate) fn status_message(&self) -> Option<&str> {
        self.status_message.as_deref()
    }

    pub(crate) fn field_views(&self) -> Vec<OptimizationFieldView> {
        OptimizationField::ALL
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
        &self.optimized_candidates
    }

    pub(crate) fn running_progress(&self) -> Option<&OptimizationProgress> {
        self.running_progress.as_ref()
    }

    pub(crate) fn selected_candidate_index(&self) -> usize {
        self.selected_candidate
    }

    pub(crate) fn selected_candidate(&self) -> Option<&OptimizationCandidate> {
        self.optimized_candidates.get(self.selected_candidate)
    }

    pub(crate) fn applied_candidate(&self) -> Option<&OptimizationCandidate> {
        self.applied_candidate.as_ref()
    }

    pub(crate) fn clear_applied_candidate(&mut self) {
        self.applied_candidate = None;
        self.applied_replay_focus = AppliedReplayFocus::Validation;
    }

    pub(crate) fn optimization_window_label(&self) -> &str {
        self.optimization_window
            .as_ref()
            .map(|window| window.label.as_str())
            .unwrap_or("Training window not set yet.")
    }

    pub(crate) fn validation_window_label(&self) -> &str {
        self.validation_window
            .as_ref()
            .map(|window| window.label.as_str())
            .unwrap_or("Validation window not set yet.")
    }

    pub(crate) fn applied_replay_focus(&self) -> AppliedReplayFocus {
        self.applied_replay_focus
    }

    pub(crate) fn active_replay_window(&self) -> Option<&OptimizationWindow> {
        match self.applied_replay_focus {
            AppliedReplayFocus::Training => self.optimization_window.as_ref(),
            AppliedReplayFocus::Validation => self.validation_window.as_ref(),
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
            mode: self.mode,
            objective: self.objective,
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
        }
    }

    pub(crate) fn set_results(&mut self, outcome: OptimizationOutcome) {
        self.running_progress = None;
        self.mode = outcome.mode;
        self.objective = outcome.objective;
        self.optimization_window = Some(outcome.optimization_window);
        self.validation_window = Some(outcome.validation_window);
        self.optimized_candidates = outcome.candidates;
        self.selected_candidate = 0;

        self.status_message = if self.optimized_candidates.is_empty() {
            Some("No optimization candidates were produced from the current ranges.".to_string())
        } else if self.optimized_candidates.iter().all(|candidate| candidate.raw_signal_count == 0)
        {
            Some(
                "Optimization finished, but every candidate produced 0 strategy signals."
                    .to_string(),
            )
        } else if self.mode == OptimizationMode::ExecutionAware
            && self
                .optimized_candidates
                .iter()
                .all(|candidate| candidate.generated_signals <= candidate.blocked_signals)
        {
            let blocker = self
                .optimized_candidates
                .iter()
                .find_map(|candidate| candidate.dominant_blocker.as_deref())
                .unwrap_or("no signal made it through the current guard");
            Some(format!(
                "Optimization finished, but every candidate produced 0 actionable signals. Main blocker: {blocker}."
            ))
        } else if self.mode == OptimizationMode::ExecutionAware
            && self
                .optimized_candidates
                .iter()
                .all(|candidate| !candidate.validation_trade_floor_met)
        {
            let floor = self
                .optimized_candidates
                .first()
                .map(|candidate| candidate.min_validation_closed_trades)
                .unwrap_or(0);
            Some(format!(
                "Optimization finished, but every candidate failed the validation trade floor of {floor} closed trades."
            ))
        } else {
            Some(format!(
                "Walk-forward optimization finished in '{}' mode. Review the ranked candidates and press Enter to replay one.",
                self.mode.label(),
            ))
        };
    }

    pub(crate) fn set_error(&mut self, error: impl Into<String>) {
        self.running_progress = None;
        self.optimized_candidates.clear();
        self.selected_candidate = 0;
        self.status_message = Some(error.into());
    }

    pub(crate) fn begin_optimization(&mut self, search_space: OptimizationSearchSpace) {
        self.optimized_candidates.clear();
        self.selected_candidate = 0;
        self.running_progress = Some(OptimizationProgress {
            completed_candidates: 0,
            total_candidates: 0,
            status: format!(
                "Preparing {} optimization in '{}' mode.",
                search_space.objective.label(),
                search_space.mode.label()
            ),
        });
        self.status_message = Some("Optimization started.".to_string());
    }

    pub(crate) fn update_progress(&mut self, progress: OptimizationProgress) {
        self.running_progress = Some(progress);
    }

    pub(crate) fn apply_selected_config(&mut self, config: FairValueGapConfig) {
        self.applied_candidate = self.optimized_candidates.get(self.selected_candidate).cloned();
        self.applied_replay_focus = AppliedReplayFocus::Validation;
        self.entry_model = config.entry_model;
        self.setup_timeframe_minutes = config.setup_timeframe_minutes.max(1);
        self.confirmation_timeframe_minutes =
            config.confirmation_timeframe_minutes.max(1).min(self.setup_timeframe_minutes);
        self.entry_window_start_et = config.entry_window_start_et;
        self.entry_window_end_et = config.entry_window_end_et;
        self.min_gap_points.guess = config.min_gap_points.max(0.0);
        self.min_displacement_points.guess = config.min_displacement_points.max(0.0);
        self.max_gap_age_bars.guess = config.max_gap_age_bars.max(1);
        self.entry_level_ratio.guess = config.entry_level_ratio.clamp(0.0, 1.0);
        self.optimized_candidates.clear();
        self.selected_candidate = 0;
        self.status_message =
            Some("Loaded the selected candidate into Strategy and reset replay.".to_string());
    }

    pub(crate) fn synchronize_timeframes(&mut self, config: FairValueGapConfig) {
        self.entry_model = config.entry_model;
        self.setup_timeframe_minutes = config.setup_timeframe_minutes.max(1);
        self.confirmation_timeframe_minutes =
            config.confirmation_timeframe_minutes.max(1).min(self.setup_timeframe_minutes);
        self.entry_window_start_et = config.entry_window_start_et;
        self.entry_window_end_et = config.entry_window_end_et;
    }

    pub(crate) fn handle_key(&mut self, key_code: KeyCode) -> OptimizationAction {
        if self.has_modal() {
            return self.handle_modal_key(key_code);
        }
        if self.is_editing() {
            return self.handle_edit_key(key_code);
        }

        match key_code {
            KeyCode::Up | KeyCode::Char('k') => {
                self.selected_field = self.selected_field.previous();
                OptimizationAction::Redraw
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.selected_field = self.selected_field.next();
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
                if self.selected_field == OptimizationField::OptimizeButton {
                    self.status_message = Some(format!(
                        "Evaluating provisional candidates in '{}' mode. Ranked results will appear shortly.",
                        self.mode.label()
                    ));
                    OptimizationAction::RunOptimization(self.search_space())
                } else if self.selected_field == OptimizationField::Mode {
                    self.mode = self.mode.next();
                    self.status_message = Some("Changed optimization mode.".to_string());
                    OptimizationAction::Redraw
                } else if self.selected_field == OptimizationField::Objective {
                    self.objective = self.objective.next();
                    self.status_message = Some("Changed optimization objective.".to_string());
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

    fn handle_modal_key(&mut self, key_code: KeyCode) -> OptimizationAction {
        match key_code {
            KeyCode::Up | KeyCode::Char('k') => {
                self.selected_candidate = self.selected_candidate.saturating_sub(1);
                OptimizationAction::Redraw
            }
            KeyCode::Down | KeyCode::Char('j') => {
                let max_index = self.optimized_candidates.len().saturating_sub(1);
                self.selected_candidate = (self.selected_candidate + 1).min(max_index);
                OptimizationAction::Redraw
            }
            KeyCode::Enter => {
                let Some(candidate) = self.optimized_candidates.get(self.selected_candidate) else {
                    return OptimizationAction::None;
                };
                OptimizationAction::ApplyOptimizedConfig(candidate.config)
            }
            KeyCode::Esc => {
                self.optimized_candidates.clear();
                self.selected_candidate = 0;
                self.status_message = Some("Closed optimization results.".to_string());
                OptimizationAction::Redraw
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
            OptimizationField::Mode | OptimizationField::Objective => Ok(()),
            OptimizationField::WalkForwardTrainingPercent => parse_usize(trimmed).map(|value| {
                self.walk_forward_training_percent = value.clamp(10, 90);
            }),
            OptimizationField::ValidationSliceCount => parse_usize(trimmed).map(|value| {
                self.validation_slice_count = value.clamp(2, 6);
            }),
            OptimizationField::MinValidationClosedTrades => parse_usize(trimmed).map(|value| {
                self.min_validation_closed_trades = value;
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
            OptimizationField::OptimizeButton => Ok(()),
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
            OptimizationField::WalkForwardTrainingPercent => {
                self.walk_forward_training_percent.to_string()
            }
            OptimizationField::ValidationSliceCount => self.validation_slice_count.to_string(),
            OptimizationField::MinValidationClosedTrades => {
                self.min_validation_closed_trades.to_string()
            }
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
            OptimizationField::OptimizeButton => "[ optimize ]".to_string(),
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
        OptimizationAction, OptimizationCandidate, OptimizationField, OptimizationMode,
        OptimizationObjective, OptimizationOutcome, OptimizationSignalPreview,
        OptimizationTradePreview, OptimizationWindow, StrategyOptimizationState,
    };
    use chrono::{TimeZone, Utc};
    use crossterm::event::KeyCode;
    use tradebot_strategy_sdk::{FairValueGapConfig, FairValueGapEntryModel};

    #[test]
    fn optimize_button_returns_search_space_with_mode_and_objective() {
        let mut state = StrategyOptimizationState::new(FairValueGapConfig::default());

        state.handle_key(KeyCode::Enter);
        assert_eq!(state.mode(), OptimizationMode::ExecutionAware);
        state.handle_key(KeyCode::Down);
        state.handle_key(KeyCode::Right);
        assert_eq!(state.objective(), OptimizationObjective::HighestValidationNetPnl);

        state.handle_key(KeyCode::Down);
        state.handle_key(KeyCode::Enter);
        state.handle_key(KeyCode::Down);
        state.handle_key(KeyCode::Enter);
        state.handle_key(KeyCode::Down);
        state.handle_key(KeyCode::Enter);

        state.selected_field = OptimizationField::OptimizeButton;

        match state.handle_key(KeyCode::Enter) {
            OptimizationAction::RunOptimization(search_space) => {
                assert_eq!(search_space.mode, OptimizationMode::ExecutionAware);
                assert_eq!(search_space.objective, OptimizationObjective::HighestValidationNetPnl);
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
    fn selected_candidate_is_applied_from_modal() {
        let mut state = StrategyOptimizationState::new(FairValueGapConfig::default());
        state.set_results(OptimizationOutcome {
            mode: OptimizationMode::StrategyOnly,
            objective: OptimizationObjective::MostSignals,
            optimization_window: OptimizationWindow {
                start: Utc.with_ymd_and_hms(2026, 3, 1, 9, 30, 0).unwrap(),
                end: Utc.with_ymd_and_hms(2026, 3, 7, 15, 59, 0).unwrap(),
                label: "2026-03-01 09:30 -> 2026-03-07 15:59".to_string(),
            },
            validation_window: OptimizationWindow {
                start: Utc.with_ymd_and_hms(2026, 3, 8, 9, 30, 0).unwrap(),
                end: Utc.with_ymd_and_hms(2026, 3, 9, 15, 59, 0).unwrap(),
                label: "2026-03-08 09:30 -> 2026-03-09 15:59".to_string(),
            },
            candidates: vec![OptimizationCandidate {
                training_rank: 1,
                config: FairValueGapConfig {
                    entry_model: FairValueGapEntryModel::InverseRetest,
                    min_gap_points: 3.5,
                    min_displacement_points: 7.0,
                    max_gap_age_bars: 12,
                    entry_level_ratio: 0.25,
                    setup_timeframe_minutes: 5,
                    confirmation_timeframe_minutes: 1,
                    entry_window_start_et: chrono::NaiveTime::from_hms_opt(9, 30, 0).unwrap(),
                    entry_window_end_et: chrono::NaiveTime::from_hms_opt(11, 0, 0).unwrap(),
                },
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
                saved_run_name: "demo".to_string(),
                validation_run_name: "demo-validation".to_string(),
                dominant_blocker: Some("flatten deadline reached".to_string()),
                raw_signal_count: 8,
                validation_raw_signal_count: 3,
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
            }],
            saved_runs: Vec::new(),
        });

        match state.handle_key(KeyCode::Enter) {
            OptimizationAction::ApplyOptimizedConfig(config) => {
                assert_eq!(config.min_gap_points, 3.5);
                assert_eq!(config.entry_model, FairValueGapEntryModel::InverseRetest);
                state.apply_selected_config(config);
                assert!(!state.has_modal());
            }
            other => panic!("unexpected action: {other:?}"),
        }
    }

    #[test]
    fn applied_candidate_defaults_to_validation_and_toggles_to_training() {
        let mut state = StrategyOptimizationState::new(FairValueGapConfig::default());
        state.set_results(OptimizationOutcome {
            mode: OptimizationMode::StrategyOnly,
            objective: OptimizationObjective::MostSignals,
            optimization_window: OptimizationWindow {
                start: Utc.with_ymd_and_hms(2026, 3, 1, 9, 30, 0).unwrap(),
                end: Utc.with_ymd_and_hms(2026, 3, 7, 15, 59, 0).unwrap(),
                label: "train".to_string(),
            },
            validation_window: OptimizationWindow {
                start: Utc.with_ymd_and_hms(2026, 3, 8, 9, 30, 0).unwrap(),
                end: Utc.with_ymd_and_hms(2026, 3, 9, 15, 59, 0).unwrap(),
                label: "validate".to_string(),
            },
            candidates: vec![OptimizationCandidate {
                training_rank: 1,
                config: FairValueGapConfig::default(),
                score: 10.0,
                validation_score: 8.0,
                objective_value: 10.0,
                validation_objective_value: 8.0,
                realized_pnl: 0.0,
                gross_realized_pnl: 0.0,
                commissions_paid: 0.0,
                max_drawdown: 0.0,
                closed_trades: 0,
                generated_signals: 0,
                blocked_signals: 0,
                win_rate: 0.0,
                payoff_ratio: 0.0,
                profit_factor: 0.0,
                expectancy: 0.0,
                average_trade_net_pnl: 0.0,
                saved_run_name: "demo".to_string(),
                validation_run_name: "demo-validation".to_string(),
                dominant_blocker: None,
                raw_signal_count: 5,
                validation_raw_signal_count: 4,
                recent_signals: Vec::new(),
                validation_recent_signals: Vec::new(),
                trade_preview: Vec::new(),
                validation_trade_preview: Vec::new(),
                validation_realized_pnl: 0.0,
                validation_gross_realized_pnl: 0.0,
                validation_commissions_paid: 0.0,
                validation_max_drawdown: 0.0,
                validation_closed_trades: 0,
                validation_generated_signals: 0,
                validation_blocked_signals: 0,
                validation_win_rate: 0.0,
                validation_payoff_ratio: 0.0,
                validation_profit_factor: 0.0,
                validation_expectancy: 0.0,
                validation_average_trade_net_pnl: 0.0,
                validation_dominant_blocker: None,
                validation_slice_count: 3,
                validation_supporting_slices: 2,
                validation_weak_slices: 1,
                validation_stability_score: 72.0,
                validation_best_slice_value: 3.0,
                validation_worst_slice_value: 1.0,
                min_validation_closed_trades: 5,
                validation_trade_floor_met: false,
            }],
            saved_runs: Vec::new(),
        });

        let config = match state.handle_key(KeyCode::Enter) {
            OptimizationAction::ApplyOptimizedConfig(config) => config,
            other => panic!("unexpected action: {other:?}"),
        };
        state.apply_selected_config(config);
        assert_eq!(state.applied_replay_focus().label(), "validation");
        assert_eq!(
            state.active_replay_window().map(|window| window.label.as_str()),
            Some("validate")
        );

        assert!(state.toggle_applied_replay_focus());
        assert_eq!(state.applied_replay_focus().label(), "training");
        assert_eq!(state.active_replay_window().map(|window| window.label.as_str()), Some("train"));
    }

    #[test]
    fn progress_state_is_set_while_optimization_is_running() {
        let mut state = StrategyOptimizationState::new(FairValueGapConfig::default());
        let search_space = state.search_space();

        state.begin_optimization(search_space);
        assert!(state.is_running());

        state.update_progress(super::OptimizationProgress {
            completed_candidates: 2,
            total_candidates: 12,
            status: "Evaluating candidate 2/12".to_string(),
        });

        let progress = state.running_progress().expect("progress should be present");
        assert_eq!(progress.completed_candidates, 2);
        assert_eq!(progress.total_candidates, 12);
    }
}
