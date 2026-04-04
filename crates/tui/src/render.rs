use crate::render_optimization::{draw_strategy_optimization_body, walk_forward_summary_line};
use crate::render_runs::draw_runs_body;
use crate::{
    bar_aggregation::{ActiveTradeLevels, ChartBar, aggregate_chart_bars},
    candlestick_chart::CandlestickChart,
    paper_trading_tab::PaperTradingState,
    render_leaderboard::draw_strategy_leaderboard_body,
    render_paper::draw_paper_trading_body,
    render_settings::draw_settings_tab_body,
    render_signal_feed::draw_signal_feed_body,
    render_support::{status_panel, tab_bar},
    replay::{ActiveTab, PlaybackSettings, PlaybackState},
    replay_compare::ReplayCompareState,
    run_comparison::RunComparisonState,
    settings_tab::SettingsTabState,
    strategy_catalog::strategy_config_overview_lines,
    strategy_form::StrategyFormState,
    strategy_leaderboard::StrategyLeaderboardState,
    strategy_optimization::StrategyOptimizationState,
    trades_tab::TradesTabState,
};
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    prelude::Stylize,
    style::{Color, Style},
    text::{Line, Span, Text},
    widgets::{Block, Borders, Paragraph, Scrollbar, ScrollbarOrientation, ScrollbarState, Wrap},
};
use tradebot_backtest::{BacktestReplay, ExecutedTrade, ReplayEvent};
use tradebot_domain::{Bar, PositionSide, SignalSide};
use tradebot_engine::PropRuleGuard;
use tradebot_storage::OperatorSnapshot;
use tradebot_strategy_sdk::{Strategy, StrategyOverlaySnapshot};

#[cfg(test)]
use crate::render_support::replay_compare_summary;

pub(crate) fn draw_tui<S, G>(
    frame: &mut ratatui::Frame<'_>,
    replay: &BacktestReplay<S, G>,
    snapshot: &OperatorSnapshot,
    settings: &PlaybackSettings,
    playback: &PlaybackState,
    strategy_form: &StrategyFormState,
    optimization_form: &StrategyOptimizationState,
    trades_tab: &TradesTabState,
    run_comparison: &RunComparisonState,
    strategy_leaderboard: &StrategyLeaderboardState,
    paper_trading: &PaperTradingState,
    settings_tab: &SettingsTabState,
    compare_state: &ReplayCompareState,
    active_tab: ActiveTab,
    feed_offset: &mut usize,
) where
    S: Strategy,
    G: PropRuleGuard,
{
    let layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(6), Constraint::Min(12)])
        .split(frame.size());
    let header = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(3), Constraint::Length(3)])
        .split(layout[0]);

    frame.render_widget(tab_bar(active_tab), header[0]);
    frame.render_widget(
        status_panel(
            replay,
            snapshot,
            playback,
            strategy_form,
            optimization_form,
            trades_tab,
            run_comparison,
            strategy_leaderboard,
            paper_trading,
            settings_tab,
            compare_state,
            active_tab,
        ),
        header[1],
    );

    match active_tab {
        ActiveTab::Replay => draw_replay_body(
            frame,
            layout[1],
            replay,
            settings,
            strategy_form,
            optimization_form,
            compare_state,
        ),
        ActiveTab::Strategy => draw_strategy_body(frame, layout[1], strategy_form),
        ActiveTab::StrategyOptimization => {
            draw_strategy_optimization_body(frame, layout[1], optimization_form)
        }
        ActiveTab::Trades => draw_trades_body(frame, layout[1], replay, trades_tab),
        ActiveTab::Runs => draw_runs_body(frame, layout[1], run_comparison),
        ActiveTab::Leaderboard => {
            draw_strategy_leaderboard_body(frame, layout[1], strategy_leaderboard)
        }
        ActiveTab::PaperTrading => draw_paper_trading_body(frame, layout[1], paper_trading),
        ActiveTab::Settings => draw_settings_tab_body(frame, layout[1], settings_tab),
        ActiveTab::SignalFeed => draw_signal_feed_body(frame, layout[1], snapshot, feed_offset),
    }
}

