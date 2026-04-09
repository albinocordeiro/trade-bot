use crate::{
    bar_aggregation::ChartBar,
    candlestick_chart::CandlestickChart,
    paper_trading_tab::{
        PaperTradingAccountSummary, PaperTradingGatewayStatusKind, PaperTradingGatewaySummary,
        PaperTradingState,
    },
};
use chrono::{DateTime, Utc};
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    prelude::Stylize,
    style::{Color, Style},
    text::{Line, Span, Text},
    widgets::{Block, Borders, Paragraph, Widget, Wrap},
};
use tradebot_domain::{Bar, PaperTradingSessionStatus, Timeframe};
use tradebot_storage::StoredPaperTradingSession;
use tradebot_storage::StoredPaperTradingSessionEvent;

pub(crate) fn draw_paper_trading_body(
    frame: &mut ratatui::Frame<'_>,
    area: ratatui::layout::Rect,
    paper_trading: &PaperTradingState,
) {
    let chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(32), Constraint::Percentage(68)])
        .split(area);
    let detail_chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(13), Constraint::Min(10), Constraint::Min(8)])
        .split(chunks[1]);

    let list_lines = if paper_trading.sessions().is_empty() {
        vec![Line::from(
            "No paper sessions have been created yet. Press p on a leaderboard entry first.",
        )]
    } else {
        let mut lines = vec![
            Line::from(
                "Controls: j/k move | g gateway start | o open login | s start | a run loop | x stop | r refresh",
            )
                .style(Style::default().fg(Color::Cyan)),
            Line::from(""),
        ];
        lines.extend(
            paper_trading
                .sessions()
                .iter()
                .enumerate()
                .flat_map(|(index, session)| {
                    vec![
                        paper_session_list_title_line(
                            session,
                            index == paper_trading.selected_index(),
                        ),
                        paper_session_list_context_line(session),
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
                paper_trading.selected_gateway_summary(),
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
            .block(Block::default().borders(Borders::ALL).title("Paper Session Summary"))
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

#[allow(clippy::too_many_arguments)]
fn paper_trading_detail_lines(
    session: &StoredPaperTradingSession,
    status_message: Option<&str>,
    account_snapshot: Option<&PaperTradingAccountSummary>,
    gateway_summary: Option<&PaperTradingGatewaySummary>,
    session_events: &[StoredPaperTradingSessionEvent],
    recent_bars: &[Bar],
    last_refresh_at: Option<DateTime<Utc>>,
    active_runtime_session_id: Option<i64>,
    active_runtime_pid: Option<u32>,
) -> Vec<Line<'static>> {
    let feed_freshness = feed_freshness_label(recent_bars, last_refresh_at);
    let latest_error = latest_error_summary(session, session_events);
    let mut lines = vec![
        paper_session_status_badge_line(session, active_runtime_session_id, active_runtime_pid),
        paper_session_health_badge_line(account_snapshot, gateway_summary, &feed_freshness),
        Line::from(format!(
            "Strategy: {} | {} {} | feed {}",
            session.strategy_name.replace('_', " "),
            session.root,
            session.timeframe,
            session.market_data_source
        )),
        Line::from(format!(
            "Window: {} → {}",
            session.selected_test_start_at, session.selected_test_end_at
        )),
        Line::from(format!(
            "Account: {} | net liq {} | cash {} | pos {}",
            account_id_label(account_snapshot),
            account_value_label(
                account_snapshot.and_then(|snapshot| snapshot.net_liquidation_value)
            ),
            account_value_label(account_snapshot.and_then(|snapshot| snapshot.cash_balance)),
            active_position_label(account_snapshot)
        )),
        Line::from(format!(
            "Telemetry: last bar {} | refresh {} | {}",
            latest_processed_bar_label(recent_bars),
            last_refresh_label(last_refresh_at),
            feed_freshness
        ))
        .style(feed_freshness_style(recent_bars, last_refresh_at)),
        gateway_summary_line(gateway_summary),
        Line::from(format!(
            "Flow: {} | routed {} | {}",
            latest_signal_label(session_events),
            latest_routed_orders_label(session_events),
            latest_order_status_label(session_events)
        )),
        Line::from(format!("Runtime note: {}", latest_runtime_note_label(session_events))),
        Line::from(format!(
            "Lifecycle: created {} | updated {}{}{}",
            session.created_at,
            session.updated_at,
            session
                .started_at
                .as_ref()
                .map(|started_at| format!(" | started {started_at}"))
                .unwrap_or_default(),
            session
                .stopped_at
                .as_ref()
                .map(|stopped_at| format!(" | stopped {stopped_at}"))
                .unwrap_or_default()
        )),
    ];

    if latest_error != "none" {
        lines.push(
            Line::from(format!("Latest error: {latest_error}"))
                .style(Style::default().fg(Color::LightRed).bold()),
        );
    }
    lines.push(
        Line::from(format!(
            "Next step: {}",
            operator_next_step_label(
                session,
                status_message,
                gateway_summary,
                active_runtime_session_id
            )
        ))
        .style(Style::default().fg(Color::Cyan)),
    );

    lines
}

fn paper_session_list_title_line(
    session: &StoredPaperTradingSession,
    selected: bool,
) -> Line<'static> {
    let prefix = if selected { "› " } else { "  " };
    let strategy_style =
        if selected { Style::default().fg(Color::Yellow).bold() } else { Style::default().bold() };

    Line::from(vec![
        Span::raw(prefix),
        session_status_badge(session.status),
        Span::raw(" "),
        Span::styled(
            format!("#{} {}", session.id, session.strategy_name.replace('_', " ")),
            strategy_style,
        ),
    ])
}

fn paper_session_list_context_line(session: &StoredPaperTradingSession) -> Line<'static> {
    Line::from(format!(
        "    {} • {} • {} {} • source {}",
        session.provider,
        session.environment,
        session.root,
        session.timeframe,
        session.market_data_source
    ))
}

fn paper_session_status_badge_line(
    session: &StoredPaperTradingSession,
    active_runtime_session_id: Option<i64>,
    active_runtime_pid: Option<u32>,
) -> Line<'static> {
    Line::from(join_badges(vec![
        session_status_badge(session.status),
        provider_environment_badge(session),
        runtime_badge(session.id, active_runtime_session_id, active_runtime_pid),
    ]))
}

fn paper_session_health_badge_line(
    account_snapshot: Option<&PaperTradingAccountSummary>,
    gateway_summary: Option<&PaperTradingGatewaySummary>,
    feed_freshness: &str,
) -> Line<'static> {
    let mut badges = vec![feed_badge(feed_freshness), account_connection_badge(account_snapshot)];
    if let Some(gateway_summary) = gateway_summary {
        badges.push(gateway_badge(gateway_summary));
    }
    Line::from(join_badges(badges))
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

fn latest_runtime_note_label(session_events: &[StoredPaperTradingSessionEvent]) -> String {
    session_events
        .iter()
        .find_map(|event| parse_runtime_note(&event.message))
        .unwrap_or_else(|| "no recent runtime note".to_string())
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

fn account_id_label(account_snapshot: Option<&PaperTradingAccountSummary>) -> String {
    let Some(snapshot) = account_snapshot else {
        return "snapshot unavailable".to_string();
    };
    snapshot
        .account_id
        .clone()
        .map(|account_id| {
            if snapshot.connected {
                format!("connected {account_id}")
            } else {
                format!("disconnected {account_id}")
            }
        })
        .unwrap_or_else(|| {
            if snapshot.connected {
                "connected account unknown".to_string()
            } else {
                "disconnected account unknown".to_string()
            }
        })
}

fn account_value_label(value: Option<f64>) -> String {
    value.map(|value| format!("{value:.2}")).unwrap_or_else(|| "n/a".to_string())
}

fn gateway_summary_line(gateway_summary: Option<&PaperTradingGatewaySummary>) -> Line<'static> {
    match gateway_summary {
        Some(gateway_summary) => Line::from(format!("Gateway: {}", gateway_summary.detail))
            .style(gateway_detail_style(gateway_summary.kind)),
        None => Line::from("Gateway: not applicable for this provider")
            .style(Style::default().fg(Color::Gray)),
    }
}

fn operator_next_step_label(
    session: &StoredPaperTradingSession,
    status_message: Option<&str>,
    gateway_summary: Option<&PaperTradingGatewaySummary>,
    active_runtime_session_id: Option<i64>,
) -> String {
    if let Some(status_message) = status_message {
        return status_message.to_string();
    }

    if let Some(gateway_summary) = gateway_summary {
        return gateway_summary.next_step.clone();
    }

    match session.status {
        PaperTradingSessionStatus::PendingConfiguration => {
            "choose a provider before starting live execution.".to_string()
        }
        PaperTradingSessionStatus::Configured => {
            "press s to snapshot/start, then a to launch the CLI polling loop.".to_string()
        }
        PaperTradingSessionStatus::Running if active_runtime_session_id == Some(session.id) => {
            "runtime is active in this tab; press r to keep telemetry fresh.".to_string()
        }
        PaperTradingSessionStatus::Running => {
            "use `paper run --session-id <id>` or press a to launch the CLI polling loop."
                .to_string()
        }
        PaperTradingSessionStatus::Stopped => {
            "inspect recent bars/events, then press s to restart when the account is ready."
                .to_string()
        }
        PaperTradingSessionStatus::Failed => {
            "inspect the latest error and event trail before retrying the session.".to_string()
        }
    }
}

fn session_status_badge(status: PaperTradingSessionStatus) -> Span<'static> {
    let style = match status {
        PaperTradingSessionStatus::PendingConfiguration => {
            Style::default().fg(Color::Black).bg(Color::LightBlue).bold()
        }
        PaperTradingSessionStatus::Configured => {
            Style::default().fg(Color::White).bg(Color::Blue).bold()
        }
        PaperTradingSessionStatus::Running => {
            Style::default().fg(Color::Black).bg(Color::LightGreen).bold()
        }
        PaperTradingSessionStatus::Stopped => {
            Style::default().fg(Color::Black).bg(Color::Yellow).bold()
        }
        PaperTradingSessionStatus::Failed => {
            Style::default().fg(Color::White).bg(Color::Red).bold()
        }
    };
    badge(format!(" {} ", status.as_str().replace('_', " ").to_uppercase()), style)
}

