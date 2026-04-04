use crate::{
    bar_aggregation::{ActiveTradeLevels, ChartBar, aggregate_chart_bars},
    candlestick_chart::CandlestickChart,
    paper_trading_tab::PaperTradingState,
    replay::{ActiveTab, PlaybackSettings, PlaybackState},
    replay_compare::ReplayCompareState,
    run_comparison::RunComparisonState,
    settings_tab::{SettingsField, SettingsTabState},
    signal_feed::{draw_signal_feed, max_visible_cards},
    strategy_catalog::{
        strategy_config_detail_lines, strategy_config_overview_lines, strategy_trade_management,
    },
    strategy_form::{ReplayStrategyConfig, StrategyFormState},
    strategy_leaderboard::StrategyLeaderboardState,
    strategy_optimization::{
        OptimizationCandidate, OptimizationPanelFocus, StrategyOptimizationState,
    },
    trades_tab::TradesTabState,
};
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    prelude::Stylize,
    style::{Color, Style},
    text::{Line, Span, Text},
    widgets::{
        Block, Borders, Gauge, Paragraph, Scrollbar, ScrollbarOrientation, ScrollbarState,
        Sparkline, Tabs, Wrap,
    },
};
use tradebot_backtest::{BacktestReplay, ExecutedTrade, ReplayEvent, TradeQualityMetrics};
use tradebot_domain::{Bar, PositionSide, SignalSide};
use tradebot_engine::PropRuleGuard;
use tradebot_storage::{
    OperatorSnapshot, StoredOptimizedStrategyResult, StoredPaperTradingSession, StoredRunSummary,
};
use tradebot_strategy_sdk::{Strategy, StrategyOverlaySnapshot};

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

