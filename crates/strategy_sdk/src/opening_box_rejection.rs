use crate::{OPENING_BOX_REJECTION_STRATEGY_KIND, Strategy, StrategyContext};
use chrono::{NaiveDate, NaiveTime};
use chrono_tz::America::New_York;
use serde::{Deserialize, Serialize};
use tradebot_domain::{Bar, Signal, SignalSide, StrategyDecision};

const DEFAULT_MINIMUM_REWARD_TO_RISK: f64 = 2.0;
const DEFAULT_REJECTION_CONFIRMATION_BUFFER_POINTS: f64 = 0.25;
const DEFAULT_MINIMUM_REJECTION_BODY_POINTS: f64 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OpeningBoxRejectionConfig {
    pub breakout_buffer_points: f64,
    pub midpoint_tolerance_points: f64,
    pub rejection_confirmation_buffer_points: f64,
    pub minimum_rejection_body_points: f64,
    pub rejection_wick_buffer_points: f64,
    pub max_retest_bars: usize,
    pub minimum_reward_to_risk: f64,
}

impl Default for OpeningBoxRejectionConfig {
    fn default() -> Self {
        Self {
            breakout_buffer_points: 0.25,
            midpoint_tolerance_points: 0.50,
            rejection_confirmation_buffer_points: DEFAULT_REJECTION_CONFIRMATION_BUFFER_POINTS,
            minimum_rejection_body_points: DEFAULT_MINIMUM_REJECTION_BODY_POINTS,
            rejection_wick_buffer_points: 0.25,
            max_retest_bars: 20,
            minimum_reward_to_risk: DEFAULT_MINIMUM_REWARD_TO_RISK,
        }
    }
}

#[derive(Clone, Debug)]
pub struct OpeningBoxRejectionStrategy {
    config: OpeningBoxRejectionConfig,
    previous_rth_levels: Option<SessionLevels>,
    current_rth_levels: Option<SessionLevels>,
    active_day: Option<TradingDayState>,
}

impl OpeningBoxRejectionStrategy {
    pub fn new(config: OpeningBoxRejectionConfig) -> Self {
        Self { config, previous_rth_levels: None, current_rth_levels: None, active_day: None }
    }

    fn roll_trading_day(&mut self, trading_day: NaiveDate) {
        if self.active_day.as_ref().is_some_and(|active_day| active_day.trading_day == trading_day)
        {
            return;
        }

        if self
            .current_rth_levels
            .as_ref()
            .is_some_and(|summary| summary.trading_day != trading_day)
        {
            self.previous_rth_levels = self.current_rth_levels.take();
        }

        self.active_day = Some(TradingDayState::new(trading_day, self.previous_rth_levels));
    }

    fn update_current_rth_levels(
        &mut self,
        trading_day: NaiveDate,
        local_time: NaiveTime,
        bar: &Bar,
    ) {
        if !is_regular_trading_hours(local_time) {
            return;
        }

        match &mut self.current_rth_levels {
            Some(summary) if summary.trading_day == trading_day => summary.update(bar),
            _ => {
                self.current_rth_levels = Some(SessionLevels::new(trading_day, bar.high, bar.low));
            }
        }
    }

    fn active_day_mut(&mut self) -> &mut TradingDayState {
        self.active_day.as_mut().expect("trading day must be initialized before processing a bar")
    }

    fn update_opening_box(day: &mut TradingDayState, local_time: NaiveTime, bar: &Bar) -> bool {
        if !is_opening_box_window(local_time) {
            return false;
        }

        day.opening_box.get_or_insert_with(OpeningBox::default).accumulate(bar.high, bar.low);
        day.active_breakout = None;
        true
    }

    fn detect_breakout(
        config: OpeningBoxRejectionConfig,
        opening_box: OpeningBox,
        bar: &Bar,
    ) -> Option<BreakoutWatch> {
        if bar.close >= opening_box.high + config.breakout_buffer_points.max(0.0) {
            Some(BreakoutWatch::new(SignalSide::Long, bar.close))
        } else if bar.close <= opening_box.low - config.breakout_buffer_points.max(0.0) {
            Some(BreakoutWatch::new(SignalSide::Short, bar.close))
        } else {
            None
        }
    }

