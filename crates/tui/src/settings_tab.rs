use chrono::NaiveTime;
use crossterm::event::KeyCode;
use tradebot_domain::{ReplayExecutionMode, SimulationSettings};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum SettingsField {
    ExecutionMode,
    InitialBalance,
    OrderSize,
    StopLossPoints,
    TakeProfitPoints,
    SlippagePoints,
    CommissionPerContract,
    MaxContracts,
    DailyLossLimit,
    FlattenDeadlineUtc,
    RequireDeliveryChannel,
    ApplyButton,
}

impl SettingsField {
    const ALL: [SettingsField; 12] = [
        SettingsField::ExecutionMode,
        SettingsField::InitialBalance,
        SettingsField::OrderSize,
        SettingsField::StopLossPoints,
        SettingsField::TakeProfitPoints,
        SettingsField::SlippagePoints,
        SettingsField::CommissionPerContract,
        SettingsField::MaxContracts,
        SettingsField::DailyLossLimit,
        SettingsField::FlattenDeadlineUtc,
        SettingsField::RequireDeliveryChannel,
        SettingsField::ApplyButton,
    ];

    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::ExecutionMode => "Execution mode",
            Self::InitialBalance => "Initial balance",
            Self::OrderSize => "Order size (contracts)",
            Self::StopLossPoints => "Fallback stop (points)",
            Self::TakeProfitPoints => "Fallback target (points)",
            Self::SlippagePoints => "Slippage (points/fill)",
            Self::CommissionPerContract => "Commission (per contract/fill)",
            Self::MaxContracts => "Max contracts",
            Self::DailyLossLimit => "Daily loss limit",
            Self::FlattenDeadlineUtc => "Flatten deadline (UTC)",
            Self::RequireDeliveryChannel => "Require delivery route",
            Self::ApplyButton => "Apply replay settings",
        }
    }

    fn next(self) -> Self {
        let index = Self::ALL.iter().position(|field| *field == self).unwrap_or(0);
        Self::ALL[(index + 1) % Self::ALL.len()]
    }

    fn previous(self) -> Self {
        let index = Self::ALL.iter().position(|field| *field == self).unwrap_or(0);
        Self::ALL[(index + Self::ALL.len() - 1) % Self::ALL.len()]
    }

    fn is_toggle(self) -> bool {
        matches!(self, Self::ExecutionMode | Self::RequireDeliveryChannel)
    }

    fn accepts_decimal(self) -> bool {
        matches!(
            self,
            Self::InitialBalance
                | Self::StopLossPoints
                | Self::TakeProfitPoints
                | Self::SlippagePoints
                | Self::CommissionPerContract
                | Self::DailyLossLimit
        )
    }

    fn accepts_colon(self) -> bool {
        self == Self::FlattenDeadlineUtc
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SettingsFieldView {
    pub(crate) field: SettingsField,
    pub(crate) value: String,
    pub(crate) selected: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum SettingsTabAction {
    None,
    Redraw,
    RebuildReplay(SimulationSettings),
}

#[derive(Clone, Debug)]
pub(crate) struct SettingsTabState {
    settings: SimulationSettings,
    selected_field: SettingsField,
    edit_buffer: Option<String>,
    status_message: Option<String>,
}

impl SettingsTabState {
    pub(crate) fn new(settings: SimulationSettings) -> Self {
        Self {
            settings,
            selected_field: SettingsField::ExecutionMode,
            edit_buffer: None,
            status_message: None,
        }
    }

    pub(crate) fn settings(&self) -> SimulationSettings {
        self.settings
    }

    pub(crate) fn is_editing(&self) -> bool {
        self.edit_buffer.is_some()
    }

    pub(crate) fn status_message(&self) -> Option<&str> {
        self.status_message.as_deref()
    }

    pub(crate) fn field_views(&self) -> Vec<SettingsFieldView> {
        SettingsField::ALL
            .into_iter()
            .map(|field| SettingsFieldView {
                field,
                value: self.field_value(field),
                selected: field == self.selected_field,
            })
            .collect()
    }

    pub(crate) fn handle_key(&mut self, key_code: KeyCode) -> SettingsTabAction {
        if self.is_editing() {
            return self.handle_edit_key(key_code);
        }

        match key_code {
            KeyCode::Up | KeyCode::Char('k') => {
                self.selected_field = self.selected_field.previous();
                SettingsTabAction::Redraw
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.selected_field = self.selected_field.next();
                SettingsTabAction::Redraw
            }
            KeyCode::Left if self.selected_field == SettingsField::ExecutionMode => {
                self.settings.execution_mode =
                    previous_execution_mode(self.settings.execution_mode);
                self.status_message = Some("Changed replay execution mode.".to_string());
                SettingsTabAction::Redraw
            }
            KeyCode::Right if self.selected_field == SettingsField::ExecutionMode => {
                self.settings.execution_mode = next_execution_mode(self.settings.execution_mode);
                self.status_message = Some("Changed replay execution mode.".to_string());
                SettingsTabAction::Redraw
            }
            KeyCode::Left | KeyCode::Right
                if self.selected_field == SettingsField::RequireDeliveryChannel =>
            {
                self.settings.require_delivery_channel = !self.settings.require_delivery_channel;
                self.status_message = Some("Changed delivery-route requirement.".to_string());
                SettingsTabAction::Redraw
            }
            KeyCode::Enter | KeyCode::Char('e') => match self.selected_field {
                SettingsField::ExecutionMode => {
                    self.settings.execution_mode =
                        next_execution_mode(self.settings.execution_mode);
                    self.status_message = Some("Changed replay execution mode.".to_string());
                    SettingsTabAction::Redraw
                }
                SettingsField::RequireDeliveryChannel => {
                    self.settings.require_delivery_channel =
                        !self.settings.require_delivery_channel;
                    self.status_message = Some("Changed delivery-route requirement.".to_string());
                    SettingsTabAction::Redraw
                }
                SettingsField::ApplyButton => {
                    self.status_message =
                        Some("Applied replay settings and reset replay.".to_string());
                    SettingsTabAction::RebuildReplay(self.settings)
                }
                _ => {
                    self.edit_buffer = Some(String::new());
                    self.status_message =
                        Some("Editing setting. Enter applies the typed value.".to_string());
                    SettingsTabAction::Redraw
                }
            },
            _ => SettingsTabAction::None,
        }
    }

    fn handle_edit_key(&mut self, key_code: KeyCode) -> SettingsTabAction {
        match key_code {
            KeyCode::Esc => {
                self.edit_buffer = None;
                self.status_message = Some("Canceled edit.".to_string());
                SettingsTabAction::Redraw
            }
            KeyCode::Backspace => {
                if let Some(buffer) = &mut self.edit_buffer {
                    buffer.pop();
                }
                SettingsTabAction::Redraw
            }
            KeyCode::Enter => self.apply_edit_buffer(),
            KeyCode::Char(character) if self.accepts_character(character) => {
                if let Some(buffer) = &mut self.edit_buffer {
                    buffer.push(character);
                }
                SettingsTabAction::Redraw
            }
            _ => SettingsTabAction::None,
        }
    }

    fn apply_edit_buffer(&mut self) -> SettingsTabAction {
        let Some(buffer) = self.edit_buffer.take() else {
            return SettingsTabAction::None;
        };
        let trimmed = buffer.trim();
        if trimmed.is_empty() {
            self.status_message = Some("Field value cannot be empty.".to_string());
            return SettingsTabAction::Redraw;
        }

        let result: Result<(), String> = match self.selected_field {
            SettingsField::InitialBalance => parse_float(trimmed).map(|value| {
                self.settings.initial_balance = value.max(0.0);
            }),
            SettingsField::OrderSize => parse_i32(trimmed).map(|value| {
                self.settings.order_size = value.max(1);
            }),
            SettingsField::StopLossPoints => parse_float(trimmed).map(|value| {
                self.settings.stop_loss_points = value.max(0.0);
            }),
            SettingsField::TakeProfitPoints => parse_float(trimmed).map(|value| {
                self.settings.take_profit_points = value.max(0.0);
            }),
            SettingsField::SlippagePoints => parse_float(trimmed).map(|value| {
                self.settings.slippage_points = value.max(0.0);
            }),
            SettingsField::CommissionPerContract => parse_float(trimmed).map(|value| {
                self.settings.commission_per_contract = value.max(0.0);
            }),
            SettingsField::MaxContracts => parse_i32(trimmed).map(|value| {
                self.settings.max_contracts = value.max(1);
            }),
            SettingsField::DailyLossLimit => parse_float(trimmed).map(|value| {
                self.settings.daily_loss_limit = value.max(0.0);
            }),
            SettingsField::FlattenDeadlineUtc => parse_time(trimmed).map(|value| {
                self.settings.flatten_deadline_utc = value;
            }),
            SettingsField::ExecutionMode
            | SettingsField::RequireDeliveryChannel
            | SettingsField::ApplyButton => Ok(()),
        };

        match result {
            Ok(()) => {
                self.status_message = Some("Updated replay setting.".to_string());
                SettingsTabAction::Redraw
            }
            Err(_) => {
                self.status_message = Some("Invalid value for the selected setting.".to_string());
                SettingsTabAction::Redraw
            }
        }
    }

    fn field_value(&self, field: SettingsField) -> String {
        if field == self.selected_field {
            if let Some(buffer) = &self.edit_buffer {
                return buffer.clone();
            }
        }

        match field {
            SettingsField::ExecutionMode => {
                execution_mode_label(self.settings.execution_mode).to_string()
            }
            SettingsField::InitialBalance => format!("{:.2}", self.settings.initial_balance),
            SettingsField::OrderSize => self.settings.order_size.to_string(),
            SettingsField::StopLossPoints => format!("{:.2}", self.settings.stop_loss_points),
            SettingsField::TakeProfitPoints => format!("{:.2}", self.settings.take_profit_points),
            SettingsField::SlippagePoints => format!("{:.2}", self.settings.slippage_points),
            SettingsField::CommissionPerContract => {
                format!("{:.2}", self.settings.commission_per_contract)
            }
            SettingsField::MaxContracts => self.settings.max_contracts.to_string(),
            SettingsField::DailyLossLimit => format!("{:.2}", self.settings.daily_loss_limit),
            SettingsField::FlattenDeadlineUtc => {
                self.settings.flatten_deadline_utc.format("%H:%M:%S").to_string()
            }
            SettingsField::RequireDeliveryChannel => {
                bool_label(self.settings.require_delivery_channel).to_string()
            }
            SettingsField::ApplyButton => "[ Apply ]".to_string(),
        }
    }

    fn accepts_character(&self, character: char) -> bool {
        if self.selected_field.is_toggle() || self.selected_field == SettingsField::ApplyButton {
            return false;
        }

        if character.is_ascii_digit() {
            return true;
        }

        if character == '.'
            && self.selected_field.accepts_decimal()
            && self.edit_buffer.as_ref().is_some_and(|buffer| !buffer.contains('.'))
        {
            return true;
        }

        if character == ':'
            && self.selected_field.accepts_colon()
            && self.edit_buffer.as_ref().is_some_and(|buffer| buffer.matches(':').count() < 2)
        {
            return true;
        }

        false
    }
}

fn next_execution_mode(mode: ReplayExecutionMode) -> ReplayExecutionMode {
    match mode {
        ReplayExecutionMode::VisualStrategyOnly => ReplayExecutionMode::FullExecutionConstraints,
        ReplayExecutionMode::FullExecutionConstraints => ReplayExecutionMode::VisualStrategyOnly,
    }
}

fn previous_execution_mode(mode: ReplayExecutionMode) -> ReplayExecutionMode {
    next_execution_mode(mode)
}

fn execution_mode_label(mode: ReplayExecutionMode) -> &'static str {
    match mode {
        ReplayExecutionMode::VisualStrategyOnly => "Visual strategy only",
        ReplayExecutionMode::FullExecutionConstraints => "Full execution constraints",
    }
}

fn bool_label(value: bool) -> &'static str {
    if value { "On" } else { "Off" }
}