fn tab_bar(active_tab: ActiveTab) -> Tabs<'static> {
    Tabs::new(vec![
        "Replay",
        "Strategy",
        "Strategy Optimization",
        "Trades",
        "Runs",
        "Leaderboard",
        "Paper Trading",
        "Settings",
        "Signal Feed",
    ])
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
    strategy_form: &StrategyFormState,
    optimization_form: &StrategyOptimizationState,
    trades_tab: &TradesTabState,
    run_comparison: &RunComparisonState,
    strategy_leaderboard: &StrategyLeaderboardState,
    paper_trading: &PaperTradingState,
    settings_tab: &SettingsTabState,
    compare_state: &ReplayCompareState,
    active_tab: ActiveTab,
) -> Paragraph<'static>
where
    S: Strategy,
    G: PropRuleGuard,
{
    let body = match active_tab {
        ActiveTab::Replay => {
            let progress = format!("{}/{}", replay.processed_bars(), replay.total_bars());
            let target_speed = playback.target_speed_label();
            let actual_speed = playback.actual_speed_label();
            let chart_timeframe = strategy_form.chart_timeframe().label();
            let compare_summary = replay_compare_summary(compare_state);
            let window_summary = optimization_form
                .applied_candidate()
                .map(|_| format!("Window {}", optimization_form.applied_replay_focus().label()))
                .unwrap_or_else(|| "Window full".to_string());

            let mut spans = vec![
                Span::styled(
                    playback.status_label(replay.is_finished()),
                    playback.status_style(replay.is_finished()),
                ),
                Span::raw("  "),
                Span::raw(format!("Progress {progress}")),
                Span::raw("  "),
                Span::raw(format!("Chart {chart_timeframe}")),
                Span::raw("  "),
                Span::raw(format!("Target {target_speed}")),
                Span::raw("  "),
                Span::raw(format!("Actual {actual_speed}")),
                Span::raw("  "),
                Span::raw(window_summary),
                Span::raw("  "),
                Span::styled("Space", Style::default().fg(Color::Cyan)),
                Span::raw(" pause/resume  "),
                Span::styled("←/↓", Style::default().fg(Color::Cyan)),
                Span::raw(" slower  "),
                Span::styled("→/↑", Style::default().fg(Color::Cyan)),
                Span::raw(" faster  "),
            ];
            spans.extend([
                Span::styled("w", Style::default().fg(Color::Cyan)),
                Span::raw(if optimization_form.applied_candidate().is_some() {
                    " test/validate/train  "
                } else {
                    " window unavailable  "
                }),
                Span::styled("c", Style::default().fg(Color::Cyan)),
                Span::raw(" compare  "),
            ]);
            spans.extend([
                Span::styled("Tab", Style::default().fg(Color::Cyan)),
                Span::raw(" switch view  "),
                Span::styled("q", Style::default().fg(Color::Cyan)),
                Span::raw(" quit  "),
                Span::raw(compare_summary),
            ]);

            Line::from(spans)
        }
        ActiveTab::Strategy => {
            let mode = if strategy_form.is_editing() { "editing" } else { "navigation" };
            let status = strategy_form
                .status_message()
                .unwrap_or(strategy_form.default_help_message())
                .to_string();

            Line::from(vec![
                Span::raw(format!("Mode {mode}")),
                Span::raw("  "),
                Span::styled("↑/↓", Style::default().fg(Color::Cyan)),
                Span::raw(" move field  "),
                Span::styled("Enter", Style::default().fg(Color::Cyan)),
                Span::raw(" edit/apply  "),
                Span::styled("Backspace", Style::default().fg(Color::Cyan)),
                Span::raw(" delete  "),
                Span::styled("Esc", Style::default().fg(Color::Cyan)),
                Span::raw(" cancel  "),
                Span::styled("s", Style::default().fg(Color::Cyan)),
                Span::raw(" switch strategy  "),
                Span::raw(status),
            ])
        }
        ActiveTab::StrategyOptimization => {
            let mode = if optimization_form.is_running() {
                "running"
            } else if optimization_form.is_editing() {
                "editing"
            } else {
                "navigation"
            };
            let status = optimization_form
                .status_message()
                .unwrap_or("Set parameter ranges and an initial guess, then run optimize.")
                .to_string();
            let scroll_hint = if optimization_form.focused_panel() == OptimizationPanelFocus::Form {
                "move field"
            } else {
                "scroll focused panel"
            };

            Line::from(vec![
                Span::raw(format!("Mode {mode}")),
                Span::raw("  "),
                Span::raw(format!("Scope {}", optimization_form.mode().label())),
                Span::raw("  "),
                Span::raw(format!("Objective {}", optimization_form.objective().label())),
                Span::raw("  "),
                Span::raw(format!("Panel {}", optimization_form.focused_panel().label())),
                Span::raw("  "),
                Span::styled("[ / ]", Style::default().fg(Color::Cyan)),
                Span::raw(" focus panel  "),
                Span::styled("↑/↓", Style::default().fg(Color::Cyan)),
                Span::raw(format!("{scroll_hint}  ")),
                Span::styled("PgUp/PgDn", Style::default().fg(Color::Cyan)),
                Span::raw(" fast scroll  "),
                Span::styled("←/→", Style::default().fg(Color::Cyan)),
                Span::raw(if optimization_form.is_running() {
                    " progress locked  "
                } else {
                    " change mode/objective  "
                }),
                Span::styled("Enter", Style::default().fg(Color::Cyan)),
                Span::raw(" edit/activate  "),
                Span::styled("s", Style::default().fg(Color::Cyan)),
                Span::raw(if optimization_form.is_running() {
                    " pause optimizer  "
                } else {
                    " start/resume optimizer  "
                }),
                Span::styled("Esc", Style::default().fg(Color::Cyan)),
                Span::raw(" cancel edit  "),
                Span::raw(format!(
                    "{} [{}]",
                    status,
                    optimization_form.strategy_config().strategy_name()
                )),
            ])
        }
        ActiveTab::Trades => {
            let status = if replay.trades().is_empty() {
                "Closed trades will appear here as replay exits positions."
            } else {
                "Inspect closed trades here. The newest trade is at the top of the list."
            };

            Line::from(vec![
                Span::raw(format!("Closed trades {}", replay.trades().len())),
                Span::raw("  "),
                Span::raw(format!("Selected {}", trades_tab.selected_index().saturating_add(1))),
                Span::raw("  "),
                Span::styled("↑/↓", Style::default().fg(Color::Cyan)),
                Span::raw(" change selected trade  "),
                Span::styled("Tab", Style::default().fg(Color::Cyan)),
                Span::raw(" switch view  "),
                Span::raw(status),
            ])
        }
        ActiveTab::Runs => {
            let status = run_comparison
                .status_message()
                .map(str::to_string)
                .unwrap_or_else(|| {
                    if run_comparison.runs().is_empty() {
                        "Saved runs will appear here after backtests and optimization candidates are stored."
                            .to_string()
                    } else {
                        "Compare the selected run, or press x to export its trades to CSV."
                            .to_string()
                    }
                });

            Line::from(vec![
                Span::raw(format!("Saved runs {}", run_comparison.runs().len())),
                Span::raw("  "),
                Span::styled("↑/↓", Style::default().fg(Color::Cyan)),
                Span::raw(" change selected run  "),
                Span::styled("x", Style::default().fg(Color::Cyan)),
                Span::raw(" export csv  "),
                Span::styled("Tab", Style::default().fg(Color::Cyan)),
                Span::raw(" switch view  "),
                Span::raw(status),
            ])
        }
        ActiveTab::Leaderboard => {
            let status =
                strategy_leaderboard.status_message().map(str::to_string).unwrap_or_else(|| {
                    if strategy_leaderboard.entries().is_empty() {
                        "No optimized strategies have been stored yet."
                    } else {
                        "Top 3 ranked by test net PnL."
                    }
                    .to_string()
                });

            Line::from(vec![
                Span::raw(format!("Stored strategies {}", strategy_leaderboard.entries().len())),
                Span::raw("  "),
                Span::styled("↑/↓", Style::default().fg(Color::Cyan)),
                Span::raw(" inspect ranked strategies  "),
                Span::styled("p", Style::default().fg(Color::Cyan)),
                Span::raw(" create paper session  "),
                Span::styled("Tab", Style::default().fg(Color::Cyan)),
                Span::raw(" switch view  "),
                Span::raw(status),
            ])
        }
        ActiveTab::PaperTrading => {
            let status = paper_trading.status_message().map(str::to_string).unwrap_or_else(|| {
                if paper_trading.sessions().is_empty() {
                    "Create a paper session from the Leaderboard tab to prepare live execution."
                        .to_string()
                } else {
                    "Review saved paper sessions here. Stop a selected session with x.".to_string()
                }
            });

            Line::from(vec![
                Span::raw(format!("Paper sessions {}", paper_trading.sessions().len())),
                Span::raw("  "),
                Span::styled("↑/↓", Style::default().fg(Color::Cyan)),
                Span::raw(" change selected session  "),
                Span::styled("r", Style::default().fg(Color::Cyan)),
                Span::raw(" refresh  "),
                Span::styled("x", Style::default().fg(Color::Cyan)),
                Span::raw(" stop selected  "),
                Span::styled("Tab", Style::default().fg(Color::Cyan)),
                Span::raw(" switch view  "),
                Span::raw(status),
            ])
        }
        ActiveTab::Settings => {
            let mode = if settings_tab.is_editing() { "editing" } else { "navigation" };
            let status = settings_tab
                .status_message()
                .unwrap_or(
                    "Adjust simulation settings here. Applying a value resets replay from bar 1.",
                )
                .to_string();

            Line::from(vec![
                Span::raw(format!("Mode {mode}")),
                Span::raw("  "),
                Span::styled("↑/↓", Style::default().fg(Color::Cyan)),
                Span::raw(" move field  "),
                Span::styled("Enter", Style::default().fg(Color::Cyan)),
                Span::raw(" edit/apply  "),
                Span::styled("Backspace", Style::default().fg(Color::Cyan)),
                Span::raw(" delete  "),
                Span::styled("Esc", Style::default().fg(Color::Cyan)),
                Span::raw(" cancel  "),
                Span::styled("Tab", Style::default().fg(Color::Cyan)),
                Span::raw(" switch view  "),
                Span::raw(status),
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

fn draw_strategy_optimization_body(
    frame: &mut ratatui::Frame<'_>,
    area: ratatui::layout::Rect,
    optimization_form: &StrategyOptimizationState,
) {
    let columns = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(38), Constraint::Percentage(62)])
        .split(area);

    let lines = optimization_form
        .field_views()
        .into_iter()
        .map(|field| {
            let prefix = if field.selected { "> " } else { "  " };
            if matches!(
                field.field,
                crate::strategy_optimization::OptimizationField::OptimizeButton
                    | crate::strategy_optimization::OptimizationField::ReplayIncumbentButton
            ) {
                button_line(
                    prefix,
                    if matches!(
                        field.field,
                        crate::strategy_optimization::OptimizationField::OptimizeButton
                    ) {
                        "Optimize / Resume"
                    } else {
                        "Replay Incumbent"
                    },
                    field.selected,
                    if matches!(
                        field.field,
                        crate::strategy_optimization::OptimizationField::OptimizeButton
                    ) {
                        Color::Blue
                    } else {
                        Color::Green
                    },
                )
            } else if field.selected {
                Line::from(format!("{prefix}{}: {}", field.field.label(), field.value))
                    .style(Style::default().fg(Color::Yellow).bold())
            } else {
                Line::from(format!("{prefix}{}: {}", field.field.label(), field.value))
            }
        })
        .collect::<Vec<_>>();

    draw_scrollable_text_panel(
        frame,
        columns[0],
        &format!("Strategy Optimization ({})", optimization_form.strategy_config().strategy_name()),
        lines,
        optimization_form.form_scroll_offset(columns[0].height.saturating_sub(2) as usize),
        optimization_form.focused_panel() == OptimizationPanelFocus::Form,
    );

    let workspace = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(16), Constraint::Min(16)])
        .split(columns[1]);
    let top = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(58), Constraint::Percentage(42)])
        .split(workspace[0]);
    let bottom = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(44), Constraint::Percentage(56)])
        .split(workspace[1]);

    draw_scrollable_text_panel(
        frame,
        top[0],
        "Optimizer Session",
        optimizer_session_lines(optimization_form),
        optimization_form.panel_scroll_offset(OptimizationPanelFocus::Session),
        optimization_form.focused_panel() == OptimizationPanelFocus::Session,
    );
    draw_convergence_panel(frame, top[1], optimization_form);

    let mut candidate_lines = validation_first_candidate_intro_lines(
        optimization_form.mode(),
        optimization_form.objective().label(),
    );
    candidate_lines.extend(
        optimization_form
            .optimized_candidates()
            .iter()
            .enumerate()
            .flat_map(|(index, candidate)| {
                ranked_candidate_lines(index, candidate, index == 0, optimization_form.mode())
            })
            .collect::<Vec<_>>(),
    );
    if optimization_form.optimized_candidates().is_empty() {
        candidate_lines
            .push(Line::from("No elite candidates yet. Start the optimizer to build the archive."));
    }
    draw_scrollable_text_panel(
        frame,
        bottom[0],
        &format!("Validation-First Archive ({})", optimization_form.mode().label()),
        candidate_lines,
        optimization_form.panel_scroll_offset(OptimizationPanelFocus::Archive),
        optimization_form.focused_panel() == OptimizationPanelFocus::Archive,
    );
    draw_scrollable_text_panel(
        frame,
        bottom[1],
        "Current Incumbent",
        selected_candidate_detail_lines(
            optimization_form.objective().label(),
            optimization_form.mode(),
            optimization_form.optimization_window_label(),
            optimization_form.validation_window_label(),
            optimization_form.test_window_label(),
            0,
            optimization_form.incumbent_candidate(),
        ),
        optimization_form.panel_scroll_offset(OptimizationPanelFocus::Incumbent),
        optimization_form.focused_panel() == OptimizationPanelFocus::Incumbent,
    );
}

