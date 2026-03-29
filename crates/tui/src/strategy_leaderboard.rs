use anyhow::Result;
use crossterm::event::KeyCode;
use tradebot_storage::StoredOptimizedStrategyResult;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum StrategyLeaderboardAction {
    None,
    Redraw,
    CreatePaperSession,
}

#[derive(Clone, Debug)]
pub(crate) struct StrategyLeaderboardState {
    entries: Vec<StoredOptimizedStrategyResult>,
    selected_index: usize,
    status_message: Option<String>,
}

impl StrategyLeaderboardState {
    pub(crate) fn new(entries: Vec<StoredOptimizedStrategyResult>) -> Self {
        Self { entries, selected_index: 0, status_message: None }
    }

    pub(crate) fn entries(&self) -> &[StoredOptimizedStrategyResult] {
        &self.entries
    }

    pub(crate) fn selected_index(&self) -> usize {
        self.selected_index
    }

    pub(crate) fn selected_entry(&self) -> Option<&StoredOptimizedStrategyResult> {
        self.entries.get(self.selected_index)
    }

    pub(crate) fn status_message(&self) -> Option<&str> {
        self.status_message.as_deref()
    }

    pub(crate) fn set_status(&mut self, status_message: impl Into<String>) {
        self.status_message = Some(status_message.into());
    }

    pub(crate) fn refresh(
        &mut self,
        load_entries: impl Fn() -> Result<Vec<StoredOptimizedStrategyResult>>,
    ) {
        match load_entries() {
            Ok(entries) => {
                self.entries = entries;
                if self.selected_index >= self.entries.len() {
                    self.selected_index = self.entries.len().saturating_sub(1);
                }
                self.status_message = None;
            }
            Err(error) => {
                self.status_message = Some(format!("Could not refresh leaderboard: {error}"));
            }
        }
    }

    pub(crate) fn handle_key(&mut self, key_code: KeyCode) -> StrategyLeaderboardAction {
        match key_code {
            KeyCode::Down | KeyCode::Char('j') => {
                let max_index = self.entries.len().saturating_sub(1);
                self.selected_index = (self.selected_index + 1).min(max_index);
                StrategyLeaderboardAction::Redraw
            }
            KeyCode::Up | KeyCode::Char('k') => {
                self.selected_index = self.selected_index.saturating_sub(1);
                StrategyLeaderboardAction::Redraw
            }
            KeyCode::Char('p') => StrategyLeaderboardAction::CreatePaperSession,
            _ => StrategyLeaderboardAction::None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{StrategyLeaderboardAction, StrategyLeaderboardState};
    use crossterm::event::KeyCode;
    use tradebot_storage::StoredOptimizedStrategyResult;

    fn entry(name: &str, pnl: f64) -> StoredOptimizedStrategyResult {
        StoredOptimizedStrategyResult {
            recorded_at: "2026-03-29T00:00:00Z".to_string(),
            strategy_name: name.to_string(),
            strategy_signature: format!("signature-{name}"),
            strategy_config_json: "{}".to_string(),
            simulation_settings_json: "{}".to_string(),
            optimization_mode: "Execution-aware".to_string(),
            optimization_objective: "Highest validation net PnL".to_string(),
            root: "MNQ".to_string(),
            timeframe: "1m".to_string(),
            test_start_at: "2026-01-01T14:00:00Z".to_string(),
            test_end_at: "2026-01-01T15:00:00Z".to_string(),
            validation_score: 10.0,
            validation_objective_value: 10.0,
            test_objective_value: 10.0,
            test_realized_pnl: pnl,
            test_gross_realized_pnl: pnl,
            test_commissions_paid: 2.0,
            test_max_drawdown: 5.0,
            test_closed_trades: 3,
            test_generated_signals: 4,
            test_blocked_signals: 1,
            test_win_rate: 55.0,
            test_profit_factor: 1.5,
            test_expectancy: 12.0,
            test_average_trade_net_pnl: 4.0,
        }
    }

    #[test]
    fn handle_key_moves_selection_within_bounds() {
        let mut state = StrategyLeaderboardState::new(vec![entry("a", 10.0), entry("b", 20.0)]);

        assert_eq!(state.handle_key(KeyCode::Down), StrategyLeaderboardAction::Redraw);
        assert_eq!(state.selected_index(), 1);
        assert_eq!(state.handle_key(KeyCode::Down), StrategyLeaderboardAction::Redraw);
        assert_eq!(state.selected_index(), 1);
        assert_eq!(state.handle_key(KeyCode::Up), StrategyLeaderboardAction::Redraw);
        assert_eq!(state.selected_index(), 0);
    }

    #[test]
    fn refresh_replaces_entries() {
        let mut state = StrategyLeaderboardState::new(vec![entry("a", 10.0)]);

        state.refresh(|| Ok(vec![entry("b", 20.0), entry("c", 30.0)]));

        assert_eq!(state.entries().len(), 2);
        assert_eq!(state.entries()[0].strategy_name, "b");
        assert!(state.status_message().is_none());
    }
}
