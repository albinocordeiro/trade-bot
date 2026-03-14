use crate::{
    replay::{ActiveTab, PlaybackSettings, PlaybackState},
    signal_feed::{draw_signal_feed, max_visible_cards},
};
use ratatui::{
    layout::{Constraint, Direction, Layout},
    prelude::Stylize,
    style::{Color, Style},
    symbols,
    text::{Line, Span, Text},
    widgets::{Axis, Block, Borders, Chart, Dataset, GraphType, Paragraph, Tabs, Wrap},
};
use tradebot_backtest::{BacktestReplay, ReplayEvent};
use tradebot_domain::{Bar, PositionSide, SignalSide};
use tradebot_engine::PropRuleGuard;
use tradebot_storage::OperatorSnapshot;
use tradebot_strategy_sdk::Strategy;

pub(crate) fn draw_tui<S, G>(
    frame: &mut ratatui::Frame<'_>,
    replay: &BacktestReplay<S, G>,
    snapshot: &OperatorSnapshot,
    settings: &PlaybackSettings,
    playback: &PlaybackState,
    active_tab: ActiveTab,
    feed_offset: &mut usize,
) where
    S: Strategy,
    G: PropRuleGuard,
{
    let layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(5), Constraint::Min(12)])
        .split(frame.size());
    let header = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(2), Constraint::Length(3)])
        .split(layout[0]);

    frame.render_widget(tab_bar(active_tab), header[0]);
    frame.render_widget(status_panel(replay, snapshot, playback, active_tab), header[1]);

    match active_tab {
        ActiveTab::Replay => draw_replay_body(frame, layout[1], replay, settings),
        ActiveTab::SignalFeed => draw_signal_feed_body(frame, layout[1], snapshot, feed_offset),
    }
}

fn tab_bar(active_tab: ActiveTab) -> Tabs<'static> {
    Tabs::new(vec!["Replay", "Signal Feed"])
        .select(active_tab.index())
        .style(Style::default().fg(Color::Gray))
        .highlight_style(Style::default().fg(Color::Yellow).bold())
        .divider(" | ")
        .block(Block::default().borders(Borders::ALL).title("Views"))
}

fn status_panel<S, G>(
    replay: &BacktestReplay<S, G>,
    snapshot: &OperatorSnapshot,
    playback: &PlaybackState,
    active_tab: ActiveTab,
) -> Paragraph<'static>
where
    S: Strategy,
    G: PropRuleGuard,
{
    let body = match active_tab {
        ActiveTab::Replay => {
            let metrics = replay.metrics();
            let progress = format!("{}/{}", metrics.processed_bars, replay.total_bars());
            let speed = format_duration(playback.candle_interval);

            Line::from(vec![
                Span::styled(
                    playback.status_label(replay.is_finished()),
                    playback.status_style(replay.is_finished()),
                ),
                Span::raw("  "),
                Span::raw(format!("Progress {progress}")),
                Span::raw("  "),
                Span::raw(format!("Speed {speed}/bar")),
                Span::raw("  "),
                Span::styled("Space", Style::default().fg(Color::Cyan)),
                Span::raw(" pause/resume  "),
                Span::styled("Tab", Style::default().fg(Color::Cyan)),
                Span::raw(" switch view  "),
                Span::styled("q", Style::default().fg(Color::Cyan)),
                Span::raw(" quit"),
            ])
        }
        ActiveTab::SignalFeed => Line::from(vec![
            Span::raw(format!("Stored cards {}", snapshot.signal_cards.len())),
            Span::raw("  "),
            Span::styled("j/k", Style::default().fg(Color::Cyan)),
            Span::raw(" scroll  "),
            Span::styled("Tab", Style::default().fg(Color::Cyan)),
            Span::raw(" switch view  "),
            Span::styled("q", Style::default().fg(Color::Cyan)),
            Span::raw(" quit"),
        ]),
    };

    Paragraph::new(Text::from(vec![body]))
        .block(Block::default().borders(Borders::ALL).title("Controls"))
}

