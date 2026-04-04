use crate::paper_trading_tab::PaperTradingState;
use ratatui::{
    layout::{Constraint, Direction, Layout},
    prelude::Stylize,
    style::{Color, Style},
    text::{Line, Text},
    widgets::{Block, Borders, Paragraph, Wrap},
};
use tradebot_storage::StoredPaperTradingSession;

pub(crate) fn draw_paper_trading_body(
    frame: &mut ratatui::Frame<'_>,
    area: ratatui::layout::Rect,
    paper_trading: &PaperTradingState,
) {
    let chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(42), Constraint::Percentage(58)])
        .split(area);

    let list_lines = if paper_trading.sessions().is_empty() {
        vec![Line::from(
            "No paper sessions have been created yet. Press p on a leaderboard entry first.",
        )]
    } else {
        paper_trading
            .sessions()
            .iter()
            .enumerate()
            .flat_map(|(index, session)| {
                let selected = index == paper_trading.selected_index();
                let prefix = if selected { "> " } else { "  " };
                let style = if selected {
                    Style::default().fg(Color::Yellow).bold()
                } else {
                    Style::default()
                };

                vec![
                    Line::from(format!(
                        "{prefix}#{} {} [{}]",
                        session.id,
                        session.strategy_name.replace('_', " "),
                        session.status
                    ))
                    .style(style),
                    Line::from(format!(
                        "    provider {} | env {} | {} {} | source {}",
                        session.provider,
                        session.environment,
                        session.root,
                        session.timeframe,
                        session.market_data_source
                    )),
                    Line::from(""),
                ]
            })
            .collect::<Vec<_>>()
    };

    frame.render_widget(
        Paragraph::new(Text::from(list_lines))
            .block(Block::default().borders(Borders::ALL).title("Paper Sessions"))
            .wrap(Wrap { trim: false }),
        chunks[0],
    );

    let detail_lines =
        paper_trading.selected_session().map(paper_trading_detail_lines).unwrap_or_else(|| {
            vec![Line::from("Select or create a paper session to inspect it here.")]
        });

    frame.render_widget(
        Paragraph::new(Text::from(detail_lines))
            .block(Block::default().borders(Borders::ALL).title("Paper Session Detail"))
            .wrap(Wrap { trim: false }),
        chunks[1],
    );
}

fn paper_trading_detail_lines(session: &StoredPaperTradingSession) -> Vec<Line<'static>> {
    let mut lines = vec![
        Line::from(format!(
            "{} | {} | {} {}",
            session.status, session.provider, session.environment, session.market_data_source
        ))
        .style(Style::default().fg(Color::Yellow).bold()),
        Line::from(format!(
            "Strategy: {} ({})",
            session.strategy_name.replace('_', " "),
            session.strategy_signature
        )),
        Line::from(format!("Root/timeframe: {} {}", session.root, session.timeframe)),
        Line::from(format!(
            "Selected window: {} to {}",
            session.selected_test_start_at, session.selected_test_end_at
        )),
        Line::from(format!("Created: {}", session.created_at)),
        Line::from(format!("Updated: {}", session.updated_at)),
    ];

    if let Some(started_at) = &session.started_at {
        lines.push(Line::from(format!("Started: {started_at}")));
    }
    if let Some(stopped_at) = &session.stopped_at {
        lines.push(Line::from(format!("Stopped: {stopped_at}")));
    }
    if let Some(latest_error) = &session.latest_error {
        lines.push(
            Line::from(format!("Latest error: {latest_error}"))
                .style(Style::default().fg(Color::LightRed)),
        );
    }

    lines
}
