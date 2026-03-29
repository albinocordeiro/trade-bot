use crate::{Strategy, StrategyContext, TradeManagementConfig};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use tradebot_domain::{Bar, Signal, SignalSide, StrategyDecision};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct MovingAverageCrossoverConfig {
    pub short_window: usize,
    pub long_window: usize,
    #[serde(default)]
    pub trade_management: TradeManagementConfig,
}

impl Default for MovingAverageCrossoverConfig {
    fn default() -> Self {
        Self { short_window: 2, long_window: 3, trade_management: TradeManagementConfig::default() }
    }
}

#[derive(Clone, Debug)]
pub struct MovingAverageCrossoverStrategy {
    config: MovingAverageCrossoverConfig,
    closes: VecDeque<f64>,
    last_side: Option<SignalSide>,
}

impl MovingAverageCrossoverStrategy {
    pub fn new(short_window: usize, long_window: usize) -> Self {
        Self::from_config(MovingAverageCrossoverConfig {
            short_window,
            long_window,
            ..MovingAverageCrossoverConfig::default()
        })
    }

    pub fn from_config(config: MovingAverageCrossoverConfig) -> Self {
        Self { closes: VecDeque::with_capacity(config.long_window), config, last_side: None }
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

    fn on_bar(&mut self, _context: &StrategyContext, bar: &Bar) -> Option<StrategyDecision> {
        self.closes.push_back(bar.close);
        if self.closes.len() > self.config.long_window {
            self.closes.pop_front();
        }

        if self.closes.len() < self.config.long_window {
            return None;
        }

        let short_average = Self::average(
            self.closes
                .iter()
                .skip(self.closes.len().saturating_sub(self.config.short_window))
                .copied(),
        );
        let long_average = Self::average(self.closes.iter().copied());

        let next_side =
            if short_average >= long_average { SignalSide::Long } else { SignalSide::Short };

        if self.last_side == Some(next_side) {
            return None;
        }

        self.last_side = Some(next_side);
        let signal = Signal {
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
        };
        let (stop_loss, take_profit) =
            self.config.trade_management.exit_levels(bar.close, signal.side);

        Some(StrategyDecision { signal, stop_loss, take_profit })
    }
}