fn draw_scrollable_text_panel(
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

fn draw_runs_body(
    frame: &mut ratatui::Frame<'_>,
    area: ratatui::layout::Rect,
    run_comparison: &RunComparisonState,
) {
    let chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(42), Constraint::Percentage(58)])
        .split(area);

    let run_list = if run_comparison.runs().is_empty() {
        vec![Line::from(
            "No saved runs yet. Backtests and optimization candidates will appear here.",
        )]
    } else {
        run_comparison
            .runs()
            .iter()
            .enumerate()
            .flat_map(|(index, run)| {
                let prefix = if index == run_comparison.selected_index() { "> " } else { "  " };
                let label = format!(
                    "{prefix}{name} ({kind})",
                    name = run.name,
                    kind = human_run_kind(&run.run_kind)
                );
                let summary = format!(
                    "    net {net:.2} | drawdown {drawdown:.2} | trades {trades} | {timeframe}",
                    net = run.realized_pnl,
                    drawdown = run.max_drawdown,
                    trades = run.closed_trades,
                    timeframe = run.timeframe
                );

                let style = if index == run_comparison.selected_index() {
                    Style::default().fg(Color::Yellow).bold()
                } else {
                    Style::default()
                };

                vec![Line::from(label).style(style), Line::from(summary), Line::from("")]
            })
            .collect::<Vec<_>>()
    };

    frame.render_widget(
        Paragraph::new(Text::from(run_list))
            .block(Block::default().borders(Borders::ALL).title("Saved Runs"))
            .wrap(Wrap { trim: false }),
        chunks[0],
    );

    let detail_lines = match run_comparison.selected_run() {
        Some(selected_run) => selected_run_lines(
            selected_run,
            run_comparison.comparison_run(),
            run_comparison.walk_forward_peer(),
            run_comparison.selected_trade_quality(),
        ),
        None => vec![Line::from("Select or create a run to inspect detailed metrics here.")],
    };

    frame.render_widget(
        Paragraph::new(Text::from(detail_lines))
            .block(Block::default().borders(Borders::ALL).title("Run Comparison"))
            .wrap(Wrap { trim: false }),
        chunks[1],
    );
}

fn draw_strategy_leaderboard_body(
    frame: &mut ratatui::Frame<'_>,
    area: ratatui::layout::Rect,
    strategy_leaderboard: &StrategyLeaderboardState,
) {
    let chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(42), Constraint::Percentage(58)])
        .split(area);

    let rank_lines = if strategy_leaderboard.entries().is_empty() {
        vec![Line::from(
            "No optimized strategies have been recorded yet. Let Strategy Optimization produce archive candidates first.",
        )]
    } else {
        strategy_leaderboard
            .entries()
            .iter()
            .enumerate()
            .flat_map(|(index, entry)| {
                let selected = index == strategy_leaderboard.selected_index();
                let prefix = if selected { "> " } else { "  " };
                let style = if selected {
                    Style::default().fg(Color::Yellow).bold()
                } else {
                    Style::default()
                };

                vec![
                    Line::from(format!(
                        "{prefix}#{} {}",
                        index + 1,
                        entry.strategy_name.replace('_', " ")
                    ))
                    .style(style),
                    Line::from(format!(
                        "    test net {:.2} | drawdown {:.2} | PF {:.2} | trades {}",
                        entry.test_realized_pnl,
                        entry.test_max_drawdown,
                        entry.test_profit_factor,
                        entry.test_closed_trades
                    )),
                    Line::from(""),
                ]
            })
            .collect::<Vec<_>>()
    };

    frame.render_widget(
        Paragraph::new(Text::from(rank_lines))
            .block(Block::default().borders(Borders::ALL).title("Top Optimized Strategies"))
            .wrap(Wrap { trim: false }),
        chunks[0],
    );

    let detail_lines = strategy_leaderboard
        .selected_entry()
        .map(strategy_leaderboard_detail_lines)
        .unwrap_or_else(|| {
            vec![Line::from("Select or store an optimized strategy to inspect it here.")]
        });

    frame.render_widget(
        Paragraph::new(Text::from(detail_lines))
            .block(Block::default().borders(Borders::ALL).title("Leaderboard Detail"))
            .wrap(Wrap { trim: false }),
        chunks[1],
    );
}

