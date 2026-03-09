use crate::{Strategy, StrategyContext};
use std::collections::VecDeque;
use tradebot_domain::{Bar, Signal, SignalSide};

#[derive(Clone, Debug)]
pub struct MovingAverageCrossoverStrategy {
    short_window: usize,
    long_window: usize,
    closes: VecDeque<f64>,
    last_side: Option<SignalSide>,
}

impl MovingAverageCrossoverStrategy {
    pub fn new(short_window: usize, long_window: usize) -> Self {
        Self {
            short_window,
            long_window,
            closes: VecDeque::with_capacity(long_window),
            last_side: None,
        }
    }

    fn average(values: impl Iterator<Item = f64>) -> f64 {
        let (sum, count) =
            values.fold((0.0, 0usize), |(sum, count), value| (sum + value, count + 1));

        if count == 0 { 0.0 } else { sum / count as f64 }
    }
}

impl Strategy for MovingAverageCrossoverStrategy {
    fn name(&self) -> &'static str {
        "moving_average_crossover"
    }

    fn on_bar(&mut self, _context: &StrategyContext, bar: &Bar) -> Option<Signal> {
        self.closes.push_back(bar.close);
        if self.closes.len() > self.long_window {
            self.closes.pop_front();
        }

        if self.closes.len() < self.long_window {
            return None;
        }

        let short_average = Self::average(
            self.closes.iter().skip(self.closes.len().saturating_sub(self.short_window)).copied(),
        );
        let long_average = Self::average(self.closes.iter().copied());

        let next_side =
            if short_average >= long_average { SignalSide::Long } else { SignalSide::Short };

        if self.last_side == Some(next_side) {
            return None;
        }

        self.last_side = Some(next_side);

        Some(Signal {
            strategy_name: self.name().to_string(),
            root: bar.root,
            timeframe: bar.timeframe,
            side: next_side,
            confidence: ((short_average - long_average).abs() / bar.close.max(1.0)).min(1.0),
            rationale: format!(
                "short_ma={short_average:.2}, long_ma={long_average:.2}, position={}",
                if next_side == SignalSide::Long { "long" } else { "short" }
            ),
            generated_at: bar.timestamp,
        })
    }
}
