use crate::{
    bar_aggregation::ChartBar, candlestick_chart::CandlestickChart,
    paper_trading_tab::PaperTradingState,
};
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    prelude::Stylize,
    style::{Color, Style},
    text::{Line, Text},
    widgets::{Block, Borders, Paragraph, Widget, Wrap},
};
use tradebot_domain::{Bar, Timeframe};
use tradebot_storage::StoredPaperTradingSession;

pub(crate) fn draw_paper_trading_body(
    frame: &mut ratatui::Frame<'_>,
    area: ratatui::layout::Rect,
    paper_trading: &PaperTradingState,
) {
    let chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(34), Constraint::Percentage(66)])
        .split(area);
    let detail_chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(10), Constraint::Min(12), Constraint::Min(8)])
        .split(chunks[1]);

    let list_lines = if paper_trading.sessions().is_empty() {
        vec![Line::from(
            "No paper sessions have been created yet. Press p on a leaderboard entry first.",
        )]
    } else {
        let mut lines = vec![
            Line::from("Controls: j/k move | s start | a run loop | x stop | r refresh")
                .style(Style::default().fg(Color::Cyan)),
            Line::from(""),
        ];
        lines.extend(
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
                .collect::<Vec<_>>(),
        );
        lines
    };

    frame.render_widget(
        Paragraph::new(Text::from(list_lines))
            .block(Block::default().borders(Borders::ALL).title("Paper Sessions"))
            .wrap(Wrap { trim: false }),
        chunks[0],
    );

    let detail_lines = paper_trading
        .selected_session()
        .map(|session| {
            paper_trading_detail_lines(
                session,
                paper_trading.status_message(),
                paper_trading.active_runtime_session_id(),
                paper_trading.active_runtime_pid(),
            )
        })
        .unwrap_or_else(|| {
            vec![Line::from("Select or create a paper session to inspect it here.")]
        });
    let event_lines = paper_trading
        .selected_session()
        .map(|_| paper_trading_event_lines(paper_trading))
        .unwrap_or_else(|| {
            vec![Line::from("Start or select a paper session to inspect recent runtime events.")]
        });

    frame.render_widget(
        Paragraph::new(Text::from(detail_lines))
            .block(Block::default().borders(Borders::ALL).title("Paper Session Detail"))
            .wrap(Wrap { trim: false }),
        detail_chunks[0],
    );
    draw_recent_bars_panel(frame, detail_chunks[1], paper_trading.selected_recent_bars());
    frame.render_widget(
        Paragraph::new(Text::from(event_lines))
            .block(Block::default().borders(Borders::ALL).title("Recent Session Events"))
            .wrap(Wrap { trim: false }),
        detail_chunks[2],
    );
}

fn paper_trading_detail_lines(
    session: &StoredPaperTradingSession,
    status_message: Option<&str>,
    active_runtime_session_id: Option<i64>,
    active_runtime_pid: Option<u32>,
) -> Vec<Line<'static>> {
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
        Line::from(
            "Workflow: create from Leaderboard -> press s to start -> press a to launch the runtime loop -> inspect bars/events here.",
        )
        .style(Style::default().fg(Color::Cyan)),
        Line::from(
            "Runtime today: autonomous `paper run` still stays in the CLI, but this tab now surfaces the latest bars and event trail.",
        ),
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
    if let Some(status_message) = status_message {
        lines.push(
            Line::from(format!("Operator status: {status_message}"))
                .style(Style::default().fg(Color::Yellow).bold()),
        );
    }
    if active_runtime_session_id == Some(session.id) {
        lines.push(
            Line::from(format!(
                "Runtime loop: active in this TUI process{}",
                active_runtime_pid.map(|pid| format!(" (pid {pid})")).unwrap_or_default()
            ))
            .style(Style::default().fg(Color::Green).bold()),
        );
    } else {
        lines.push(Line::from(
            "Runtime loop: not active in this TUI yet. Press a to launch it here.",
        ));
    }

    lines
}

fn paper_trading_event_lines(paper_trading: &PaperTradingState) -> Vec<Line<'static>> {
    if paper_trading.selected_session_events().is_empty() {
        return vec![
            Line::from(
                "No session events loaded yet. Press r to refresh or s to start the selected session.",
            ),
            Line::from(
                "For full autonomous execution, run `paper run --session-id <id>` in a separate terminal for now.",
            )
            .style(Style::default().fg(Color::Cyan)),
        ];
    }

    paper_trading
        .selected_session_events()
        .iter()
        .flat_map(|event| {
            vec![
                Line::from(format!("[{}] {}", event.recorded_at, event.level))
                    .style(Style::default().fg(Color::Yellow).bold()),
                Line::from(format!("  {}", event.message)),
                Line::from(""),
            ]
        })
        .collect()
}