pub(crate) fn draw_scrollable_text_panel(
    frame: &mut ratatui::Frame<'_>,
    area: Rect,
    title: &str,
    lines: Vec<Line<'static>>,
    requested_scroll_offset: usize,
    focused: bool,
) {
    let block = Block::default().borders(Borders::ALL).title(title).border_style(if focused {
        Style::default().fg(Color::Yellow).bold()
    } else {
        Style::default()
    });
    let inner = block.inner(area);
    frame.render_widget(block, area);

    if inner.width == 0 || inner.height == 0 {
        return;
    }

    let text = Text::from(lines);
    let content_height = rendered_text_height(&text, inner.width.saturating_sub(1).max(1));
    let viewport_height = inner.height as usize;
    let max_scroll = content_height.saturating_sub(viewport_height);
    let scroll_offset = requested_scroll_offset.min(max_scroll);
    let has_scrollbar = content_height > viewport_height && inner.width > 1;

    let content_area = if has_scrollbar {
        Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Min(0), Constraint::Length(1)])
            .split(inner)[0]
    } else {
        inner
    };

    frame.render_widget(
        Paragraph::new(text).wrap(Wrap { trim: false }).scroll((scroll_offset as u16, 0)),
        content_area,
    );

    if has_scrollbar {
        let scrollbar_area = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Min(0), Constraint::Length(1)])
            .split(inner)[1];
        let mut scrollbar_state = ScrollbarState::new(content_height).position(scroll_offset);
        frame.render_stateful_widget(
            Scrollbar::default()
                .orientation(ScrollbarOrientation::VerticalRight)
                .begin_symbol(None)
                .end_symbol(None),
            scrollbar_area,
            &mut scrollbar_state,
        );
    }
}

fn rendered_text_height(text: &Text<'_>, width: u16) -> usize {
    let width = width.max(1) as usize;
    text.lines
        .iter()
        .map(|line| {
            let line_width =
                line.spans.iter().map(|span| span.content.chars().count()).sum::<usize>();
            line_width.max(1).div_ceil(width)
        })
        .sum::<usize>()
}

fn draw_replay_body<S, G>(
    frame: &mut ratatui::Frame<'_>,
    area: ratatui::layout::Rect,
    replay: &BacktestReplay<S, G>,
    settings: &PlaybackSettings,
    strategy_form: &StrategyFormState,
    optimization_form: &StrategyOptimizationState,
    compare_state: &ReplayCompareState,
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
        .constraints([Constraint::Length(16), Constraint::Length(12), Constraint::Min(8)])
        .split(body[1]);

    let chart_bars = chart_bars_for_render(replay, settings, strategy_form, compare_state);
    let active_trade = active_trade_levels(replay);
    let strategy_overlay = replay.strategy_overlay();

    render_price_panel(
        frame,
        left[0],
        &chart_bars,
        Some(&strategy_overlay),
        strategy_form.chart_timeframe().minutes(),
        compare_state.is_enabled(),
        active_trade,
    );
    frame.render_widget(candles_panel(&chart_bars, settings), left[1]);
    frame.render_widget(
        summary_panel(replay, strategy_form, optimization_form, compare_state),
        right[0],
    );
    frame.render_widget(signal_explanation_panel(replay), right[1]);
    frame.render_widget(events_panel(replay, settings), right[2]);
}