fn draw_paper_trading_body(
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

fn draw_settings_tab_body(
    frame: &mut ratatui::Frame<'_>,
    area: ratatui::layout::Rect,
    settings_tab: &SettingsTabState,
) {
    let lines = settings_tab
        .field_views()
        .into_iter()
        .flat_map(|field| {
            let prefix = if field.selected { "> " } else { "  " };
            let label = if field.field == SettingsField::ApplyButton {
                button_line(prefix, "Apply Replay Settings", field.selected, Color::Green)
            } else if field.selected {
                Line::from(format!("{prefix}{}: {}", field.field.title(), field.value))
                    .style(Style::default().fg(Color::Yellow).bold())
            } else {
                Line::from(format!("{prefix}{}: {}", field.field.title(), field.value))
            };

            let hint = Line::from(match field.field {
                SettingsField::ExecutionMode => {
                    "    Visual strategy only ignores live guard blockers. Full execution constraints re-applies them."
                }
                SettingsField::InitialBalance => {
                    "    Starting paper account equity used for replay balance tracking."
                }
                SettingsField::OrderSize => {
                    "    Contracts per signal. Each buy or sell signal opens this size."
                }
                SettingsField::StopLossPoints => {
                    "    Default stop distance in points. Used only when the active strategy leaves stop loss unset."
                }
                SettingsField::TakeProfitPoints => {
                    "    Default target distance in points. Used only when the active strategy leaves take profit unset."
                }
                SettingsField::SlippagePoints => {
                    "    Adverse fill offset applied on every entry and exit fill."
                }
                SettingsField::CommissionPerContract => {
                    "    Flat cost charged for each contract on every fill."
                }
                SettingsField::MaxContracts => {
                    "    Upper bound enforced when replay uses full execution constraints."
                }
                SettingsField::DailyLossLimit => {
                    "    Daily PnL buffer used by the paper guard when full constraints are enabled."
                }
                SettingsField::FlattenDeadlineUtc => {
                    "    New entries are blocked at or after this UTC time in full execution mode."
                }
                SettingsField::RequireDeliveryChannel => {
                    "    When on, full execution mode still requires a routing channel before paper entry."
                }
                SettingsField::ApplyButton => {
                    "    Rebuilds replay from bar 1 using the current replay settings and guard defaults."
                }
            });

            vec![label, hint]
        })
        .collect::<Vec<_>>();

    frame.render_widget(
        Paragraph::new(Text::from(lines))
            .block(Block::default().borders(Borders::ALL).title("Replay And Guard Settings"))
            .wrap(Wrap { trim: false }),
        area,
    );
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

fn selected_run_lines(
    selected_run: &StoredRunSummary,
    comparison_run: Option<&StoredRunSummary>,
    walk_forward_peer: Option<&StoredRunSummary>,
    trade_quality: Option<&TradeQualityMetrics>,
) -> Vec<Line<'static>> {
    let mut lines = vec![
        Line::from(selected_run.name.clone()).style(Style::default().fg(Color::Yellow).bold()),
        Line::from(format!(
            "Saved: {} | Kind: {}",
            selected_run.created_at,
            human_run_kind(&selected_run.run_kind)
        )),
        Line::from(format!(
            "Strategy: {} | Market: {} {}",
            selected_run.strategy_name, selected_run.root, selected_run.timeframe
        )),
        Line::from(format!("Range: {} -> {}", selected_run.start_at, selected_run.end_at)),
        Line::from(format!(
            "Net {:.2} | Gross {:.2} | Fees {:.2}",
            selected_run.realized_pnl,
            selected_run.gross_realized_pnl,
            selected_run.commissions_paid
        )),
        Line::from(format!(
            "Drawdown {:.2} | Signals {} | Trades {} | Bars {}",
            selected_run.max_drawdown,
            selected_run.generated_signals,
            selected_run.closed_trades,
            selected_run.processed_bars
        )),
    ];

    lines.push(Line::from(""));
    lines.push(Line::from("Trade quality:").style(Style::default().bold()));
    match trade_quality {
        Some(metrics) if selected_run.closed_trades > 0 => {
            lines.push(Line::from(format!(
                "Success {:.1}% | expectancy {:.2} | profit factor {:.2} | payoff {:.2}",
                metrics.win_rate, metrics.expectancy, metrics.profit_factor, metrics.payoff_ratio
            )));
            lines.push(Line::from(format!(
                "Avg winner {:.2} | avg loser {:.2}",
                metrics.average_winner, metrics.average_loser
            )));
            lines.push(Line::from(format!(
                "Streaks: wins {} | losses {}",
                metrics.max_win_streak, metrics.max_loss_streak
            )));
        }
        Some(_) => {
            lines.push(Line::from("No closed trades were stored for this run yet."));
        }
        None => {
            lines.push(Line::from("Trade quality is loading or unavailable for this run."));
        }
    }

    if let Some(rank) = selected_run.run_rank {
        lines.push(Line::from(""));
        lines.push(Line::from(format!("Optimization rank: #{rank}")));
    }
    if let Some(group) = &selected_run.run_group {
        lines.push(Line::from(format!("Run group: {group}")));
    }

    if let Some(peer) = walk_forward_peer {
        lines.push(Line::from(""));
        lines.push(Line::from("Walk-forward pair:").style(Style::default().bold()));
        lines.push(Line::from(format!(
            "Peer run: {} ({})",
            peer.name,
            human_run_kind(&peer.run_kind)
        )));
        lines.push(Line::from(format!(
            "Peer net {:.2} | drawdown {:.2} | trades {} | signals {}",
            peer.realized_pnl, peer.max_drawdown, peer.closed_trades, peer.generated_signals
        )));
        lines.push(Line::from(format!(
            "Train/validate net delta: {}",
            format_signed(selected_run.realized_pnl - peer.realized_pnl)
        )));
    }

    lines.push(Line::from(""));
    lines.push(Line::from("Comparison vs next older saved run:").style(Style::default().bold()));

    match comparison_run {
        Some(previous_run) => {
            lines.push(Line::from(format!("Baseline: {}", previous_run.name)));
            lines.push(Line::from(format!(
                "Net PnL delta: {}",
                format_signed(selected_run.realized_pnl - previous_run.realized_pnl)
            )));
            lines.push(Line::from(format!(
                "Drawdown delta: {}",
                format_signed(selected_run.max_drawdown - previous_run.max_drawdown)
            )));
            lines.push(Line::from(format!(
                "Closed trades delta: {}",
                format_signed_usize(selected_run.closed_trades, previous_run.closed_trades)
            )));
            lines.push(Line::from(format!(
                "Signals delta: {}",
                format_signed_usize(selected_run.generated_signals, previous_run.generated_signals)
            )));
        }
        None => {
            lines.push(Line::from(
                "No older run is available yet. Save another run to compare improvements.",
            ));
        }
    }

    lines
}

fn strategy_leaderboard_detail_lines(entry: &StoredOptimizedStrategyResult) -> Vec<Line<'static>> {
    let mut lines = vec![
        Line::from(entry.strategy_name.clone()).style(Style::default().fg(Color::Yellow).bold()),
        Line::from(format!(
            "Recorded: {} | Mode: {} | Objective: {}",
            entry.recorded_at, entry.optimization_mode, entry.optimization_objective
        )),
        Line::from(format!(
            "Market: {} {} | Test window: {} -> {}",
            entry.root, entry.timeframe, entry.test_start_at, entry.test_end_at
        )),
        Line::from(format!(
            "Validation score {:.2} | validation objective {:.2} | test objective {:.2}",
            entry.validation_score, entry.validation_objective_value, entry.test_objective_value
        )),
        Line::from(format!(
            "Test net {:.2} | gross {:.2} | fees {:.2} | drawdown {:.2}",
            entry.test_realized_pnl,
            entry.test_gross_realized_pnl,
            entry.test_commissions_paid,
            entry.test_max_drawdown
        )),
        Line::from(format!(
            "Trades {} | signals {} | blocked {} | win {:.1}% | PF {:.2} | expectancy {:.2}",
            entry.test_closed_trades,
            entry.test_generated_signals,
            entry.test_blocked_signals,
            entry.test_win_rate,
            entry.test_profit_factor,
            entry.test_expectancy
        )),
        Line::from(format!("Average trade net PnL: {:.2}", entry.test_average_trade_net_pnl)),
        Line::from(""),
        Line::from("Strategy config:").style(Style::default().bold()),
    ];

    lines.extend(strategy_leaderboard_config_lines(entry));
    lines
}

fn strategy_leaderboard_config_lines(entry: &StoredOptimizedStrategyResult) -> Vec<Line<'static>> {
    match serde_json::from_str::<ReplayStrategyConfig>(&entry.strategy_config_json) {
        Ok(config) => std::iter::once(Line::from(format!("Kind: {}", config.strategy_name())))
            .chain(strategy_config_detail_lines(config).into_iter().map(Line::from))
            .collect(),
        Err(_) => vec![
            Line::from("Stored strategy config could not be decoded."),
            Line::from(entry.strategy_config_json.clone()),
        ],
    }
}

fn paper_trading_detail_lines(session: &StoredPaperTradingSession) -> Vec<Line<'static>> {
    let mut lines = vec![
        Line::from(format!("Session #{}", session.id))
            .style(Style::default().fg(Color::Yellow).bold()),
        Line::from(format!(
            "Status: {} | Provider: {} | Environment: {} | Source: {}",
            session.status, session.provider, session.environment, session.market_data_source
        )),
        Line::from(format!(
            "Strategy: {} | Signature: {}",
            session.strategy_name, session.strategy_signature
        )),
        Line::from(format!(
            "Market: {} {} | Selected test window: {} -> {}",
            session.root,
            session.timeframe,
            session.selected_test_start_at,
            session.selected_test_end_at
        )),
        Line::from(format!("Created: {} | Updated: {}", session.created_at, session.updated_at)),
    ];

    if let Some(started_at) = &session.started_at {
        lines.push(Line::from(format!("Started at: {started_at}")));
    }
    if let Some(stopped_at) = &session.stopped_at {
        lines.push(Line::from(format!("Stopped at: {stopped_at}")));
    }
    if let Some(latest_error) = &session.latest_error {
        lines.push(
            Line::from(format!("Latest error: {latest_error}"))
                .style(Style::default().fg(Color::LightRed)),
        );
    }

    lines.push(Line::from(""));
    lines.push(Line::from("Strategy config:").style(Style::default().bold()));
    lines.extend(
        match serde_json::from_str::<ReplayStrategyConfig>(&session.strategy_config_json) {
            Ok(config) => std::iter::once(Line::from(format!("Kind: {}", config.strategy_name())))
                .chain(strategy_config_detail_lines(config).into_iter().map(Line::from))
                .collect(),
            Err(_) => vec![
                Line::from("Stored strategy config could not be decoded."),
                Line::from(session.strategy_config_json.clone()),
            ],
        },
    );

    lines
}