fn parse_float(input: &str) -> Result<f64, String> {
    input.parse::<f64>().map_err(|_| "invalid float".to_string())
}

fn parse_i32(input: &str) -> Result<i32, String> {
    input.parse::<i32>().map_err(|_| "invalid integer".to_string())
}

fn parse_time(input: &str) -> Result<NaiveTime, String> {
    NaiveTime::parse_from_str(input, "%H:%M:%S").map_err(|_| "invalid time".to_string())
}

#[cfg(test)]
mod tests {
    use super::{SettingsField, SettingsTabAction, SettingsTabState};
    use crossterm::event::KeyCode;
    use tradebot_domain::{ReplayExecutionMode, SimulationSettings};

    #[test]
    fn apply_button_returns_updated_settings() {
        let mut state = SettingsTabState::new(SimulationSettings::default());

        for _ in 0..11 {
            state.handle_key(KeyCode::Down);
        }
        assert_eq!(state.field_views()[11].field, SettingsField::ApplyButton);

        match state.handle_key(KeyCode::Enter) {
            SettingsTabAction::RebuildReplay(settings) => {
                assert_eq!(settings.order_size, 1);
                assert_eq!(settings.max_contracts, 1);
            }
            other => panic!("unexpected action: {other:?}"),
        }
    }

    #[test]
    fn execution_mode_cycles_without_entering_edit_mode() {
        let mut state = SettingsTabState::new(SimulationSettings::default());

        assert_eq!(state.settings().execution_mode, ReplayExecutionMode::FullExecutionConstraints);
        assert_eq!(state.handle_key(KeyCode::Enter), SettingsTabAction::Redraw);
        assert_eq!(state.settings().execution_mode, ReplayExecutionMode::VisualStrategyOnly);
    }

    #[test]
    fn empty_values_are_rejected() {
        let mut state = SettingsTabState::new(SimulationSettings::default());

        state.handle_key(KeyCode::Down);
        state.handle_key(KeyCode::Enter);

        assert_eq!(state.handle_key(KeyCode::Enter), SettingsTabAction::Redraw);
        assert_eq!(state.settings().initial_balance, 10_000.0);
        assert!(state.status_message().unwrap_or_default().contains("cannot be empty"));
    }
}