fn draw_trades_body<S, G>(
    frame: &mut ratatui::Frame<'_>,
    area: ratatui::layout::Rect,
    replay: &BacktestReplay<S, G>,
    trades_tab: &TradesTabState,
) where
    S: Strategy,
    G: PropRuleGuard,
{
    let chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(42), Constraint::Percentage(58)])
        .split(area);
    let trades = replay.trades();

    let list_lines = if trades.is_empty() {
        vec![Line::from("No closed trades yet. Open and exit a paper trade to inspect it here.")]
    } else {
        trades
            .iter()
            .rev()
            .enumerate()
            .flat_map(|(display_index, trade)| {
                let actual_index = trades.len().saturating_sub(1).saturating_sub(display_index);
                let selected = actual_index == trades_tab.selected_index();
                let prefix = if selected { "> " } else { "  " };
                let style = if selected {
                    Style::default().fg(Color::Yellow).bold()
                } else {
                    Style::default()
                };

                vec![
                    Line::from(format!(
                        "{prefix}{} {} {} -> {:.2}",
                        trade.entry_time.format("%m-%d %H:%M"),
                        position_label(trade.side),
                        trade.contract,
                        trade.realized_pnl
                    ))
                    .style(style),
                    Line::from(format!(
                        "    exit {} | hold {} | reason {}",
                        trade.exit_time.format("%m-%d %H:%M"),
                        trade_duration_label(trade),
                        trade.exit_reason
                    )),
                    Line::from(""),
                ]
            })
            .collect()
    };

    frame.render_widget(
        Paragraph::new(Text::from(list_lines))
            .block(Block::default().borders(Borders::ALL).title("Closed Trades"))
            .wrap(Wrap { trim: false }),
        chunks[0],
    );

    let detail_lines = trades
        .get(trades_tab.selected_index())
        .map(trade_detail_lines)
        .unwrap_or_else(|| vec![Line::from("Select a closed trade to inspect it.")]);
    frame.render_widget(
        Paragraph::new(Text::from(detail_lines))
            .block(Block::default().borders(Borders::ALL).title("Trade Detail"))
            .wrap(Wrap { trim: false }),
        chunks[1],
    );
}

fn draw_strategy_body(
    frame: &mut ratatui::Frame<'_>,
    area: ratatui::layout::Rect,
    strategy_form: &StrategyFormState,
) {
    let mut lines = vec![
        Line::from(format!(
            "Active strategy: {} (press s to switch)",
            strategy_form.strategy_config().strategy_name()
        ))
        .style(Style::default().fg(Color::Cyan).bold()),
        Line::from(""),
    ];
    lines.extend(strategy_form.field_views().into_iter().flat_map(|field| {
        let prefix = if field.selected { "> " } else { "  " };
        let label = if field.selected {
            Line::from(format!("{prefix}{}: {}", field.label, field.value))
                .style(Style::default().fg(Color::Yellow).bold())
        } else {
            Line::from(format!("{prefix}{}: {}", field.label, field.value))
        };
        let hint = Line::from(field.hint);

        vec![label, hint]
    }));

    frame.render_widget(
        Paragraph::new(Text::from(lines))
            .block(Block::default().borders(Borders::ALL).title(strategy_form.title()))
            .wrap(Wrap { trim: false }),
        area,
    );
}

fn render_price_panel(
    frame: &mut ratatui::Frame<'_>,
    area: ratatui::layout::Rect,
    chart_bars: &[ChartBar],
    strategy_overlay: Option<&StrategyOverlaySnapshot>,
    chart_interval_minutes: usize,
    compare_enabled: bool,
    active_trade: Option<ActiveTradeLevels>,
) {
    frame.render_widget(
        CandlestickChart::new(
            chart_bars,
            strategy_overlay,
            chart_interval_minutes,
            compare_enabled,
            active_trade,
        ),
        area,
    );
}

fn candles_panel(chart_bars: &[ChartBar], settings: &PlaybackSettings) -> Paragraph<'static> {
    let lines = candle_lines(chart_bars, settings.candle_list_len.max(1));

    Paragraph::new(Text::from(lines))
        .block(Block::default().borders(Borders::ALL).title("Recent Candles"))
        .wrap(Wrap { trim: false })
}