fn ranked_candidate_lines(
    index: usize,
    candidate: &OptimizationCandidate,
    selected: bool,
    optimization_mode: crate::strategy_optimization::OptimizationMode,
) -> Vec<Line<'static>> {
    let actionable_signals = candidate.generated_signals.saturating_sub(candidate.blocked_signals);
    let prefix = if selected { "> " } else { "  " };
    let instability = candidate_instability_label(candidate, optimization_mode);
    let validation_delta = candidate.validation_score - candidate.score;
    let (summary, secondary, tertiary, quaternary) = match optimization_mode {
        crate::strategy_optimization::OptimizationMode::StrategyOnly => (
            format!(
                "{prefix}validation rank #{rank} | validation score {validation:.2} | validation objective {validation_objective:.2} | training objective {training_objective:.2}",
                rank = index + 1,
                validation = candidate.validation_score,
                validation_objective = candidate.validation_objective_value,
                training_objective = candidate.score,
            ),
            format!(
                "    raw signals: validation {validate_raw} | training {train_raw} | training rank #{train_rank}",
                validate_raw = candidate.validation_raw_signal_count,
                train_raw = candidate.raw_signal_count,
                train_rank = candidate.training_rank
            ),
            instability,
            format!(
                "    validation slices {support}/{count} supporting | stability {stability:.0}% | validation minus training score {delta:+.2}",
                support = candidate.validation_supporting_slices,
                count = candidate.validation_slice_count,
                delta = validation_delta,
                stability = candidate.validation_stability_score,
            ),
        ),
        crate::strategy_optimization::OptimizationMode::ExecutionAware => (
            format!(
                "{prefix}validation rank #{rank} | validation score {validation:.2} | validation objective {validation_objective:.2} | training objective {training_objective:.2}",
                rank = index + 1,
                validation = candidate.validation_score,
                validation_objective = candidate.validation_objective_value,
                training_objective = candidate.score,
            ),
            format!(
                "    validation net PnL {validate_net:.2} | validation drawdown {validate_drawdown:.2} | training rank #{train_rank}",
                validate_net = candidate.validation_realized_pnl,
                validate_drawdown = candidate.validation_max_drawdown,
                train_rank = candidate.training_rank
            ),
            format!(
                "    actionable signals: validation {validation_actionable} | training {actionable} | {instability}",
                validation_actionable = candidate
                    .validation_generated_signals
                    .saturating_sub(candidate.validation_blocked_signals),
                actionable = actionable_signals,
                instability = instability,
            ),
            format!(
                "    validation win rate {win:.1}% | profit factor {pf:.2} | expectancy {expectancy:.2} | stability {stability:.0}%",
                win = candidate.validation_win_rate,
                pf = candidate.validation_profit_factor,
                expectancy = candidate.validation_expectancy,
                stability = candidate.validation_stability_score,
            ),
        ),
    };

    let style = if selected { Style::default().fg(Color::Yellow).bold() } else { Style::default() };
    let tertiary_style = if tertiary.starts_with("Watch") {
        Style::default().fg(Color::LightRed).bold()
    } else {
        Style::default()
    };

    vec![
        Line::from(summary).style(style),
        Line::from(secondary),
        Line::from(tertiary).style(tertiary_style),
        Line::from(quaternary),
        Line::from(""),
    ]
}

fn optimizer_session_lines(optimization_form: &StrategyOptimizationState) -> Vec<Line<'static>> {
    let Some(session) = optimization_form.optimizer_session() else {
        return vec![
            Line::from("1. Set the range start and end for each parameter."),
            Line::from("2. Set an initial guess inside each range."),
            Line::from("3. Choose strategy-only or execution-aware scoring."),
            Line::from("4. Choose the generation budget and validation trade floor."),
            Line::from("5. Press Optimize or s to start the evolutionary search."),
            Line::from(
                "6. In execution-aware mode, the archive prefers candidates that clear validation/test health checks before comparing validation scores. Replay uses the held-out final 3-month test window.",
            ),
            Line::from(""),
            Line::from(format!("Selected field: {}", optimization_form.selected_field().label()))
                .style(Style::default().fg(Color::Yellow).bold()),
            Line::from(optimization_form.selected_field_help()),
        ];
    };

    let total_budget = session.generation_budget + session.survivor_budget;
    let progress_ratio = if total_budget == 0 {
        0.0
    } else {
        session.generation_progress as f64 / total_budget as f64
    };
    let incumbent_summary = session
        .incumbent
        .as_ref()
        .map(|candidate| {
            format!(
                "Current best: {} | validation score {:.2} | validation objective {:.2} | train objective {:.2}",
                if candidate_promotion_ready(candidate) { "promotion-ready" } else { "not ready" },
                candidate.validation_score,
                candidate.validation_objective_value,
                candidate.score
            )
        })
        .unwrap_or_else(|| "Current best: waiting for the first validated survivor.".to_string());

    vec![
        Line::from(format!(
            "Status: {} | Strategy {}",
            session.status.label(),
            session.search_space.strategy_config.strategy_name()
        ))
        .style(Style::default().fg(Color::Cyan).bold()),
        Line::from(format!(
            "Generation {} | phase {} | progress {}/{}",
            session.generation, session.current_phase, session.generation_progress, total_budget
        )),
        Line::from(format!(
            "Evaluations: total {} | per-second {:.2} | survivors {}",
            session.total_evaluations, session.evaluations_per_second, session.survivor_budget
        )),
        Line::from(format!(
            "Windows: train {} | validation {} | test {}",
            optimization_form.optimization_window_label(),
            optimization_form.validation_window_label(),
            optimization_form.test_window_label()
        )),
        Line::from(format!("Ranking rule: {}", validation_ranking_rule(optimization_form.mode()))),
        Line::from(format!(
            "Generation completion: {:.0}%",
            progress_ratio.clamp(0.0, 1.0) * 100.0
        )),
        Line::from(incumbent_summary).style(Style::default().fg(Color::Yellow).bold()),
        Line::from(session.latest_status.clone()),
        Line::from(""),
        Line::from(
            "Pause with s, replay the incumbent from the held-out 3-month test window, then return here and press s again to keep evolving from the current winner.",
        ),
    ]
}

fn draw_convergence_panel(
    frame: &mut ratatui::Frame<'_>,
    area: ratatui::layout::Rect,
    optimization_form: &StrategyOptimizationState,
) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Length(4),
            Constraint::Length(4),
            Constraint::Min(3),
        ])
        .split(area);

    frame.render_widget(Block::default().borders(Borders::ALL).title("Convergence"), area);

    let Some(session) = optimization_form.optimizer_session() else {
        frame.render_widget(
            Paragraph::new(Text::from(vec![
                Line::from("Best and median validation scores per generation will appear here once the search starts."),
                Line::from("A rising best-score line with a stabilizing median line usually means the search is converging."),
            ]))
            .wrap(Wrap { trim: false }),
            chunks[3],
        );
        return;
    };

    let total_budget = session.generation_budget + session.survivor_budget;
    let ratio = if total_budget == 0 {
        0.0
    } else {
        session.generation_progress as f64 / total_budget as f64
    };
    frame.render_widget(
        Gauge::default()
            .block(Block::default().title("Generation Progress"))
            .gauge_style(Style::default().fg(Color::Blue).bold())
            .ratio(ratio.clamp(0.0, 1.0))
            .label(format!("{}/{}", session.generation_progress, total_budget)),
        chunks[0],
    );

    let best_series = sparkline_points(
        session.convergence.iter().map(|point| point.best_validation_score).collect::<Vec<_>>(),
    );
    frame.render_widget(
        Sparkline::default()
            .block(Block::default().title("Best Validation Score / Generation"))
            .data(&best_series)
            .style(Style::default().fg(Color::Yellow)),
        chunks[1],
    );

    let median_series = sparkline_points(
        session.convergence.iter().map(|point| point.median_validation_score).collect::<Vec<_>>(),
    );
    frame.render_widget(
        Sparkline::default()
            .block(Block::default().title("Median Validation Score / Generation"))
            .data(&median_series)
            .style(Style::default().fg(Color::Cyan)),
        chunks[2],
    );

    let latest_point = session.convergence.last();
    let detail_lines = vec![
        Line::from(format!(
            "Generations completed: {} | archive size {}",
            session.convergence.len(),
            session.elite_candidates.len()
        )),
        Line::from(match latest_point {
            Some(point) => format!(
                "Latest generation: best {:.2} | median {:.2} | incumbent {:.2}",
                point.best_validation_score,
                point.median_validation_score,
                point.incumbent_validation_score
            ),
            None => "Latest generation: waiting for the first completed generation.".to_string(),
        }),
    ];
    frame.render_widget(
        Paragraph::new(Text::from(detail_lines)).wrap(Wrap { trim: false }),
        chunks[3],
    );
}

