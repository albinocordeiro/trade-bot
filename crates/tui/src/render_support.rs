use crate::{
    paper_trading_tab::PaperTradingState,
    replay::{ActiveTab, PlaybackState},
    replay_compare::ReplayCompareState,
    run_comparison::RunComparisonState,
    settings_tab::SettingsTabState,
    strategy_form::StrategyFormState,
    strategy_leaderboard::StrategyLeaderboardState,
    strategy_optimization::{OptimizationPanelFocus, StrategyOptimizationState},
    trades_tab::TradesTabState,
};
use ratatui::{
    prelude::Stylize,
    style::{Color, Style},
    text::{Line, Span, Text},
    widgets::{Block, Borders, Paragraph, Tabs},
};
use tradebot_backtest::BacktestReplay;
use tradebot_engine::PropRuleGuard;
use tradebot_storage::OperatorSnapshot;
use tradebot_strategy_sdk::Strategy;

pub(crate) fn tab_bar(active_tab: ActiveTab) -> Tabs<'static> {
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

pub(crate) fn status_panel<S, G>(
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
                        "Compare the selected run, press x for CSV, or press m for a journal-ready markdown summary."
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
                Span::styled("m", Style::default().fg(Color::Cyan)),
                Span::raw(" export journal  "),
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

pub(crate) fn replay_compare_summary(compare_state: &ReplayCompareState) -> String {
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
