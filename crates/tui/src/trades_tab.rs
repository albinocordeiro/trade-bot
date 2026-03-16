use crossterm::event::KeyCode;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum TradesTabAction {
    None,
    Redraw,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct TradesTabState {
    selected_index: usize,
}

impl TradesTabState {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn selected_index(&self) -> usize {
        self.selected_index
    }

    pub(crate) fn sync(&mut self, trade_count: usize) {
        if trade_count == 0 {
            self.selected_index = 0;
        } else if self.selected_index >= trade_count {
            self.selected_index = trade_count - 1;
        }
    }

    pub(crate) fn handle_key(&mut self, key_code: KeyCode, trade_count: usize) -> TradesTabAction {
        self.sync(trade_count);

        match key_code {
            KeyCode::Down | KeyCode::Char('j') => {
                let max_index = trade_count.saturating_sub(1);
                self.selected_index = (self.selected_index + 1).min(max_index);
                TradesTabAction::Redraw
            }
            KeyCode::Up | KeyCode::Char('k') => {
                self.selected_index = self.selected_index.saturating_sub(1);
                TradesTabAction::Redraw
            }
            _ => TradesTabAction::None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{TradesTabAction, TradesTabState};
    use crossterm::event::KeyCode;

    #[test]
    fn handle_key_moves_selection_within_bounds() {
        let mut state = TradesTabState::new();

        assert_eq!(state.handle_key(KeyCode::Down, 3), TradesTabAction::Redraw);
        assert_eq!(state.selected_index(), 1);
        assert_eq!(state.handle_key(KeyCode::Down, 3), TradesTabAction::Redraw);
        assert_eq!(state.selected_index(), 2);
        assert_eq!(state.handle_key(KeyCode::Down, 3), TradesTabAction::Redraw);
        assert_eq!(state.selected_index(), 2);
        assert_eq!(state.handle_key(KeyCode::Up, 3), TradesTabAction::Redraw);
        assert_eq!(state.selected_index(), 1);
    }
}