fn draw_replay_body<S, G>(
    frame: &mut ratatui::Frame<'_>,
    area: ratatui::layout::Rect,
    replay: &BacktestReplay<S, G>,
    settings: &PlaybackSettings,
) where
    S: Strategy,
    G: PropRuleGuard,
{
    let body = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(58), Constraint::Percentage(42)])
        .split(area);
    let left = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Percentage(58), Constraint::Percentage(42)])
        .split(body[0]);
    let right = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
        .split(body[1]);

    render_price_panel(frame, left[0], replay, settings);
    frame.render_widget(candles_panel(replay, settings), left[1]);
    frame.render_widget(summary_panel(replay), right[0]);
    frame.render_widget(events_panel(replay, settings), right[1]);
}

fn draw_signal_feed_body(
    frame: &mut ratatui::Frame<'_>,
    area: ratatui::layout::Rect,
    snapshot: &OperatorSnapshot,
    feed_offset: &mut usize,
) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(8), Constraint::Min(8)])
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
    let run_panel = Paragraph::new(run_text)
        .block(Block::default().borders(Borders::ALL).title("Latest Backtest"));
    frame.render_widget(run_panel, chunks[0]);

    let max_offset =
        snapshot.signal_cards.len().saturating_sub(max_visible_cards(chunks[1]).max(1));
    *feed_offset = (*feed_offset).min(max_offset);
    draw_signal_feed(frame, chunks[1], snapshot, *feed_offset);
}

fn render_price_panel<S, G>(
    frame: &mut ratatui::Frame<'_>,
    area: ratatui::layout::Rect,
    replay: &BacktestReplay<S, G>,
    settings: &PlaybackSettings,
) where
    S: Strategy,
    G: PropRuleGuard,
{
    let bars = replay.visible_bars(settings.chart_window.max(1));
    if bars.is_empty() {
        frame.render_widget(
            Paragraph::new("Replay will start once the first candle is processed.")
                .block(Block::default().borders(Borders::ALL).title("Price")),
            area,
        );
        return;
    }

    let points = close_points(bars);
    let y_bounds = price_bounds(bars);
    let first_label =
        bars.first().map(|bar| bar.timestamp.format("%H:%M").to_string()).unwrap_or_default();
    let last_label =
        bars.last().map(|bar| bar.timestamp.format("%H:%M").to_string()).unwrap_or_default();
    let x_max = points.last().map(|point| point.0).unwrap_or(1.0).max(1.0);

    frame.render_widget(
        Chart::new(vec![
            Dataset::default()
                .name("close")
                .marker(symbols::Marker::Braille)
                .graph_type(GraphType::Line)
                .style(Style::default().fg(Color::Yellow))
                .data(&points),
        ])
        .block(Block::default().borders(Borders::ALL).title("Price"))
        .x_axis(
            Axis::default()
                .bounds([0.0, x_max])
                .labels(vec![Span::raw(first_label), Span::raw(last_label)]),
        )
        .y_axis(Axis::default().bounds(y_bounds).labels(vec![
            Span::raw(format!("{:.2}", y_bounds[0])),
            Span::raw(format!("{:.2}", y_bounds[1])),
        ])),
        area,
    );
}

fn candles_panel<S, G>(
    replay: &BacktestReplay<S, G>,
    settings: &PlaybackSettings,
) -> Paragraph<'static>
where
    S: Strategy,
    G: PropRuleGuard,
{
    let lines = candle_lines(replay.visible_bars(settings.candle_list_len.max(1)));

    Paragraph::new(Text::from(lines))
        .block(Block::default().borders(Borders::ALL).title("Recent Candles"))
        .wrap(Wrap { trim: false })
}