fn sparkline_points(values: Vec<f64>) -> Vec<u64> {
    if values.is_empty() {
        return vec![0];
    }
    let min = values.iter().copied().fold(f64::INFINITY, |current, value| current.min(value));
    let max = values.iter().copied().fold(f64::NEG_INFINITY, |current, value| current.max(value));
    if (max - min).abs() < f64::EPSILON {
        return vec![50; values.len()];
    }

    values.into_iter().map(|value| (((value - min) / (max - min)) * 100.0).round() as u64).collect()
}

fn selected_candidate_detail_lines(
    objective_label: &str,
    optimization_mode: crate::strategy_optimization::OptimizationMode,
    optimization_window_label: &str,
    validation_window_label: &str,
    test_window_label: &str,
    selected_candidate_index: usize,
    candidate: Option<&OptimizationCandidate>,
) -> Vec<Line<'static>> {
    let Some(candidate) = candidate else {
        return vec![Line::from(
            "No incumbent is available yet. Start the optimizer and wait for the first validated survivor.",
        )];
    };
    let actionable_signals = candidate.generated_signals.saturating_sub(candidate.blocked_signals);
    let instability_label = candidate_instability_label(candidate, optimization_mode);
    let promotion_status = if candidate_promotion_ready(candidate) {
        Line::from(
            "Promotion status: ready for replay/live review. Validation and test both cleared the current health checks.",
        )
        .style(Style::default().fg(Color::Green).bold())
    } else {
        Line::from(
            "Promotion status: not ready. The archive can still show this candidate, but the health guardrails did not all clear yet.",
        )
        .style(Style::default().fg(Color::LightRed).bold())
    };

    let mut lines = vec![
        Line::from(
            "This pane explains why the current incumbent is leading the validation-first archive.",
        )
        .style(Style::default().fg(Color::Cyan)),
        Line::from(
            "Validation rank is the incumbent's position inside the elite archive after holdout scoring and health filtering. Training rank is shown separately to help spot overfitting.",
        ),
        Line::from("Abbreviations: PnL = profit and loss, PF = profit factor, EXP = expectancy (average net PnL per trade)."),
        Line::from(""),
        Line::from(format!("Scope: {} | Objective: {objective_label}", optimization_mode.label()))
            .style(Style::default().fg(Color::Yellow).bold()),
        Line::from(format!(
            "Validation rank #{} | training rank #{}",
            selected_candidate_index + 1,
            candidate.training_rank
        )),
        Line::from(format!("Strategy: {}", candidate.config.strategy_name())),
        Line::from(format!("Train window: {optimization_window_label}")),
        Line::from(format!("Validation window: {validation_window_label}")),
        Line::from(format!("Test window: {test_window_label}")),
        Line::from(""),
        Line::from(validation_ranking_rule(optimization_mode)).style(Style::default().bold()),
        Line::from(match optimization_mode {
            crate::strategy_optimization::OptimizationMode::StrategyOnly => format!(
                "Criteria used: validation raw-signal count first, then slice-stability penalties.",
            ),
            crate::strategy_optimization::OptimizationMode::ExecutionAware => format!(
                "Criteria used: promotion-ready candidates first, then validation score after trade-count and stability penalties.",
            ),
        })
        .style(Style::default().bold()),
        Line::from("Replay goal: inspect the untouched 3-month test window first, then toggle across the exact disjoint validation and training windows with w.").style(Style::default().bold()),
        Line::from(instability_label.clone()).style(
            if instability_label.starts_with("Watch") {
                Style::default().fg(Color::LightRed).bold()
            } else {
                Style::default().fg(Color::Green)
            },
        ),
        Line::from(format!(
            "Delta: raw signals {} | net PnL {} | drawdown {}",
            format_signed_usize(candidate.validation_raw_signal_count, candidate.raw_signal_count),
            format_signed(candidate.validation_realized_pnl - candidate.realized_pnl),
            format_signed(candidate.validation_max_drawdown - candidate.max_drawdown)
        )),
        Line::from(format!(
            "Validation trust: floor {floor} ({status}) | slices {support}/{count} supporting | stable {stability:.0}%",
            floor = candidate.min_validation_closed_trades,
            status = if candidate.validation_trade_floor_met { "met" } else { "not met" },
            support = candidate.validation_supporting_slices,
            count = candidate.validation_slice_count,
            stability = candidate.validation_stability_score,
        )),
        Line::from(format!(
            "Validation slice range: best {:.2} | worst {:.2}",
            candidate.validation_best_slice_value, candidate.validation_worst_slice_value
        )),
        Line::from(format!(
            "Delta: block rate {:+.1}% | actionable {}",
            (block_rate(
                candidate.validation_generated_signals,
                candidate.validation_blocked_signals
            ) - block_rate(candidate.generated_signals, candidate.blocked_signals))
                * 100.0,
            format_signed_usize(
                candidate
                    .validation_generated_signals
                    .saturating_sub(candidate.validation_blocked_signals),
                actionable_signals
            )
        )),
    ];
    let mut config_lines = strategy_config_detail_lines(candidate.config)
        .into_iter()
        .map(|line| Line::from(format!("Config: {line}")))
        .collect::<Vec<_>>();
    config_lines.push(promotion_status.clone());
    config_lines.push(Line::from(""));
    lines.splice(4..4, config_lines);

    match optimization_mode {
        crate::strategy_optimization::OptimizationMode::StrategyOnly => {
            lines.push(Line::from(format!(
                "Test objective {:.2} | Test raw signals {}",
                candidate.test_objective_value, candidate.test_raw_signal_count
            )));
            lines.push(Line::from(format!(
                "Test success rate {:.1}% | Closed trades {} | Avg trade {:.2}",
                candidate.test_win_rate,
                candidate.test_closed_trades,
                candidate.test_average_trade_net_pnl
            )));
            lines.push(Line::from(format!(
                "Test payoff {:.2} | Profit factor {:.2} | Expectancy {:.2}",
                candidate.test_payoff_ratio,
                candidate.test_profit_factor,
                candidate.test_expectancy
            )));
            lines.push(Line::from(""));
            lines.push(Line::from(format!(
                "Validation score {:.2} | Validation objective {:.2} | Validation raw signals {}",
                candidate.validation_score,
                candidate.validation_objective_value,
                candidate.validation_raw_signal_count
            )));
            lines.push(Line::from(format!(
                "Validation success rate {:.1}% | Closed trades {} | Avg trade {:.2}",
                candidate.validation_win_rate,
                candidate.validation_closed_trades,
                candidate.validation_average_trade_net_pnl
            )));
            lines.push(Line::from(format!(
                "Validation payoff {:.2} | Profit factor {:.2} | Expectancy {:.2}",
                candidate.validation_payoff_ratio,
                candidate.validation_profit_factor,
                candidate.validation_expectancy
            )));
            lines.push(Line::from(format!(
                "Training score {:.2} | Training objective {:.2} | Training raw signals {} | delta {:+.2}",
                candidate.score,
                candidate.objective_value,
                candidate.raw_signal_count,
                candidate.validation_score - candidate.score
            )));
            lines.push(Line::from(format!(
                "Train success rate {:.1}% | Closed trades {} | Avg trade {:.2}",
                candidate.win_rate, candidate.closed_trades, candidate.average_trade_net_pnl
            )));
            lines.push(Line::from(format!(
                "Train payoff {:.2} | Profit factor {:.2} | Expectancy {:.2}",
                candidate.payoff_ratio, candidate.profit_factor, candidate.expectancy
            )));
            lines.push(Line::from(""));
            lines.push(Line::from("Validation strategy signals:").style(Style::default().bold()));
            if candidate.validation_recent_signals.is_empty() {
                lines.push(Line::from(
                    "No validation-window strategy signals were produced for this candidate.",
                ));
            } else {
                lines.extend(candidate.validation_recent_signals.iter().map(|signal| {
                    Line::from(format!(
                        "{} {} | {}",
                        signal.generated_at, signal.side, signal.rationale
                    ))
                }));
            }
            lines.push(Line::from(""));
            lines.push(Line::from("Training strategy signals:").style(Style::default().bold()));
            if candidate.recent_signals.is_empty() {
                lines.push(Line::from("No training-window strategy signals were produced."));
            } else {
                lines.extend(candidate.recent_signals.iter().map(|signal| {
                    Line::from(format!(
                        "{} {} | {}",
                        signal.generated_at, signal.side, signal.rationale
                    ))
                }));
            }
        }
        crate::strategy_optimization::OptimizationMode::ExecutionAware => {
            lines.push(Line::from(format!(
                "Test objective {:.2} | Test net PnL {:.2} | Test drawdown {:.2}",
                candidate.test_objective_value,
                candidate.test_realized_pnl,
                candidate.test_max_drawdown,
            )));
            lines.push(Line::from(format!(
                "Test success rate {:.1}% | Closed trades {} | Avg trade {:.2}",
                candidate.test_win_rate,
                candidate.test_closed_trades,
                candidate.test_average_trade_net_pnl
            )));
            lines.push(Line::from(format!(
                "Test payoff {:.2} | Profit factor {:.2} | Expectancy {:.2}",
                candidate.test_payoff_ratio,
                candidate.test_profit_factor,
                candidate.test_expectancy
            )));
            lines.push(Line::from(format!(
                "Test signals {} | Actionable {} | Blocked {}",
                candidate.test_generated_signals,
                candidate.test_generated_signals.saturating_sub(candidate.test_blocked_signals),
                candidate.test_blocked_signals
            )));
            lines.push(Line::from(""));
            lines.push(Line::from(format!(
                "Validation score {:.2} | Validation objective {:.2} | Validation net PnL {:.2} | Validation drawdown {:.2}",
                candidate.validation_score,
                candidate.validation_objective_value,
                candidate.validation_realized_pnl,
                candidate.validation_max_drawdown,
            )));
            lines.push(Line::from(format!(
                "Validation success rate {:.1}% | Closed trades {} | Avg trade {:.2}",
                candidate.validation_win_rate,
                candidate.validation_closed_trades,
                candidate.validation_average_trade_net_pnl
            )));
            lines.push(Line::from(format!(
                "Validation payoff {:.2} | Profit factor {:.2} | Expectancy {:.2}",
                candidate.validation_payoff_ratio,
                candidate.validation_profit_factor,
                candidate.validation_expectancy
            )));
            lines.push(Line::from(format!(
                "Validation signals {} | Actionable {} | Blocked {}",
                candidate.validation_generated_signals,
                candidate
                    .validation_generated_signals
                    .saturating_sub(candidate.validation_blocked_signals),
                candidate.validation_blocked_signals
            )));
            lines.push(Line::from(format!(
                "Training score {:.2} | Training objective {:.2} | Training net PnL {:.2} | Training drawdown {:.2} | delta {:+.2}",
                candidate.score,
                candidate.objective_value,
                candidate.realized_pnl,
                candidate.max_drawdown,
                candidate.validation_score - candidate.score
            )));
            lines.push(Line::from(format!(
                "Train success rate {:.1}% | Closed trades {} | Avg trade {:.2}",
                candidate.win_rate, candidate.closed_trades, candidate.average_trade_net_pnl
            )));
            lines.push(Line::from(format!(
                "Train payoff {:.2} | Profit factor {:.2} | Expectancy {:.2}",
                candidate.payoff_ratio, candidate.profit_factor, candidate.expectancy
            )));
            lines.push(Line::from(format!(
                "Train signals {} | Actionable {} | Blocked {}",
                candidate.generated_signals, actionable_signals, candidate.blocked_signals
            )));
            if let Some(blocker) = &candidate.dominant_blocker {
                lines.push(
                    Line::from(format!("Main blocker: {blocker}"))
                        .style(Style::default().fg(Color::LightRed).bold()),
                );
            }
            if let Some(blocker) = &candidate.validation_dominant_blocker {
                lines.push(
                    Line::from(format!("Validation blocker: {blocker}"))
                        .style(Style::default().fg(Color::LightRed).bold()),
                );
            }
        }
    }
    lines.push(Line::from(""));
    lines.extend(validation_guardrail_lines(candidate));
    lines.push(Line::from(""));
    lines.push(button_line("  ", "Replay Current Incumbent", false, Color::Green));
    lines.push(Line::from(
        "  Press Enter on Replay incumbent to load the current best and start on the held-out 3-month test window. Press w in Replay to switch windows.",
    ));

    lines
}

