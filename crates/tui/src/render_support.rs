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
use chrono::Utc;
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

#[allow(clippy::too_many_arguments)]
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
        ActiveTab::PaperTrading => paper_trading_controls_line(paper_trading),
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

fn paper_trading_controls_line(paper_trading: &PaperTradingState) -> Line<'static> {
    let status = paper_trading.status_message().map(str::to_string).unwrap_or_else(|| {
        if paper_trading.sessions().is_empty() {
            "Create a paper session from the Leaderboard tab to prepare live execution."
                .to_string()
        } else {
            "Review saved paper sessions here, refresh with r, and use s/a/x to start, run, or stop the selected session."
                .to_string()
        }
    });

    let mut spans = vec![
        Span::raw(format!("Paper sessions {}", paper_trading.sessions().len())),
        Span::raw("  "),
    ];

    if let Some(session) = paper_trading.selected_session() {
        spans.extend([
            Span::raw(format!(
                "Selected #{} {} {} {} {} {}",
                session.id,
                session.status.as_str().replace('_', " "),
                session.provider,
                session.environment,
                session.root,
                session.timeframe
            )),
            Span::raw("  "),
            Span::raw(format!(
                "Telemetry bars {} events {} refresh {}",
                paper_trading.selected_recent_bars().len(),
                paper_trading.selected_session_events().len(),
                paper_trading_refresh_age_label(paper_trading)
            )),
            Span::raw("  "),
            Span::raw(format!("Account {}", paper_trading_account_status_label(paper_trading))),
            Span::raw("  "),
            Span::raw(format!("Gateway {}", paper_trading_gateway_status_label(paper_trading))),
            Span::raw("  "),
            Span::raw(format!(
                "Runtime {}",
                paper_trading_runtime_label(paper_trading, session.id)
            )),
            Span::raw("  "),
        ]);
    }

    spans.extend([
        Span::styled("↑/↓", Style::default().fg(Color::Cyan)),
        Span::raw(" change selected session  "),
        Span::styled("g", Style::default().fg(Color::Cyan)),
        Span::raw(" gateway start  "),
        Span::styled("o", Style::default().fg(Color::Cyan)),
        Span::raw(" open login  "),
        Span::styled("s", Style::default().fg(Color::Cyan)),
        Span::raw(" start  "),
        Span::styled("a", Style::default().fg(Color::Cyan)),
        Span::raw(" run loop  "),
        Span::styled("r", Style::default().fg(Color::Cyan)),
        Span::raw(" refresh  "),
        Span::styled("x", Style::default().fg(Color::Cyan)),
        Span::raw(" stop  "),
        Span::styled("Tab", Style::default().fg(Color::Cyan)),
        Span::raw(" switch view  "),
        Span::raw(status),
    ]);

    Line::from(spans)
}

fn paper_trading_refresh_age_label(paper_trading: &PaperTradingState) -> String {
    let Some(last_refresh_at) = paper_trading.last_refresh_at() else {
        return "not yet".to_string();
    };
    let age = Utc::now().signed_duration_since(last_refresh_at).num_seconds().max(0);
    format!("{age}s ago")
}

fn paper_trading_account_status_label(paper_trading: &PaperTradingState) -> String {
    match paper_trading.selected_account_snapshot() {
        Some(snapshot) => {
            let connection = if snapshot.connected { "connected" } else { "disconnected" };
            snapshot
                .account_id
                .as_ref()
                .map(|account_id| format!("{connection} {account_id}"))
                .unwrap_or_else(|| connection.to_string())
        }
        None => "snapshot n/a".to_string(),
    }
}

fn paper_trading_gateway_status_label(paper_trading: &PaperTradingState) -> String {
    paper_trading
        .selected_gateway_summary()
        .map(|summary| summary.status_label.clone())
        .unwrap_or_else(|| "n/a".to_string())
}

fn paper_trading_runtime_label(paper_trading: &PaperTradingState, session_id: i64) -> String {
    if paper_trading.active_runtime_session_id() == Some(session_id) {
        return paper_trading
            .active_runtime_pid()
            .map(|pid| format!("active pid {pid}"))
            .unwrap_or_else(|| "active".to_string());
    }

    paper_trading
        .active_runtime_session_id()
        .map(|active_session_id| format!("active on #{active_session_id}"))
        .unwrap_or_else(|| "idle".to_string())
}

#[cfg(test)]
mod tests {
    use super::{
        paper_trading_account_status_label, paper_trading_controls_line,
        paper_trading_gateway_status_label, paper_trading_runtime_label,
    };
    use crate::paper_trading_tab::{
        PaperTradingAccountSummary, PaperTradingGatewayStatusKind, PaperTradingGatewaySummary,
        PaperTradingState,
    };
    use tradebot_domain::{
        Bar, ContractRoot, InstrumentId, PaperTradingEventLevel, PaperTradingProvider,
        PaperTradingSessionStatus, Timeframe, TradingEnvironment,
    };
    use tradebot_storage::{StoredPaperTradingSession, StoredPaperTradingSessionEvent};