fn summary_panel<S, G>(replay: &BacktestReplay<S, G>) -> Paragraph<'static>
where
    S: Strategy,
    G: PropRuleGuard,
{
    let metrics = replay.metrics();
    let request = replay.request();
    let execution = replay.execution_state();
    let risk = replay.latest_risk();
    let latest_bar = replay.latest_bar();
    let position = match execution.position {
        Some(position) => format!(
            "{} {} @ {:.2}",
            position_label(position.side),
            position.contract,
            position.average_price
        ),
        None => "Flat".to_string(),
    };
    let latest_signal = replay
        .latest_decision()
        .map(latest_signal_summary)
        .unwrap_or_else(|| "No signal on the latest candle.".to_string());

    let lines = vec![
        Line::from(format!("Strategy: {}", replay.strategy_name())),
        Line::from(format!(
            "Range: {} -> {}",
            request.start.format("%Y-%m-%d %H:%M"),
            request.end.format("%Y-%m-%d %H:%M")
        )),
        Line::from(format!(
            "Current candle: {}",
            latest_bar
                .map(format_bar_summary)
                .unwrap_or_else(|| "waiting for first bar".to_string())
        )),
        Line::from(format!("Position: {position}")),
        Line::from(format!(
            "PnL: realized {:.2} | unrealized {:.2} | drawdown {:.2}",
            metrics.realized_pnl, metrics.unrealized_pnl, metrics.max_drawdown
        )),
        Line::from(format!(
            "Risk: open {}/{} | buffer {:.2} | trading {}",
            risk.open_contracts,
            risk.max_contracts,
            risk.remaining_loss_buffer,
            if risk.trading_enabled { "enabled" } else { "disabled" }
        )),
        Line::from(format!(
            "Signals: {} generated | {} blocked | {} orders | {} trades closed",
            metrics.generated_signals,
            metrics.blocked_signals,
            metrics.executed_orders,
            metrics.closed_trades
        )),
        Line::from(format!("Latest signal: {latest_signal}")),
    ];

    Paragraph::new(Text::from(lines))
        .block(Block::default().borders(Borders::ALL).title("Strategy State"))
        .wrap(Wrap { trim: true })
}

fn events_panel<S, G>(
    replay: &BacktestReplay<S, G>,
    settings: &PlaybackSettings,
) -> Paragraph<'static>
where
    S: Strategy,
    G: PropRuleGuard,
{
    let lines = event_lines(replay.events(), settings.event_list_len.max(1));

    Paragraph::new(Text::from(lines))
        .block(Block::default().borders(Borders::ALL).title("Signal Log"))
        .wrap(Wrap { trim: true })
}

fn close_points(bars: &[Bar]) -> Vec<(f64, f64)> {
    bars.iter().enumerate().map(|(index, bar)| (index as f64, bar.close)).collect()
}

fn price_bounds(bars: &[Bar]) -> [f64; 2] {
    let min = bars.iter().map(|bar| bar.low).fold(f64::INFINITY, f64::min);
    let max = bars.iter().map(|bar| bar.high).fold(f64::NEG_INFINITY, f64::max);
    let padding = ((max - min) * 0.1).max(1.0);

    if min.is_finite() && max.is_finite() { [min - padding, max + padding] } else { [0.0, 1.0] }
}

fn candle_lines(bars: &[Bar]) -> Vec<Line<'static>> {
    if bars.is_empty() {
        return vec![Line::from("No candles processed yet.")];
    }

    let last_index = bars.len().saturating_sub(1);
    bars.iter()
        .enumerate()
        .map(|(index, bar)| {
            let marker = if index == last_index { '>' } else { ' ' };
            let direction = if bar.close >= bar.open { '+' } else { '-' };

            Line::from(format!(
                "{marker}{direction} {} O:{:.2} H:{:.2} L:{:.2} C:{:.2} V:{}",
                bar.timestamp.format("%H:%M:%S"),
                bar.open,
                bar.high,
                bar.low,
                bar.close,
                bar.volume
            ))
        })
        .collect()
}

fn event_lines(events: &[ReplayEvent], limit: usize) -> Vec<Line<'static>> {
    if events.is_empty() {
        return vec![Line::from("No signals generated yet.")];
    }

    events
        .iter()
        .rev()
        .take(limit)
        .map(|event| {
            let details = if event.details.is_empty() {
                String::new()
            } else {
                format!(" | {}", event.details.join("; "))
            };

            Line::from(format!(
                "{} {}{}",
                event.timestamp.format("%H:%M:%S"),
                event.headline,
                details
            ))
        })
        .collect()
}

