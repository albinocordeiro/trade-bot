use anyhow::Result;
use crossterm::event::KeyCode;
use tradebot_storage::{StoredPaperTradingSession, StoredPaperTradingSessionEvent};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PaperTradingAction {
    None,
    Redraw,
    RefreshRequested,
    StartSelected(i64),
    StopSelected(i64),
}

#[derive(Clone, Debug)]
pub(crate) struct PaperTradingState {
    sessions: Vec<StoredPaperTradingSession>,
    session_events: Vec<StoredPaperTradingSessionEvent>,
    selected_index: usize,
    status_message: Option<String>,
}

impl PaperTradingState {
    pub(crate) fn new(sessions: Vec<StoredPaperTradingSession>) -> Self {
        Self { sessions, session_events: Vec::new(), selected_index: 0, status_message: None }
    }

    pub(crate) fn sessions(&self) -> &[StoredPaperTradingSession] {
        &self.sessions
    }

    pub(crate) fn selected_index(&self) -> usize {
        self.selected_index
    }

    pub(crate) fn selected_session(&self) -> Option<&StoredPaperTradingSession> {
        self.sessions.get(self.selected_index)
    }

    pub(crate) fn selected_session_events(&self) -> &[StoredPaperTradingSessionEvent] {
        &self.session_events
    }

    pub(crate) fn status_message(&self) -> Option<&str> {
        self.status_message.as_deref()
    }

    pub(crate) fn set_status(&mut self, status_message: impl Into<String>) {
        self.status_message = Some(status_message.into());
    }

    pub(crate) fn refresh(
        &mut self,
        load_sessions: impl Fn() -> Result<Vec<StoredPaperTradingSession>>,
        load_events: impl Fn(i64) -> Result<Vec<StoredPaperTradingSessionEvent>>,
    ) {
        match load_sessions() {
            Ok(sessions) => {
                self.sessions = sessions;
                if self.selected_index >= self.sessions.len() {
                    self.selected_index = self.sessions.len().saturating_sub(1);
                }
                self.refresh_selected_session_events(load_events);
            }
            Err(error) => {
                self.status_message = Some(format!("Could not refresh paper sessions: {error}"));
            }
        }
    }

    pub(crate) fn refresh_selected_session_events(
        &mut self,
        load_events: impl Fn(i64) -> Result<Vec<StoredPaperTradingSessionEvent>>,
    ) {
        let Some(session_id) = self.selected_session().map(|session| session.id) else {
            self.session_events.clear();
            self.status_message = None;
            return;
        };

        match load_events(session_id) {
            Ok(events) => {
                self.session_events = events;
                self.status_message = None;
            }
            Err(error) => {
                self.session_events.clear();
                self.status_message =
                    Some(format!("Could not load paper session {session_id} events: {error}"));
            }
        }
    }

    pub(crate) fn handle_key(&mut self, key_code: KeyCode) -> PaperTradingAction {
        match key_code {
            KeyCode::Down | KeyCode::Char('j') => {
                let max_index = self.sessions.len().saturating_sub(1);
                self.selected_index = (self.selected_index + 1).min(max_index);
                PaperTradingAction::Redraw
            }
            KeyCode::Up | KeyCode::Char('k') => {
                self.selected_index = self.selected_index.saturating_sub(1);
                PaperTradingAction::Redraw
            }
            KeyCode::Char('r') => PaperTradingAction::RefreshRequested,
            KeyCode::Char('s') => self
                .selected_session()
                .map(|session| PaperTradingAction::StartSelected(session.id))
                .unwrap_or(PaperTradingAction::None),
            KeyCode::Char('x') => self
                .selected_session()
                .map(|session| PaperTradingAction::StopSelected(session.id))
                .unwrap_or(PaperTradingAction::None),
            _ => PaperTradingAction::None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{PaperTradingAction, PaperTradingState};
    use crossterm::event::KeyCode;
    use tradebot_domain::{
        PaperTradingEventLevel, PaperTradingProvider, PaperTradingSessionStatus, TradingEnvironment,
    };
    use tradebot_storage::{StoredPaperTradingSession, StoredPaperTradingSessionEvent};

    fn session(id: i64, status: PaperTradingSessionStatus) -> StoredPaperTradingSession {
        StoredPaperTradingSession {
            id,
            created_at: "2026-03-29T00:00:00Z".to_string(),
            updated_at: "2026-03-29T00:00:00Z".to_string(),
            status,
            provider: PaperTradingProvider::TopstepX,
            environment: TradingEnvironment::Evaluation,
            market_data_source: "preferred".to_string(),
            strategy_name: "moving_average_crossover".to_string(),
            strategy_signature: format!("signature-{id}"),
            strategy_config_json: "{}".to_string(),
            simulation_settings_json: "{}".to_string(),
            optimization_mode: "Execution-aware".to_string(),
            optimization_objective: "Highest validation net PnL".to_string(),
            root: "MNQ".to_string(),
            timeframe: "1m".to_string(),
            selected_recorded_at: "2026-03-29T00:00:00Z".to_string(),
            selected_test_start_at: "2026-01-01T14:00:00Z".to_string(),
            selected_test_end_at: "2026-01-01T15:00:00Z".to_string(),
            started_at: None,
            stopped_at: None,
            latest_error: None,
        }
    }

    fn event(session_id: i64, message: &str) -> StoredPaperTradingSessionEvent {
        StoredPaperTradingSessionEvent {
            session_id,
            recorded_at: "2026-03-29T00:00:00Z".to_string(),
            level: PaperTradingEventLevel::Info,
            message: message.to_string(),
        }
    }

    #[test]
    fn navigates_and_returns_start_and_stop_actions() {
        let mut state = PaperTradingState::new(vec![
            session(1, PaperTradingSessionStatus::Configured),
            session(2, PaperTradingSessionStatus::Running),
        ]);

        assert_eq!(state.handle_key(KeyCode::Char('s')), PaperTradingAction::StartSelected(1));
        assert_eq!(state.handle_key(KeyCode::Down), PaperTradingAction::Redraw);
        assert_eq!(state.selected_index(), 1);
        assert_eq!(state.handle_key(KeyCode::Char('x')), PaperTradingAction::StopSelected(2));
    }

    #[test]
    fn refresh_loads_selected_session_events() {
        let mut state =
            PaperTradingState::new(vec![session(1, PaperTradingSessionStatus::Configured)]);

        state.refresh(
            || Ok(vec![session(1, PaperTradingSessionStatus::Running)]),
            |session_id| Ok(vec![event(session_id, "runtime bootstrapped")]),
        );

        assert_eq!(state.selected_session_events().len(), 1);
        assert_eq!(state.selected_session_events()[0].message, "runtime bootstrapped");
        assert!(state.status_message().is_none());
    }
}
