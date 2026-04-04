use crate::{
    bar_aggregation::ChartBar,
    candlestick_chart::CandlestickChart,
    paper_trading_tab::{PaperTradingAccountSummary, PaperTradingState},
};
use chrono::{DateTime, Utc};
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    prelude::Stylize,
    style::{Color, Style},
    text::{Line, Text},
    widgets::{Block, Borders, Paragraph, Widget, Wrap},
};
use tradebot_domain::{Bar, Timeframe};
use tradebot_storage::StoredPaperTradingSession;
use tradebot_storage::StoredPaperTradingSessionEvent;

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
                paper_trading.selected_account_snapshot(),
                paper_trading.selected_session_events(),
                paper_trading.selected_recent_bars(),
                paper_trading.last_refresh_at(),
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
    account_snapshot: Option<&PaperTradingAccountSummary>,
    session_events: &[StoredPaperTradingSessionEvent],
    recent_bars: &[Bar],
    last_refresh_at: Option<DateTime<Utc>>,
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
    lines.push(Line::from(format!(
        "Latest processed bar: {}",
        latest_processed_bar_label(recent_bars)
    )));
    lines.push(Line::from(format!("Latest signal: {}", latest_signal_label(session_events))));
    lines.push(Line::from(format!(
        "Latest routed orders: {}",
        latest_routed_orders_label(session_events)
    )));
    lines.push(Line::from(format!(
        "Active broker position: {}",
        active_position_label(account_snapshot)
    )));
    lines.push(Line::from(format!("Last refresh: {}", last_refresh_label(last_refresh_at))));
    lines.push(
        Line::from(format!(
            "Feed freshness: {}",
            feed_freshness_label(recent_bars, last_refresh_at)
        ))
        .style(feed_freshness_style(recent_bars, last_refresh_at)),
    );
    lines.push(Line::from(format!(
        "Latest order status: {}",
        latest_order_status_label(session_events)
    )));
    lines.push(Line::from(format!(
        "Latest error summary: {}",
        latest_error_summary(session, session_events)
    )));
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

fn latest_processed_bar_label(recent_bars: &[Bar]) -> String {
    recent_bars
        .last()
        .map(|bar| bar.timestamp.format("%Y-%m-%d %H:%M:%S").to_string())
        .unwrap_or_else(|| "not available".to_string())
}

fn latest_signal_label(session_events: &[StoredPaperTradingSessionEvent]) -> String {
    session_events
        .iter()
        .find_map(|event| parse_latest_signal_from_event(&event.message))
        .unwrap_or_else(|| "no recent signal recorded".to_string())
}

fn latest_routed_orders_label(session_events: &[StoredPaperTradingSessionEvent]) -> String {
    session_events
        .iter()
        .find_map(|event| parse_routed_orders_from_event(&event.message))
        .map(|count| count.to_string())
        .unwrap_or_else(|| "not available".to_string())
}

fn latest_order_status_label(session_events: &[StoredPaperTradingSessionEvent]) -> String {
    session_events
        .iter()
        .find_map(|event| parse_latest_order_status(&event.message))
        .unwrap_or_else(|| "no recent routed order".to_string())
}

fn latest_error_summary(
    session: &StoredPaperTradingSession,
    session_events: &[StoredPaperTradingSessionEvent],
) -> String {
    session
        .latest_error
        .clone()
        .or_else(|| {
            session_events
                .iter()
                .find(|event| {
                    event.level.to_string().eq_ignore_ascii_case("error")
                        || event.message.contains("failed")
                        || event.message.contains("mismatch")
                })
                .map(|event| event.message.clone())
        })
        .unwrap_or_else(|| "none".to_string())
}

fn last_refresh_label(last_refresh_at: Option<DateTime<Utc>>) -> String {
    let Some(last_refresh_at) = last_refresh_at else {
        return "not refreshed yet".to_string();
    };
    let age = Utc::now().signed_duration_since(last_refresh_at).num_seconds().max(0);
    format!("{age}s ago")
}

fn feed_freshness_label(recent_bars: &[Bar], last_refresh_at: Option<DateTime<Utc>>) -> String {
    let Some(last_refresh_at) = last_refresh_at else {
        return "unknown".to_string();
    };
    let refresh_age = Utc::now().signed_duration_since(last_refresh_at).num_seconds().max(0);
    let last_bar_age = recent_bars
        .last()
        .map(|bar| Utc::now().signed_duration_since(bar.timestamp).num_seconds().max(0));

    match last_bar_age {
        Some(age) if age <= 180 && refresh_age <= 10 => format!("healthy (last bar {age}s ago)"),
        Some(age) if age <= 600 => format!("slow (last bar {age}s ago)"),
        Some(age) => format!("stale (last bar {age}s ago)"),
        None if refresh_age <= 10 => "waiting for first recent bar".to_string(),
        None => "stale (no recent bars loaded)".to_string(),
    }
}

