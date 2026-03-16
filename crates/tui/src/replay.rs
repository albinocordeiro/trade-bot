use crate::{
    render::draw_tui,
    replay_compare::{ReplayCompareOverlay, ReplayCompareState},
    run_comparison::{RunComparisonAction, RunComparisonState},
    settings_tab::{SettingsTabAction, SettingsTabState},
    strategy_form::{ChartTimeframe, StrategyFormAction, StrategyFormState},
    strategy_optimization::{
        OptimizationAction, OptimizationOutcome, OptimizationProgress, OptimizationSearchSpace,
        OptimizationWindow, StrategyOptimizationState,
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
    io,
    path::PathBuf,
    time::{Duration, Instant},
};
use tradebot_backtest::{BacktestReplay, TradeQualityMetrics};
use tradebot_domain::SimulationSettings;
use tradebot_engine::PropRuleGuard;
use tradebot_storage::OperatorSnapshot;
use tradebot_strategy_sdk::{FairValueGapConfig, Strategy};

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
            Self::Settings => 5,
            Self::SignalFeed => 6,
        }
    }

    fn next(self) -> Self {
        match self {
            Self::Replay => Self::Strategy,
            Self::Strategy => Self::StrategyOptimization,
            Self::StrategyOptimization => Self::Trades,
            Self::Trades => Self::Runs,
            Self::Runs => Self::Settings,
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
            Self::Settings => Self::Runs,
            Self::SignalFeed => Self::Settings,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct PlaybackState {
    pub(crate) paused: bool,
    pub(crate) candle_interval: Duration,
}

const MIN_CANDLE_INTERVAL_US: u64 = 100;
const MAX_CANDLE_INTERVAL_US: u64 = 10_000_000;

impl PlaybackState {
    fn new(settings: &PlaybackSettings) -> Self {
        Self { paused: false, candle_interval: settings.candle_interval }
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
            self.candle_interval.saturating_sub(last_tick.elapsed())
        }
    }

    pub(crate) fn increase_speed(&mut self) {
        self.candle_interval =
            Duration::from_micros((self.interval_micros() / 2).max(MIN_CANDLE_INTERVAL_US));
    }

    pub(crate) fn decrease_speed(&mut self) {
        self.candle_interval = Duration::from_micros(
            self.interval_micros().saturating_mul(2).min(MAX_CANDLE_INTERVAL_US),
        );
    }

    fn interval_micros(&self) -> u64 {
        self.candle_interval.as_micros().max(1) as u64
    }
}

pub fn run_replay_dashboard<S, G, F, O, C>(
    replay: BacktestReplay<S, G>,
    snapshot: &OperatorSnapshot,
    settings: PlaybackSettings,
    initial_strategy_config: FairValueGapConfig,
    initial_simulation_settings: SimulationSettings,
    initial_chart_timeframe: ChartTimeframe,
    rebuild_replay: F,
    optimize_strategy: O,
    compare_strategies: C,
    load_run_trade_quality: impl Fn(&str) -> Result<TradeQualityMetrics>,
    export_run_csv: impl Fn(&str) -> Result<PathBuf>,
) -> Result<()>
where
    S: Strategy,
    G: PropRuleGuard,
    F: Fn(
        &FairValueGapConfig,
        &SimulationSettings,
        Option<&OptimizationWindow>,
    ) -> BacktestReplay<S, G>,
    O: Fn(
        &OptimizationSearchSpace,
        &SimulationSettings,
        &mut dyn FnMut(OptimizationProgress),
    ) -> Result<OptimizationOutcome>,
    C: Fn(
        &FairValueGapConfig,
        &FairValueGapConfig,
        Option<&OptimizationWindow>,
    ) -> ReplayCompareOverlay,
{
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let result = run_loop(
        &mut terminal,
        replay,
        snapshot,
        settings,
        StrategyFormState::new(initial_strategy_config, initial_chart_timeframe),
        StrategyOptimizationState::new(initial_strategy_config),
        TradesTabState::new(),
        RunComparisonState::new(snapshot.recent_runs.clone()),
        SettingsTabState::new(initial_simulation_settings),
        rebuild_replay,
        optimize_strategy,
        compare_strategies,
        load_run_trade_quality,
        export_run_csv,
    );

    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;
    result
}

fn run_loop<B, S, G, F, O, C>(
    terminal: &mut Terminal<B>,
    mut replay: BacktestReplay<S, G>,
    snapshot: &OperatorSnapshot,
    settings: PlaybackSettings,
    mut strategy_form: StrategyFormState,
    mut optimization_form: StrategyOptimizationState,
    mut trades_tab: TradesTabState,
    mut run_comparison: RunComparisonState,
    mut settings_tab: SettingsTabState,
    rebuild_replay: F,
    optimize_strategy: O,
    compare_strategies: C,
    load_run_trade_quality: impl Fn(&str) -> Result<TradeQualityMetrics>,
    export_run_csv: impl Fn(&str) -> Result<PathBuf>,
) -> Result<()>
where
    B: Backend,
    S: Strategy,
    G: PropRuleGuard,
    F: Fn(
        &FairValueGapConfig,
        &SimulationSettings,
        Option<&OptimizationWindow>,
    ) -> BacktestReplay<S, G>,
    O: Fn(
        &OptimizationSearchSpace,
        &SimulationSettings,
        &mut dyn FnMut(OptimizationProgress),
    ) -> Result<OptimizationOutcome>,
    C: Fn(
        &FairValueGapConfig,
        &FairValueGapConfig,
        Option<&OptimizationWindow>,
    ) -> ReplayCompareOverlay,
{
    let mut playback = PlaybackState::new(&settings);
    let mut active_tab = ActiveTab::Replay;
    let mut compare_state = ReplayCompareState::default();
    let mut feed_offset = 0usize;
    let mut last_tick = Instant::now();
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
                            optimization_form.clear_applied_candidate();
                            replay =
                                rebuild_replay(&strategy_form.config(), &simulation_settings, None);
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
                    match strategy_form.handle_key(key.code) {
                        StrategyFormAction::RebuildReplay => {
                            optimization_form.clear_applied_candidate();
                            optimization_form.synchronize_timeframes(strategy_form.config());
                            compare_state.clear();
                            replay = rebuild_replay(
                                &strategy_form.config(),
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
                        StrategyFormAction::Redraw => continue,
                        StrategyFormAction::None => {}
                    }
                }

                if active_tab == ActiveTab::StrategyOptimization {
                    let modal_open = optimization_form.has_modal();
                    match optimization_form.handle_key(key.code) {
                        OptimizationAction::RunOptimization(search_space) => {
                            optimization_form.begin_optimization(search_space);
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
                                    &settings_tab,
                                    &compare_state,
                                    active_tab,
                                    &mut feed_offset,
                                )
                            })?;
                            let mut update_progress = |progress: OptimizationProgress| {
                                optimization_form.update_progress(progress);
                                let _ = terminal.draw(|frame| {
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
                                        &settings_tab,
                                        &compare_state,
                                        active_tab,
                                        &mut feed_offset,
                                    )
                                });
                            };
                            match optimize_strategy(
                                &search_space,
                                &settings_tab.settings(),
                                &mut update_progress,
                            ) {
                                Ok(outcome) => {
                                    let saved_runs = outcome.saved_runs.clone();
                                    optimization_form.set_results(outcome);
                                    run_comparison.prepend_runs(saved_runs);
                                    run_comparison
                                        .refresh_selected_trade_quality(&load_run_trade_quality);
                                }
                                Err(error) => {
                                    optimization_form
                                        .set_error(format!("Optimization failed: {error}"));
                                }
                            }
                            continue;
                        }
                        OptimizationAction::ApplyOptimizedConfig(config) => {
                            let previous_config = strategy_form.config();
                            optimization_form.apply_selected_config(config);
                            let replay_window = optimization_form.active_replay_window().cloned();
                            strategy_form.replace_config(config);
                            compare_state.configure(
                                "Previous",
                                "Optimized",
                                previous_config,
                                config,
                            );
                            replay = rebuild_replay(
                                &config,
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
                        OptimizationAction::None if modal_open => continue,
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
                        RunComparisonAction::Redraw => {
                            run_comparison.refresh_selected_trade_quality(&load_run_trade_quality);
                            continue;
                        }
                        RunComparisonAction::None => {}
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
                        if previous_tab != ActiveTab::Replay && active_tab == ActiveTab::Replay {
                            last_tick = Instant::now();
                        }
                    }
                    KeyCode::BackTab | KeyCode::Char('h') => {
                        let previous_tab = active_tab;
                        active_tab = active_tab.previous();
                        if previous_tab != ActiveTab::Replay && active_tab == ActiveTab::Replay {
                            last_tick = Instant::now();
                        }
                    }
                    KeyCode::Right | KeyCode::Up if active_tab == ActiveTab::Replay => {
                        playback.increase_speed();
                        last_tick = Instant::now();
                    }
                    KeyCode::Left | KeyCode::Down if active_tab == ActiveTab::Replay => {
                        playback.decrease_speed();
                        last_tick = Instant::now();
                    }
                    KeyCode::Char(' ')
                        if active_tab == ActiveTab::Replay && !replay.is_finished() =>
                    {
                        playback.paused = !playback.paused;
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
                            let candidate_config = strategy_form.config();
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
        } else if active_tab == ActiveTab::Replay && !playback.paused && !replay.is_finished() {
            if replay.step()? {
                last_tick = Instant::now();
            }

            if replay.is_finished() {
                playback.paused = true;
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
        return Ok(());
    }

    replay.step()?;
    *last_tick = Instant::now();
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
    use super::{MAX_CANDLE_INTERVAL_US, MIN_CANDLE_INTERVAL_US, PlaybackSettings, PlaybackState};
    use std::time::Duration;

    #[test]
    fn speed_controls_halve_and_double_the_interval() {
        let settings = PlaybackSettings::from_millis(1000);
        let mut playback = PlaybackState::new(&settings);

        playback.increase_speed();
        assert_eq!(playback.candle_interval, Duration::from_millis(500));

        playback.decrease_speed();
        assert_eq!(playback.candle_interval, Duration::from_millis(1000));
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
        assert_eq!(fast_playback.candle_interval, Duration::from_micros(MIN_CANDLE_INTERVAL_US));

        let slow_settings = PlaybackSettings {
            candle_interval: Duration::from_micros(MAX_CANDLE_INTERVAL_US),
            chart_window: 60,
            candle_list_len: 10,
            event_list_len: 10,
        };
        let mut slow_playback = PlaybackState::new(&slow_settings);
        slow_playback.decrease_speed();
        assert_eq!(slow_playback.candle_interval, Duration::from_micros(MAX_CANDLE_INTERVAL_US));
    }
}
