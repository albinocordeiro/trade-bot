use anyhow::Result;
use chrono::{DateTime, Utc};
use crossterm::event::KeyCode;
use tradebot_domain::Bar;
use tradebot_storage::{StoredPaperTradingSession, StoredPaperTradingSessionEvent};

#[derive(Clone, Debug, PartialEq)]
pub struct PaperTradingAccountSummary {
    pub connected: bool,
    pub account_id: Option<String>,
    pub cash_balance: Option<f64>,
    pub net_liquidation_value: Option<f64>,
    pub position_label: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PaperTradingGatewayStatusKind {
    Ready,
    LoginRequired,
    Unreachable,
    UnknownContext,
    Mismatch,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PaperTradingGatewaySummary {
    pub kind: PaperTradingGatewayStatusKind,
    pub status_label: String,
    pub detail: String,
    pub next_step: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PaperTradingAction {
    None,
    Redraw,
    SelectionChanged(i64),
    RefreshRequested,
    GatewayStartSelected(i64),
    GatewayLoginSelected(i64),
    StartSelected(i64),
    RunSelected(i64),
    StopSelected(i64),
}

#[derive(Clone, Debug)]
pub(crate) struct PaperTradingState {
    sessions: Vec<StoredPaperTradingSession>,
    session_events: Vec<StoredPaperTradingSessionEvent>,
    recent_bars: Vec<Bar>,
    account_snapshot: Option<PaperTradingAccountSummary>,
    gateway_summary: Option<PaperTradingGatewaySummary>,
    active_runtime_session_id: Option<i64>,
    active_runtime_pid: Option<u32>,
    last_refresh_at: Option<DateTime<Utc>>,
    selected_index: usize,
    status_message: Option<String>,
}

impl PaperTradingState {
    pub(crate) fn new(sessions: Vec<StoredPaperTradingSession>) -> Self {
        Self {
            sessions,
            session_events: Vec::new(),
            recent_bars: Vec::new(),
            account_snapshot: None,
            gateway_summary: None,
            active_runtime_session_id: None,
            active_runtime_pid: None,
            last_refresh_at: None,
            selected_index: 0,
            status_message: None,
        }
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

    pub(crate) fn selected_recent_bars(&self) -> &[Bar] {
        &self.recent_bars
    }

    pub(crate) fn selected_account_snapshot(&self) -> Option<&PaperTradingAccountSummary> {
        self.account_snapshot.as_ref()
    }

    pub(crate) fn selected_gateway_summary(&self) -> Option<&PaperTradingGatewaySummary> {
        self.gateway_summary.as_ref()
    }

    pub(crate) fn status_message(&self) -> Option<&str> {
        self.status_message.as_deref()
    }

    pub(crate) fn active_runtime_session_id(&self) -> Option<i64> {
        self.active_runtime_session_id
    }

    pub(crate) fn active_runtime_pid(&self) -> Option<u32> {
        self.active_runtime_pid
    }

    pub(crate) fn last_refresh_at(&self) -> Option<DateTime<Utc>> {
        self.last_refresh_at
    }

    pub(crate) fn set_status(&mut self, status_message: impl Into<String>) {
        self.status_message = Some(status_message.into());
    }

    pub(crate) fn mark_runtime_started(&mut self, session_id: i64, pid: u32) {
        self.active_runtime_session_id = Some(session_id);
        self.active_runtime_pid = Some(pid);
    }

    pub(crate) fn clear_runtime_process(&mut self) {
        self.active_runtime_session_id = None;
        self.active_runtime_pid = None;
    }

    pub(crate) fn refresh(
        &mut self,
        load_sessions: impl Fn() -> Result<Vec<StoredPaperTradingSession>>,
        load_events: impl Fn(i64) -> Result<Vec<StoredPaperTradingSessionEvent>>,
        load_recent_bars: impl Fn(i64) -> Result<Vec<Bar>>,
        load_account_snapshot: impl Fn(i64) -> Result<Option<PaperTradingAccountSummary>>,
        load_gateway_summary: impl Fn(i64) -> Result<Option<PaperTradingGatewaySummary>>,
    ) {
        match load_sessions() {
            Ok(sessions) => {
                self.sessions = sessions;
                if self.selected_index >= self.sessions.len() {
                    self.selected_index = self.sessions.len().saturating_sub(1);
                }
                self.refresh_selected_session_context(
                    load_events,
                    load_recent_bars,
                    load_account_snapshot,
                    load_gateway_summary,
                );
            }
            Err(error) => {
                self.status_message = Some(format!("Could not refresh paper sessions: {error}"));
            }
        }
    }

    pub(crate) fn refresh_selected_session_context(
        &mut self,
        load_events: impl Fn(i64) -> Result<Vec<StoredPaperTradingSessionEvent>>,
        load_recent_bars: impl Fn(i64) -> Result<Vec<Bar>>,
        load_account_snapshot: impl Fn(i64) -> Result<Option<PaperTradingAccountSummary>>,
        load_gateway_summary: impl Fn(i64) -> Result<Option<PaperTradingGatewaySummary>>,
    ) {
        let Some(session_id) = self.selected_session().map(|session| session.id) else {
            self.clear_selected_session_context();
            return;
        };

        let mut issues = Vec::new();

        match load_events(session_id) {
            Ok(events) => self.session_events = events,
            Err(error) => {
                self.session_events.clear();
                issues.push(format!("events: {error}"));
            }
        }

        match load_recent_bars(session_id) {
            Ok(bars) => self.recent_bars = bars,
            Err(error) => {
                self.recent_bars.clear();
                issues.push(format!("recent bars: {error}"));
            }
        }

        match load_account_snapshot(session_id) {
            Ok(snapshot) => self.account_snapshot = snapshot,
            Err(error) => {
                self.account_snapshot = None;
                issues.push(format!("account snapshot: {error}"));
            }
        }

        match load_gateway_summary(session_id) {
            Ok(summary) => self.gateway_summary = summary,
            Err(error) => {
                self.gateway_summary = None;
                issues.push(format!("gateway: {error}"));
            }
        }

        self.status_message = if issues.is_empty() {
            None
        } else {
            Some(format!(
                "Could not fully refresh paper session {session_id}: {}",
                issues.join(" | ")
            ))
        };
        self.last_refresh_at = Some(Utc::now());
    }

    pub(crate) fn handle_key(&mut self, key_code: KeyCode) -> PaperTradingAction {
        match key_code {
            KeyCode::Down | KeyCode::Char('j') => {
                let previous_index = self.selected_index;
                let max_index = self.sessions.len().saturating_sub(1);
                self.selected_index = (self.selected_index + 1).min(max_index);
                if self.selected_index != previous_index {
                    self.selected_session()
                        .map(|session| PaperTradingAction::SelectionChanged(session.id))
                        .unwrap_or(PaperTradingAction::Redraw)
                } else {
                    PaperTradingAction::Redraw
                }
            }
            KeyCode::Up | KeyCode::Char('k') => {
                let previous_index = self.selected_index;
                self.selected_index = self.selected_index.saturating_sub(1);
                if self.selected_index != previous_index {
                    self.selected_session()
                        .map(|session| PaperTradingAction::SelectionChanged(session.id))
                        .unwrap_or(PaperTradingAction::Redraw)
                } else {
                    PaperTradingAction::Redraw
                }
            }
            KeyCode::Char('r') => PaperTradingAction::RefreshRequested,
            KeyCode::Char('g') => {
                self.selected_session_action(PaperTradingAction::GatewayStartSelected)
            }
            KeyCode::Char('o') => {
                self.selected_session_action(PaperTradingAction::GatewayLoginSelected)
            }
            KeyCode::Char('s') => self.selected_session_action(PaperTradingAction::StartSelected),
            KeyCode::Char('a') => self.selected_session_action(PaperTradingAction::RunSelected),
            KeyCode::Char('x') => self.selected_session_action(PaperTradingAction::StopSelected),
            _ => PaperTradingAction::None,
        }
    }

    fn clear_selected_session_context(&mut self) {
        self.session_events.clear();
        self.recent_bars.clear();
        self.account_snapshot = None;
        self.gateway_summary = None;
        self.last_refresh_at = None;
        self.status_message = None;
    }

    fn selected_session_action(
        &self,
        action: impl FnOnce(i64) -> PaperTradingAction,
    ) -> PaperTradingAction {
        self.selected_session()
            .map(|session| action(session.id))
            .unwrap_or(PaperTradingAction::None)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        PaperTradingAccountSummary, PaperTradingAction, PaperTradingGatewayStatusKind,
        PaperTradingGatewaySummary, PaperTradingState,
    };
    use crossterm::event::KeyCode;
    use tradebot_domain::{
        Bar, ContractRoot, InstrumentId, PaperTradingEventLevel, PaperTradingProvider,
        PaperTradingSessionStatus, Timeframe, TradingEnvironment,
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

    fn bar() -> Bar {
        Bar {
            instrument: InstrumentId::Continuous(ContractRoot::Mnq),
            root: ContractRoot::Mnq,
            timeframe: Timeframe::OneMinute,
            timestamp: chrono::Utc::now(),
            open: 1.0,
            high: 2.0,
            low: 0.5,
            close: 1.5,
            volume: 10,
        }
    }

    fn snapshot() -> PaperTradingAccountSummary {
        PaperTradingAccountSummary {
            connected: true,
            account_id: Some("DU123456".to_string()),
            cash_balance: Some(1000.0),
            net_liquidation_value: Some(1010.0),
            position_label: "flat".to_string(),
        }
    }

    fn gateway_summary(label: &str) -> PaperTradingGatewaySummary {
        PaperTradingGatewaySummary {
            kind: PaperTradingGatewayStatusKind::LoginRequired,
            status_label: label.to_string(),
            detail: "gateway reachable but login is still required".to_string(),
            next_step: "Open https://localhost:5000 and sign in.".to_string(),
        }
    }

    #[test]
    fn navigates_and_returns_start_run_and_stop_actions() {
        let mut state = PaperTradingState::new(vec![
            session(1, PaperTradingSessionStatus::Configured),
            session(2, PaperTradingSessionStatus::Running),
        ]);

        assert_eq!(state.handle_key(KeyCode::Char('s')), PaperTradingAction::StartSelected(1));
        assert_eq!(state.handle_key(KeyCode::Char('a')), PaperTradingAction::RunSelected(1));
        assert_eq!(
            state.handle_key(KeyCode::Char('g')),
            PaperTradingAction::GatewayStartSelected(1)
        );
        assert_eq!(
            state.handle_key(KeyCode::Char('o')),
            PaperTradingAction::GatewayLoginSelected(1)
        );
        assert_eq!(state.handle_key(KeyCode::Down), PaperTradingAction::SelectionChanged(2));
        assert_eq!(state.selected_index(), 1);
        assert_eq!(state.handle_key(KeyCode::Char('x')), PaperTradingAction::StopSelected(2));
        assert_eq!(state.handle_key(KeyCode::Up), PaperTradingAction::SelectionChanged(1));
    }

    #[test]
    fn refresh_loads_selected_session_events() {
        let mut state =
            PaperTradingState::new(vec![session(1, PaperTradingSessionStatus::Configured)]);

        state.refresh(
            || Ok(vec![session(1, PaperTradingSessionStatus::Running)]),
            |session_id| Ok(vec![event(session_id, "runtime bootstrapped")]),
            |_| Ok(vec![bar()]),
            |_| Ok(Some(snapshot())),
            |_| Ok(Some(gateway_summary("IBKR LOGIN REQUIRED"))),
        );

        assert_eq!(state.selected_session_events().len(), 1);
        assert_eq!(state.selected_recent_bars().len(), 1);
        assert!(state.selected_account_snapshot().is_some());
        assert_eq!(state.selected_gateway_summary().unwrap().status_label, "IBKR LOGIN REQUIRED");
        assert_eq!(state.selected_session_events()[0].message, "runtime bootstrapped");
        assert!(state.status_message().is_none());
    }

    #[test]
    fn runtime_tracking_can_be_started_and_cleared() {
        let mut state =
            PaperTradingState::new(vec![session(1, PaperTradingSessionStatus::Configured)]);

        state.mark_runtime_started(1, 12345);
        assert_eq!(state.active_runtime_session_id(), Some(1));
        assert_eq!(state.active_runtime_pid(), Some(12345));

        state.clear_runtime_process();
        assert_eq!(state.active_runtime_session_id(), None);
        assert_eq!(state.active_runtime_pid(), None);
    }

    #[test]
    fn refresh_selected_session_context_follows_selection_changes() {
        let mut state = PaperTradingState::new(vec![
            session(1, PaperTradingSessionStatus::Configured),
            session(2, PaperTradingSessionStatus::Running),
        ]);

        state.refresh_selected_session_context(
            |session_id| Ok(vec![event(session_id, &format!("event-{session_id}"))]),
            |session_id| {
                let mut latest_bar = bar();
                latest_bar.volume = session_id as u64;
                Ok(vec![latest_bar])
            },
            |session_id| {
                Ok(Some(PaperTradingAccountSummary {
                    position_label: format!("session-{session_id}"),
                    ..snapshot()
                }))
            },
            |session_id| Ok(Some(gateway_summary(&format!("gateway-{session_id}")))),
        );
        assert_eq!(state.selected_session_events()[0].session_id, 1);
        assert_eq!(state.selected_recent_bars()[0].volume, 1);
        assert_eq!(state.selected_account_snapshot().unwrap().position_label, "session-1");
        assert_eq!(state.selected_gateway_summary().unwrap().status_label, "gateway-1");

        assert_eq!(state.handle_key(KeyCode::Down), PaperTradingAction::SelectionChanged(2));

        state.refresh_selected_session_context(
            |session_id| Ok(vec![event(session_id, &format!("event-{session_id}"))]),
            |session_id| {
                let mut latest_bar = bar();
                latest_bar.volume = session_id as u64;
                Ok(vec![latest_bar])
            },
            |session_id| {
                Ok(Some(PaperTradingAccountSummary {
                    position_label: format!("session-{session_id}"),
                    ..snapshot()
                }))
            },
            |session_id| Ok(Some(gateway_summary(&format!("gateway-{session_id}")))),
        );

        assert_eq!(state.selected_session().unwrap().id, 2);
        assert_eq!(state.selected_session_events()[0].session_id, 2);
        assert_eq!(state.selected_recent_bars()[0].volume, 2);
        assert_eq!(state.selected_account_snapshot().unwrap().position_label, "session-2");
        assert_eq!(state.selected_gateway_summary().unwrap().status_label, "gateway-2");
    }
}
