use crossterm::event::KeyCode;
use tradebot_backtest::TradeQualityMetrics;
use tradebot_storage::StoredRunSummary;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RunComparisonAction {
    None,
    Redraw,
    ExportSelected,
    ExportSelectedJournal,
}

#[derive(Clone, Debug)]
pub(crate) struct RunComparisonState {
    runs: Vec<StoredRunSummary>,
    selected_index: usize,
    selected_trade_quality: Option<SelectedRunTradeQuality>,
    status_message: Option<String>,
}

#[derive(Clone, Debug)]
struct SelectedRunTradeQuality {
    run_name: String,
    metrics: TradeQualityMetrics,
}

impl RunComparisonState {
    pub(crate) fn new(runs: Vec<StoredRunSummary>) -> Self {
        Self { runs, selected_index: 0, selected_trade_quality: None, status_message: None }
    }

    pub(crate) fn runs(&self) -> &[StoredRunSummary] {
        &self.runs
    }

    pub(crate) fn selected_index(&self) -> usize {
        self.selected_index
    }

    pub(crate) fn selected_run(&self) -> Option<&StoredRunSummary> {
        self.runs.get(self.selected_index)
    }

    pub(crate) fn comparison_run(&self) -> Option<&StoredRunSummary> {
        self.runs.get(self.selected_index + 1)
    }

    pub(crate) fn walk_forward_peer(&self) -> Option<&StoredRunSummary> {
        let selected = self.selected_run()?;
        let run_group = selected.run_group.as_ref()?;
        let run_rank = selected.run_rank?;

        self.runs.iter().find(|run| {
            run.name != selected.name
                && run.run_group.as_ref() == Some(run_group)
                && run.run_rank == Some(run_rank)
        })
    }

    pub(crate) fn status_message(&self) -> Option<&str> {
        self.status_message.as_deref()
    }

    pub(crate) fn selected_trade_quality(&self) -> Option<&TradeQualityMetrics> {
        match self.selected_trade_quality.as_ref() {
            Some(cached) if self.selected_run_name() == Some(cached.run_name.as_str()) => {
                Some(&cached.metrics)
            }
            _ => None,
        }
    }

    pub(crate) fn selected_run_name(&self) -> Option<&str> {
        self.selected_run().map(|run| run.name.as_str())
    }

    pub(crate) fn set_status(&mut self, status: impl Into<String>) {
        self.status_message = Some(status.into());
    }

    pub(crate) fn refresh_selected_trade_quality(
        &mut self,
        load_trade_quality: impl Fn(&str) -> anyhow::Result<TradeQualityMetrics>,
    ) {
        let Some(run_name) = self.selected_run_name().map(ToOwned::to_owned) else {
            self.selected_trade_quality = None;
            return;
        };

        if self.selected_trade_quality.as_ref().map(|cached| cached.run_name.as_str())
            == Some(run_name.as_str())
        {
            return;
        }

        match load_trade_quality(&run_name) {
            Ok(metrics) => {
                self.selected_trade_quality = Some(SelectedRunTradeQuality { run_name, metrics });
            }
            Err(error) => {
                self.selected_trade_quality = None;
                self.set_status(format!("Could not load saved trade metrics: {error}"));
            }
        }
    }

    #[allow(dead_code)]
    pub(crate) fn prepend_runs(&mut self, incoming_runs: Vec<StoredRunSummary>) {
        for run in incoming_runs.into_iter().rev() {
            if self
                .runs
                .iter()
                .any(|existing| existing.name == run.name && existing.created_at == run.created_at)
            {
                continue;
            }
            self.runs.insert(0, run);
        }

        if self.selected_index >= self.runs.len() {
            self.selected_index = self.runs.len().saturating_sub(1);
        }
        self.selected_trade_quality = None;
    }

    pub(crate) fn handle_key(&mut self, key_code: KeyCode) -> RunComparisonAction {
        match key_code {
            KeyCode::Down | KeyCode::Char('j') => {
                let max_index = self.runs.len().saturating_sub(1);
                self.selected_index = (self.selected_index + 1).min(max_index);
                RunComparisonAction::Redraw
            }
            KeyCode::Up | KeyCode::Char('k') => {
                self.selected_index = self.selected_index.saturating_sub(1);
                RunComparisonAction::Redraw
            }
            KeyCode::Char('x') if self.selected_run().is_some() => {
                RunComparisonAction::ExportSelected
            }
            KeyCode::Char('m') if self.selected_run().is_some() => {
                RunComparisonAction::ExportSelectedJournal
            }
            _ => RunComparisonAction::None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{RunComparisonAction, RunComparisonState};
    use crossterm::event::KeyCode;
    use tradebot_backtest::TradeQualityMetrics;
    use tradebot_storage::StoredRunSummary;

    fn run(name: &str, created_at: &str) -> StoredRunSummary {
        StoredRunSummary {
            name: name.to_string(),
            created_at: created_at.to_string(),
            run_kind: "backtest".to_string(),
            run_group: None,
            run_rank: None,
            strategy_name: "fair_value_gap".to_string(),
            root: "MES".to_string(),
            timeframe: "1m".to_string(),
            start_at: "2026-03-09T14:00:00Z".to_string(),
            end_at: "2026-03-09T15:00:00Z".to_string(),
            processed_bars: 60,
            realized_pnl: 10.0,
            gross_realized_pnl: 12.0,
            unrealized_pnl: 0.0,
            commissions_paid: 2.0,
            max_drawdown: 5.0,
            generated_signals: 4,
            closed_trades: 2,
        }
    }

    #[test]
    fn prepend_keeps_new_runs_visible_first() {
        let mut state = RunComparisonState::new(vec![run("older", "1")]);

        state.prepend_runs(vec![run("rank-1", "2"), run("rank-2", "3")]);

        assert_eq!(state.runs()[0].name, "rank-1");
        assert_eq!(state.runs()[1].name, "rank-2");
        assert_eq!(state.runs()[2].name, "older");
    }

    #[test]
    fn handle_key_moves_selection() {
        let mut state = RunComparisonState::new(vec![run("a", "1"), run("b", "2")]);

        assert_eq!(state.handle_key(KeyCode::Down), RunComparisonAction::Redraw);
        assert_eq!(state.selected_index(), 1);
        assert_eq!(state.handle_key(KeyCode::Up), RunComparisonAction::Redraw);
        assert_eq!(state.selected_index(), 0);
    }

    #[test]
    fn export_shortcut_is_available_when_a_run_is_selected() {
        let mut state = RunComparisonState::new(vec![run("a", "1")]);

        assert_eq!(state.handle_key(KeyCode::Char('x')), RunComparisonAction::ExportSelected);
        assert_eq!(
            state.handle_key(KeyCode::Char('m')),
            RunComparisonAction::ExportSelectedJournal
        );
    }

    #[test]
    fn loads_trade_quality_for_the_selected_run() {
        let mut state = RunComparisonState::new(vec![run("a", "1")]);

        state.refresh_selected_trade_quality(|run_name| {
            assert_eq!(run_name, "a");
            Ok(TradeQualityMetrics { expectancy: 12.5, ..TradeQualityMetrics::default() })
        });

        assert_eq!(state.selected_trade_quality().map(|metrics| metrics.expectancy), Some(12.5));
    }
}