    fn rejection_decision(
        config: OpeningBoxRejectionConfig,
        bar: &Bar,
        breakout: BreakoutWatch,
        opening_box: OpeningBox,
        prior_rth_levels: SessionLevels,
    ) -> Option<StrategyDecision> {
        let midpoint = opening_box.midpoint();
        let entry_reference = bar.close;
        let minimum_reward_to_risk =
            config.minimum_reward_to_risk.max(DEFAULT_MINIMUM_REWARD_TO_RISK);
        let rejection_confirmation_buffer = config.rejection_confirmation_buffer_points.max(0.0);
        let minimum_rejection_body_points = config.minimum_rejection_body_points.max(0.0);
        let wick_buffer = config.rejection_wick_buffer_points.max(0.0);

        let (stop_loss, take_profit, reward_to_risk) = match breakout.side {
            SignalSide::Long => {
                // Require the retest candle to reclaim the midpoint with intent, not just print
                // a marginal close above it. This makes the rejection quality tunable.
                if bar.close < midpoint + rejection_confirmation_buffer
                    || bar.close <= bar.open
                    || (bar.close - bar.open) < minimum_rejection_body_points
                {
                    return None;
                }

                let stop_loss = bar.low - wick_buffer;
                let take_profit = prior_rth_levels.high;
                let risk = entry_reference - stop_loss;
                let reward = take_profit - entry_reference;
                if risk <= f64::EPSILON || reward <= f64::EPSILON {
                    return None;
                }

                (stop_loss, take_profit, reward / risk)
            }
            SignalSide::Short => {
                if bar.close > midpoint - rejection_confirmation_buffer
                    || bar.close >= bar.open
                    || (bar.open - bar.close) < minimum_rejection_body_points
                {
                    return None;
                }

                let stop_loss = bar.high + wick_buffer;
                let take_profit = prior_rth_levels.low;
                let risk = stop_loss - entry_reference;
                let reward = entry_reference - take_profit;
                if risk <= f64::EPSILON || reward <= f64::EPSILON {
                    return None;
                }

                (stop_loss, take_profit, reward / risk)
            }
        };

        if reward_to_risk + f64::EPSILON < minimum_reward_to_risk {
            return None;
        }

        Some(StrategyDecision {
            signal: Signal {
                strategy_name: OPENING_BOX_REJECTION_STRATEGY_KIND.to_string(),
                root: bar.root,
                timeframe: bar.timeframe,
                side: breakout.side,
                confidence: (reward_to_risk / minimum_reward_to_risk.max(1.0)).clamp(0.55, 0.99),
                rationale: format!(
                    "opening_box_rejection side={} | box 08:00-08:15 {:.2}-{:.2} | midpoint {:.2} | reclaim {:.2} | body {:.2} | breakout {:.2} | prior_rth {:.2}-{:.2} | rr {:.2}x",
                    side_label(breakout.side),
                    opening_box.low,
                    opening_box.high,
                    midpoint,
                    rejection_confirmation_buffer,
                    minimum_rejection_body_points,
                    breakout.breakout_close,
                    prior_rth_levels.low,
                    prior_rth_levels.high,
                    reward_to_risk,
                ),
                generated_at: bar.timestamp,
            },
            stop_loss: Some(stop_loss),
            take_profit: Some(take_profit),
        })
    }
}

impl Strategy for OpeningBoxRejectionStrategy {
    fn name(&self) -> &'static str {
        OPENING_BOX_REJECTION_STRATEGY_KIND
    }

    fn on_bar(&mut self, _context: &StrategyContext, bar: &Bar) -> Option<StrategyDecision> {
        let local_timestamp = bar.timestamp.with_timezone(&New_York);
        let trading_day = local_timestamp.date_naive();
        let local_time = local_timestamp.time();
        let config = self.config;

        self.roll_trading_day(trading_day);
        self.update_current_rth_levels(trading_day, local_time, bar);

        let day = self.active_day_mut();
        if day.trade_taken || local_time >= regular_trading_hours_end_et() {
            return None;
        }

        if Self::update_opening_box(day, local_time, bar) || local_time < opening_box_end_et() {
            return None;
        }

        let Some(opening_box) = day.opening_box else {
            return None;
        };
        let Some(prior_rth_levels) = day.prior_rth_levels else {
            return None;
        };

        let midpoint = opening_box.midpoint();
        let midpoint_tolerance = config.midpoint_tolerance_points.max(0.0);
        let midpoint_touched =
            bar.low <= midpoint + midpoint_tolerance && bar.high >= midpoint - midpoint_tolerance;

        if let Some(active_breakout) = day.active_breakout {
            if let Some(opposite_breakout) = Self::detect_breakout(config, opening_box, bar)
                .filter(|candidate| candidate.side != active_breakout.side)
            {
                day.active_breakout = Some(opposite_breakout);
                return None;
            }

            if midpoint_touched {
                let decision = Self::rejection_decision(
                    config,
                    bar,
                    active_breakout,
                    opening_box,
                    prior_rth_levels,
                );
                day.active_breakout = None;
                if decision.is_some() {
                    day.trade_taken = true;
                }
                return decision;
            }

            let mut next_breakout = active_breakout;
            next_breakout.bars_since_breakout = next_breakout.bars_since_breakout.saturating_add(1);
            if next_breakout.bars_since_breakout > config.max_retest_bars.max(1) {
                day.active_breakout = None;
            } else {
                day.active_breakout = Some(next_breakout);
            }
            return None;
        }

        day.active_breakout = Self::detect_breakout(config, opening_box, bar);
        None
    }
}