fn validation_first_candidate_intro_lines(
    optimization_mode: crate::strategy_optimization::OptimizationMode,
    objective_label: &str,
) -> Vec<Line<'static>> {
    vec![
        Line::from("These candidates are ranked on validation data, not training data.")
            .style(Style::default().fg(Color::Cyan)),
        Line::from(
            "Left-list order = final validation score, highest first. Training rank is shown only as context.",
        ),
        Line::from(format!(
            "The three headline numbers are: validation score | validation objective | training objective. Objective = {}.",
            objective_label
        )),
        Line::from(
            "The optimizer first screens all candidates on training, then fully validates/tests only the strongest training survivors.",
        ),
        Line::from(
            "The final 3 calendar months are held out as test data, and train/validation/test remain disjoint windows throughout optimization and replay.",
        ),
        Line::from(validation_ranking_rule(optimization_mode)),
        Line::from(""),
    ]
}

fn validation_ranking_rule(
    optimization_mode: crate::strategy_optimization::OptimizationMode,
) -> &'static str {
    match optimization_mode {
        crate::strategy_optimization::OptimizationMode::StrategyOnly => {
            "Final validation score starts from validation raw-signal count and then subtracts instability penalties."
        }
        crate::strategy_optimization::OptimizationMode::ExecutionAware => {
            "The archive prefers candidates that clear validation/test health checks and sane exit geometry, then ranks them by validation score after trade-count and stability penalties."
        }
    }
}

fn replay_compare_summary(compare_state: &ReplayCompareState) -> String {
    if let Some(overlay) = compare_state.overlay() {
        let mode = if compare_state.is_enabled() { "on" } else { "off" };
        return format!(
            "Compare {mode} | {base} {base_count} | {candidate} {candidate_count}",
            base = overlay.base_label,
            base_count = overlay.base_signals.len(),
            candidate = overlay.candidate_label,
            candidate_count = overlay.candidate_signals.len()
        );
    }

    if compare_state.is_available() {
        "Compare ready | press c to build overlay".to_string()
    } else {
        "Compare unavailable until you replay an optimized candidate.".to_string()
    }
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

fn walk_forward_summary_line(optimization_form: &StrategyOptimizationState) -> Line<'static> {
    let Some(candidate) = optimization_form.applied_candidate() else {
        return Line::from(
            "Walk-forward: apply an optimized candidate to keep its train/validation/test context in Replay.",
        );
    };

    Line::from(format!(
        "Walk-forward: {} replaying {} | train {:.2} on {} | validate {:.2} on {} | test {:.2} on {}",
        candidate.config.strategy_name(),
        optimization_form.applied_replay_focus().label(),
        candidate.score,
        optimization_form.optimization_window_label(),
        candidate.validation_score,
        optimization_form.validation_window_label(),
        candidate.test_objective_value,
        optimization_form.test_window_label()
    ))
}

