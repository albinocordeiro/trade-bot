use crate::signal_feed::{draw_signal_feed, max_visible_cards};
use anyhow::Result;
use crossterm::{
    event::{self, Event, KeyCode},
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use ratatui::{
    layout::{Constraint, Direction, Layout},
    prelude::{Backend, CrosstermBackend, Terminal},
    style::Stylize,
    text::{Line, Text},
    widgets::{Block, Borders, Paragraph},
};
use std::{io, time::Duration};
use tradebot_storage::OperatorSnapshot;

pub fn run_dashboard(snapshot: &OperatorSnapshot) -> Result<()> {
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let result = run_loop(&mut terminal, snapshot);

    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;
    result
}

fn run_loop<B: Backend>(terminal: &mut Terminal<B>, snapshot: &OperatorSnapshot) -> Result<()> {
    let mut feed_offset = 0usize;

    loop {
        terminal.draw(|frame| draw_dashboard(frame, snapshot, &mut feed_offset))?;

        if event::poll(Duration::from_millis(250))? {
            if let Event::Key(key) = event::read()? {
                match key.code {
                    KeyCode::Char('q') => break,
                    KeyCode::Down | KeyCode::Char('j') => {
                        feed_offset = feed_offset.saturating_add(1);
                    }
                    KeyCode::Up | KeyCode::Char('k') => {
                        feed_offset = feed_offset.saturating_sub(1);
                    }
                    _ => {}
                }
            }
        }
    }

    Ok(())
}

fn draw_dashboard(
    frame: &mut ratatui::Frame<'_>,
    snapshot: &OperatorSnapshot,
    feed_offset: &mut usize,
) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(3), Constraint::Length(8), Constraint::Min(8)])
        .split(frame.size());

    let max_offset =
        snapshot.signal_cards.len().saturating_sub(max_visible_cards(chunks[2]).max(1));
    *feed_offset = (*feed_offset).min(max_offset);

    let title = Paragraph::new(Text::from(vec![Line::from(vec![
        "Trade Bot Operator Console".bold().yellow(),
        "  ".into(),
        "q quit".gray(),
        "  ".into(),
        "j/k scroll cards".gray(),
    ])]))
    .block(Block::default().borders(Borders::ALL).title("Status"));
    frame.render_widget(title, chunks[0]);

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
    let run_panel = Paragraph::new(run_text)
        .block(Block::default().borders(Borders::ALL).title("Latest Backtest"));
    frame.render_widget(run_panel, chunks[1]);

    draw_signal_feed(frame, chunks[2], snapshot, *feed_offset);
}