fn latest_signal_summary(decision: &tradebot_engine::SignalDecision) -> String {
    let signal = &decision.recommendation.signal;
    let status = if decision.guard_decision.allowed { "executed" } else { "blocked" };

    format!(
        "{} {} at {:.2} ({status})",
        signal_side_label(signal.side),
        decision.recommendation.tradable_contract,
        decision.recommendation.entry_reference
    )
}

fn format_bar_summary(bar: &Bar) -> String {
    format!(
        "{} O:{:.2} H:{:.2} L:{:.2} C:{:.2} V:{}",
        bar.timestamp.format("%Y-%m-%d %H:%M:%S"),
        bar.open,
        bar.high,
        bar.low,
        bar.close,
        bar.volume
    )
}

fn signal_side_label(side: SignalSide) -> &'static str {
    match side {
        SignalSide::Long => "Long",
        SignalSide::Short => "Short",
    }
}

fn position_label(side: PositionSide) -> &'static str {
    match side {
        PositionSide::Long => "Long",
        PositionSide::Short => "Short",
    }
}

fn format_duration(duration: std::time::Duration) -> String {
    if duration.as_millis() % 1000 == 0 {
        format!("{}s", duration.as_secs())
    } else {
        format!("{}ms", duration.as_millis())
    }
}

#[cfg(test)]
mod tests {
    use super::{candle_lines, event_lines, price_bounds};
    use chrono::{TimeZone, Utc};
    use tradebot_backtest::ReplayEvent;
    use tradebot_domain::{Bar, ContractRoot, InstrumentId, Timeframe};

    #[test]
    fn price_bounds_expand_flat_series() {
        let bar = Bar {
            instrument: InstrumentId::Continuous(ContractRoot::Mes),
            root: ContractRoot::Mes,
            timeframe: Timeframe::OneMinute,
            timestamp: Utc.with_ymd_and_hms(2026, 3, 9, 14, 0, 0).unwrap(),
            open: 5000.0,
            high: 5000.0,
            low: 5000.0,
            close: 5000.0,
            volume: 10,
        };

        assert_eq!(price_bounds(&[bar]), [4999.0, 5001.0]);
    }

    #[test]
    fn event_lines_limit_newest_entries() {
        let events = vec![
            ReplayEvent {
                timestamp: Utc.with_ymd_and_hms(2026, 3, 9, 14, 0, 0).unwrap(),
                headline: "first".into(),
                details: vec!["a".into()],
            },
            ReplayEvent {
                timestamp: Utc.with_ymd_and_hms(2026, 3, 9, 14, 1, 0).unwrap(),
                headline: "second".into(),
                details: vec!["b".into()],
            },
        ];

        let lines = event_lines(&events, 1);

        assert_eq!(lines.len(), 1);
        assert!(lines[0].to_string().contains("second"));
    }

    #[test]
    fn newest_candle_is_marked() {
        let bars = vec![
            Bar {
                instrument: InstrumentId::Continuous(ContractRoot::Mes),
                root: ContractRoot::Mes,
                timeframe: Timeframe::OneMinute,
                timestamp: Utc.with_ymd_and_hms(2026, 3, 9, 14, 0, 0).unwrap(),
                open: 5000.0,
                high: 5001.0,
                low: 4999.0,
                close: 5000.5,
                volume: 10,
            },
            Bar {
                instrument: InstrumentId::Continuous(ContractRoot::Mes),
                root: ContractRoot::Mes,
                timeframe: Timeframe::OneMinute,
                timestamp: Utc.with_ymd_and_hms(2026, 3, 9, 14, 1, 0).unwrap(),
                open: 5000.5,
                high: 5002.0,
                low: 5000.0,
                close: 5001.0,
                volume: 12,
            },
        ];

        let lines = candle_lines(&bars);

        assert!(lines[1].to_string().starts_with(">+"));
    }
}