fn provider_environment_badge(session: &StoredPaperTradingSession) -> Span<'static> {
    badge(
        format!(" {} {} ", session.provider, session.environment),
        Style::default().fg(Color::White).bg(Color::Blue).bold(),
    )
}

fn feed_badge(feed_freshness: &str) -> Span<'static> {
    let (label, foreground, background) = match feed_freshness {
        value if value.starts_with("healthy") => {
            (" FEED HEALTHY ", Color::Black, Color::LightGreen)
        }
        value if value.starts_with("slow") => (" FEED SLOW ", Color::Black, Color::Yellow),
        value if value.starts_with("waiting") => (" FEED WAITING ", Color::Black, Color::Yellow),
        _ => (" FEED STALE ", Color::White, Color::Red),
    };
    badge(label, Style::default().fg(foreground).bg(background).bold())
}

fn account_connection_badge(
    account_snapshot: Option<&PaperTradingAccountSummary>,
) -> Span<'static> {
    let (label, style) = match account_snapshot {
        Some(snapshot) if snapshot.connected => (
            " ACCOUNT UP ".to_string(),
            Style::default().fg(Color::Black).bg(Color::LightGreen).bold(),
        ),
        Some(_) => {
            (" ACCOUNT DOWN ".to_string(), Style::default().fg(Color::White).bg(Color::Red).bold())
        }
        None => {
            (" ACCOUNT N/A ".to_string(), Style::default().fg(Color::Black).bg(Color::Gray).bold())
        }
    };
    badge(label, style)
}

