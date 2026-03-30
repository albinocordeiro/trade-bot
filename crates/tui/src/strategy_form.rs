use chrono::NaiveTime;
use crossterm::event::KeyCode;
use serde::{Deserialize, Serialize};
use tradebot_domain::Timeframe;
use tradebot_strategy_sdk::{
    FairValueGapConfig, FairValueGapEntryModel, MovingAverageCrossoverConfig,
    OpeningBoxRejectionConfig, TradeManagementConfig,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum ChartTimeframe {
    OneMinute,
    FiveMinutes,
    TenMinutes,
    FifteenMinutes,
    ThirtyMinutes,
    SixtyMinutes,
}

impl ChartTimeframe {
    pub const ALL: [ChartTimeframe; 6] = [
        ChartTimeframe::OneMinute,
        ChartTimeframe::FiveMinutes,
        ChartTimeframe::TenMinutes,
        ChartTimeframe::FifteenMinutes,
        ChartTimeframe::ThirtyMinutes,
        ChartTimeframe::SixtyMinutes,
    ];

    pub fn from_source_timeframe(timeframe: Timeframe) -> Self {
        match timeframe {
            Timeframe::OneMinute => Self::OneMinute,
            Timeframe::FiveMinutes => Self::FiveMinutes,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::OneMinute => "1m",
            Self::FiveMinutes => "5m",
            Self::TenMinutes => "10m",
            Self::FifteenMinutes => "15m",
            Self::ThirtyMinutes => "30m",
            Self::SixtyMinutes => "60m",
        }
    }

    pub fn minutes(self) -> usize {
        match self {
            Self::OneMinute => 1,
            Self::FiveMinutes => 5,
            Self::TenMinutes => 10,
            Self::FifteenMinutes => 15,
            Self::ThirtyMinutes => 30,
            Self::SixtyMinutes => 60,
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

    fn from_minutes(minutes: usize) -> Option<Self> {
        Self::ALL.into_iter().find(|candidate| candidate.minutes() == minutes)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum ReplayStrategyConfig {
    FairValueGap(FairValueGapConfig),
    OpeningBoxRejection(OpeningBoxRejectionConfig),
    MovingAverageCrossover(MovingAverageCrossoverConfig),
}

impl ReplayStrategyConfig {
    pub fn strategy_name(self) -> &'static str {
        match self {
            Self::FairValueGap(_) => "fair_value_gap",
            Self::OpeningBoxRejection(_) => "opening_box_rejection",
            Self::MovingAverageCrossover(_) => "moving_average_crossover",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct StrategyFieldView {
    pub(crate) label: &'static str,
    pub(crate) value: String,
    pub(crate) selected: bool,
    pub(crate) hint: &'static str,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum StrategyFormAction {
    None,
    RebuildReplay,
    Redraw,
}

#[derive(Clone, Debug)]
pub(crate) enum StrategyFormState {
    FairValueGap(FairValueGapFormState),
    OpeningBoxRejection(OpeningBoxRejectionFormState),
    MovingAverageCrossover(MovingAverageCrossoverFormState),
}

impl StrategyFormState {
    pub(crate) fn new(config: ReplayStrategyConfig, chart_timeframe: ChartTimeframe) -> Self {
        match config {
            ReplayStrategyConfig::FairValueGap(config) => {
                Self::FairValueGap(FairValueGapFormState::new(config, chart_timeframe))
            }
            ReplayStrategyConfig::OpeningBoxRejection(config) => Self::OpeningBoxRejection(
                OpeningBoxRejectionFormState::new(config, chart_timeframe),
            ),
            ReplayStrategyConfig::MovingAverageCrossover(config) => Self::MovingAverageCrossover(
                MovingAverageCrossoverFormState::new(config, chart_timeframe),
            ),
        }
    }

    pub(crate) fn chart_timeframe(&self) -> ChartTimeframe {
        match self {
            Self::FairValueGap(state) => state.chart_timeframe(),
            Self::OpeningBoxRejection(state) => state.chart_timeframe(),
            Self::MovingAverageCrossover(state) => state.chart_timeframe(),
        }
    }

    pub(crate) fn strategy_config(&self) -> ReplayStrategyConfig {
        match self {
            Self::FairValueGap(state) => ReplayStrategyConfig::FairValueGap(state.config()),
            Self::OpeningBoxRejection(state) => {
                ReplayStrategyConfig::OpeningBoxRejection(state.config())
            }
            Self::MovingAverageCrossover(state) => {
                ReplayStrategyConfig::MovingAverageCrossover(state.config())
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn fair_value_gap_config(&self) -> Option<FairValueGapConfig> {
        match self {
            Self::FairValueGap(state) => Some(state.config()),
            Self::OpeningBoxRejection(_) => None,
            Self::MovingAverageCrossover(_) => None,
        }
    }

    pub(crate) fn title(&self) -> &'static str {
        match self {
            Self::FairValueGap(_) => "Fair Value Gap Strategy",
            Self::OpeningBoxRejection(_) => "Opening Box Rejection Strategy",
            Self::MovingAverageCrossover(_) => "Moving Average Crossover Strategy",
        }
    }

    pub(crate) fn is_editing(&self) -> bool {
        match self {
            Self::FairValueGap(state) => state.is_editing(),
            Self::OpeningBoxRejection(state) => state.is_editing(),
            Self::MovingAverageCrossover(state) => state.is_editing(),
        }
    }

    pub(crate) fn status_message(&self) -> Option<&str> {
        match self {
            Self::FairValueGap(state) => state.status_message(),
            Self::OpeningBoxRejection(state) => state.status_message(),
            Self::MovingAverageCrossover(state) => state.status_message(),
        }
    }

    pub(crate) fn default_help_message(&self) -> &'static str {
        match self {
            Self::FairValueGap(_) => {
                "Adjust FVG params here. Applying a value resets replay from bar 1."
            }
            Self::OpeningBoxRejection(_) => {
                "Adjust the fixed 08:00-08:15 ET opening-box breakout and retest filters here. The strategy only targets the prior RTH high/low when the setup still clears the minimum reward-to-risk floor."
            }
            Self::MovingAverageCrossover(_) => {
                "Adjust crossover windows and strategy-owned exits here. Applying a value resets replay from bar 1."
            }
        }
    }

    pub(crate) fn field_views(&self) -> Vec<StrategyFieldView> {
        match self {
            Self::FairValueGap(state) => state.field_views(),
            Self::OpeningBoxRejection(state) => state.field_views(),
            Self::MovingAverageCrossover(state) => state.field_views(),
        }
    }

    pub(crate) fn handle_key(&mut self, key_code: KeyCode) -> StrategyFormAction {
        match self {
            Self::FairValueGap(state) => state.handle_key(key_code),
            Self::OpeningBoxRejection(state) => state.handle_key(key_code),
            Self::MovingAverageCrossover(state) => state.handle_key(key_code),
        }
    }

    pub(crate) fn replace_config(&mut self, config: ReplayStrategyConfig) {
        let chart_timeframe = self.chart_timeframe();
        *self = Self::new(config, chart_timeframe);
        match self {
            Self::FairValueGap(state) => {
                state.status_message =
                    Some("Loaded optimized parameters into the strategy form.".to_string())
            }
            Self::OpeningBoxRejection(state) => {
                state.status_message =
                    Some("Loaded strategy parameters into the strategy form.".to_string())
            }
            Self::MovingAverageCrossover(state) => {
                state.status_message =
                    Some("Loaded strategy parameters into the strategy form.".to_string())
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum FairValueGapField {
    EntryModel,
    MinGapPoints,
    MinDisplacementPoints,
    MaxGapAgeBars,
    EntryLevelRatio,
    StopLossPoints,
    RewardMultiple,
    SetupTimeframe,
    ConfirmationTimeframe,
    EntryWindowStartEt,
    EntryWindowEndEt,
    ChartTimeframe,
}

impl FairValueGapField {
    const ALL: [FairValueGapField; 12] = [
        FairValueGapField::EntryModel,
        FairValueGapField::MinGapPoints,
        FairValueGapField::MinDisplacementPoints,
        FairValueGapField::MaxGapAgeBars,
        FairValueGapField::EntryLevelRatio,
        FairValueGapField::StopLossPoints,
        FairValueGapField::RewardMultiple,
        FairValueGapField::SetupTimeframe,
        FairValueGapField::ConfirmationTimeframe,
        FairValueGapField::EntryWindowStartEt,
        FairValueGapField::EntryWindowEndEt,
        FairValueGapField::ChartTimeframe,
    ];

    fn title(self) -> &'static str {
        match self {
            Self::EntryModel => "Entry model",
            Self::MinGapPoints => "Min gap points",
            Self::MinDisplacementPoints => "Min displacement",
            Self::MaxGapAgeBars => "Max gap age (bars)",
            Self::EntryLevelRatio => "Entry level ratio",
            Self::StopLossPoints => "Stop loss (pts)",
            Self::RewardMultiple => "Reward multiple",
            Self::SetupTimeframe => "Setup timeframe",
            Self::ConfirmationTimeframe => "Confirmation timeframe",
            Self::EntryWindowStartEt => "Entry window start (ET)",
            Self::EntryWindowEndEt => "Entry window end (ET)",
            Self::ChartTimeframe => "Chart timeframe",
        }
    }

    fn hint(self) -> &'static str {
        match self {
            Self::EntryModel => {
                "    Standard retest enters the original gap. Inverse retest waits for the gap to fail, then enters the opposite-side retest. Primary respect -> secondary IFVG waits for the higher-timeframe FVG to react, then enters on a lower-timeframe IFVG continuation close."
            }
            Self::MinGapPoints => "    Minimum size for a detected imbalance.",
            Self::MinDisplacementPoints => {
                "    Minimum middle-candle body size required to form a gap."
            }
            Self::MaxGapAgeBars => "    Bars to wait before an untouched gap expires.",
            Self::EntryLevelRatio => {
                "    0.0 enters at the near edge, 0.5 at midpoint, 1.0 at the far edge."
            }
            Self::StopLossPoints => {
                "    Strategy-owned stop distance in points. Replay settings are only used when the strategy leaves exits unset. Changing this preserves the current reward multiple."
            }
            Self::RewardMultiple => {
                "    Target distance expressed as a multiple of the stop. Internal take-profit points are derived automatically from stop x reward multiple."
            }
            Self::SetupTimeframe => "    Higher timeframe where the three-candle FVG is detected.",
            Self::ConfirmationTimeframe => {
                "    Lower timeframe used for entry confirmation: either the retest close or the secondary IFVG continuation close, depending on the selected entry model."
            }
            Self::EntryWindowStartEt => {
                "    New York time when FVG entries are allowed to start triggering."
            }
            Self::EntryWindowEndEt => "    New York time after which new FVG entries are blocked.",
            Self::ChartTimeframe => {
                "    Aggregated chart view built from the underlying 1m replay stream."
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
            Self::EntryModel
                | Self::MaxGapAgeBars
                | Self::SetupTimeframe
                | Self::ConfirmationTimeframe
                | Self::EntryWindowStartEt
                | Self::EntryWindowEndEt
                | Self::ChartTimeframe
        )
    }
}

#[derive(Clone, Debug)]
pub(crate) struct FairValueGapFormState {
    config: FairValueGapConfig,
    chart_timeframe: ChartTimeframe,
    selected_field: FairValueGapField,
    edit_buffer: Option<String>,
    status_message: Option<String>,
}

impl FairValueGapFormState {
    fn new(config: FairValueGapConfig, chart_timeframe: ChartTimeframe) -> Self {
        let mut state = Self {
            config,
            chart_timeframe,
            selected_field: FairValueGapField::EntryModel,
            edit_buffer: None,
            status_message: None,
        };
        state.normalize_strategy_timeframes();
        state
    }

    fn chart_timeframe(&self) -> ChartTimeframe {
        self.chart_timeframe
    }

    fn config(&self) -> FairValueGapConfig {
        self.config
    }

    fn is_editing(&self) -> bool {
        self.edit_buffer.is_some()
    }

    fn status_message(&self) -> Option<&str> {
        self.status_message.as_deref()
    }

    fn field_views(&self) -> Vec<StrategyFieldView> {
        FairValueGapField::ALL
            .into_iter()
            .map(|field| StrategyFieldView {
                label: field.title(),
                value: self.field_value(field),
                selected: field == self.selected_field,
                hint: field.hint(),
            })
            .collect()
    }

    fn handle_key(&mut self, key_code: KeyCode) -> StrategyFormAction {
        if self.is_editing() {
            return self.handle_edit_key(key_code);
        }

        match key_code {
            KeyCode::Up | KeyCode::Char('k') => {
                self.selected_field = self.selected_field.previous();
                StrategyFormAction::Redraw
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.selected_field = self.selected_field.next();
                StrategyFormAction::Redraw
            }
            KeyCode::Enter | KeyCode::Char('e') => self.handle_cycle_or_edit(1),
            KeyCode::Left
                if matches!(
                    self.selected_field,
                    FairValueGapField::EntryModel
                        | FairValueGapField::SetupTimeframe
                        | FairValueGapField::ConfirmationTimeframe
                        | FairValueGapField::EntryWindowStartEt
                        | FairValueGapField::EntryWindowEndEt
                        | FairValueGapField::ChartTimeframe
                ) =>
            {
                self.handle_cycle_or_edit(-1)
            }
            KeyCode::Right
                if matches!(
                    self.selected_field,
                    FairValueGapField::EntryModel
                        | FairValueGapField::SetupTimeframe
                        | FairValueGapField::ConfirmationTimeframe
                        | FairValueGapField::EntryWindowStartEt
                        | FairValueGapField::EntryWindowEndEt
                        | FairValueGapField::ChartTimeframe
                ) =>
            {
                self.handle_cycle_or_edit(1)
            }
            _ => StrategyFormAction::None,
        }
    }

    fn handle_edit_key(&mut self, key_code: KeyCode) -> StrategyFormAction {
        match key_code {
            KeyCode::Esc => {
                self.edit_buffer = None;
                self.status_message = Some("Canceled field edit.".to_string());
                StrategyFormAction::Redraw
            }
            KeyCode::Backspace => {
                if let Some(buffer) = &mut self.edit_buffer {
                    buffer.pop();
                }
                StrategyFormAction::Redraw
            }
            KeyCode::Enter => self.apply_edit_buffer(),
            KeyCode::Char(character) if self.accepts_character(character) => {
                if let Some(buffer) = &mut self.edit_buffer {
                    buffer.push(character);
                }
                StrategyFormAction::Redraw
            }
            _ => StrategyFormAction::None,
        }
    }

    fn apply_edit_buffer(&mut self) -> StrategyFormAction {
        let Some(buffer) = self.edit_buffer.take() else {
            return StrategyFormAction::None;
        };

        let trimmed = buffer.trim();
        if trimmed.is_empty() {
            self.status_message = Some("Field value cannot be empty.".to_string());
            return StrategyFormAction::Redraw;
        }

        let result: Result<(), String> = match self.selected_field {
            FairValueGapField::EntryModel => Ok(()),
            FairValueGapField::MinGapPoints => trimmed
                .parse::<f64>()
                .map(|value| {
                    self.config.min_gap_points = value.max(0.0);
                })
                .map_err(|_| "invalid float".to_string()),
            FairValueGapField::MinDisplacementPoints => trimmed
                .parse::<f64>()
                .map(|value| {
                    self.config.min_displacement_points = value.max(0.0);
                })
                .map_err(|_| "invalid float".to_string()),
            FairValueGapField::MaxGapAgeBars => trimmed
                .parse::<usize>()
                .map(|value| {
                    self.config.max_gap_age_bars = value.max(1);
                })
                .map_err(|_| "invalid integer".to_string()),
            FairValueGapField::EntryLevelRatio => trimmed
                .parse::<f64>()
                .map(|value| {
                    self.config.entry_level_ratio = value.clamp(0.0, 1.0);
                })
                .map_err(|_| "invalid float".to_string()),
            FairValueGapField::StopLossPoints => trimmed
                .parse::<f64>()
                .map(|value| {
                    set_stop_loss_preserving_reward_multiple(
                        &mut self.config.trade_management,
                        value.max(0.0),
                    );
                })
                .map_err(|_| "invalid float".to_string()),
            FairValueGapField::RewardMultiple => trimmed
                .parse::<f64>()
                .map(|value| {
                    set_reward_multiple(&mut self.config.trade_management, value.max(0.0));
                })
                .map_err(|_| "invalid float".to_string()),
            FairValueGapField::EntryWindowStartEt => parse_time(trimmed).map(|value| {
                self.config.entry_window_start_et = value;
            }),
            FairValueGapField::EntryWindowEndEt => parse_time(trimmed).map(|value| {
                self.config.entry_window_end_et = value;
            }),
            FairValueGapField::SetupTimeframe
            | FairValueGapField::ConfirmationTimeframe
            | FairValueGapField::ChartTimeframe => Ok(()),
        };

        match result {
            Ok(()) => {
                self.normalize_strategy_timeframes();
                self.status_message =
                    Some("Applied strategy settings and reset replay.".to_string());
                StrategyFormAction::RebuildReplay
            }
            Err(_) => {
                self.status_message = Some("Invalid value for the selected field.".to_string());
                StrategyFormAction::Redraw
            }
        }
    }

    fn field_value(&self, field: FairValueGapField) -> String {
        if field == self.selected_field {
            if let Some(buffer) = &self.edit_buffer {
                return buffer.clone();
            }
        }

        match field {
            FairValueGapField::EntryModel => self.config.entry_model.label().to_string(),
            FairValueGapField::MinGapPoints => format!("{:.2}", self.config.min_gap_points),
            FairValueGapField::MinDisplacementPoints => {
                format!("{:.2}", self.config.min_displacement_points)
            }
            FairValueGapField::MaxGapAgeBars => self.config.max_gap_age_bars.to_string(),
            FairValueGapField::EntryLevelRatio => format!("{:.2}", self.config.entry_level_ratio),
            FairValueGapField::StopLossPoints => {
                format!("{:.2}", self.config.trade_management.stop_loss_points)
            }
            FairValueGapField::RewardMultiple => {
                format!("{:.2}x", trade_management_reward_multiple(self.config.trade_management))
            }
            FairValueGapField::SetupTimeframe => {
                timeframe_label(self.config.setup_timeframe_minutes)
            }
            FairValueGapField::ConfirmationTimeframe => {
                timeframe_label(self.config.confirmation_timeframe_minutes)
            }
            FairValueGapField::EntryWindowStartEt => {
                self.config.entry_window_start_et.format("%H:%M:%S").to_string()
            }
            FairValueGapField::EntryWindowEndEt => {
                self.config.entry_window_end_et.format("%H:%M:%S").to_string()
            }
            FairValueGapField::ChartTimeframe => self.chart_timeframe.label().to_string(),
        }
    }

    fn accepts_character(&self, character: char) -> bool {
        if !character.is_ascii_digit() {
            return match character {
                '.' => {
                    self.selected_field.accepts_decimal()
                        && self.edit_buffer.as_ref().is_some_and(|buffer| !buffer.contains('.'))
                }
                ':' => {
                    matches!(
                        self.selected_field,
                        FairValueGapField::EntryWindowStartEt | FairValueGapField::EntryWindowEndEt
                    ) && self
                        .edit_buffer
                        .as_ref()
                        .is_some_and(|buffer| buffer.matches(':').count() < 2)
                }
                _ => false,
            };
        }

        true
    }

    fn handle_cycle_or_edit(&mut self, direction: i8) -> StrategyFormAction {
        match self.selected_field {
            FairValueGapField::EntryModel => {
                self.config.entry_model = cycle_entry_model(self.config.entry_model, direction);
                self.status_message = Some("Updated the FVG entry model.".to_string());
                StrategyFormAction::RebuildReplay
            }
            FairValueGapField::SetupTimeframe => {
                self.config.setup_timeframe_minutes =
                    cycle_timeframe_minutes(self.config.setup_timeframe_minutes, direction, None);
                self.normalize_strategy_timeframes();
                self.status_message =
                    Some("Updated the higher timeframe used to detect FVG setups.".to_string());
                StrategyFormAction::RebuildReplay
            }
            FairValueGapField::ConfirmationTimeframe => {
                self.config.confirmation_timeframe_minutes = cycle_timeframe_minutes(
                    self.config.confirmation_timeframe_minutes,
                    direction,
                    Some(self.config.setup_timeframe_minutes),
                );
                self.normalize_strategy_timeframes();
                self.status_message = Some(
                    "Updated the lower timeframe used to confirm the entry before the setup candle closes.".to_string(),
                );
                StrategyFormAction::RebuildReplay
            }
            FairValueGapField::EntryWindowStartEt | FairValueGapField::EntryWindowEndEt => {
                self.edit_buffer = Some(self.field_value(self.selected_field));
                self.status_message =
                    Some("Editing field. Enter applies and resets replay.".to_string());
                StrategyFormAction::Redraw
            }
            FairValueGapField::ChartTimeframe => {
                self.chart_timeframe = if direction >= 0 {
                    self.chart_timeframe.next()
                } else {
                    self.chart_timeframe.previous()
                };
                self.status_message = Some("Updated chart timeframe.".to_string());
                StrategyFormAction::Redraw
            }
            _ => {
                self.edit_buffer = Some(String::new());
                self.status_message =
                    Some("Editing field. Enter applies and resets replay.".to_string());
                StrategyFormAction::Redraw
            }
        }
    }

    fn normalize_strategy_timeframes(&mut self) {
        self.config.setup_timeframe_minutes =
            nearest_supported_timeframe(self.config.setup_timeframe_minutes);
        self.config.confirmation_timeframe_minutes = nearest_supported_timeframe(
            self.config.confirmation_timeframe_minutes.min(self.config.setup_timeframe_minutes),
        )
        .min(self.config.setup_timeframe_minutes);
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum OpeningBoxRejectionField {
    BreakoutBufferPoints,
    MidpointTolerancePoints,
    RejectionCloseBufferPoints,
    MinimumRejectionBodyPoints,
    RejectionWickBufferPoints,
    MaxRetestBars,
    MinimumRewardToRisk,
    ChartTimeframe,
}

impl OpeningBoxRejectionField {
    const ALL: [OpeningBoxRejectionField; 8] = [
        OpeningBoxRejectionField::BreakoutBufferPoints,
        OpeningBoxRejectionField::MidpointTolerancePoints,
        OpeningBoxRejectionField::RejectionCloseBufferPoints,
        OpeningBoxRejectionField::MinimumRejectionBodyPoints,
        OpeningBoxRejectionField::RejectionWickBufferPoints,
        OpeningBoxRejectionField::MaxRetestBars,
        OpeningBoxRejectionField::MinimumRewardToRisk,
        OpeningBoxRejectionField::ChartTimeframe,
    ];

    fn title(self) -> &'static str {
        match self {
            Self::BreakoutBufferPoints => "Breakout buffer (pts)",
            Self::MidpointTolerancePoints => "Midpoint tolerance (pts)",
            Self::RejectionCloseBufferPoints => "Reclaim buffer (pts)",
            Self::MinimumRejectionBodyPoints => "Min rejection body (pts)",
            Self::RejectionWickBufferPoints => "Rejection wick buffer (pts)",
            Self::MaxRetestBars => "Max retest bars",
            Self::MinimumRewardToRisk => "Min reward / risk",
            Self::ChartTimeframe => "Chart timeframe",
        }
    }

    fn hint(self) -> &'static str {
        match self {
            Self::BreakoutBufferPoints => {
                "    Close distance beyond the 08:00-08:15 ET box required before the strategy treats price as a real breakout."
            }
            Self::MidpointTolerancePoints => {
                "    Touch allowance around the box midpoint when waiting for the retest."
            }
            Self::RejectionCloseBufferPoints => {
                "    Extra distance the retest candle must close back beyond the midpoint before the reclaim counts as a real rejection."
            }
            Self::MinimumRejectionBodyPoints => {
                "    Minimum candle body size in the breakout direction on the rejection bar. Higher values filter weaker midpoint reclaims."
            }
            Self::RejectionWickBufferPoints => {
                "    Extra points beyond the rejection wick used to place the protective stop."
            }
            Self::MaxRetestBars => {
                "    Bars allowed between the breakout close and the midpoint retest before the setup expires."
            }
            Self::MinimumRewardToRisk => {
                "    Hard floor for target distance relative to stop distance. Trades are skipped when the prior-session target does not clear this multiple."
            }
            Self::ChartTimeframe => {
                "    Aggregated chart view built from the underlying 1m replay stream."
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
        !matches!(self, Self::MaxRetestBars | Self::ChartTimeframe)
    }
}

#[derive(Clone, Debug)]
pub(crate) struct OpeningBoxRejectionFormState {
    config: OpeningBoxRejectionConfig,
    chart_timeframe: ChartTimeframe,
    selected_field: OpeningBoxRejectionField,
    edit_buffer: Option<String>,
    status_message: Option<String>,
}

impl OpeningBoxRejectionFormState {
    fn new(config: OpeningBoxRejectionConfig, chart_timeframe: ChartTimeframe) -> Self {
        let mut state = Self {
            config,
            chart_timeframe,
            selected_field: OpeningBoxRejectionField::BreakoutBufferPoints,
            edit_buffer: None,
            status_message: None,
        };
        state.normalize_config();
        state
    }

    fn chart_timeframe(&self) -> ChartTimeframe {
        self.chart_timeframe
    }

    fn config(&self) -> OpeningBoxRejectionConfig {
        self.config
    }

    fn is_editing(&self) -> bool {
        self.edit_buffer.is_some()
    }

    fn status_message(&self) -> Option<&str> {
        self.status_message.as_deref()
    }

    fn field_views(&self) -> Vec<StrategyFieldView> {
        OpeningBoxRejectionField::ALL
            .into_iter()
            .map(|field| StrategyFieldView {
                label: field.title(),
                value: self.field_value(field),
                selected: field == self.selected_field,
                hint: field.hint(),
            })
            .collect()
    }

    fn handle_key(&mut self, key_code: KeyCode) -> StrategyFormAction {
        if self.is_editing() {
            return self.handle_edit_key(key_code);
        }

        match key_code {
            KeyCode::Up | KeyCode::Char('k') => {
                self.selected_field = self.selected_field.previous();
                StrategyFormAction::Redraw
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.selected_field = self.selected_field.next();
                StrategyFormAction::Redraw
            }
            KeyCode::Enter | KeyCode::Char('e') => self.handle_cycle_or_edit(1),
            KeyCode::Left | KeyCode::Right
                if self.selected_field == OpeningBoxRejectionField::ChartTimeframe =>
            {
                self.handle_cycle_or_edit(if matches!(key_code, KeyCode::Right) { 1 } else { -1 })
            }
            _ => StrategyFormAction::None,
        }
    }

    fn handle_edit_key(&mut self, key_code: KeyCode) -> StrategyFormAction {
        match key_code {
            KeyCode::Esc => {
                self.edit_buffer = None;
                self.status_message = Some("Canceled field edit.".to_string());
                StrategyFormAction::Redraw
            }
            KeyCode::Backspace => {
                if let Some(buffer) = &mut self.edit_buffer {
                    buffer.pop();
                }
                StrategyFormAction::Redraw
            }
            KeyCode::Enter => self.apply_edit_buffer(),
            KeyCode::Char(character) if self.accepts_character(character) => {
                if let Some(buffer) = &mut self.edit_buffer {
                    buffer.push(character);
                }
                StrategyFormAction::Redraw
            }
            _ => StrategyFormAction::None,
        }
    }

    fn apply_edit_buffer(&mut self) -> StrategyFormAction {
        let Some(buffer) = self.edit_buffer.take() else {
            return StrategyFormAction::None;
        };

        let trimmed = buffer.trim();
        if trimmed.is_empty() {
            self.status_message = Some("Field value cannot be empty.".to_string());
            return StrategyFormAction::Redraw;
        }

        let result: Result<(), String> = match self.selected_field {
            OpeningBoxRejectionField::BreakoutBufferPoints => parse_float(trimmed).map(|value| {
                self.config.breakout_buffer_points = value.max(0.0);
            }),
            OpeningBoxRejectionField::MidpointTolerancePoints => {
                parse_float(trimmed).map(|value| {
                    self.config.midpoint_tolerance_points = value.max(0.0);
                })
            }
            OpeningBoxRejectionField::RejectionCloseBufferPoints => {
                parse_float(trimmed).map(|value| {
                    self.config.rejection_confirmation_buffer_points = value.max(0.0);
                })
            }
            OpeningBoxRejectionField::MinimumRejectionBodyPoints => {
                parse_float(trimmed).map(|value| {
                    self.config.minimum_rejection_body_points = value.max(0.0);
                })
            }
            OpeningBoxRejectionField::RejectionWickBufferPoints => {
                parse_float(trimmed).map(|value| {
                    self.config.rejection_wick_buffer_points = value.max(0.0);
                })
            }
            OpeningBoxRejectionField::MaxRetestBars => parse_usize(trimmed).map(|value| {
                self.config.max_retest_bars = value.max(1);
            }),
            OpeningBoxRejectionField::MinimumRewardToRisk => parse_float(trimmed).map(|value| {
                self.config.minimum_reward_to_risk = value.max(2.0);
            }),
            OpeningBoxRejectionField::ChartTimeframe => Ok(()),
        };

        match result {
            Ok(()) => {
                self.normalize_config();
                self.status_message =
                    Some("Applied strategy settings and reset replay.".to_string());
                StrategyFormAction::RebuildReplay
            }
            Err(_) => {
                self.status_message = Some("Invalid value for the selected field.".to_string());
                StrategyFormAction::Redraw
            }
        }
    }

    fn field_value(&self, field: OpeningBoxRejectionField) -> String {
        if field == self.selected_field {
            if let Some(buffer) = &self.edit_buffer {
                return buffer.clone();
            }
        }

        match field {
            OpeningBoxRejectionField::BreakoutBufferPoints => {
                format!("{:.2}", self.config.breakout_buffer_points)
            }
            OpeningBoxRejectionField::MidpointTolerancePoints => {
                format!("{:.2}", self.config.midpoint_tolerance_points)
            }
            OpeningBoxRejectionField::RejectionCloseBufferPoints => {
                format!("{:.2}", self.config.rejection_confirmation_buffer_points)
            }
            OpeningBoxRejectionField::MinimumRejectionBodyPoints => {
                format!("{:.2}", self.config.minimum_rejection_body_points)
            }
            OpeningBoxRejectionField::RejectionWickBufferPoints => {
                format!("{:.2}", self.config.rejection_wick_buffer_points)
            }
            OpeningBoxRejectionField::MaxRetestBars => self.config.max_retest_bars.to_string(),
            OpeningBoxRejectionField::MinimumRewardToRisk => {
                format!("{:.2}x", self.config.minimum_reward_to_risk)
            }
            OpeningBoxRejectionField::ChartTimeframe => self.chart_timeframe.label().to_string(),
        }
    }

    fn accepts_character(&self, character: char) -> bool {
        if !character.is_ascii_digit() {
            return matches!(character, '.')
                && self.selected_field.accepts_decimal()
                && self.edit_buffer.as_ref().is_some_and(|buffer| !buffer.contains('.'));
        }

        true
    }

    fn handle_cycle_or_edit(&mut self, direction: i8) -> StrategyFormAction {
        match self.selected_field {
            OpeningBoxRejectionField::ChartTimeframe => {
                self.chart_timeframe = if direction >= 0 {
                    self.chart_timeframe.next()
                } else {
                    self.chart_timeframe.previous()
                };
                self.status_message = Some("Updated chart timeframe.".to_string());
                StrategyFormAction::Redraw
            }
            _ => {
                self.edit_buffer = Some(String::new());
                self.status_message =
                    Some("Editing field. Enter applies and resets replay.".to_string());
                StrategyFormAction::Redraw
            }
        }
    }

    fn normalize_config(&mut self) {
        self.config.breakout_buffer_points = self.config.breakout_buffer_points.max(0.0);
        self.config.midpoint_tolerance_points = self.config.midpoint_tolerance_points.max(0.0);
        self.config.rejection_confirmation_buffer_points =
            self.config.rejection_confirmation_buffer_points.max(0.0);
        self.config.minimum_rejection_body_points =
            self.config.minimum_rejection_body_points.max(0.0);
        self.config.rejection_wick_buffer_points =
            self.config.rejection_wick_buffer_points.max(0.0);
        self.config.max_retest_bars = self.config.max_retest_bars.max(1);
        self.config.minimum_reward_to_risk = self.config.minimum_reward_to_risk.max(2.0);
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum MovingAverageCrossoverField {
    ShortWindow,
    LongWindow,
    StopLossPoints,
    RewardMultiple,
    ChartTimeframe,
}

impl MovingAverageCrossoverField {
    const ALL: [MovingAverageCrossoverField; 5] = [
        MovingAverageCrossoverField::ShortWindow,
        MovingAverageCrossoverField::LongWindow,
        MovingAverageCrossoverField::StopLossPoints,
        MovingAverageCrossoverField::RewardMultiple,
        MovingAverageCrossoverField::ChartTimeframe,
    ];

    fn title(self) -> &'static str {
        match self {
            Self::ShortWindow => "Short window",
            Self::LongWindow => "Long window",
            Self::StopLossPoints => "Stop loss (pts)",
            Self::RewardMultiple => "Reward multiple",
            Self::ChartTimeframe => "Chart timeframe",
        }
    }

    fn hint(self) -> &'static str {
        match self {
            Self::ShortWindow => {
                "    Candle count used for the faster moving average. Shorter windows react faster but flip more often."
            }
            Self::LongWindow => {
                "    Candle count used for the slower moving average. Keep it above the short window so the crossover remains meaningful."
            }
            Self::StopLossPoints => {
                "    Strategy-owned stop distance in points for crossover entries. Changing this preserves the current reward multiple."
            }
            Self::RewardMultiple => {
                "    Target distance expressed as a multiple of the stop. Internal take-profit points are derived automatically from stop x reward multiple."
            }
            Self::ChartTimeframe => {
                "    Aggregated chart view built from the underlying 1m replay stream."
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
        matches!(self, Self::StopLossPoints | Self::RewardMultiple)
    }
}

#[derive(Clone, Debug)]
pub(crate) struct MovingAverageCrossoverFormState {
    config: MovingAverageCrossoverConfig,
    chart_timeframe: ChartTimeframe,
    selected_field: MovingAverageCrossoverField,
    edit_buffer: Option<String>,
    status_message: Option<String>,
}

impl MovingAverageCrossoverFormState {
    fn new(config: MovingAverageCrossoverConfig, chart_timeframe: ChartTimeframe) -> Self {
        let mut state = Self {
            config,
            chart_timeframe,
            selected_field: MovingAverageCrossoverField::ShortWindow,
            edit_buffer: None,
            status_message: None,
        };
        state.normalize_windows();
        state
    }

    fn chart_timeframe(&self) -> ChartTimeframe {
        self.chart_timeframe
    }

    fn config(&self) -> MovingAverageCrossoverConfig {
        self.config
    }

    fn is_editing(&self) -> bool {
        self.edit_buffer.is_some()
    }

    fn status_message(&self) -> Option<&str> {
        self.status_message.as_deref()
    }

    fn field_views(&self) -> Vec<StrategyFieldView> {
        MovingAverageCrossoverField::ALL
            .into_iter()
            .map(|field| StrategyFieldView {
                label: field.title(),
                value: self.field_value(field),
                selected: field == self.selected_field,
                hint: field.hint(),
            })
            .collect()
    }

    fn handle_key(&mut self, key_code: KeyCode) -> StrategyFormAction {
        if self.is_editing() {
            return self.handle_edit_key(key_code);
        }

        match key_code {
            KeyCode::Up | KeyCode::Char('k') => {
                self.selected_field = self.selected_field.previous();
                StrategyFormAction::Redraw
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.selected_field = self.selected_field.next();
                StrategyFormAction::Redraw
            }
            KeyCode::Enter | KeyCode::Char('e') => self.handle_cycle_or_edit(1),
            KeyCode::Left | KeyCode::Right
                if self.selected_field == MovingAverageCrossoverField::ChartTimeframe =>
            {
                self.handle_cycle_or_edit(if matches!(key_code, KeyCode::Right) { 1 } else { -1 })
            }
            _ => StrategyFormAction::None,
        }
    }

    fn handle_edit_key(&mut self, key_code: KeyCode) -> StrategyFormAction {
        match key_code {
            KeyCode::Esc => {
                self.edit_buffer = None;
                self.status_message = Some("Canceled field edit.".to_string());
                StrategyFormAction::Redraw
            }
            KeyCode::Backspace => {
                if let Some(buffer) = &mut self.edit_buffer {
                    buffer.pop();
                }
                StrategyFormAction::Redraw
            }
            KeyCode::Enter => self.apply_edit_buffer(),
            KeyCode::Char(character) if self.accepts_character(character) => {
                if let Some(buffer) = &mut self.edit_buffer {
                    buffer.push(character);
                }
                StrategyFormAction::Redraw
            }
            _ => StrategyFormAction::None,
        }
    }

    fn apply_edit_buffer(&mut self) -> StrategyFormAction {
        let Some(buffer) = self.edit_buffer.take() else {
            return StrategyFormAction::None;
        };

        let trimmed = buffer.trim();
        if trimmed.is_empty() {
            self.status_message = Some("Field value cannot be empty.".to_string());
            return StrategyFormAction::Redraw;
        }

        let result: Result<(), String> = match self.selected_field {
            MovingAverageCrossoverField::ShortWindow => trimmed
                .parse::<usize>()
                .map(|value| {
                    self.config.short_window = value.max(1);
                })
                .map_err(|_| "invalid integer".to_string()),
            MovingAverageCrossoverField::LongWindow => trimmed
                .parse::<usize>()
                .map(|value| {
                    self.config.long_window = value.max(1);
                })
                .map_err(|_| "invalid integer".to_string()),
            MovingAverageCrossoverField::StopLossPoints => trimmed
                .parse::<f64>()
                .map(|value| {
                    set_stop_loss_preserving_reward_multiple(
                        &mut self.config.trade_management,
                        value.max(0.0),
                    );
                })
                .map_err(|_| "invalid float".to_string()),
            MovingAverageCrossoverField::RewardMultiple => trimmed
                .parse::<f64>()
                .map(|value| {
                    set_reward_multiple(&mut self.config.trade_management, value.max(0.0));
                })
                .map_err(|_| "invalid float".to_string()),
            MovingAverageCrossoverField::ChartTimeframe => Ok(()),
        };

        match result {
            Ok(()) => {
                self.normalize_windows();
                self.status_message =
                    Some("Applied strategy settings and reset replay.".to_string());
                StrategyFormAction::RebuildReplay
            }
            Err(_) => {
                self.status_message = Some("Invalid value for the selected field.".to_string());
                StrategyFormAction::Redraw
            }
        }
    }

    fn field_value(&self, field: MovingAverageCrossoverField) -> String {
        if field == self.selected_field {
            if let Some(buffer) = &self.edit_buffer {
                return buffer.clone();
            }
        }

        match field {
            MovingAverageCrossoverField::ShortWindow => self.config.short_window.to_string(),
            MovingAverageCrossoverField::LongWindow => self.config.long_window.to_string(),
            MovingAverageCrossoverField::StopLossPoints => {
                format!("{:.2}", self.config.trade_management.stop_loss_points)
            }
            MovingAverageCrossoverField::RewardMultiple => {
                format!("{:.2}x", trade_management_reward_multiple(self.config.trade_management))
            }
            MovingAverageCrossoverField::ChartTimeframe => self.chart_timeframe.label().to_string(),
        }
    }

    fn accepts_character(&self, character: char) -> bool {
        if !character.is_ascii_digit() {
            return matches!(character, '.')
                && self.selected_field.accepts_decimal()
                && self.edit_buffer.as_ref().is_some_and(|buffer| !buffer.contains('.'));
        }

        true
    }

    fn handle_cycle_or_edit(&mut self, direction: i8) -> StrategyFormAction {
        match self.selected_field {
            MovingAverageCrossoverField::ChartTimeframe => {
                self.chart_timeframe = if direction >= 0 {
                    self.chart_timeframe.next()
                } else {
                    self.chart_timeframe.previous()
                };
                self.status_message = Some("Updated chart timeframe.".to_string());
                StrategyFormAction::Redraw
            }
            _ => {
                self.edit_buffer = Some(String::new());
                self.status_message =
                    Some("Editing field. Enter applies and resets replay.".to_string());
                StrategyFormAction::Redraw
            }
        }
    }

    fn normalize_windows(&mut self) {
        self.config.short_window = self.config.short_window.max(1);
        self.config.long_window = self.config.long_window.max(self.config.short_window + 1);
    }
}

fn trade_management_reward_multiple(trade_management: TradeManagementConfig) -> f64 {
    trade_management.reward_multiple()
}

fn set_stop_loss_preserving_reward_multiple(
    trade_management: &mut TradeManagementConfig,
    stop_loss_points: f64,
) {
    trade_management.stop_loss_points = stop_loss_points.max(0.0);
}

fn set_reward_multiple(trade_management: &mut TradeManagementConfig, reward_multiple: f64) {
    trade_management.reward_multiple = reward_multiple.max(0.0);
}

fn cycle_timeframe_minutes(
    current_minutes: usize,
    direction: i8,
    max_minutes: Option<usize>,
) -> usize {
    let available = ChartTimeframe::ALL
        .into_iter()
        .filter(|timeframe| max_minutes.map(|limit| timeframe.minutes() <= limit).unwrap_or(true))
        .collect::<Vec<_>>();
    let current = available
        .iter()
        .position(|candidate| candidate.minutes() == nearest_supported_timeframe(current_minutes))
        .unwrap_or(0);
    let next = if direction >= 0 {
        (current + 1) % available.len()
    } else {
        (current + available.len() - 1) % available.len()
    };

    available[next].minutes()
}

fn nearest_supported_timeframe(minutes: usize) -> usize {
    ChartTimeframe::from_minutes(minutes).map(|timeframe| timeframe.minutes()).unwrap_or_else(
        || {
            ChartTimeframe::ALL
                .into_iter()
                .map(|timeframe| timeframe.minutes())
                .filter(|candidate| *candidate <= minutes.max(1))
                .max()
                .unwrap_or(1)
        },
    )
}

fn timeframe_label(minutes: usize) -> String {
    format!("{}m", nearest_supported_timeframe(minutes))
}

fn cycle_entry_model(current: FairValueGapEntryModel, direction: i8) -> FairValueGapEntryModel {
    let all = [
        FairValueGapEntryModel::StandardRetest,
        FairValueGapEntryModel::InverseRetest,
        FairValueGapEntryModel::PrimaryRespectSecondaryInverseContinuation,
    ];
    let current_index = all.iter().position(|candidate| *candidate == current).unwrap_or(0);
    let next_index = if direction >= 0 {
        (current_index + 1) % all.len()
    } else {
        (current_index + all.len() - 1) % all.len()
    };

    all[next_index]
}

fn parse_float(input: &str) -> Result<f64, String> {
    input.parse::<f64>().map_err(|_| "invalid float".to_string())
}

fn parse_usize(input: &str) -> Result<usize, String> {
    input.parse::<usize>().map_err(|_| "invalid integer".to_string())
}

fn parse_time(input: &str) -> Result<NaiveTime, String> {
    NaiveTime::parse_from_str(input, "%H:%M:%S").map_err(|_| "invalid time".to_string())
}

#[cfg(test)]
mod tests {
    use super::{ChartTimeframe, ReplayStrategyConfig, StrategyFormAction, StrategyFormState};
    use chrono::NaiveTime;
    use crossterm::event::KeyCode;
    use tradebot_strategy_sdk::{
        FairValueGapConfig, FairValueGapEntryModel, MovingAverageCrossoverConfig,
        OpeningBoxRejectionConfig,
    };

    #[test]
    fn applies_numeric_edits_to_fair_value_gap_strategy_config() {
        let mut form = StrategyFormState::new(
            ReplayStrategyConfig::FairValueGap(FairValueGapConfig::default()),
            ChartTimeframe::OneMinute,
        );

        form.handle_key(KeyCode::Down);
        assert_eq!(form.handle_key(KeyCode::Enter), StrategyFormAction::Redraw);
        assert_eq!(form.handle_key(KeyCode::Backspace), StrategyFormAction::Redraw);
        assert_eq!(form.handle_key(KeyCode::Char('3')), StrategyFormAction::Redraw);
        assert_eq!(form.handle_key(KeyCode::Char('.')), StrategyFormAction::Redraw);
        assert_eq!(form.handle_key(KeyCode::Char('5')), StrategyFormAction::Redraw);
        assert_eq!(form.handle_key(KeyCode::Enter), StrategyFormAction::RebuildReplay);
        assert_eq!(form.fair_value_gap_config().unwrap().min_gap_points, 3.5);
    }

    #[test]
    fn fair_value_gap_stop_edit_preserves_reward_multiple() {
        let mut form = StrategyFormState::new(
            ReplayStrategyConfig::FairValueGap(FairValueGapConfig::default()),
            ChartTimeframe::OneMinute,
        );

        for _ in 0..5 {
            form.handle_key(KeyCode::Down);
        }
        assert_eq!(form.field_views()[5].label, "Stop loss (pts)");
        assert_eq!(form.handle_key(KeyCode::Enter), StrategyFormAction::Redraw);
        assert_eq!(form.handle_key(KeyCode::Char('1')), StrategyFormAction::Redraw);
        assert_eq!(form.handle_key(KeyCode::Char('0')), StrategyFormAction::Redraw);
        assert_eq!(form.handle_key(KeyCode::Enter), StrategyFormAction::RebuildReplay);

        let config = form.fair_value_gap_config().unwrap();
        assert_eq!(config.trade_management.stop_loss_points, 10.0);
        assert_eq!(config.trade_management.reward_multiple, 1.5);
        assert_eq!(config.trade_management.take_profit_points(), 15.0);
        assert_eq!(form.field_views()[6].label, "Reward multiple");
        assert_eq!(form.field_views()[6].value, "1.50x");
    }

    #[test]
    fn fair_value_gap_reward_multiple_edit_updates_target_points() {
        let mut form = StrategyFormState::new(
            ReplayStrategyConfig::FairValueGap(FairValueGapConfig::default()),
            ChartTimeframe::OneMinute,
        );

        for _ in 0..6 {
            form.handle_key(KeyCode::Down);
        }
        assert_eq!(form.field_views()[6].label, "Reward multiple");
        assert_eq!(form.handle_key(KeyCode::Enter), StrategyFormAction::Redraw);
        assert_eq!(form.handle_key(KeyCode::Char('2')), StrategyFormAction::Redraw);
        assert_eq!(form.handle_key(KeyCode::Enter), StrategyFormAction::RebuildReplay);

        let config = form.fair_value_gap_config().unwrap();
        assert_eq!(config.trade_management.stop_loss_points, 8.0);
        assert_eq!(config.trade_management.reward_multiple, 2.0);
        assert_eq!(config.trade_management.take_profit_points(), 16.0);
    }

    #[test]
    fn cycles_chart_timeframes_without_rebuilding_strategy() {
        let mut form = StrategyFormState::new(
            ReplayStrategyConfig::FairValueGap(FairValueGapConfig::default()),
            ChartTimeframe::OneMinute,
        );

        for _ in 0..11 {
            form.handle_key(KeyCode::Down);
        }
        assert_eq!(form.field_views()[11].label, "Chart timeframe");
        assert_eq!(form.handle_key(KeyCode::Right), StrategyFormAction::Redraw);
        assert_eq!(form.chart_timeframe(), ChartTimeframe::FiveMinutes);
    }

    #[test]
    fn cycles_setup_and_confirmation_timeframes_with_validation() {
        let mut form = StrategyFormState::new(
            ReplayStrategyConfig::FairValueGap(FairValueGapConfig::default()),
            ChartTimeframe::OneMinute,
        );

        for _ in 0..7 {
            form.handle_key(KeyCode::Down);
        }
        assert_eq!(form.field_views()[7].label, "Setup timeframe");
        assert_eq!(form.handle_key(KeyCode::Right), StrategyFormAction::RebuildReplay);
        assert_eq!(form.fair_value_gap_config().unwrap().setup_timeframe_minutes, 5);

        form.handle_key(KeyCode::Down);
        assert_eq!(form.field_views()[8].label, "Confirmation timeframe");
        assert_eq!(form.handle_key(KeyCode::Left), StrategyFormAction::RebuildReplay);
        assert_eq!(form.fair_value_gap_config().unwrap().confirmation_timeframe_minutes, 5);
    }

    #[test]
    fn applies_entry_window_time_edits() {
        let mut form = StrategyFormState::new(
            ReplayStrategyConfig::FairValueGap(FairValueGapConfig::default()),
            ChartTimeframe::OneMinute,
        );

        for _ in 0..9 {
            form.handle_key(KeyCode::Down);
        }
        assert_eq!(form.field_views()[9].label, "Entry window start (ET)");
        assert_eq!(form.handle_key(KeyCode::Enter), StrategyFormAction::Redraw);
        for _ in 0..8 {
            assert_eq!(form.handle_key(KeyCode::Backspace), StrategyFormAction::Redraw);
        }
        for character in ['0', '9', ':', '3', '0', ':', '0', '0'] {
            assert_eq!(form.handle_key(KeyCode::Char(character)), StrategyFormAction::Redraw);
        }
        assert_eq!(form.handle_key(KeyCode::Enter), StrategyFormAction::RebuildReplay);
        assert_eq!(
            form.fair_value_gap_config().unwrap().entry_window_start_et,
            NaiveTime::from_hms_opt(9, 30, 0).unwrap()
        );
    }

    #[test]
    fn cycles_entry_model_and_rebuilds_replay() {
        let mut form = StrategyFormState::new(
            ReplayStrategyConfig::FairValueGap(FairValueGapConfig::default()),
            ChartTimeframe::OneMinute,
        );

        assert_eq!(form.field_views()[0].label, "Entry model");
        assert_eq!(form.handle_key(KeyCode::Right), StrategyFormAction::RebuildReplay);
        assert_eq!(
            form.fair_value_gap_config().unwrap().entry_model,
            FairValueGapEntryModel::InverseRetest
        );
        assert_eq!(form.handle_key(KeyCode::Right), StrategyFormAction::RebuildReplay);
        assert_eq!(
            form.fair_value_gap_config().unwrap().entry_model,
            FairValueGapEntryModel::PrimaryRespectSecondaryInverseContinuation
        );
        assert_eq!(form.handle_key(KeyCode::Left), StrategyFormAction::RebuildReplay);
        assert_eq!(
            form.fair_value_gap_config().unwrap().entry_model,
            FairValueGapEntryModel::InverseRetest
        );
    }

    #[test]
    fn applies_numeric_edits_to_moving_average_strategy_config() {
        let mut form = StrategyFormState::new(
            ReplayStrategyConfig::MovingAverageCrossover(MovingAverageCrossoverConfig::default()),
            ChartTimeframe::OneMinute,
        );

        assert_eq!(form.field_views()[0].label, "Short window");
        assert_eq!(form.handle_key(KeyCode::Enter), StrategyFormAction::Redraw);
        assert_eq!(form.handle_key(KeyCode::Backspace), StrategyFormAction::Redraw);
        assert_eq!(form.handle_key(KeyCode::Char('9')), StrategyFormAction::Redraw);
        assert_eq!(form.handle_key(KeyCode::Enter), StrategyFormAction::RebuildReplay);

        match form.strategy_config() {
            ReplayStrategyConfig::MovingAverageCrossover(config) => {
                assert_eq!(config.short_window, 9);
                assert_eq!(config.long_window, 10);
            }
            _ => panic!("expected crossover config"),
        }
    }

    #[test]
    fn moving_average_reward_multiple_edit_updates_target_points() {
        let mut form = StrategyFormState::new(
            ReplayStrategyConfig::MovingAverageCrossover(MovingAverageCrossoverConfig::default()),
            ChartTimeframe::OneMinute,
        );

        for _ in 0..3 {
            form.handle_key(KeyCode::Down);
        }
        assert_eq!(form.field_views()[3].label, "Reward multiple");
        assert_eq!(form.handle_key(KeyCode::Enter), StrategyFormAction::Redraw);
        assert_eq!(form.handle_key(KeyCode::Char('2')), StrategyFormAction::Redraw);
        assert_eq!(form.handle_key(KeyCode::Enter), StrategyFormAction::RebuildReplay);

        match form.strategy_config() {
            ReplayStrategyConfig::MovingAverageCrossover(config) => {
                assert_eq!(config.trade_management.stop_loss_points, 8.0);
                assert_eq!(config.trade_management.reward_multiple, 2.0);
                assert_eq!(config.trade_management.take_profit_points(), 16.0);
            }
            _ => panic!("expected crossover config"),
        }
    }

    #[test]
    fn moving_average_chart_timeframe_changes_without_rebuild() {
        let mut form = StrategyFormState::new(
            ReplayStrategyConfig::MovingAverageCrossover(MovingAverageCrossoverConfig::default()),
            ChartTimeframe::OneMinute,
        );

        for _ in 0..4 {
            form.handle_key(KeyCode::Down);
        }
        assert_eq!(form.field_views()[4].label, "Chart timeframe");
        assert_eq!(form.handle_key(KeyCode::Right), StrategyFormAction::Redraw);
        assert_eq!(form.chart_timeframe(), ChartTimeframe::FiveMinutes);
    }

    #[test]
    fn applies_numeric_edits_to_opening_box_strategy_config() {
        let mut form = StrategyFormState::new(
            ReplayStrategyConfig::OpeningBoxRejection(OpeningBoxRejectionConfig::default()),
            ChartTimeframe::OneMinute,
        );

        assert_eq!(form.field_views()[0].label, "Breakout buffer (pts)");
        assert_eq!(form.handle_key(KeyCode::Enter), StrategyFormAction::Redraw);
        assert_eq!(form.handle_key(KeyCode::Backspace), StrategyFormAction::Redraw);
        assert_eq!(form.handle_key(KeyCode::Char('0')), StrategyFormAction::Redraw);
        assert_eq!(form.handle_key(KeyCode::Char('.')), StrategyFormAction::Redraw);
        assert_eq!(form.handle_key(KeyCode::Char('5')), StrategyFormAction::Redraw);
        assert_eq!(form.handle_key(KeyCode::Enter), StrategyFormAction::RebuildReplay);

        match form.strategy_config() {
            ReplayStrategyConfig::OpeningBoxRejection(config) => {
                assert_eq!(config.breakout_buffer_points, 0.5);
            }
            _ => panic!("expected opening box config"),
        }
    }

    #[test]
    fn opening_box_chart_timeframe_changes_without_rebuild() {
        let mut form = StrategyFormState::new(
            ReplayStrategyConfig::OpeningBoxRejection(OpeningBoxRejectionConfig::default()),
            ChartTimeframe::OneMinute,
        );

        for _ in 0..7 {
            form.handle_key(KeyCode::Down);
        }
        assert_eq!(form.field_views()[7].label, "Chart timeframe");
        assert_eq!(form.handle_key(KeyCode::Right), StrategyFormAction::Redraw);
        assert_eq!(form.chart_timeframe(), ChartTimeframe::FiveMinutes);
    }
}