fn summary_panel<S, G>(
    replay: &BacktestReplay<S, G>,
    strategy_form: &StrategyFormState,
    optimization_form: &StrategyOptimizationState,
    compare_state: &ReplayCompareState,
) -> Paragraph<'static>
where
    S: Strategy,
    G: PropRuleGuard,
{
    let metrics = replay.metrics();
    let request = replay.request();
    let execution = replay.execution_state();
    let risk = replay.latest_risk();
    let latest_bar = replay.latest_bar();
    let simulation = replay.simulation_settings();
    let position = match execution.position {
        Some(ref position) => format!(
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

    let mut lines = vec![Line::from(format!("Strategy: {}", replay.strategy_name()))];
    lines.extend(
        strategy_config_overview_lines(strategy_form.strategy_config()).into_iter().map(Line::from),
    );
    lines.extend([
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
            "Account: balance {:.2} | initial {:.2}",
            execution.account_balance(),
            execution.initial_balance
        )),
        Line::from(format!(
            "PnL: gross {:.2} | net {:.2} | unrealized {:.2}",
            metrics.gross_realized_pnl, metrics.realized_pnl, metrics.unrealized_pnl
        )),
        Line::from(format!(
            "Costs: commissions {:.2} | drawdown {:.2}",
            metrics.commissions_paid, metrics.max_drawdown
        )),
        Line::from(format!(
            "Trade quality: win {:.1}% | expectancy {:.2} | profit factor {:.2} | payoff {:.2}",
            metrics.trade_quality.win_rate,
            metrics.trade_quality.expectancy,
            metrics.trade_quality.profit_factor,
            metrics.trade_quality.payoff_ratio
        )),
        Line::from(format!(
            "Streaks: max wins {} | max losses {}",
            metrics.trade_quality.max_win_streak, metrics.trade_quality.max_loss_streak
        )),
        Line::from(format!(
            "Replay defaults: mode {} | size {} | fallback stop {:.2} | fallback target {:.2} | slip {:.2} | fee {:.2}",
            human_execution_mode(simulation.execution_mode),
            simulation.order_size.max(1),
            simulation.stop_loss_points,
            simulation.take_profit_points,
            simulation.slippage_points,
            simulation.commission_per_contract
        )),
        Line::from(format!(
            "Guard: max {} | loss {:.2} | flatten {} | route {}",
            simulation.max_contracts.max(1),
            simulation.daily_loss_limit,
            simulation.flatten_deadline_utc.format("%H:%M:%S"),
            if simulation.require_delivery_channel { "required" } else { "optional" }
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
        trade_summary_line(replay),
        walk_forward_summary_line(optimization_form),
        replay_summary_compare_line(compare_state),
        replay_summary_legend_line(compare_state),
        Line::from(format!("Latest signal: {latest_signal}")),
    ]);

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

fn signal_explanation_panel<S, G>(replay: &BacktestReplay<S, G>) -> Paragraph<'static>
where
    S: Strategy,
    G: PropRuleGuard,
{
    Paragraph::new(Text::from(latest_signal_detail_lines(
        replay.latest_decision(),
        replay.latest_bar(),
    )))
    .block(Block::default().borders(Borders::ALL).title("Signal Explanation"))
    .wrap(Wrap { trim: true })
}

fn candle_lines(bars: &[ChartBar], limit: usize) -> Vec<Line<'static>> {
    if bars.is_empty() {
        return vec![Line::from("No candles processed yet.")];
    }

    let window = &bars[bars.len().saturating_sub(limit)..];
    let last_index = window.len().saturating_sub(1);
    window
        .iter()
        .enumerate()
        .map(|(index, bar)| {
            let marker = if index == last_index { '>' } else { ' ' };
            let direction = if bar.close >= bar.open { '+' } else { '-' };
            let direction_color = if bar.close >= bar.open { Color::Green } else { Color::Red };

            Line::from(vec![
                Span::raw(format!("{marker}")),
                Span::styled(format!("{direction}"), Style::default().fg(direction_color)),
                Span::raw(format!(
                    " {} O:{:.2} H:{:.2} L:{:.2} C:{:.2} V:{}",
                    bar.timestamp.format("%H:%M:%S"),
                    bar.open,
                    bar.high,
                    bar.low,
                    bar.close,
                    bar.volume
                )),
            ])
        })
        .collect()
}

fn chart_bars_for_render<S, G>(
    replay: &BacktestReplay<S, G>,
    settings: &PlaybackSettings,
    strategy_form: &StrategyFormState,
    compare_state: &ReplayCompareState,
) -> Vec<ChartBar>
where
    S: Strategy,
    G: PropRuleGuard,
{
    let source_window = settings.chart_window.max(1) * strategy_form.chart_timeframe().minutes();
    let raw_bars = replay.visible_bars(source_window);

    aggregate_chart_bars(
        raw_bars,
        replay.recommendations(),
        compare_state.active_overlay(),
        replay.trades(),
        strategy_form.chart_timeframe(),
    )
}

fn replay_summary_compare_line(compare_state: &ReplayCompareState) -> Line<'static> {
    let Some(overlay) = compare_state.overlay() else {
        return if compare_state.is_available() {
            Line::from("Compare: press c to build the side-by-side marker overlay on demand.")
        } else {
            Line::from("Compare: apply an optimized candidate to unlock side-by-side markers.")
        };
    };
    let status = if compare_state.is_enabled() { "on" } else { "off" };

    Line::from(format!(
        "Compare: {status} | {base} {base_count} raw signals | {candidate} {candidate_count} raw signals",
        base = overlay.base_label,
        base_count = overlay.base_signals.len(),
        candidate = overlay.candidate_label,
        candidate_count = overlay.candidate_signals.len()
    ))
}

fn replay_summary_legend_line(compare_state: &ReplayCompareState) -> Line<'static> {
    if compare_state.is_available() && compare_state.overlay().is_none() {
        return Line::from(
            "Chart legend: replay markers B/S. Compare markers load when you press c.",
        );
    }

    if !compare_state.is_enabled() {
        return Line::from(
            "Chart legend: replay markers B/S. Press c to toggle compare when available.",
        );
    }

    let Some(overlay) = compare_state.overlay() else {
        return Line::from(
            "Chart legend: replay markers B/S. Press c to toggle compare when available.",
        );
    };

    Line::from(format!(
        "Chart legend: {base} b/s | {candidate} B/S",
        base = overlay.base_label,
        candidate = overlay.candidate_label
    ))
}