fn gateway_badge(gateway_summary: &PaperTradingGatewaySummary) -> Span<'static> {
    let style = match gateway_summary.kind {
        PaperTradingGatewayStatusKind::Ready => {
            Style::default().fg(Color::Black).bg(Color::LightGreen).bold()
        }
        PaperTradingGatewayStatusKind::LoginRequired
        | PaperTradingGatewayStatusKind::UnknownContext => {
            Style::default().fg(Color::Black).bg(Color::Yellow).bold()
        }
        PaperTradingGatewayStatusKind::Unreachable | PaperTradingGatewayStatusKind::Mismatch => {
            Style::default().fg(Color::White).bg(Color::Red).bold()
        }
    };

    badge(format!(" {} ", gateway_summary.status_label), style)
}

fn gateway_detail_style(kind: PaperTradingGatewayStatusKind) -> Style {
    match kind {
        PaperTradingGatewayStatusKind::Ready => Style::default().fg(Color::Green).bold(),
        PaperTradingGatewayStatusKind::LoginRequired
        | PaperTradingGatewayStatusKind::UnknownContext => {
            Style::default().fg(Color::Yellow).bold()
        }
        PaperTradingGatewayStatusKind::Unreachable | PaperTradingGatewayStatusKind::Mismatch => {
            Style::default().fg(Color::LightRed).bold()
        }
    }
}