fn feed_freshness_style(recent_bars: &[Bar], last_refresh_at: Option<DateTime<Utc>>) -> Style {
    let label = feed_freshness_label(recent_bars, last_refresh_at);
    if label.starts_with("healthy") {
        Style::default().fg(Color::Green).bold()
    } else if label.starts_with("slow") || label.starts_with("waiting") {
        Style::default().fg(Color::Yellow).bold()
    } else {
        Style::default().fg(Color::LightRed).bold()
    }
}

fn active_position_label(account_snapshot: Option<&PaperTradingAccountSummary>) -> String {
    let Some(snapshot) = account_snapshot else {
        return "no account snapshot".to_string();
    };
    snapshot.position_label.clone()
}

fn parse_routed_orders_from_event(message: &str) -> Option<usize> {
    let marker = "routed_orders=";
    let start = message.find(marker)? + marker.len();
    let digits = message[start..]
        .chars()
        .take_while(|character| character.is_ascii_digit())
        .collect::<String>();
    digits.parse().ok()
}

fn parse_latest_signal_from_event(message: &str) -> Option<String> {
    let signal_index = message.find(" signal ")?;
    let timestamp = message[..signal_index]
        .split_whitespace()
        .last()
        .unwrap_or_default()
        .trim_start_matches("notes=")
        .trim();
    if DateTime::parse_from_rfc3339(timestamp).is_err() {
        return None;
    }

    let remainder = &message[signal_index + " signal ".len()..];
    let allowed_marker = " allowed=";
    let allowed_index = remainder.find(allowed_marker)?;
    let side = remainder[..allowed_index].trim();
    let allowed = remainder[allowed_index + allowed_marker.len()..]
        .split_whitespace()
        .next()
        .unwrap_or("unknown");
    Some(format!("{side} (allowed={allowed}) @ {timestamp}"))
}

fn parse_latest_order_status(message: &str) -> Option<String> {
    let marker = "status=";
    let start = message.find(marker)? + marker.len();
    let status = message[start..].split_whitespace().next()?.trim();
    let order_id = message
        .find("order_id=")
        .map(|index| {
            message[index + "order_id=".len()..].split_whitespace().next().unwrap_or("n/a")
        })
        .unwrap_or("n/a");
    Some(format!("{status} (order_id={order_id})"))
}

#[cfg(test)]
mod tests {
    use super::{
        feed_freshness_label, latest_order_status_label, latest_processed_bar_label,
        latest_routed_orders_label, latest_signal_label, paper_chart_bars,
        paper_chart_interval_minutes, recent_bar_lines,
    };
    use chrono::{TimeZone, Utc};
    use tradebot_domain::{Bar, ContractRoot, InstrumentId, PaperTradingEventLevel, Timeframe};
    use tradebot_storage::StoredPaperTradingSessionEvent;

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

    #[test]
    fn runtime_summary_helpers_extract_signal_and_routed_order_context() {
        let events = vec![StoredPaperTradingSessionEvent {
            session_id: 1,
            recorded_at: "2026-04-04T14:02:00Z".to_string(),
            level: PaperTradingEventLevel::Info,
            message: "Processed 1 closed 1m bars; routed_orders=2; notes=2026-04-04T14:01:00+00:00 signal LONG allowed=true notes=none | signal transition: BUY MNQM26 x1 status=filled order_id=abc123".to_string(),
        }];
        let bars = vec![bar(Timeframe::OneMinute, 1), bar(Timeframe::OneMinute, 2)];

        assert_eq!(latest_routed_orders_label(&events), "2");
        assert!(latest_signal_label(&events).contains("LONG"));
        assert!(latest_processed_bar_label(&bars).contains("2026-04-04 14:02:00"));
        assert_eq!(latest_order_status_label(&events), "filled (order_id=abc123)");
    }

    #[test]
    fn feed_freshness_marks_recent_and_stale_context() {
        let now = Utc::now();
        let recent = vec![Bar {
            instrument: InstrumentId::Continuous(ContractRoot::Mnq),
            root: ContractRoot::Mnq,
            timeframe: Timeframe::OneMinute,
            timestamp: now - chrono::Duration::seconds(30),
            open: 1.0,
            high: 2.0,
            low: 0.5,
            close: 1.5,
            volume: 10,
        }];

        assert!(feed_freshness_label(&recent, Some(now)).starts_with("healthy"));
        assert!(
            feed_freshness_label(&[], Some(now - chrono::Duration::seconds(20)))
                .starts_with("stale")
        );
    }
}