fn active_trade_levels<S, G>(replay: &BacktestReplay<S, G>) -> Option<ActiveTradeLevels>
where
    S: Strategy,
    G: PropRuleGuard,
{
    let execution = replay.execution_state();

    execution.position.as_ref().map(|position| ActiveTradeLevels {
        entry_price: position.average_price,
        stop_loss: execution.active_stop_loss,
        take_profit: execution.active_take_profit,
    })
}

fn human_execution_mode(mode: tradebot_domain::ReplayExecutionMode) -> &'static str {
    match mode {
        tradebot_domain::ReplayExecutionMode::VisualStrategyOnly => "visual",
        tradebot_domain::ReplayExecutionMode::FullExecutionConstraints => "full",
    }
}

fn trade_summary_line<S, G>(replay: &BacktestReplay<S, G>) -> Line<'static>
where
    S: Strategy,
    G: PropRuleGuard,
{
    let execution = replay.execution_state();
    let open_trade = match execution.position {
        Some(position) => {
            let opened_at = execution
                .position_opened_at
                .map(|timestamp| timestamp.format("%H:%M").to_string())
                .unwrap_or_else(|| "--:--".to_string());
            format!(
                "open {} {} @ {:.2} since {}",
                position_label(position.side),
                position.contract,
                position.average_price,
                opened_at
            )
        }
        None => "open flat".to_string(),
    };
    let last_closed = replay
        .trades()
        .last()
        .map(|trade| {
            format!(
                "last {} {} {} {:.2}",
                trade.exit_time.format("%H:%M"),
                position_label(trade.side),
                trade.exit_reason,
                trade.realized_pnl
            )
        })
        .unwrap_or_else(|| "last none".to_string());

    Line::from(format!(
        "Trade summary: {open_trade} | {last_closed} | realized {:.2} | unrealized {:.2}",
        execution.realized_pnl, execution.unrealized_pnl
    ))
}

fn trade_detail_lines(trade: &ExecutedTrade) -> Vec<Line<'static>> {
    vec![
        Line::from(format!("{} {} {}", position_label(trade.side), trade.contract, trade.quantity))
            .style(Style::default().fg(Color::Yellow).bold()),
        Line::from(format!(
            "Entry: {} @ {:.2}",
            trade.entry_time.format("%Y-%m-%d %H:%M"),
            trade.entry_price
        )),
        Line::from(format!(
            "Exit: {} @ {:.2}",
            trade.exit_time.format("%Y-%m-%d %H:%M"),
            trade.exit_price
        )),
        Line::from(format!("Active for: {}", trade_duration_label(trade))),
        Line::from(format!("Reason: {}", trade.exit_reason)),
        Line::from(format!(
            "Gross {:.2} | Fees {:.2} | Net {:.2}",
            trade.gross_realized_pnl, trade.commissions_paid, trade.realized_pnl
        )),
    ]
}

