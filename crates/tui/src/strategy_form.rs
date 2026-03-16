use chrono::NaiveTime;
use crossterm::event::KeyCode;
use tradebot_domain::Timeframe;
use tradebot_strategy_sdk::{FairValueGapConfig, FairValueGapEntryModel};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum StrategyField {
    EntryModel,
    MinGapPoints,
    MinDisplacementPoints,
    MaxGapAgeBars,
    EntryLevelRatio,
    SetupTimeframe,
    ConfirmationTimeframe,
    EntryWindowStartEt,
    EntryWindowEndEt,
    ChartTimeframe,
}

impl StrategyField {
    const ALL: [StrategyField; 10] = [
        StrategyField::EntryModel,
        StrategyField::MinGapPoints,
        StrategyField::MinDisplacementPoints,
        StrategyField::MaxGapAgeBars,
        StrategyField::EntryLevelRatio,
        StrategyField::SetupTimeframe,
        StrategyField::ConfirmationTimeframe,
        StrategyField::EntryWindowStartEt,
        StrategyField::EntryWindowEndEt,
        StrategyField::ChartTimeframe,
    ];

    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::EntryModel => "Entry model",
            Self::MinGapPoints => "Min gap points",
            Self::MinDisplacementPoints => "Min displacement",
            Self::MaxGapAgeBars => "Max gap age (bars)",
            Self::EntryLevelRatio => "Entry level ratio",
            Self::SetupTimeframe => "Setup timeframe",
            Self::ConfirmationTimeframe => "Confirmation timeframe",
            Self::EntryWindowStartEt => "Entry window start (ET)",
            Self::EntryWindowEndEt => "Entry window end (ET)",
            Self::ChartTimeframe => "Chart timeframe",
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

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct StrategyFieldView {
    pub(crate) field: StrategyField,
    pub(crate) value: String,
    pub(crate) selected: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum StrategyFormAction {
    None,
    RebuildReplay,
    Redraw,
}

#[derive(Clone, Debug)]
pub(crate) struct StrategyFormState {
    config: FairValueGapConfig,
    chart_timeframe: ChartTimeframe,
    selected_field: StrategyField,
    edit_buffer: Option<String>,
    status_message: Option<String>,
}

impl StrategyFormState {
    pub(crate) fn new(config: FairValueGapConfig, chart_timeframe: ChartTimeframe) -> Self {
        let mut state = Self {
            config,
            chart_timeframe,
            selected_field: StrategyField::EntryModel,
            edit_buffer: None,
            status_message: None,
        };
        state.normalize_strategy_timeframes();
        state
    }

    pub(crate) fn chart_timeframe(&self) -> ChartTimeframe {
        self.chart_timeframe
    }

    pub(crate) fn config(&self) -> FairValueGapConfig {
        self.config
    }

    pub(crate) fn replace_config(&mut self, config: FairValueGapConfig) {
        self.config = config;
        self.normalize_strategy_timeframes();
        self.edit_buffer = None;
        self.status_message =
            Some("Loaded optimized parameters into the strategy form.".to_string());
    }

    pub(crate) fn is_editing(&self) -> bool {
        self.edit_buffer.is_some()
    }

    pub(crate) fn status_message(&self) -> Option<&str> {
        self.status_message.as_deref()
    }

    pub(crate) fn field_views(&self) -> Vec<StrategyFieldView> {
        StrategyField::ALL
            .into_iter()
            .map(|field| StrategyFieldView {
                field,
                value: self.field_value(field),
                selected: field == self.selected_field,
            })
            .collect()
    }

    pub(crate) fn handle_key(&mut self, key_code: KeyCode) -> StrategyFormAction {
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
                    StrategyField::EntryModel
                        | StrategyField::SetupTimeframe
                        | StrategyField::ConfirmationTimeframe
                        | StrategyField::EntryWindowStartEt
                        | StrategyField::EntryWindowEndEt
                        | StrategyField::ChartTimeframe
                ) =>
            {
                self.handle_cycle_or_edit(-1)
            }
            KeyCode::Right
                if matches!(
                    self.selected_field,
                    StrategyField::EntryModel
                        | StrategyField::SetupTimeframe
                        | StrategyField::ConfirmationTimeframe
                        | StrategyField::EntryWindowStartEt
                        | StrategyField::EntryWindowEndEt
                        | StrategyField::ChartTimeframe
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
            StrategyField::EntryModel => Ok(()),
            StrategyField::MinGapPoints => trimmed
                .parse::<f64>()
                .map(|value| {
                    self.config.min_gap_points = value.max(0.0);
                })
                .map_err(|_| "invalid float".to_string()),
            StrategyField::MinDisplacementPoints => trimmed
                .parse::<f64>()
                .map(|value| {
                    self.config.min_displacement_points = value.max(0.0);
                })
                .map_err(|_| "invalid float".to_string()),
            StrategyField::MaxGapAgeBars => trimmed
                .parse::<usize>()
                .map(|value| {
                    self.config.max_gap_age_bars = value.max(1);
                })
                .map_err(|_| "invalid integer".to_string()),
            StrategyField::EntryLevelRatio => trimmed
                .parse::<f64>()
                .map(|value| {
                    self.config.entry_level_ratio = value.clamp(0.0, 1.0);
                })
                .map_err(|_| "invalid float".to_string()),
            StrategyField::EntryWindowStartEt => parse_time(trimmed).map(|value| {
                self.config.entry_window_start_et = value;
            }),
            StrategyField::EntryWindowEndEt => parse_time(trimmed).map(|value| {
                self.config.entry_window_end_et = value;
            }),
            StrategyField::SetupTimeframe
            | StrategyField::ConfirmationTimeframe
            | StrategyField::ChartTimeframe => Ok(()),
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

    fn field_value(&self, field: StrategyField) -> String {
        if field == self.selected_field {
            if let Some(buffer) = &self.edit_buffer {
                return buffer.clone();
            }
        }

        match field {
            StrategyField::EntryModel => self.config.entry_model.label().to_string(),
            StrategyField::MinGapPoints => format!("{:.2}", self.config.min_gap_points),
            StrategyField::MinDisplacementPoints => {
                format!("{:.2}", self.config.min_displacement_points)
            }
            StrategyField::MaxGapAgeBars => self.config.max_gap_age_bars.to_string(),
            StrategyField::EntryLevelRatio => format!("{:.2}", self.config.entry_level_ratio),
            StrategyField::SetupTimeframe => timeframe_label(self.config.setup_timeframe_minutes),
            StrategyField::ConfirmationTimeframe => {
                timeframe_label(self.config.confirmation_timeframe_minutes)
            }
            StrategyField::EntryWindowStartEt => {
                self.config.entry_window_start_et.format("%H:%M:%S").to_string()
            }
            StrategyField::EntryWindowEndEt => {
                self.config.entry_window_end_et.format("%H:%M:%S").to_string()
            }
            StrategyField::ChartTimeframe => self.chart_timeframe.label().to_string(),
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
                        StrategyField::EntryWindowStartEt | StrategyField::EntryWindowEndEt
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
            StrategyField::EntryModel => {
                self.config.entry_model = cycle_entry_model(self.config.entry_model, direction);
                self.status_message = Some("Updated the FVG entry model.".to_string());
                StrategyFormAction::RebuildReplay
            }
            StrategyField::SetupTimeframe => {
                self.config.setup_timeframe_minutes =
                    cycle_timeframe_minutes(self.config.setup_timeframe_minutes, direction, None);
                self.normalize_strategy_timeframes();
                self.status_message =
                    Some("Updated the higher timeframe used to detect FVG setups.".to_string());
                StrategyFormAction::RebuildReplay
            }
            StrategyField::ConfirmationTimeframe => {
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
            StrategyField::EntryWindowStartEt | StrategyField::EntryWindowEndEt => {
                self.edit_buffer = Some(self.field_value(self.selected_field));
                self.status_message =
                    Some("Editing field. Enter applies and resets replay.".to_string());
                StrategyFormAction::Redraw
            }
            StrategyField::ChartTimeframe => {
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

fn parse_time(input: &str) -> Result<NaiveTime, String> {
    NaiveTime::parse_from_str(input, "%H:%M:%S").map_err(|_| "invalid time".to_string())
}

#[cfg(test)]
mod tests {
    use super::{ChartTimeframe, StrategyField, StrategyFormAction, StrategyFormState};
    use chrono::NaiveTime;
    use crossterm::event::KeyCode;
    use tradebot_strategy_sdk::{FairValueGapConfig, FairValueGapEntryModel};

    #[test]
    fn applies_numeric_edits_to_strategy_config() {
        let mut form =
            StrategyFormState::new(FairValueGapConfig::default(), ChartTimeframe::OneMinute);

        form.handle_key(KeyCode::Down);
        assert_eq!(form.handle_key(KeyCode::Enter), StrategyFormAction::Redraw);
        assert_eq!(form.handle_key(KeyCode::Backspace), StrategyFormAction::Redraw);
        assert_eq!(form.handle_key(KeyCode::Char('3')), StrategyFormAction::Redraw);
        assert_eq!(form.handle_key(KeyCode::Char('.')), StrategyFormAction::Redraw);
        assert_eq!(form.handle_key(KeyCode::Char('5')), StrategyFormAction::Redraw);
        assert_eq!(form.handle_key(KeyCode::Enter), StrategyFormAction::RebuildReplay);
        assert_eq!(form.config().min_gap_points, 3.5);
    }

    #[test]
    fn cycles_chart_timeframes_without_rebuilding_strategy() {
        let mut form =
            StrategyFormState::new(FairValueGapConfig::default(), ChartTimeframe::OneMinute);

        for _ in 0..5 {
            form.handle_key(KeyCode::Down);
        }
        for _ in 0..4 {
            form.handle_key(KeyCode::Down);
        }
        assert_eq!(form.field_views()[9].field, StrategyField::ChartTimeframe);
        assert_eq!(form.handle_key(KeyCode::Right), StrategyFormAction::Redraw);
        assert_eq!(form.chart_timeframe(), ChartTimeframe::FiveMinutes);
    }

    #[test]
    fn cycles_setup_and_confirmation_timeframes_with_validation() {
        let mut form =
            StrategyFormState::new(FairValueGapConfig::default(), ChartTimeframe::OneMinute);

        for _ in 0..5 {
            form.handle_key(KeyCode::Down);
        }
        assert_eq!(form.field_views()[5].field, StrategyField::SetupTimeframe);
        assert_eq!(form.handle_key(KeyCode::Right), StrategyFormAction::RebuildReplay);
        assert_eq!(form.config().setup_timeframe_minutes, 5);

        form.handle_key(KeyCode::Down);
        assert_eq!(form.field_views()[6].field, StrategyField::ConfirmationTimeframe);
        assert_eq!(form.handle_key(KeyCode::Left), StrategyFormAction::RebuildReplay);
        assert_eq!(form.config().confirmation_timeframe_minutes, 5);
    }

    #[test]
    fn applies_entry_window_time_edits() {
        let mut form =
            StrategyFormState::new(FairValueGapConfig::default(), ChartTimeframe::OneMinute);

        for _ in 0..7 {
            form.handle_key(KeyCode::Down);
        }
        assert_eq!(form.field_views()[7].field, StrategyField::EntryWindowStartEt);
        assert_eq!(form.handle_key(KeyCode::Enter), StrategyFormAction::Redraw);
        for _ in 0..8 {
            assert_eq!(form.handle_key(KeyCode::Backspace), StrategyFormAction::Redraw);
        }
        for character in ['0', '9', ':', '3', '0', ':', '0', '0'] {
            assert_eq!(form.handle_key(KeyCode::Char(character)), StrategyFormAction::Redraw);
        }
        assert_eq!(form.handle_key(KeyCode::Enter), StrategyFormAction::RebuildReplay);
        assert_eq!(form.config().entry_window_start_et, NaiveTime::from_hms_opt(9, 30, 0).unwrap());
    }

    #[test]
    fn cycles_entry_model_and_rebuilds_replay() {
        let mut form =
            StrategyFormState::new(FairValueGapConfig::default(), ChartTimeframe::OneMinute);

        assert_eq!(form.field_views()[0].field, StrategyField::EntryModel);
        assert_eq!(form.handle_key(KeyCode::Right), StrategyFormAction::RebuildReplay);
        assert_eq!(form.config().entry_model, FairValueGapEntryModel::InverseRetest);
        assert_eq!(form.handle_key(KeyCode::Right), StrategyFormAction::RebuildReplay);
        assert_eq!(
            form.config().entry_model,
            FairValueGapEntryModel::PrimaryRespectSecondaryInverseContinuation
        );
        assert_eq!(form.handle_key(KeyCode::Left), StrategyFormAction::RebuildReplay);
        assert_eq!(form.config().entry_model, FairValueGapEntryModel::InverseRetest);
    }
}
