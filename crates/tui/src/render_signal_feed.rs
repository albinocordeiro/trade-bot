use crate::signal_feed::{draw_signal_feed, max_visible_cards};
use ratatui::text::{Line, Text};
use tradebot_storage::OperatorSnapshot;

pub(crate) fn draw_signal_feed_body(
    frame: &mut ratatui::Frame<'_>,
    area: ratatui::layout::Rect,
    snapshot: &OperatorSnapshot,
    feed_offset: &mut usize,
) {
    let chunks = ratatui::layout::Layout::default()
        .direction(ratatui::layout::Direction::Vertical)
        .constraints([ratatui::layout::Constraint::Length(8), ratatui::layout::Constraint::Min(8)])
        .split(area);

    let run_text = if let Some(run) = &snapshot.last_run {
        Text::from(vec![
            Line::from(format!("Name: {}", run.name)),
            Line::from(format!("Created: {}", run.created_at)),
            Line::from(format!("Signals: {}", run.generated_signals)),
            Line::from(format!("Realized PnL: {:.2}", run.realized_pnl)),
            Line::from(format!("Max Drawdown: {:.2}", run.max_drawdown)),
            Line::from(format!("Stored Market Events: {}", snapshot.stored_market_events)),
        ])
    } else {
        Text::from("No stored run yet.")
    };
    let header = ratatui::widgets::Paragraph::new(run_text)
        .block(
            ratatui::widgets::Block::default()
                .borders(ratatui::widgets::Borders::ALL)
                .title("Signal Feed Summary"),
        )
        .wrap(ratatui::widgets::Wrap { trim: false });
    frame.render_widget(header, chunks[0]);

    let max_offset =
        snapshot.signal_cards.len().saturating_sub(max_visible_cards(chunks[1]).max(1));
    *feed_offset = (*feed_offset).min(max_offset);
    draw_signal_feed(frame, chunks[1], snapshot, *feed_offset);
}