#[derive(Clone, Copy, Debug)]
struct TradingDayState {
    trading_day: NaiveDate,
    prior_rth_levels: Option<SessionLevels>,
    opening_box: Option<OpeningBox>,
    active_breakout: Option<BreakoutWatch>,
    trade_taken: bool,
}

impl TradingDayState {
    fn new(trading_day: NaiveDate, prior_rth_levels: Option<SessionLevels>) -> Self {
        Self {
            trading_day,
            prior_rth_levels,
            opening_box: None,
            active_breakout: None,
            trade_taken: false,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct SessionLevels {
    trading_day: NaiveDate,
    high: f64,
    low: f64,
}

impl SessionLevels {
    fn new(trading_day: NaiveDate, high: f64, low: f64) -> Self {
        Self { trading_day, high, low }
    }

    fn update(&mut self, bar: &Bar) {
        self.high = self.high.max(bar.high);
        self.low = self.low.min(bar.low);
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct OpeningBox {
    high: f64,
    low: f64,
    has_bars: bool,
}

impl OpeningBox {
    fn accumulate(&mut self, high: f64, low: f64) {
        if self.has_bars {
            self.high = self.high.max(high);
            self.low = self.low.min(low);
        } else {
            self.high = high;
            self.low = low;
            self.has_bars = true;
        }
    }

    fn midpoint(self) -> f64 {
        (self.high + self.low) / 2.0
    }
}

#[derive(Clone, Copy, Debug)]
struct BreakoutWatch {
    side: SignalSide,
    breakout_close: f64,
    bars_since_breakout: usize,
}

impl BreakoutWatch {
    fn new(side: SignalSide, breakout_close: f64) -> Self {
        Self { side, breakout_close, bars_since_breakout: 0 }
    }
}

fn side_label(side: SignalSide) -> &'static str {
    match side {
        SignalSide::Long => "long",
        SignalSide::Short => "short",
    }
}

fn is_opening_box_window(local_time: NaiveTime) -> bool {
    local_time >= opening_box_start_et() && local_time < opening_box_end_et()
}

fn is_regular_trading_hours(local_time: NaiveTime) -> bool {
    local_time >= regular_trading_hours_start_et() && local_time < regular_trading_hours_end_et()
}

fn opening_box_start_et() -> NaiveTime {
    NaiveTime::from_hms_opt(8, 0, 0).expect("valid time")
}

fn opening_box_end_et() -> NaiveTime {
    NaiveTime::from_hms_opt(8, 15, 0).expect("valid time")
}

fn regular_trading_hours_start_et() -> NaiveTime {
    NaiveTime::from_hms_opt(9, 30, 0).expect("valid time")
}

fn regular_trading_hours_end_et() -> NaiveTime {
    NaiveTime::from_hms_opt(16, 0, 0).expect("valid time")
}

#[cfg(test)]
mod tests {
    use super::{OpeningBoxRejectionConfig, OpeningBoxRejectionStrategy};
    use crate::{Strategy, StrategyContext};
    use chrono::{TimeZone, Utc};
    use tradebot_domain::{
        Bar, ContractId, ContractMonth, ContractRoot, InstrumentId, RiskSnapshot, SignalSide,
        Timeframe,
    };

    fn strategy_context() -> StrategyContext {
        StrategyContext {
            front_month: ContractId {
                root: ContractRoot::Mes,
                month: ContractMonth { year: 2026, month: 6 },
            },
            current_position: 0,
            risk_snapshot: RiskSnapshot::flat(1, 500.0),
        }
    }

    fn bar(
        year: i32,
        month: u32,
        day: u32,
        hour: u32,
        minute: u32,
        open: f64,
        high: f64,
        low: f64,
        close: f64,
    ) -> Bar {
        Bar {
            instrument: InstrumentId::Continuous(ContractRoot::Mes),
            root: ContractRoot::Mes,
            timeframe: Timeframe::OneMinute,
            timestamp: Utc.with_ymd_and_hms(year, month, day, hour, minute, 0).unwrap(),
            open,
            high,
            low,
            close,
            volume: 100,
        }
    }

    #[test]
    fn emits_long_signal_after_upside_breakout_and_midpoint_rejection() {
        let mut strategy = OpeningBoxRejectionStrategy::new(OpeningBoxRejectionConfig::default());
        let context = strategy_context();

        let bars = vec![
            bar(2026, 3, 12, 14, 30, 99.0, 105.0, 99.0, 104.0),
            bar(2026, 3, 12, 20, 59, 100.0, 103.0, 95.0, 96.0),
            bar(2026, 3, 13, 12, 0, 99.0, 100.0, 98.5, 99.4),
            bar(2026, 3, 13, 12, 5, 99.4, 99.8, 98.8, 99.1),
            bar(2026, 3, 13, 12, 10, 99.1, 100.0, 99.0, 99.7),
            bar(2026, 3, 13, 12, 15, 100.1, 100.4, 100.0, 100.3),
            bar(2026, 3, 13, 12, 16, 99.1, 100.2, 98.9, 99.8),
        ];

        let signal = bars.iter().find_map(|bar| strategy.on_bar(&context, bar)).unwrap();

        assert_eq!(signal.signal.side, SignalSide::Long);
        assert_eq!(signal.stop_loss, Some(98.65));
        assert_eq!(signal.take_profit, Some(105.0));
        assert!(signal.signal.rationale.contains("opening_box_rejection"));
        assert!(signal.signal.rationale.contains("reclaim 0.25"));
    }

    #[test]
    fn rejects_entries_that_do_not_clear_the_minimum_reward_to_risk() {
        let mut strategy = OpeningBoxRejectionStrategy::new(OpeningBoxRejectionConfig::default());
        let context = strategy_context();

        let bars = vec![
            bar(2026, 3, 12, 14, 30, 99.0, 101.0, 99.0, 100.5),
            bar(2026, 3, 12, 20, 59, 100.5, 100.8, 95.0, 96.0),
            bar(2026, 3, 13, 12, 0, 99.0, 100.0, 98.5, 99.4),
            bar(2026, 3, 13, 12, 5, 99.4, 99.8, 98.8, 99.1),
            bar(2026, 3, 13, 12, 10, 99.1, 100.0, 99.0, 99.7),
            bar(2026, 3, 13, 12, 15, 100.1, 100.4, 100.0, 100.3),
            bar(2026, 3, 13, 12, 16, 99.1, 100.2, 98.9, 99.8),
        ];

        let signal = bars.iter().find_map(|bar| strategy.on_bar(&context, bar));

        assert!(signal.is_none());
    }

    #[test]
    fn rejects_retests_that_only_peek_above_the_midpoint() {
        let mut strategy = OpeningBoxRejectionStrategy::new(OpeningBoxRejectionConfig::default());
        let context = strategy_context();

        let bars = vec![
            bar(2026, 3, 12, 14, 30, 99.0, 105.0, 99.0, 104.0),
            bar(2026, 3, 12, 20, 59, 100.0, 103.0, 95.0, 96.0),
            bar(2026, 3, 13, 12, 0, 99.0, 100.0, 98.5, 99.4),
            bar(2026, 3, 13, 12, 5, 99.4, 99.8, 98.8, 99.1),
            bar(2026, 3, 13, 12, 10, 99.1, 100.0, 99.0, 99.7),
            bar(2026, 3, 13, 12, 15, 100.1, 100.4, 100.0, 100.3),
            bar(2026, 3, 13, 12, 16, 99.4, 100.1, 98.9, 99.2),
        ];

        let signal = bars.iter().find_map(|bar| strategy.on_bar(&context, bar));

        assert!(signal.is_none());
    }

    #[test]
    fn rejects_retests_with_bodies_that_are_too_small() {
        let mut strategy = OpeningBoxRejectionStrategy::new(OpeningBoxRejectionConfig {
            rejection_confirmation_buffer_points: 0.0,
            minimum_rejection_body_points: 1.0,
            ..OpeningBoxRejectionConfig::default()
        });
        let context = strategy_context();

        let bars = vec![
            bar(2026, 3, 12, 14, 30, 99.0, 105.0, 99.0, 104.0),
            bar(2026, 3, 12, 20, 59, 100.0, 103.0, 95.0, 96.0),
            bar(2026, 3, 13, 12, 0, 99.0, 100.0, 98.5, 99.4),
            bar(2026, 3, 13, 12, 5, 99.4, 99.8, 98.8, 99.1),
            bar(2026, 3, 13, 12, 10, 99.1, 100.0, 99.0, 99.7),
            bar(2026, 3, 13, 12, 15, 100.1, 100.4, 100.0, 100.3),
            bar(2026, 3, 13, 12, 16, 99.0, 100.2, 98.9, 99.8),
        ];

        let signal = bars.iter().find_map(|bar| strategy.on_bar(&context, bar));

        assert!(signal.is_none());
    }
}