pub(crate) fn button_line(prefix: &str, label: &str, selected: bool, tone: Color) -> Line<'static> {
    Line::from(vec![
        Span::raw(prefix.to_string()),
        Span::styled(
            format!("[ {label} ]"),
            if selected {
                Style::default().fg(Color::Black).bg(Color::Yellow).bold()
            } else {
                Style::default().fg(Color::White).bg(tone).bold()
            },
        ),
    ])
}

fn trade_duration_label(trade: &ExecutedTrade) -> String {
    let hold_seconds = trade.exit_time.signed_duration_since(trade.entry_time).num_seconds().max(0);
    let hours = hold_seconds / 3600;
    let minutes = (hold_seconds % 3600) / 60;
    let seconds = hold_seconds % 60;

    if hours > 0 {
        format!("{hours}h {minutes}m")
    } else if minutes > 0 {
        format!("{minutes}m {seconds}s")
    } else {
        format!("{seconds}s")
    }
}

#[allow(dead_code)]
fn centered_rect(
    percent_x: u16,
    percent_y: u16,
    area: ratatui::layout::Rect,
) -> ratatui::layout::Rect {
    let popup_layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(area);

    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(popup_layout[1])[1]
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

fn latest_signal_detail_lines(
    decision: Option<&tradebot_engine::SignalDecision>,
    latest_bar: Option<&Bar>,
) -> Vec<Line<'static>> {
    let Some(decision) = decision else {
        return vec![
            Line::from("No signal on the latest candle.")
                .style(Style::default().fg(Color::Yellow).bold()),
            Line::from(match latest_bar {
                Some(bar) => format!(
                    "Latest candle {} closed without triggering the strategy.",
                    bar.timestamp.format("%Y-%m-%d %H:%M:%S")
                ),
                None => "Replay is waiting for the first candle.".to_string(),
            }),
        ];
    };

    let signal = &decision.recommendation.signal;
    let recommendation = &decision.recommendation;
    let status = if decision.guard_decision.allowed { "Allowed" } else { "Blocked" };
    let status_style = if decision.guard_decision.allowed {
        Style::default().fg(Color::Green).bold()
    } else {
        Style::default().fg(Color::LightRed).bold()
    };
    let guard_summary = if decision.guard_decision.reasons.is_empty() {
        "No guard blockers on this signal.".to_string()
    } else {
        format!("Guard blockers: {}", decision.guard_decision.reasons.join(" | "))
    };
    let execution_summary = if decision.execution_report.notes.is_empty() {
        "Execution notes: none".to_string()
    } else {
        format!("Execution notes: {}", decision.execution_report.notes.join(" | "))
    };
    let routes = if recommendation.channels.is_empty() {
        "none".to_string()
    } else {
        recommendation
            .channels
            .iter()
            .map(|channel| format!("{channel:?}"))
            .collect::<Vec<_>>()
            .join(", ")
    };

    vec![
        Line::from(vec![
            Span::raw("Status: "),
            Span::styled(status, status_style),
            Span::raw(format!(
                " | {} {} @ {:.2}",
                signal_side_label(signal.side),
                recommendation.tradable_contract,
                recommendation.entry_reference
            )),
        ]),
        Line::from(format!(
            "Generated: {} | confidence {:.2}",
            signal.generated_at.format("%Y-%m-%d %H:%M:%S"),
            signal.confidence
        )),
        Line::from(format!("Rationale: {}", signal.rationale)),
        Line::from(format!(
            "Bracket: stop {} | target {}",
            recommendation
                .stop_loss
                .map(|value| format!("{value:.2}"))
                .unwrap_or_else(|| "off".to_string()),
            recommendation
                .take_profit
                .map(|value| format!("{value:.2}"))
                .unwrap_or_else(|| "off".to_string())
        )),
        Line::from(format!(
            "Delivery: routes {routes} | manual ack {} | order intents {}",
            if recommendation.manual_ack_required { "yes" } else { "no" },
            decision.execution_report.order_intents.len()
        )),
        Line::from(guard_summary),
        Line::from(execution_summary),
    ]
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

#[cfg(test)]
fn format_bars_per_second(duration: std::time::Duration) -> String {
    format_rate(1.0 / duration.as_secs_f64())
}

#[cfg(test)]
fn format_rate(rate: f64) -> String {
    let formatted = format!("{rate:.2}");

    formatted.trim_end_matches('0').trim_end_matches('.').to_string()
}

#[cfg(test)]
mod tests {
    use super::{
        candle_lines, event_lines, format_bars_per_second, format_rate,
        replay_summary_compare_line, replay_summary_legend_line,
    };
    use crate::bar_aggregation::ChartBar;
    use crate::render_support::replay_compare_summary;
    use crate::replay_compare::{ReplayCompareOverlay, ReplayCompareState, ReplaySignalMarker};
    use crate::strategy_form::ReplayStrategyConfig;
    use chrono::{TimeZone, Utc};
    use std::time::Duration;
    use tradebot_backtest::ReplayEvent;
    use tradebot_domain::SignalSide;
    use tradebot_strategy_sdk::FairValueGapConfig;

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
            chart_bar(
                Utc.with_ymd_and_hms(2026, 3, 9, 14, 0, 0).unwrap(),
                5000.0,
                5001.0,
                4999.0,
                5000.5,
                10,
            ),
            chart_bar(
                Utc.with_ymd_and_hms(2026, 3, 9, 14, 1, 0).unwrap(),
                5000.5,
                5002.0,
                5000.0,
                5001.0,
                12,
            ),
        ];

        let lines = candle_lines(&bars, 10);

        assert!(lines[1].to_string().starts_with(">+"));
    }

    #[test]
    fn speed_is_shown_as_bars_per_second() {
        assert_eq!(format_bars_per_second(Duration::from_millis(1000)), "1");
        assert_eq!(format_bars_per_second(Duration::from_millis(500)), "2");
        assert_eq!(format_bars_per_second(Duration::from_millis(2500)), "0.4");
        assert_eq!(format_rate(12345.678), "12345.68");
    }

    #[test]
    fn replay_compare_copy_reflects_counts_and_mode() {
        let mut compare_state = ReplayCompareState::default();
        compare_state.set_overlay(test_compare_overlay());

        assert!(replay_compare_summary(&compare_state).contains("Compare on"));
        assert!(replay_summary_compare_line(&compare_state).to_string().contains("Previous 1"));
        assert!(replay_summary_legend_line(&compare_state).to_string().contains("b/s"));

        compare_state.toggle();
        assert!(replay_compare_summary(&compare_state).contains("Compare off"));
    }

    fn chart_bar(
        timestamp: chrono::DateTime<Utc>,
        open: f64,
        high: f64,
        low: f64,
        close: f64,
        volume: u64,
    ) -> ChartBar {
        ChartBar {
            timestamp,
            open,
            high,
            low,
            close,
            volume,
            replay_signal_marker: None,
            compare_base_marker: None,
            compare_candidate_marker: None,
            trade_entry_marker: None,
            trade_exit_marker: None,
        }
    }

    fn test_compare_overlay() -> ReplayCompareOverlay {
        ReplayCompareOverlay {
            base_label: "Previous".to_string(),
            candidate_label: "Optimized".to_string(),
            base_config: ReplayStrategyConfig::FairValueGap(FairValueGapConfig::default()),
            candidate_config: ReplayStrategyConfig::FairValueGap(FairValueGapConfig::default()),
            base_signals: vec![ReplaySignalMarker {
                generated_at: Utc.with_ymd_and_hms(2026, 3, 9, 14, 0, 0).unwrap(),
                side: SignalSide::Long,
            }],
            candidate_signals: vec![ReplaySignalMarker {
                generated_at: Utc.with_ymd_and_hms(2026, 3, 9, 14, 1, 0).unwrap(),
                side: SignalSide::Short,
            }],
        }
    }
}