fn candidate_instability_label(
    candidate: &OptimizationCandidate,
    optimization_mode: crate::strategy_optimization::OptimizationMode,
) -> String {
    match optimization_mode {
        crate::strategy_optimization::OptimizationMode::StrategyOnly => {
            if candidate.validation_stability_score < 55.0 {
                "Watch: validation signal distribution is uneven across slices.".to_string()
            } else if candidate.validation_supporting_slices * 2 < candidate.validation_slice_count
            {
                "Watch: most validation slices produced weak signal coverage.".to_string()
            } else {
                "Stable: validation signal flow stays reasonably consistent across slices."
                    .to_string()
            }
        }
        crate::strategy_optimization::OptimizationMode::ExecutionAware => {
            if !candidate.validation_trade_floor_met {
                format!(
                    "Watch: validation closed only {} trades, below the floor of {}.",
                    candidate.validation_closed_trades, candidate.min_validation_closed_trades
                )
            } else if candidate.validation_stability_score < 55.0 {
                "Watch: validation trade outcomes are unstable across slices.".to_string()
            } else {
                "Stable: validation trade outcomes stayed reasonably consistent across slices."
                    .to_string()
            }
        }
    }
}

fn block_rate(generated_signals: usize, blocked_signals: usize) -> f64 {
    if generated_signals == 0 { 0.0 } else { blocked_signals as f64 / generated_signals as f64 }
}

const MIN_EXIT_REWARD_TO_RISK_RATIO: f64 = 0.75;
const MAX_EXIT_REWARD_TO_RISK_RATIO: f64 = 5.0;
const MIN_PROMOTION_STABILITY_SCORE: f64 = 55.0;

fn candidate_exit_ratio(candidate: &OptimizationCandidate) -> Option<f64> {
    let trade_management = strategy_trade_management(candidate.config);

    if trade_management.stop_loss_points <= f64::EPSILON
        || trade_management.reward_multiple() <= f64::EPSILON
    {
        None
    } else {
        Some(trade_management.reward_multiple())
    }
}

fn candidate_promotion_ready(candidate: &OptimizationCandidate) -> bool {
    candidate.validation_trade_floor_met
        && candidate.validation_stability_score >= MIN_PROMOTION_STABILITY_SCORE
        && candidate.validation_realized_pnl > 0.0
        && candidate.validation_closed_trades > 0
        && candidate.validation_profit_factor > 1.0
        && candidate.validation_expectancy > 0.0
        && candidate.test_closed_trades > 0
        && candidate.test_realized_pnl > 0.0
        && candidate.test_profit_factor > 1.0
        && candidate.test_expectancy > 0.0
        && candidate_exit_ratio(candidate).is_some_and(|ratio| {
            ratio >= MIN_EXIT_REWARD_TO_RISK_RATIO && ratio <= MAX_EXIT_REWARD_TO_RISK_RATIO
        })
}

fn validation_guardrail_lines(candidate: &OptimizationCandidate) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    let basic_trade_floor = 5usize;

    if candidate.validation_closed_trades < basic_trade_floor {
        lines.push(
            Line::from(format!(
                "Guardrail: validation uses only {} closed trades. Treat this result as thin evidence.",
                candidate.validation_closed_trades
            ))
            .style(Style::default().fg(Color::LightRed).bold()),
        );
    }
    if candidate.min_validation_closed_trades > basic_trade_floor
        && !candidate.validation_trade_floor_met
    {
        lines.push(
            Line::from(format!(
                "Guardrail: validation did not meet the configured trade floor of {} closed trades.",
                candidate.min_validation_closed_trades
            ))
            .style(Style::default().fg(Color::LightRed).bold()),
        );
    }
    if candidate.validation_stability_score < 55.0 {
        lines.push(
            Line::from(format!(
                "Guardrail: validation stability is only {stability:.0}% across {count} slices.",
                stability = candidate.validation_stability_score,
                count = candidate.validation_slice_count
            ))
            .style(Style::default().fg(Color::LightRed).bold()),
        );
    }
    if candidate.validation_realized_pnl <= 0.0 {
        lines.push(
            Line::from(format!(
                "Guardrail: validation net PnL is {:.2}. The candidate did not prove profitability out of sample.",
                candidate.validation_realized_pnl
            ))
            .style(Style::default().fg(Color::LightRed).bold()),
        );
    }
    if candidate.validation_closed_trades > 0 && candidate.validation_profit_factor < 1.0 {
        lines.push(
            Line::from(format!(
                "Guardrail: validation profit factor is {:.2}, so gross losses still outweigh gross profits.",
                candidate.validation_profit_factor
            ))
            .style(Style::default().fg(Color::LightRed).bold()),
        );
    }
    if candidate.validation_closed_trades > 0 && candidate.validation_expectancy <= 0.0 {
        lines.push(
            Line::from(format!(
                "Guardrail: validation expectancy is {:.2} per trade, so average trade quality is still non-positive.",
                candidate.validation_expectancy
            ))
            .style(Style::default().fg(Color::LightRed).bold()),
        );
    }
    if candidate.test_closed_trades == 0 {
        lines.push(
            Line::from(
                "Guardrail: the held-out 3-month test window closed no trades, so there is no forward-style confirmation yet.",
            )
            .style(Style::default().fg(Color::LightRed).bold()),
        );
    } else {
        if candidate.test_realized_pnl <= 0.0 {
            lines.push(
                Line::from(format!(
                    "Guardrail: test net PnL is {:.2}. The candidate did not stay profitable on the untouched 3-month test window.",
                    candidate.test_realized_pnl
                ))
                .style(Style::default().fg(Color::LightRed).bold()),
            );
        }
        if candidate.test_profit_factor <= 1.0 {
            lines.push(
                Line::from(format!(
                    "Guardrail: test profit factor is {:.2}, so forward-style gross losses still outweigh gross profits.",
                    candidate.test_profit_factor
                ))
                .style(Style::default().fg(Color::LightRed).bold()),
            );
        }
        if candidate.test_expectancy <= 0.0 {
            lines.push(
                Line::from(format!(
                    "Guardrail: test expectancy is {:.2} per trade, so average trade quality did not hold up on the untouched 3-month test window.",
                    candidate.test_expectancy
                ))
                .style(Style::default().fg(Color::LightRed).bold()),
            );
        }
    }
    match candidate_exit_ratio(candidate) {
        Some(ratio)
            if ratio < MIN_EXIT_REWARD_TO_RISK_RATIO || ratio > MAX_EXIT_REWARD_TO_RISK_RATIO =>
        {
            lines.push(
                Line::from(format!(
                    "Guardrail: target/stop ratio is {:.2}x, outside the optimizer health band of {:.2}x to {:.2}x.",
                    ratio,
                    MIN_EXIT_REWARD_TO_RISK_RATIO,
                    MAX_EXIT_REWARD_TO_RISK_RATIO
                ))
                .style(Style::default().fg(Color::LightRed).bold()),
            );
        }
        None => {
            lines.push(
                Line::from(
                    "Guardrail: stop and target must both be positive before this candidate is considered promotion-ready.",
                )
                .style(Style::default().fg(Color::LightRed).bold()),
            );
        }
        Some(_) => {}
    }

    if lines.is_empty() {
        lines.push(
            Line::from(
                "Guardrail: validation and test both cleared the basic checks for trade count, expectancy, profit factor, and exit geometry.",
            )
            .style(Style::default().fg(Color::Green)),
        );
    }

    lines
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

fn button_line(prefix: &str, label: &str, selected: bool, tone: Color) -> Line<'static> {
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

fn human_run_kind(run_kind: &str) -> &'static str {
    match run_kind {
        "optimization_candidate" => "optimization candidate",
        "optimization_validation" => "optimization validation",
        "backtest" => "backtest",
        _ => "saved run",
    }
}

fn format_signed(value: f64) -> String {
    if value >= 0.0 { format!("+{value:.2}") } else { format!("{value:.2}") }
}

fn format_signed_usize(current: usize, previous: usize) -> String {
    if current >= previous {
        format!("+{}", current - previous)
    } else {
        format!("-{}", previous - current)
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
        candle_lines, event_lines, format_bars_per_second, format_rate, replay_compare_summary,
        replay_summary_compare_line, replay_summary_legend_line,
    };
    use crate::bar_aggregation::ChartBar;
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
