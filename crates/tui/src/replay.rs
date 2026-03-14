use crate::render::draw_tui;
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
    time::{Duration, Instant},
};
use tradebot_backtest::BacktestReplay;
use tradebot_engine::PropRuleGuard;
use tradebot_storage::OperatorSnapshot;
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
    SignalFeed,
}

impl ActiveTab {
    pub(crate) fn index(self) -> usize {
        match self {
            Self::Replay => 0,
            Self::SignalFeed => 1,
        }
    }

    fn next(self) -> Self {
        match self {
            Self::Replay => Self::SignalFeed,
            Self::SignalFeed => Self::Replay,
        }
    }

    fn previous(self) -> Self {
        self.next()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct PlaybackState {
    pub(crate) paused: bool,
    pub(crate) candle_interval: Duration,
}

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
}

pub fn run_replay_dashboard<S, G>(
    replay: &mut BacktestReplay<S, G>,
    snapshot: &OperatorSnapshot,
    settings: PlaybackSettings,
) -> Result<()>
where
    S: Strategy,
    G: PropRuleGuard,
{
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let result = run_loop(&mut terminal, replay, snapshot, settings);

    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;
    result
}

fn run_loop<B, S, G>(
    terminal: &mut Terminal<B>,
    replay: &mut BacktestReplay<S, G>,
    snapshot: &OperatorSnapshot,
    settings: PlaybackSettings,
) -> Result<()>
where
    B: Backend,
    S: Strategy,
    G: PropRuleGuard,
{
    let mut playback = PlaybackState::new(&settings);
    let mut active_tab = ActiveTab::Replay;
    let mut feed_offset = 0usize;
    let mut last_tick = Instant::now();

    // Show the first candle immediately so the operator lands on a meaningful screen.
    if replay.total_bars() > 0 {
        replay.step()?;
        last_tick = Instant::now();
        if replay.is_finished() {
            playback.paused = true;
        }
    }

    loop {
        terminal.draw(|frame| {
            draw_tui(frame, replay, snapshot, &settings, &playback, active_tab, &mut feed_offset)
        })?;
        let timeout = playback.poll_timeout(active_tab, replay.is_finished(), last_tick);

        if event::poll(timeout)? {
            if let Event::Key(key) = event::read()? {
                if key.kind != KeyEventKind::Press {
                    continue;
                }

                match key.code {
                    KeyCode::Char('q') => break,
                    KeyCode::Tab | KeyCode::Right | KeyCode::Char('l') => {
                        let previous_tab = active_tab;
                        active_tab = active_tab.next();
                        if previous_tab != ActiveTab::Replay && active_tab == ActiveTab::Replay {
                            last_tick = Instant::now();
                        }
                    }
                    KeyCode::BackTab | KeyCode::Left | KeyCode::Char('h') => {
                        let previous_tab = active_tab;
                        active_tab = active_tab.previous();
                        if previous_tab != ActiveTab::Replay && active_tab == ActiveTab::Replay {
                            last_tick = Instant::now();
                        }
                    }
                    KeyCode::Char(' ')
                        if active_tab == ActiveTab::Replay && !replay.is_finished() =>
                    {
                        playback.paused = !playback.paused;
                        last_tick = Instant::now();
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