    fn session(id: i64, status: PaperTradingSessionStatus) -> StoredPaperTradingSession {
        StoredPaperTradingSession {
            id,
            created_at: "2026-04-04T14:00:00Z".to_string(),
            updated_at: "2026-04-04T14:02:00Z".to_string(),
            status,
            provider: PaperTradingProvider::Ibkr,
            environment: TradingEnvironment::Paper,
            market_data_source: "databento".to_string(),
            strategy_name: "moving_average_crossover".to_string(),
            strategy_signature: format!("sig-{id}"),
            strategy_config_json: "{}".to_string(),
            simulation_settings_json: "{}".to_string(),
            optimization_mode: "execution-aware".to_string(),
            optimization_objective: "validation pnl".to_string(),
            root: "MNQ".to_string(),
            timeframe: "1m".to_string(),
            selected_recorded_at: "2026-04-04T13:59:00Z".to_string(),
            selected_test_start_at: "2026-04-04T13:00:00Z".to_string(),
            selected_test_end_at: "2026-04-04T14:00:00Z".to_string(),
            started_at: Some("2026-04-04T14:00:00Z".to_string()),
            stopped_at: None,
            latest_error: None,
        }
    }

    fn event(session_id: i64, message: &str) -> StoredPaperTradingSessionEvent {
        StoredPaperTradingSessionEvent {
            session_id,
            recorded_at: "2026-04-04T14:02:00Z".to_string(),
            level: PaperTradingEventLevel::Info,
            message: message.to_string(),
        }
    }

    fn bar(minute: u32) -> Bar {
        Bar {
            instrument: InstrumentId::Continuous(ContractRoot::Mnq),
            root: ContractRoot::Mnq,
            timeframe: Timeframe::OneMinute,
            timestamp: chrono::Utc::now() - chrono::Duration::minutes(i64::from(5 - minute)),
            open: 1.0,
            high: 2.0,
            low: 0.5,
            close: 1.5,
            volume: 10,
        }
    }

    fn snapshot() -> PaperTradingAccountSummary {
        PaperTradingAccountSummary {
            connected: true,
            account_id: Some("DU123456".to_string()),
            cash_balance: Some(1000.0),
            net_liquidation_value: Some(1010.0),
            position_label: "MNQ long x1".to_string(),
        }
    }

    fn gateway_summary() -> PaperTradingGatewaySummary {
        PaperTradingGatewaySummary {
            kind: PaperTradingGatewayStatusKind::LoginRequired,
            status_label: "IBKR LOGIN REQUIRED".to_string(),
            detail: "gateway reachable but login is still required".to_string(),
            next_step: "Open https://localhost:5152 and sign in.".to_string(),
        }
    }

    #[test]
    fn paper_trading_controls_line_surfaces_selected_session_telemetry() {
        let mut state =
            PaperTradingState::new(vec![session(7, PaperTradingSessionStatus::Running)]);
        state.refresh_selected_session_context(
            |session_id| Ok(vec![event(session_id, "runtime bootstrapped")]),
            |_| Ok(vec![bar(1), bar(2)]),
            |_| Ok(Some(snapshot())),
            |_| Ok(Some(gateway_summary())),
        );
        state.mark_runtime_started(7, 4321);

        let rendered = paper_trading_controls_line(&state).to_string();

        assert!(rendered.contains("Selected #7 running ibkr paper MNQ 1m"));
        assert!(rendered.contains("Telemetry bars 2 events 1 refresh"));
        assert!(rendered.contains("Account connected DU123456"));
        assert!(rendered.contains("Gateway IBKR LOGIN REQUIRED"));
        assert!(rendered.contains("Runtime active pid 4321"));
        assert!(rendered.contains("run loop"));
    }

    #[test]
    fn paper_trading_runtime_label_tracks_other_active_session() {
        let mut state =
            PaperTradingState::new(vec![session(7, PaperTradingSessionStatus::Configured)]);
        state.mark_runtime_started(9, 1234);

        assert_eq!(paper_trading_runtime_label(&state, 7), "active on #9");
    }

    #[test]
    fn paper_trading_account_status_handles_missing_snapshot() {
        let state = PaperTradingState::new(vec![session(7, PaperTradingSessionStatus::Configured)]);

        assert_eq!(paper_trading_account_status_label(&state), "snapshot n/a");
    }

    #[test]
    fn paper_trading_gateway_status_handles_missing_summary() {
        let state = PaperTradingState::new(vec![session(7, PaperTradingSessionStatus::Configured)]);

        assert_eq!(paper_trading_gateway_status_label(&state), "n/a");
    }
}