fn draw_recent_bars_panel(frame: &mut ratatui::Frame<'_>, area: Rect, recent_bars: &[Bar]) {
    if recent_bars.is_empty() {
        frame.render_widget(
            Paragraph::new(Text::from(vec![
                Line::from("No recent broker bars loaded yet."),
                Line::from(
                    "Press r to refresh this session context after the gateway/session is ready.",
                )
                .style(Style::default().fg(Color::Cyan)),
            ]))
            .block(Block::default().borders(Borders::ALL).title("Recent Broker Bars"))
            .wrap(Wrap { trim: false }),
            area,
        );
        return;
    }

    let chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(62), Constraint::Percentage(38)])
        .split(area);

    let chart_bars = paper_chart_bars(recent_bars);
    CandlestickChart::new(
        &chart_bars,
        None,
        paper_chart_interval_minutes(recent_bars),
        false,
        None,
    )
    .render(chunks[0], frame.buffer_mut());

    frame.render_widget(
        Paragraph::new(Text::from(recent_bar_lines(recent_bars)))
            .block(Block::default().borders(Borders::ALL).title("Recent Bar Detail"))
            .wrap(Wrap { trim: false }),
        chunks[1],
    );
}

fn paper_chart_bars(recent_bars: &[Bar]) -> Vec<ChartBar> {
    recent_bars
        .iter()
        .map(|bar| ChartBar {
            timestamp: bar.timestamp,
            open: bar.open,
            high: bar.high,
            low: bar.low,
            close: bar.close,
            volume: bar.volume,
            replay_signal_marker: None,
            compare_base_marker: None,
            compare_candidate_marker: None,
            trade_entry_marker: None,
            trade_exit_marker: None,
        })
        .collect()
}

fn paper_chart_interval_minutes(recent_bars: &[Bar]) -> usize {
    match recent_bars.last().map(|bar| bar.timeframe).unwrap_or(Timeframe::OneMinute) {
        Timeframe::OneMinute => 1,
        Timeframe::FiveMinutes => 5,
    }
}

fn recent_bar_lines(recent_bars: &[Bar]) -> Vec<Line<'static>> {
    recent_bars
        .iter()
        .rev()
        .take(8)
        .map(|bar| {
            Line::from(format!(
                "{}  o:{:.2} h:{:.2} l:{:.2} c:{:.2} v:{}",
                bar.timestamp.format("%m-%d %H:%M"),
                bar.open,
                bar.high,
                bar.low,
                bar.close,
                bar.volume
            ))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{paper_chart_bars, paper_chart_interval_minutes, recent_bar_lines};
    use chrono::{TimeZone, Utc};
    use tradebot_domain::{Bar, ContractRoot, InstrumentId, Timeframe};

    fn bar(timeframe: Timeframe, minute: u32) -> Bar {
        Bar {
            instrument: InstrumentId::Continuous(ContractRoot::Mnq),
            root: ContractRoot::Mnq,
            timeframe,
            timestamp: Utc.with_ymd_and_hms(2026, 4, 4, 14, minute, 0).unwrap(),
            open: 10.0,
            high: 12.0,
            low: 9.0,
            close: 11.0,
            volume: 100,
        }
    }

    #[test]
    fn paper_chart_helpers_preserve_bar_shape() {
        let bars = vec![bar(Timeframe::OneMinute, 1), bar(Timeframe::OneMinute, 2)];
        let chart_bars = paper_chart_bars(&bars);

        assert_eq!(chart_bars.len(), 2);
        assert_eq!(chart_bars[0].open, 10.0);
        assert_eq!(chart_bars[1].close, 11.0);
        assert_eq!(paper_chart_interval_minutes(&bars), 1);
    }

    #[test]
    fn recent_bar_lines_show_newest_bars_first() {
        let bars = vec![bar(Timeframe::FiveMinutes, 1), bar(Timeframe::FiveMinutes, 2)];
        let rendered =
            recent_bar_lines(&bars).into_iter().map(|line| line.to_string()).collect::<Vec<_>>();

        assert!(rendered[0].contains("04-04 14:02"));
        assert_eq!(paper_chart_interval_minutes(&bars), 5);
    }
}
