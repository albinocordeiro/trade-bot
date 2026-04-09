use crate::paper_trading_tab::{PaperTradingAccountSummary, PaperTradingGatewaySummary};
use crate::{
    paper_trading_tab::{PaperTradingAction, PaperTradingState},
    render::draw_tui,
    replay_compare::{ReplayCompareOverlay, ReplayCompareState},
    run_comparison::{RunComparisonAction, RunComparisonState},
    settings_tab::{SettingsTabAction, SettingsTabState},
    strategy_catalog::{
        built_in_replay_strategy_kinds, default_replay_strategy_config, next_replay_strategy_kind,
    },
    strategy_form::{ChartTimeframe, ReplayStrategyConfig, StrategyFormAction, StrategyFormState},
    strategy_leaderboard::{StrategyLeaderboardAction, StrategyLeaderboardState},
    strategy_optimization::{
        OptimizationAction, OptimizationWindow, ReplayOptimizer, StrategyOptimizationState,
    },
    trades_tab::{TradesTabAction, TradesTabState},
};
use anyhow::Result;
use crossterm::{
    event::{self, Event, KeyCode, KeyEventKind},
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use ratatui::{
    prelude::{Backend, CrosstermBackend, Terminal},
    style::{Color, Style},
};
use std::{
    collections::{BTreeMap, VecDeque},
    io,
    path::PathBuf,
    process::Child,
    time::{Duration, Instant},
};
use tradebot_backtest::{BacktestReplay, TradeQualityMetrics};
use tradebot_domain::{Bar, SimulationSettings};
use tradebot_engine::PropRuleGuard;
use tradebot_storage::{
    OperatorSnapshot, StoredOptimizedStrategyResult, StoredPaperTradingSession,
    StoredPaperTradingSessionEvent,
};
use tradebot_strategy_sdk::Strategy;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PlaybackSettings {
    pub candle_interval: Duration,
    pub chart_window: usize,
    pub candle_list_len: usize,
    pub event_list_len: usize,
}

impl PlaybackSettings {
    pub fn from_millis(playback_ms: u64) -> Self {
        Self {
            candle_interval: Duration::from_millis(playback_ms.max(1)),
            chart_window: 60,
            candle_list_len: 10,
            event_list_len: 10,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ActiveTab {
    Replay,
    Strategy,
    StrategyOptimization,
    Trades,
    Runs,
    Leaderboard,
    PaperTrading,
    Settings,
    SignalFeed,
}

impl ActiveTab {
    pub(crate) fn index(self) -> usize {
        match self {
            Self::Replay => 0,
            Self::Strategy => 1,
            Self::StrategyOptimization => 2,
            Self::Trades => 3,
            Self::Runs => 4,
            Self::Leaderboard => 5,
            Self::PaperTrading => 6,
            Self::Settings => 7,
            Self::SignalFeed => 8,
        }
    }

    fn next(self) -> Self {
        match self {
            Self::Replay => Self::Strategy,
            Self::Strategy => Self::StrategyOptimization,
            Self::StrategyOptimization => Self::Trades,
            Self::Trades => Self::Runs,
            Self::Runs => Self::Leaderboard,
            Self::Leaderboard => Self::PaperTrading,
            Self::PaperTrading => Self::Settings,
            Self::Settings => Self::SignalFeed,
            Self::SignalFeed => Self::Replay,
        }
    }

    fn previous(self) -> Self {
        match self {
            Self::Replay => Self::SignalFeed,
            Self::Strategy => Self::Replay,
            Self::StrategyOptimization => Self::Strategy,
            Self::Trades => Self::StrategyOptimization,
            Self::Runs => Self::Trades,
            Self::Leaderboard => Self::Runs,
            Self::PaperTrading => Self::Leaderboard,
            Self::Settings => Self::PaperTrading,
            Self::SignalFeed => Self::Settings,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PlaybackSpeed {
    Timed(Duration),
    Unlimited,
}

#[derive(Clone, Debug)]
pub(crate) struct PlaybackState {
    pub(crate) paused: bool,
    pub(crate) speed: PlaybackSpeed,
    recent_step_times: VecDeque<Instant>,
}

const MIN_CANDLE_INTERVAL_US: u64 = 100;
const MAX_CANDLE_INTERVAL_US: u64 = 10_000_000;
const SPEED_SAMPLE_WINDOW: usize = 100;

impl PlaybackState {
    fn new(settings: &PlaybackSettings) -> Self {
        Self {
            paused: false,
            speed: PlaybackSpeed::Timed(settings.candle_interval),
            recent_step_times: VecDeque::with_capacity(SPEED_SAMPLE_WINDOW),
        }
    }

    pub(crate) fn status_label(&self, finished: bool) -> &'static str {
        if finished {
            "Complete"
        } else if self.paused {
            "Paused"
        } else {
            "Playing"
        }
    }

    pub(crate) fn status_style(&self, finished: bool) -> Style {
        if finished {
            Style::default().fg(Color::Green)
        } else if self.paused {
            Style::default().fg(Color::LightYellow)
        } else {
            Style::default().fg(Color::Cyan)
        }
    }

    fn poll_timeout(&self, active_tab: ActiveTab, finished: bool, last_tick: Instant) -> Duration {
        if self.paused || finished || active_tab != ActiveTab::Replay {
            Duration::from_millis(250)
        } else {
            match self.speed {
                PlaybackSpeed::Timed(candle_interval) => {
                    candle_interval.saturating_sub(last_tick.elapsed())
                }
                PlaybackSpeed::Unlimited => Duration::ZERO,
            }
        }
    }

    pub(crate) fn increase_speed(&mut self) {
        self.speed = match self.speed {
            PlaybackSpeed::Timed(candle_interval) => {
                let interval_micros = candle_interval.as_micros().max(1) as u64;
                if interval_micros <= MIN_CANDLE_INTERVAL_US {
                    PlaybackSpeed::Unlimited
                } else {
                    PlaybackSpeed::Timed(Duration::from_micros(
                        (interval_micros / 2).max(MIN_CANDLE_INTERVAL_US),
                    ))
                }
            }
            PlaybackSpeed::Unlimited => PlaybackSpeed::Unlimited,
        };
    }

    pub(crate) fn decrease_speed(&mut self) {
        self.speed = match self.speed {
            PlaybackSpeed::Unlimited => {
                PlaybackSpeed::Timed(Duration::from_micros(MIN_CANDLE_INTERVAL_US))
            }
            PlaybackSpeed::Timed(candle_interval) => PlaybackSpeed::Timed(Duration::from_micros(
                (candle_interval.as_micros().max(1) as u64)
                    .saturating_mul(2)
                    .min(MAX_CANDLE_INTERVAL_US),
            )),
        };
    }

    pub(crate) fn target_speed_label(&self) -> String {
        match self.speed {
            PlaybackSpeed::Timed(candle_interval) => {
                format!("{} bars/s", format_bars_per_second(candle_interval))
            }
            PlaybackSpeed::Unlimited => "INF".to_string(),
        }
    }

    pub(crate) fn actual_speed_label(&self) -> String {
        self.actual_bars_per_second()
            .map(|bars_per_second| format!("{} bars/s avg(100)", format_rate(bars_per_second)))
            .unwrap_or_else(|| "warming up".to_string())
    }

    fn actual_bars_per_second(&self) -> Option<f64> {
        let first = self.recent_step_times.front()?;
        let last = self.recent_step_times.back()?;
        if self.recent_step_times.len() < 2 {
            return None;
        }

        let elapsed = last.duration_since(*first).as_secs_f64();
        if elapsed <= f64::EPSILON {
            return None;
        }

        Some((self.recent_step_times.len().saturating_sub(1)) as f64 / elapsed)
    }

    fn reset_speed_samples(&mut self) {
        self.recent_step_times.clear();
    }

    fn record_step(&mut self, recorded_at: Instant) {
        self.recent_step_times.push_back(recorded_at);
        if self.recent_step_times.len() > SPEED_SAMPLE_WINDOW {
            self.recent_step_times.pop_front();
        }
    }

    fn is_unlimited(&self) -> bool {
        matches!(self.speed, PlaybackSpeed::Unlimited)
    }
}

fn format_bars_per_second(duration: Duration) -> String {
    format_rate(1.0 / duration.as_secs_f64())
}

fn format_rate(rate: f64) -> String {
    let formatted = format!("{rate:.2}");
    formatted.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn initial_strategy_drafts(
    current: ReplayStrategyConfig,
) -> BTreeMap<String, ReplayStrategyConfig> {
    let mut drafts = BTreeMap::new();

    for kind in built_in_replay_strategy_kinds() {
        if let Some(default_config) = default_replay_strategy_config(kind) {
            drafts.insert((*kind).to_string(), default_config);
        }
    }
    drafts.insert(current.strategy_name().to_string(), current);

    drafts
}

#[allow(clippy::too_many_arguments)]
pub fn run_replay_dashboard<S, G, F, O, C>(
    replay: BacktestReplay<S, G>,
    snapshot: &OperatorSnapshot,
    settings: PlaybackSettings,
    initial_strategy_config: ReplayStrategyConfig,
    initial_simulation_settings: SimulationSettings,
    initial_chart_timeframe: ChartTimeframe,
    rebuild_replay: F,
    optimizer: O,
    compare_strategies: C,
    load_run_trade_quality: impl Fn(&str) -> Result<TradeQualityMetrics>,
    export_run_csv: impl Fn(&str) -> Result<PathBuf>,
    export_run_markdown: impl Fn(&str) -> Result<PathBuf>,
    load_strategy_leaderboard: impl Fn() -> Result<Vec<StoredOptimizedStrategyResult>>,
    load_paper_trading_sessions: impl Fn() -> Result<Vec<StoredPaperTradingSession>>,
    load_paper_trading_session_events: impl Fn(i64) -> Result<Vec<StoredPaperTradingSessionEvent>>,
    load_paper_trading_recent_bars: impl Fn(i64) -> Result<Vec<Bar>>,
    load_paper_trading_account_snapshot: impl Fn(i64) -> Result<Option<PaperTradingAccountSummary>>,
    load_paper_trading_gateway_summary: impl Fn(i64) -> Result<Option<PaperTradingGatewaySummary>>,
    create_paper_trading_session: impl Fn(
        &StoredOptimizedStrategyResult,
    ) -> Result<StoredPaperTradingSession>,
    start_ibkr_gateway_for_session: impl Fn(i64) -> Result<String>,
    open_ibkr_login_for_session: impl Fn(i64) -> Result<String>,
    start_paper_trading_session: impl Fn(i64) -> Result<StoredPaperTradingSession>,
    run_paper_trading_session: impl Fn(i64) -> Result<Child>,
    stop_paper_trading_session: impl Fn(i64) -> Result<StoredPaperTradingSession>,
) -> Result<()>
where
    S: Strategy,
    G: PropRuleGuard,
    F: Fn(
        &ReplayStrategyConfig,
        &SimulationSettings,
        Option<&OptimizationWindow>,
    ) -> BacktestReplay<S, G>,
    O: ReplayOptimizer,
    C: Fn(
        &ReplayStrategyConfig,
        &ReplayStrategyConfig,
        Option<&OptimizationWindow>,
    ) -> ReplayCompareOverlay,
{
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let mut optimization_form = StrategyOptimizationState::new(initial_strategy_config);
    if let Some(saved_session) = optimizer.snapshot() {
        optimization_form.load_optimizer_session(saved_session);
    }

    let result = run_loop(
        &mut terminal,
        replay,
        snapshot,
        settings,
        StrategyFormState::new(initial_strategy_config, initial_chart_timeframe),
        optimization_form,
        TradesTabState::new(),
        RunComparisonState::new(snapshot.recent_runs.clone()),
        StrategyLeaderboardState::new(snapshot.strategy_leaderboard.clone()),
        PaperTradingState::new(snapshot.paper_trading_sessions.clone()),
        SettingsTabState::new(initial_simulation_settings),
        rebuild_replay,
        optimizer,
        compare_strategies,
        load_run_trade_quality,
        export_run_csv,
        export_run_markdown,
        load_strategy_leaderboard,
        load_paper_trading_sessions,
        load_paper_trading_session_events,
        load_paper_trading_recent_bars,
        load_paper_trading_account_snapshot,
        load_paper_trading_gateway_summary,
        create_paper_trading_session,
        start_ibkr_gateway_for_session,
        open_ibkr_login_for_session,
        start_paper_trading_session,
        run_paper_trading_session,
        stop_paper_trading_session,
    );

    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;
    result
}

#[allow(clippy::too_many_arguments)]
fn run_loop<B, S, G, F, O, C>(
    terminal: &mut Terminal<B>,
    mut replay: BacktestReplay<S, G>,
    snapshot: &OperatorSnapshot,
    settings: PlaybackSettings,
    mut strategy_form: StrategyFormState,
    mut optimization_form: StrategyOptimizationState,
    mut trades_tab: TradesTabState,
    mut run_comparison: RunComparisonState,
    mut strategy_leaderboard: StrategyLeaderboardState,
    mut paper_trading: PaperTradingState,
    mut settings_tab: SettingsTabState,
    rebuild_replay: F,
    mut optimizer: O,
    compare_strategies: C,
    load_run_trade_quality: impl Fn(&str) -> Result<TradeQualityMetrics>,
    export_run_csv: impl Fn(&str) -> Result<PathBuf>,
    export_run_markdown: impl Fn(&str) -> Result<PathBuf>,
    load_strategy_leaderboard: impl Fn() -> Result<Vec<StoredOptimizedStrategyResult>>,
    load_paper_trading_sessions: impl Fn() -> Result<Vec<StoredPaperTradingSession>>,
    load_paper_trading_session_events: impl Fn(i64) -> Result<Vec<StoredPaperTradingSessionEvent>>,
    load_paper_trading_recent_bars: impl Fn(i64) -> Result<Vec<Bar>>,
    load_paper_trading_account_snapshot: impl Fn(i64) -> Result<Option<PaperTradingAccountSummary>>,
    load_paper_trading_gateway_summary: impl Fn(i64) -> Result<Option<PaperTradingGatewaySummary>>,
    create_paper_trading_session: impl Fn(
        &StoredOptimizedStrategyResult,
    ) -> Result<StoredPaperTradingSession>,
    start_ibkr_gateway_for_session: impl Fn(i64) -> Result<String>,
    open_ibkr_login_for_session: impl Fn(i64) -> Result<String>,
    start_paper_trading_session: impl Fn(i64) -> Result<StoredPaperTradingSession>,
    run_paper_trading_session: impl Fn(i64) -> Result<Child>,
    stop_paper_trading_session: impl Fn(i64) -> Result<StoredPaperTradingSession>,
) -> Result<()>
where
    B: Backend,
    S: Strategy,
    G: PropRuleGuard,
    F: Fn(
        &ReplayStrategyConfig,
        &SimulationSettings,
        Option<&OptimizationWindow>,
    ) -> BacktestReplay<S, G>,
    O: ReplayOptimizer,
    C: Fn(
        &ReplayStrategyConfig,
        &ReplayStrategyConfig,
        Option<&OptimizationWindow>,
    ) -> ReplayCompareOverlay,
{
    let mut playback = PlaybackState::new(&settings);
    let mut active_tab = ActiveTab::Replay;
    let mut strategy_drafts = initial_strategy_drafts(strategy_form.strategy_config());
    let mut compare_state = ReplayCompareState::default();
    let mut feed_offset = 0usize;
    let mut last_tick = Instant::now();
    let mut last_paper_refresh = Instant::now();
    let mut paper_runtime_process: Option<(i64, Child)> = None;
    run_comparison.refresh_selected_trade_quality(&load_run_trade_quality);

    initialize_replay(&mut replay, &mut playback, &mut last_tick)?;

    loop {
        terminal.draw(|frame| {
            draw_tui(
                frame,
                &replay,
                snapshot,
                &settings,
                &playback,
                &strategy_form,
                &optimization_form,
                &trades_tab,
                &run_comparison,
                &strategy_leaderboard,
                &paper_trading,
                &settings_tab,
                &compare_state,
                active_tab,
                &mut feed_offset,
            )
        })?;
        let timeout = playback.poll_timeout(active_tab, replay.is_finished(), last_tick);

        if event::poll(timeout)? {
            if let Event::Key(key) = event::read()? {
                if key.kind != KeyEventKind::Press {
                    continue;
                }

                if active_tab == ActiveTab::Settings {
                    match settings_tab.handle_key(key.code) {
                        SettingsTabAction::RebuildReplay(simulation_settings) => {
                            if optimization_form.is_running() {
                                match optimizer.pause() {
                                    Ok(snapshot) => optimization_form.load_optimizer_session(snapshot),
                                    Err(error) => optimization_form.set_error(format!(
                                        "Failed to pause optimizer before applying settings: {error}"
                                    )),
                                }
                            }
                            optimization_form.clear_applied_candidate();
                            replay = rebuild_replay(
                                &strategy_form.strategy_config(),
                                &simulation_settings,
                                None,
                            );
                            restart_replay(
                                &mut replay,
                                &mut playback,
                                &mut feed_offset,
                                &mut last_tick,
                            )?;
                            active_tab = ActiveTab::Replay;
                            continue;
                        }
                        SettingsTabAction::Redraw => continue,
                        SettingsTabAction::None => {}
                    }
                }

                if active_tab == ActiveTab::Strategy {
                    if key.code == KeyCode::Char('s') {
                        if optimization_form.is_running() {
                            match optimizer.pause() {
                                Ok(snapshot) => optimization_form.load_optimizer_session(snapshot),
                                Err(error) => optimization_form.set_error(format!(
                                    "Failed to pause optimizer before switching strategy: {error}"
                                )),
                            }
                        }
                        let current = strategy_form.strategy_config();
                        strategy_drafts.insert(current.strategy_name().to_string(), current);
                        let next = next_replay_strategy_kind(current.strategy_name())
                            .and_then(|kind| {
                                strategy_drafts
                                    .get(kind)
                                    .copied()
                                    .or_else(|| default_replay_strategy_config(kind))
                            })
                            .unwrap_or(current);
                        strategy_form.replace_config(next);
                        optimization_form.replace_strategy(next);
                        strategy_drafts.insert(next.strategy_name().to_string(), next);
                        compare_state.clear();
                        replay = rebuild_replay(
                            &strategy_form.strategy_config(),
                            &settings_tab.settings(),
                            None,
                        );
                        restart_replay(
                            &mut replay,
                            &mut playback,
                            &mut feed_offset,
                            &mut last_tick,
                        )?;
                        continue;
                    }
                    match strategy_form.handle_key(key.code) {
                        StrategyFormAction::RebuildReplay => {
                            if optimization_form.is_running() {
                                match optimizer.pause() {
                                    Ok(snapshot) => optimization_form.load_optimizer_session(snapshot),
                                    Err(error) => optimization_form.set_error(format!(
                                        "Failed to pause optimizer before updating strategy values: {error}"
                                    )),
                                }
                            }
                            optimization_form.clear_applied_candidate();
                            let current = strategy_form.strategy_config();
                            strategy_drafts.insert(current.strategy_name().to_string(), current);
                            optimization_form.synchronize_strategy(current);
                            compare_state.clear();
                            replay = rebuild_replay(&current, &settings_tab.settings(), None);
                            restart_replay(
                                &mut replay,
                                &mut playback,
                                &mut feed_offset,
                                &mut last_tick,
                            )?;
                            continue;
                        }
                        StrategyFormAction::Redraw => continue,
                        StrategyFormAction::None => {}
                    }
                }

                if active_tab == ActiveTab::StrategyOptimization {
                    match optimization_form.handle_key(key.code) {
                        OptimizationAction::StartOrResume(search_space) => {
                            match optimizer.start_or_resume(search_space, settings_tab.settings()) {
                                Ok(snapshot) => optimization_form.load_optimizer_session(snapshot),
                                Err(error) => optimization_form
                                    .set_error(format!("Optimization failed to start: {error}")),
                            }
                            continue;
                        }
                        OptimizationAction::PauseOptimization => {
                            match optimizer.pause() {
                                Ok(snapshot) => optimization_form.load_optimizer_session(snapshot),
                                Err(error) => optimization_form
                                    .set_error(format!("Optimization failed to pause: {error}")),
                            }
                            continue;
                        }
                        OptimizationAction::ApplyOptimizedCandidate(candidate) => {
                            let previous_config = strategy_form.strategy_config();
                            let config = candidate.config;
                            optimization_form.apply_optimized_candidate(candidate);
                            let replay_window = optimization_form.active_replay_window().cloned();
                            strategy_form.replace_config(config);
                            let current = strategy_form.strategy_config();
                            strategy_drafts.insert(current.strategy_name().to_string(), current);
                            compare_state.configure(
                                "Previous",
                                "Optimized",
                                previous_config,
                                current,
                            );
                            replay = rebuild_replay(
                                &current,
                                &settings_tab.settings(),
                                replay_window.as_ref(),
                            );
                            active_tab = ActiveTab::Replay;
                            restart_replay(
                                &mut replay,
                                &mut playback,
                                &mut feed_offset,
                                &mut last_tick,
                            )?;
                            continue;
                        }
                        OptimizationAction::Redraw => continue,
                        OptimizationAction::None => {}
                    }
                }

                if active_tab == ActiveTab::Runs {
                    match run_comparison.handle_key(key.code) {
                        RunComparisonAction::ExportSelected => {
                            if let Some(run_name) = run_comparison.selected_run_name() {
                                match export_run_csv(run_name) {
                                    Ok(path) => {
                                        run_comparison.set_status(format!(
                                            "Exported {} to {}",
                                            run_name,
                                            path.display()
                                        ));
                                    }
                                    Err(error) => {
                                        run_comparison.set_status(format!(
                                            "Export failed for {}: {}",
                                            run_name, error
                                        ));
                                    }
                                }
                            }
                            continue;
                        }
                        RunComparisonAction::ExportSelectedJournal => {
                            if let Some(run_name) = run_comparison.selected_run_name() {
                                match export_run_markdown(run_name) {
                                    Ok(path) => {
                                        run_comparison.set_status(format!(
                                            "Exported {} journal summary to {}",
                                            run_name,
                                            path.display()
                                        ));
                                    }
                                    Err(error) => {
                                        run_comparison.set_status(format!(
                                            "Journal export failed for {}: {}",
                                            run_name, error
                                        ));
                                    }
                                }
                            }
                            continue;
                        }
                        RunComparisonAction::Redraw => {
                            run_comparison.refresh_selected_trade_quality(&load_run_trade_quality);
                            continue;
                        }
                        RunComparisonAction::None => {}
                    }
                }

                if active_tab == ActiveTab::Leaderboard {
                    match strategy_leaderboard.handle_key(key.code) {
                        StrategyLeaderboardAction::Redraw => continue,
                        StrategyLeaderboardAction::CreatePaperSession => {
                            let Some(entry) = strategy_leaderboard.selected_entry() else {
                                strategy_leaderboard
                                    .set_status("No optimized strategy is selected.");
                                continue;
                            };
                            match create_paper_trading_session(entry) {
                                Ok(session) => {
                                    paper_trading.refresh(
                                        &load_paper_trading_sessions,
                                        &load_paper_trading_session_events,
                                        &load_paper_trading_recent_bars,
                                        &load_paper_trading_account_snapshot,
                                        &load_paper_trading_gateway_summary,
                                    );
                                    paper_trading.set_status(format!(
                                        "Created paper session {} for {}.",
                                        session.id, session.strategy_name
                                    ));
                                    active_tab = ActiveTab::PaperTrading;
                                }
                                Err(error) => {
                                    strategy_leaderboard.set_status(format!(
                                        "Could not create paper session: {error}"
                                    ));
                                }
                            }
                            continue;
                        }
                        StrategyLeaderboardAction::None => {}
                    }
                }

                if active_tab == ActiveTab::PaperTrading {
                    match paper_trading.handle_key(key.code) {
                        PaperTradingAction::Redraw => continue,
                        PaperTradingAction::SelectionChanged(_) => {
                            paper_trading.refresh_selected_session_context(
                                &load_paper_trading_session_events,
                                &load_paper_trading_recent_bars,
                                &load_paper_trading_account_snapshot,
                                &load_paper_trading_gateway_summary,
                            );
                            continue;
                        }
                        PaperTradingAction::RefreshRequested => {
                            paper_trading.refresh(
                                &load_paper_trading_sessions,
                                &load_paper_trading_session_events,
                                &load_paper_trading_recent_bars,
                                &load_paper_trading_account_snapshot,
                                &load_paper_trading_gateway_summary,
                            );
                            continue;
                        }
                        PaperTradingAction::GatewayStartSelected(session_id) => {
                            match start_ibkr_gateway_for_session(session_id) {
                                Ok(message) => {
                                    paper_trading.refresh(
                                        &load_paper_trading_sessions,
                                        &load_paper_trading_session_events,
                                        &load_paper_trading_recent_bars,
                                        &load_paper_trading_account_snapshot,
                                        &load_paper_trading_gateway_summary,
                                    );
                                    paper_trading.set_status(message);
                                }
                                Err(error) => {
                                    paper_trading.set_status(format!(
                                        "Could not start the IBKR gateway for session {session_id}: {error}"
                                    ));
                                }
                            }
                            continue;
                        }
                        PaperTradingAction::GatewayLoginSelected(session_id) => {
                            match open_ibkr_login_for_session(session_id) {
                                Ok(message) => paper_trading.set_status(message),
                                Err(error) => {
                                    paper_trading.set_status(format!(
                                        "Could not open IBKR login guidance for session {session_id}: {error}"
                                    ));
                                }
                            }
                            continue;
                        }
                        PaperTradingAction::StartSelected(session_id) => {
                            match start_paper_trading_session(session_id) {
                                Ok(session) => {
                                    paper_trading.refresh(
                                        &load_paper_trading_sessions,
                                        &load_paper_trading_session_events,
                                        &load_paper_trading_recent_bars,
                                        &load_paper_trading_account_snapshot,
                                        &load_paper_trading_gateway_summary,
                                    );
                                    paper_trading.set_status(format!(
                                        "Started paper session {} for {}. Run `paper run --session-id {}` in another terminal to keep the autonomous loop polling.",
                                        session.id, session.strategy_name, session.id
                                    ));
                                }
                                Err(error) => {
                                    paper_trading.set_status(format!(
                                        "Could not start paper session {session_id}: {error}"
                                    ));
                                }
                            }
                            continue;
                        }
                        PaperTradingAction::RunSelected(session_id) => {
                            let already_active = paper_runtime_process.as_ref().is_some_and(
                                |(active_session_id, _)| *active_session_id == session_id,
                            );
                            if already_active {
                                paper_trading.set_status(format!(
                                    "Paper runtime loop is already active for session {session_id}."
                                ));
                                continue;
                            }

                            if let Some((active_session_id, mut child)) =
                                paper_runtime_process.take()
                            {
                                let _ = child.kill();
                                let _ = child.wait();
                                paper_trading.clear_runtime_process();
                                paper_trading.set_status(format!(
                                    "Stopped previous runtime loop for session {active_session_id} before launching session {session_id}."
                                ));
                            }

                            match run_paper_trading_session(session_id) {
                                Ok(child) => {
                                    let pid = child.id();
                                    paper_runtime_process = Some((session_id, child));
                                    paper_trading.mark_runtime_started(session_id, pid);
                                    paper_trading.set_status(format!(
                                        "Launched autonomous runtime for session {session_id} in the background (pid {pid}). Press r to force a refresh while it runs."
                                    ));
                                }
                                Err(error) => {
                                    paper_trading.set_status(format!(
                                        "Could not launch paper runtime for session {session_id}: {error}"
                                    ));
                                }
                            }
                            continue;
                        }
                        PaperTradingAction::StopSelected(session_id) => {
                            if paper_runtime_process.as_ref().is_some_and(
                                |(active_session_id, _)| *active_session_id == session_id,
                            ) {
                                if let Some((_, mut child)) = paper_runtime_process.take() {
                                    let _ = child.kill();
                                    let _ = child.wait();
                                }
                                paper_trading.clear_runtime_process();
                            }
                            match stop_paper_trading_session(session_id) {
                                Ok(session) => {
                                    paper_trading.refresh(
                                        &load_paper_trading_sessions,
                                        &load_paper_trading_session_events,
                                        &load_paper_trading_recent_bars,
                                        &load_paper_trading_account_snapshot,
                                        &load_paper_trading_gateway_summary,
                                    );
                                    paper_trading.set_status(format!(
                                        "Stopped paper session {} for {}.",
                                        session.id, session.strategy_name
                                    ));
                                }
                                Err(error) => {
                                    paper_trading.set_status(format!(
                                        "Could not stop paper session {session_id}: {error}"
                                    ));
                                }
                            }
                            continue;
                        }
                        PaperTradingAction::None => {}
                    }
                }

                if active_tab == ActiveTab::Trades {
                    match trades_tab.handle_key(key.code, replay.trades().len()) {
                        TradesTabAction::Redraw => continue,
                        TradesTabAction::None => {}
                    }
                }

                match key.code {
                    KeyCode::Char('q') => break,
                    KeyCode::Tab | KeyCode::Char('l') => {
                        let previous_tab = active_tab;
                        active_tab = active_tab.next();
                        if previous_tab != active_tab
                            && (previous_tab == ActiveTab::Replay
                                || active_tab == ActiveTab::Replay)
                        {
                            playback.reset_speed_samples();
                        }
                        if previous_tab != ActiveTab::Replay && active_tab == ActiveTab::Replay {
                            last_tick = Instant::now();
                        }
                        if previous_tab != ActiveTab::Leaderboard
                            && active_tab == ActiveTab::Leaderboard
                        {
                            strategy_leaderboard.refresh(&load_strategy_leaderboard);
                        }
                        if previous_tab != ActiveTab::PaperTrading
                            && active_tab == ActiveTab::PaperTrading
                        {
                            paper_trading.refresh(
                                &load_paper_trading_sessions,
                                &load_paper_trading_session_events,
                                &load_paper_trading_recent_bars,
                                &load_paper_trading_account_snapshot,
                                &load_paper_trading_gateway_summary,
                            );
                        }
                    }
                    KeyCode::BackTab | KeyCode::Char('h') => {
                        let previous_tab = active_tab;
                        active_tab = active_tab.previous();
                        if previous_tab != active_tab
                            && (previous_tab == ActiveTab::Replay
                                || active_tab == ActiveTab::Replay)
                        {
                            playback.reset_speed_samples();
                        }
                        if previous_tab != ActiveTab::Replay && active_tab == ActiveTab::Replay {
                            last_tick = Instant::now();
                        }
                        if previous_tab != ActiveTab::Leaderboard
                            && active_tab == ActiveTab::Leaderboard
                        {
                            strategy_leaderboard.refresh(&load_strategy_leaderboard);
                        }
                        if previous_tab != ActiveTab::PaperTrading
                            && active_tab == ActiveTab::PaperTrading
                        {
                            paper_trading.refresh(
                                &load_paper_trading_sessions,
                                &load_paper_trading_session_events,
                                &load_paper_trading_recent_bars,
                                &load_paper_trading_account_snapshot,
                                &load_paper_trading_gateway_summary,
                            );
                        }
                    }
                    KeyCode::Right | KeyCode::Up if active_tab == ActiveTab::Replay => {
                        playback.increase_speed();
                        playback.reset_speed_samples();
                        last_tick = Instant::now();
                    }
                    KeyCode::Left | KeyCode::Down if active_tab == ActiveTab::Replay => {
                        playback.decrease_speed();
                        playback.reset_speed_samples();
                        last_tick = Instant::now();
                    }
                    KeyCode::Char(' ')
                        if active_tab == ActiveTab::Replay && !replay.is_finished() =>
                    {
                        playback.paused = !playback.paused;
                        playback.reset_speed_samples();
                        last_tick = Instant::now();
                    }
                    KeyCode::Char('c') if active_tab == ActiveTab::Replay => {
                        if compare_state.overlay().is_some() {
                            compare_state.toggle();
                        } else if let Some(request) = compare_state.request().cloned() {
                            let replay_window = optimization_form.active_replay_window().cloned();
                            compare_state.set_overlay(compare_strategies(
                                &request.base_config,
                                &request.candidate_config,
                                replay_window.as_ref(),
                            ));
                        }
                    }
                    KeyCode::Char('w') if active_tab == ActiveTab::Replay => {
                        if optimization_form.toggle_applied_replay_focus() {
                            let candidate_config = strategy_form.strategy_config();
                            let replay_window = optimization_form.active_replay_window().cloned();
                            replay = rebuild_replay(
                                &candidate_config,
                                &settings_tab.settings(),
                                replay_window.as_ref(),
                            );
                            if compare_state.is_enabled() {
                                let Some(request) = compare_state.request().cloned() else {
                                    restart_replay(
                                        &mut replay,
                                        &mut playback,
                                        &mut feed_offset,
                                        &mut last_tick,
                                    )?;
                                    continue;
                                };
                                compare_state.set_overlay(compare_strategies(
                                    &request.base_config,
                                    &request.candidate_config,
                                    replay_window.as_ref(),
                                ));
                            } else if compare_state.is_available() {
                                compare_state.invalidate_overlay();
                            }
                            restart_replay(
                                &mut replay,
                                &mut playback,
                                &mut feed_offset,
                                &mut last_tick,
                            )?;
                        }
                    }
                    KeyCode::Down | KeyCode::Char('j') if active_tab == ActiveTab::SignalFeed => {
                        feed_offset = feed_offset.saturating_add(1);
                    }
                    KeyCode::Up | KeyCode::Char('k') if active_tab == ActiveTab::SignalFeed => {
                        feed_offset = feed_offset.saturating_sub(1);
                    }
                    _ => {}
                }
            }
        } else {
            if optimization_form.is_running() {
                match optimizer.step() {
                    Ok(Some(snapshot)) => {
                        optimization_form.load_optimizer_session(snapshot);
                        if active_tab == ActiveTab::Leaderboard {
                            strategy_leaderboard.refresh(&load_strategy_leaderboard);
                        }
                    }
                    Ok(None) => {}
                    Err(error) => {
                        optimization_form.set_error(format!("Optimization session failed: {error}"))
                    }
                }
            }

            if active_tab == ActiveTab::PaperTrading {
                if let Some((active_session_id, child)) = paper_runtime_process.as_mut() {
                    if let Some(status) = child.try_wait()? {
                        paper_trading.clear_runtime_process();
                        paper_trading.set_status(format!(
                            "Autonomous runtime for session {} exited with status {}.",
                            active_session_id, status
                        ));
                        paper_runtime_process = None;
                    }
                }

                if last_paper_refresh.elapsed() >= Duration::from_secs(2) {
                    paper_trading.refresh(
                        &load_paper_trading_sessions,
                        &load_paper_trading_session_events,
                        &load_paper_trading_recent_bars,
                        &load_paper_trading_account_snapshot,
                        &load_paper_trading_gateway_summary,
                    );
                    last_paper_refresh = Instant::now();
                }
            }

            if active_tab == ActiveTab::Replay && !playback.paused && !replay.is_finished() {
                if playback.is_unlimited() {
                    let batch_started_at = Instant::now();
                    while !replay.is_finished() {
                        if event::poll(Duration::ZERO)? {
                            break;
                        }
                        if !replay.step()? {
                            break;
                        }
                        let stepped_at = Instant::now();
                        playback.record_step(stepped_at);
                        last_tick = stepped_at;
                        if batch_started_at.elapsed() >= Duration::from_millis(10) {
                            break;
                        }
                    }
                } else if replay.step()? {
                    let stepped_at = Instant::now();
                    playback.record_step(stepped_at);
                    last_tick = stepped_at;
                }

                if replay.is_finished() {
                    playback.paused = true;
                }
            }
        }
    }

    Ok(())
}

fn initialize_replay<S, G>(
    replay: &mut BacktestReplay<S, G>,
    playback: &mut PlaybackState,
    last_tick: &mut Instant,
) -> Result<()>
where
    S: Strategy,
    G: PropRuleGuard,
{
    // Show the first candle immediately so the operator lands on a meaningful screen.
    if replay.total_bars() == 0 {
        playback.paused = true;
        playback.reset_speed_samples();
        return Ok(());
    }

    playback.reset_speed_samples();
    replay.step()?;
    let stepped_at = Instant::now();
    playback.record_step(stepped_at);
    *last_tick = stepped_at;
    if replay.is_finished() {
        playback.paused = true;
    }

    Ok(())
}

fn restart_replay<S, G>(
    replay: &mut BacktestReplay<S, G>,
    playback: &mut PlaybackState,
    feed_offset: &mut usize,
    last_tick: &mut Instant,
) -> Result<()>
where
    S: Strategy,
    G: PropRuleGuard,
{
    playback.paused = false;
    *feed_offset = 0;
    *last_tick = Instant::now();
    initialize_replay(replay, playback, last_tick)
}

#[cfg(test)]
mod tests {
    use super::{
        MAX_CANDLE_INTERVAL_US, MIN_CANDLE_INTERVAL_US, PlaybackSettings, PlaybackSpeed,
        PlaybackState,
    };
    use std::time::Duration;

    #[test]
    fn speed_controls_halve_and_double_the_interval() {
        let settings = PlaybackSettings::from_millis(1000);
        let mut playback = PlaybackState::new(&settings);

        playback.increase_speed();
        assert_eq!(playback.speed, PlaybackSpeed::Timed(Duration::from_millis(500)));

        playback.decrease_speed();
        assert_eq!(playback.speed, PlaybackSpeed::Timed(Duration::from_millis(1000)));
    }

    #[test]
    fn speed_controls_respect_bounds() {
        let fast_settings = PlaybackSettings {
            candle_interval: Duration::from_micros(MIN_CANDLE_INTERVAL_US),
            chart_window: 60,
            candle_list_len: 10,
            event_list_len: 10,
        };
        let mut fast_playback = PlaybackState::new(&fast_settings);
        fast_playback.increase_speed();
        assert_eq!(fast_playback.speed, PlaybackSpeed::Unlimited);

        let slow_settings = PlaybackSettings {
            candle_interval: Duration::from_micros(MAX_CANDLE_INTERVAL_US),
            chart_window: 60,
            candle_list_len: 10,
            event_list_len: 10,
        };
        let mut slow_playback = PlaybackState::new(&slow_settings);
        slow_playback.decrease_speed();
        assert_eq!(
            slow_playback.speed,
            PlaybackSpeed::Timed(Duration::from_micros(MAX_CANDLE_INTERVAL_US))
        );
    }

    #[test]
    fn decreasing_speed_from_unlimited_returns_to_max_finite_speed() {
        let settings = PlaybackSettings {
            candle_interval: Duration::from_micros(MIN_CANDLE_INTERVAL_US),
            chart_window: 60,
            candle_list_len: 10,
            event_list_len: 10,
        };
        let mut playback = PlaybackState::new(&settings);
        playback.increase_speed();
        assert_eq!(playback.speed, PlaybackSpeed::Unlimited);

        playback.decrease_speed();
        assert_eq!(
            playback.speed,
            PlaybackSpeed::Timed(Duration::from_micros(MIN_CANDLE_INTERVAL_US))
        );
    }
}