fn runtime_badge(
    session_id: i64,
    active_runtime_session_id: Option<i64>,
    active_runtime_pid: Option<u32>,
) -> Span<'static> {
    if active_runtime_session_id == Some(session_id) {
        return badge(
            format!(
                " RUNTIME ACTIVE{} ",
                active_runtime_pid.map(|pid| format!(" PID {pid}")).unwrap_or_default()
            ),
            Style::default().fg(Color::Black).bg(Color::LightGreen).bold(),
        );
    }

    badge(
        " RUNTIME IDLE ".to_string(),
        Style::default().fg(Color::White).bg(Color::DarkGray).bold(),
    )
}

fn badge(label: impl Into<String>, style: Style) -> Span<'static> {
    Span::styled(label.into(), style)
}

fn join_badges(badges: Vec<Span<'static>>) -> Vec<Span<'static>> {
    let mut spans = Vec::with_capacity(badges.len() * 2);
    for (index, badge) in badges.into_iter().enumerate() {
        if index > 0 {
            spans.push(Span::raw(" "));
        }
        spans.push(badge);
    }
    spans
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

fn parse_runtime_note(message: &str) -> Option<String> {
    let marker = "notes=";
    let start = message.find(marker)? + marker.len();
    let notes = message[start..].trim();
    if notes.is_empty() {
        return None;
    }

    Some(truncate_label(notes, 120))
}

fn truncate_label(value: &str, max_len: usize) -> String {
    if value.len() <= max_len {
        return value.to_string();
    }

    format!("{}…", value[..max_len.saturating_sub(1)].trim_end())
}

#[cfg(test)]
mod tests {
    use super::{
        feed_freshness_label, latest_order_status_label, latest_processed_bar_label,
        latest_routed_orders_label, latest_runtime_note_label, latest_signal_label,
        operator_next_step_label, paper_chart_bars, paper_chart_interval_minutes,
        paper_trading_detail_lines, recent_bar_lines,
    };
    use chrono::{TimeZone, Utc};
    use tradebot_domain::{
        Bar, ContractRoot, InstrumentId, PaperTradingEventLevel, PaperTradingProvider,
        PaperTradingSessionStatus, Timeframe, TradingEnvironment,
    };
    use tradebot_storage::{StoredPaperTradingSession, StoredPaperTradingSessionEvent};

    use crate::paper_trading_tab::{
        PaperTradingAccountSummary, PaperTradingGatewayStatusKind, PaperTradingGatewaySummary,
    };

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
        assert!(latest_runtime_note_label(&events).contains("signal LONG"));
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

    #[test]
    fn detail_lines_surface_runtime_and_account_telemetry() {
        let session = session(PaperTradingSessionStatus::Running);
        let events = vec![StoredPaperTradingSessionEvent {
            session_id: 1,
            recorded_at: "2026-04-04T14:02:00Z".to_string(),
            level: PaperTradingEventLevel::Info,
            message: "Processed 1 closed 1m bars; routed_orders=1; notes=2026-04-04T14:01:00+00:00 signal LONG allowed=true notes=none | signal transition: BUY MNQM26 x1 status=filled order_id=abc123".to_string(),
        }];
        let snapshot = PaperTradingAccountSummary {
            connected: true,
            account_id: Some("DU123456".to_string()),
            cash_balance: Some(1000.0),
            net_liquidation_value: Some(1010.0),
            position_label: "MNQM26 Long x1".to_string(),
        };
        let gateway = PaperTradingGatewaySummary {
            kind: PaperTradingGatewayStatusKind::LoginRequired,
            status_label: "IBKR LOGIN REQUIRED".to_string(),
            detail: "gateway reachable but session is not ready".to_string(),
            next_step: "Open https://localhost:5000 on this machine and sign in.".to_string(),
        };
        let lines = paper_trading_detail_lines(
            &session,
            None,
            Some(&snapshot),
            Some(&gateway),
            &events,
            &[bar(Timeframe::OneMinute, 1), bar(Timeframe::OneMinute, 2)],
            Some(Utc::now()),
            Some(1),
            Some(4321),
        );
        let rendered =
            lines.into_iter().map(|line| line.to_string()).collect::<Vec<_>>().join("\n");

        assert!(rendered.contains("RUNTIME ACTIVE PID 4321"));
        assert!(rendered.contains("FEED "));
        assert!(rendered.contains("ACCOUNT UP"));
        assert!(rendered.contains("IBKR LOGIN REQUIRED"));
        assert!(rendered.contains("Account: connected DU123456"));
        assert!(rendered.contains("Gateway: gateway reachable but session is not ready"));
        assert!(rendered.contains("net liq 1010.00"));
        assert!(rendered.contains("pos MNQM26 Long x1"));
        assert!(rendered.contains("Flow:"));
        assert!(rendered.contains("Runtime note:"));
        assert!(rendered.contains("Open https://localhost:5000 on this machine and sign in."));
    }

    #[test]
    fn operator_guidance_tracks_session_status() {
        assert!(
            operator_next_step_label(
                &session(PaperTradingSessionStatus::Configured),
                None,
                None,
                None
            )
            .contains("press s to snapshot/start")
        );
        assert!(
            operator_next_step_label(&session(PaperTradingSessionStatus::Failed), None, None, None)
                .contains("latest error")
        );
    }

    fn session(status: PaperTradingSessionStatus) -> StoredPaperTradingSession {
        StoredPaperTradingSession {
            id: 1,
            created_at: "2026-04-04T13:55:00Z".to_string(),
            updated_at: "2026-04-04T14:02:00Z".to_string(),
            status,
            provider: PaperTradingProvider::Ibkr,
            environment: TradingEnvironment::Paper,
            market_data_source: "databento".to_string(),
            strategy_name: "moving_average_crossover".to_string(),
            strategy_signature: "sig-123".to_string(),
            strategy_config_json: "{}".to_string(),
            simulation_settings_json: "{}".to_string(),
            optimization_mode: "execution-aware".to_string(),
            optimization_objective: "validation pnl".to_string(),
            root: "MNQ".to_string(),
            timeframe: "1m".to_string(),
            selected_recorded_at: "2026-04-04T13:54:00Z".to_string(),
            selected_test_start_at: "2026-04-04T13:00:00Z".to_string(),
            selected_test_end_at: "2026-04-04T14:00:00Z".to_string(),
            started_at: Some("2026-04-04T14:00:00Z".to_string()),
            stopped_at: None,
            latest_error: None,
        }
    }
}
