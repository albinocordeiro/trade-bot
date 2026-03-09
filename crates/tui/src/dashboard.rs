use anyhow::Result;
use crossterm::{
    event::{self, Event, KeyCode},
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use ratatui::{
    layout::{Constraint, Direction, Layout},
    prelude::{Backend, CrosstermBackend, Terminal},
    style::{Color, Style, Stylize},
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
    loop {
        terminal.draw(|frame| draw_dashboard(frame, snapshot))?;

        if event::poll(Duration::from_millis(250))? {
            if let Event::Key(key) = event::read()? {
                if key.code == KeyCode::Char('q') {
                    break;
                }
            }
        }
    }

    Ok(())
}

fn draw_dashboard(frame: &mut ratatui::Frame<'_>, snapshot: &OperatorSnapshot) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(3), Constraint::Length(8), Constraint::Min(8)])
        .split(frame.size());

    let title = Paragraph::new(Text::from(vec![Line::from(vec![
        "Trade Bot Operator Console".bold().yellow(),
        "  ".into(),
        "Press q to quit".gray(),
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

    let notifications = if snapshot.latest_notifications.is_empty() {
        vec![Line::from("No notifications recorded yet.")]
    } else {
        snapshot.latest_notifications.iter().map(|message| Line::from(message.clone())).collect()
    };
    let notifications_panel = Paragraph::new(Text::from(notifications))
        .style(Style::default().fg(Color::Cyan))
        .block(Block::default().borders(Borders::ALL).title("Notification Log"));
    frame.render_widget(notifications_panel, chunks[2]);
}
