use crate::{
    BacktestConfig, BacktestMetrics, BacktestReport, ExecutedRecommendation, ExecutedTrade,
    analyze_executed_trades,
};
use anyhow::Result;
use chrono::{DateTime, Utc};
use std::collections::VecDeque;
use tradebot_domain::{Bar, PaperPosition, PropRuleSettings, RiskSnapshot};
use tradebot_engine::{HistoricalDataRequest, PropRuleGuard, SignalDecision, SignalPipeline};
use tradebot_execution::{PaperExecutionState, SimulatedExecutionSink, SimulatedTrade};
use tradebot_strategy_sdk::{Strategy, StrategyOverlaySnapshot};

const SIGNAL_CONTEXT_BARS: usize = 24;

#[derive(Clone, Debug, PartialEq)]
pub struct ReplayEvent {
    pub timestamp: DateTime<Utc>,
    pub headline: String,
    pub details: Vec<String>,
}

pub struct BacktestReplay<S, G> {
    request: HistoricalDataRequest,
    bars: Vec<Bar>,
    strategy_name: &'static str,
    strategy: S,
    guard: G,
    config: BacktestConfig,
    pipeline: SignalPipeline,
    paper_sink: SimulatedExecutionSink,
    cursor: usize,
    latest_risk: RiskSnapshot,
    latest_decision: Option<SignalDecision>,
    recommendations: Vec<ExecutedRecommendation>,
    closed_trades: Vec<ExecutedTrade>,
    events: Vec<ReplayEvent>,
    generated_signals: usize,
    blocked_signals: usize,
    executed_orders: usize,
    peak_equity: f64,
    max_drawdown: f64,
    cached_metrics: BacktestMetrics,
    recent_bars: VecDeque<Bar>,
}

impl<S, G> BacktestReplay<S, G>
where
    S: Strategy,
    G: PropRuleGuard,
{
    pub fn new(
        strategy: S,
        bars: Vec<Bar>,
        request: HistoricalDataRequest,
        guard: G,
        config: BacktestConfig,
    ) -> Self {
        let strategy_name = strategy.name();
        let roll_days_before_expiry = config.roll_days_before_expiry;
        let simulation_settings = config.simulation_settings;
        let initial_risk =
            RiskSnapshot::flat(config.risk_rules.max_contracts, config.risk_rules.daily_loss_limit);

        Self {
            request,
            bars,
            strategy_name,
            strategy,
            guard,
            config,
            pipeline: SignalPipeline::new(tradebot_engine::QuarterlyRollPolicy::new(
                roll_days_before_expiry,
            )),
            paper_sink: SimulatedExecutionSink::new(simulation_settings),
            cursor: 0,
            latest_risk: initial_risk,
            latest_decision: None,
            recommendations: Vec::new(),
            closed_trades: Vec::new(),
            events: Vec::new(),
            generated_signals: 0,
            blocked_signals: 0,
            executed_orders: 0,
            peak_equity: 0.0,
            max_drawdown: 0.0,
            cached_metrics: BacktestMetrics {
                processed_bars: 0,
                generated_signals: 0,
                blocked_signals: 0,
                executed_orders: 0,
                closed_trades: 0,
                gross_realized_pnl: 0.0,
                realized_pnl: 0.0,
                unrealized_pnl: 0.0,
                commissions_paid: 0.0,
                max_drawdown: 0.0,
                trade_quality: crate::TradeQualityMetrics::default(),
            },
            recent_bars: VecDeque::with_capacity(SIGNAL_CONTEXT_BARS),
        }
    }

    pub fn step(&mut self) -> Result<bool> {
        if self.is_finished() {
            return Ok(false);
        }

        let bar = self.bars[self.cursor].clone();
        self.cursor += 1;
        self.recent_bars.push_back(bar.clone());
        if self.recent_bars.len() > SIGNAL_CONTEXT_BARS {
            self.recent_bars.pop_front();
        }
        let context_bars = self.recent_bars.iter().cloned().collect::<Vec<_>>();

        // Mark the open paper position against the incoming bar first so the strategy sees
        // the same risk state a real operator would see at that point in the replay.
        let risk_exit_notes = self.paper_sink.mark_to_market(&bar);
        let state_before_signal = self.paper_sink.snapshot();
        let risk_snapshot = build_risk_snapshot(&state_before_signal, &self.config.risk_rules);
        let current_position =
            state_before_signal.position.as_ref().map(position_quantity).unwrap_or(0);

        // Replay each bar through the production signal pipeline so backtest playback and
        // batch backtests stay behaviorally aligned.
        self.latest_decision = self.pipeline.process_bar(
            &mut self.strategy,
            &self.guard,
            &mut self.paper_sink,
            tradebot_engine::SignalPipelineInput {
                bar: &bar,
                context_bars: &context_bars,
                current_position,
                risk_snapshot,
                simulation_settings: &self.config.simulation_settings,
                channels: self.config.channels.clone(),
                manual_ack_required: self.config.risk_rules.manual_ack_required,
            },
        )?;

        if !risk_exit_notes.is_empty() {
            self.events.push(ReplayEvent {
                timestamp: bar.timestamp,
                headline: "Simulated risk exit".to_string(),
                details: risk_exit_notes,
            });
        }

        if let Some(decision) = &self.latest_decision {
            self.generated_signals += 1;
            if !decision.guard_decision.allowed {
                self.blocked_signals += 1;
            }
            self.executed_orders += decision.execution_report.order_intents.len();
            self.recommendations.push(executed_recommendation(decision));
            self.events.push(replay_event(decision));
        }

        self.sync_closed_trades();

        let state_after_signal = self.paper_sink.snapshot();
        self.latest_risk = build_risk_snapshot(&state_after_signal, &self.config.risk_rules);
        let equity = state_after_signal.realized_pnl + state_after_signal.unrealized_pnl;
        self.peak_equity = self.peak_equity.max(equity);
        self.max_drawdown = self.max_drawdown.max(self.peak_equity - equity);
        let trade_quality =
            if state_after_signal.trades_executed != self.cached_metrics.closed_trades {
                analyze_executed_trades(&self.closed_trades)
            } else {
                self.cached_metrics.trade_quality
            };
        self.cached_metrics = BacktestMetrics {
            processed_bars: self.cursor,
            generated_signals: self.generated_signals,
            blocked_signals: self.blocked_signals,
            executed_orders: self.executed_orders,
            closed_trades: state_after_signal.trades_executed,
            gross_realized_pnl: state_after_signal.gross_realized_pnl,
            realized_pnl: state_after_signal.realized_pnl,
            unrealized_pnl: state_after_signal.unrealized_pnl,
            commissions_paid: state_after_signal.commissions_paid,
            max_drawdown: self.max_drawdown,
            trade_quality,
        };

        Ok(true)
    }

    pub fn request(&self) -> &HistoricalDataRequest {
        &self.request
    }

    pub fn strategy_name(&self) -> &'static str {
        self.strategy_name
    }

    pub fn total_bars(&self) -> usize {
        self.bars.len()
    }

    pub fn processed_bars(&self) -> usize {
        self.cursor
    }

    pub fn is_finished(&self) -> bool {
        self.cursor >= self.bars.len()
    }

    pub fn latest_bar(&self) -> Option<&Bar> {
        self.cursor.checked_sub(1).and_then(|index| self.bars.get(index))
    }

    pub fn visible_bars(&self, limit: usize) -> &[Bar] {
        let start = self.cursor.saturating_sub(limit);
        &self.bars[start..self.cursor]
    }

    pub fn latest_risk(&self) -> &RiskSnapshot {
        &self.latest_risk
    }

    pub fn execution_state(&self) -> PaperExecutionState {
        self.paper_sink.snapshot()
    }

    pub fn simulation_settings(&self) -> tradebot_domain::SimulationSettings {
        self.config.simulation_settings
    }

    pub fn latest_decision(&self) -> Option<&SignalDecision> {
        self.latest_decision.as_ref()
    }

    pub fn recommendations(&self) -> &[ExecutedRecommendation] {
        &self.recommendations
    }

    pub fn strategy_overlay(&self) -> StrategyOverlaySnapshot {
        self.strategy.overlay_snapshot()
    }

    pub fn trades(&self) -> &[ExecutedTrade] {
        &self.closed_trades
    }

    pub fn events(&self) -> &[ReplayEvent] {
        &self.events
    }

    pub fn metrics(&self) -> BacktestMetrics {
        self.cached_metrics.clone()
    }

    pub fn report(&self) -> BacktestReport {
        let state = self.paper_sink.snapshot();

        BacktestReport {
            metrics: self.cached_metrics.clone(),
            latest_risk: self.latest_risk,
            open_position: state.position,
            recommendations: self.recommendations.clone(),
            trades: self.closed_trades.clone(),
        }
    }

    fn sync_closed_trades(&mut self) {
        while self.closed_trades.len() < self.paper_sink.trades().len() {
            let next_trade = &self.paper_sink.trades()[self.closed_trades.len()];
            self.closed_trades.push(executed_trade(next_trade));
        }
    }
}

pub(crate) fn position_quantity(position: &PaperPosition) -> i32 {
    match position.side {
        tradebot_domain::PositionSide::Long => position.quantity,
        tradebot_domain::PositionSide::Short => -position.quantity,
    }
}

pub(crate) fn build_risk_snapshot(
    state: &PaperExecutionState,
    settings: &PropRuleSettings,
) -> RiskSnapshot {
    let total_pnl = state.realized_pnl + state.unrealized_pnl;
    let remaining_loss_buffer = settings.daily_loss_limit + total_pnl;
    let open_contracts = state.position.as_ref().map(|position| position.quantity).unwrap_or(0);

    RiskSnapshot {
        daily_realized_pnl: state.realized_pnl,
        daily_unrealized_pnl: state.unrealized_pnl,
        open_contracts,
        max_contracts: settings.max_contracts,
        remaining_loss_buffer,
        trading_enabled: remaining_loss_buffer > 0.0,
    }
}

fn executed_recommendation(decision: &SignalDecision) -> ExecutedRecommendation {
    ExecutedRecommendation {
        generated_at: decision.recommendation.signal.generated_at,
        contract: decision.recommendation.tradable_contract.to_string(),
        side: decision.recommendation.signal.side,
        allowed: decision.guard_decision.allowed,
        notes: decision.execution_report.notes.clone(),
    }
}

pub(crate) fn executed_trade(trade: &SimulatedTrade) -> ExecutedTrade {
    ExecutedTrade {
        entry_time: trade.entry_time,
        exit_time: trade.exit_time,
        contract: trade.contract.clone(),
        side: trade.side,
        quantity: trade.quantity,
        entry_price: trade.entry_price,
        exit_price: trade.exit_price,
        gross_realized_pnl: trade.gross_realized_pnl,
        commissions_paid: trade.commissions_paid,
        realized_pnl: trade.realized_pnl,
        exit_reason: trade.exit_reason.clone(),
    }
}

fn replay_event(decision: &SignalDecision) -> ReplayEvent {
    let signal = &decision.recommendation.signal;
    let status = if decision.guard_decision.allowed { "executed" } else { "blocked" };
    let mut details = decision.execution_report.notes.clone();
    if !decision.guard_decision.reasons.is_empty() {
        details.push(format!("guard: {}", decision.guard_decision.reasons.join(", ")));
    }

    ReplayEvent {
        timestamp: signal.generated_at,
        headline: format!(
            "{} {} {}",
            decision.recommendation.tradable_contract,
            signal_side_label(signal.side),
            status
        ),
        details,
    }
}

fn signal_side_label(side: tradebot_domain::SignalSide) -> &'static str {
    match side {
        tradebot_domain::SignalSide::Long => "Long",
        tradebot_domain::SignalSide::Short => "Short",
    }
}

#[cfg(test)]
mod tests {
    use super::BacktestReplay;
    use crate::BacktestConfig;
    use chrono::{NaiveTime, TimeZone, Utc};
    use tradebot_domain::{
        Bar, ContractRoot, InstrumentId, PropRuleSettings, SimulationSettings, Timeframe,
    };
    use tradebot_engine::{HistoricalDataRequest, StaticPropRuleGuard};
    use tradebot_strategy_sdk::MovingAverageCrossoverStrategy;

    #[test]
    fn replay_advances_one_bar_at_a_time() {
        let request = HistoricalDataRequest {
            root: ContractRoot::Mes,
            timeframe: Timeframe::OneMinute,
            start: Utc.with_ymd_and_hms(2026, 3, 9, 14, 0, 0).unwrap(),
            end: Utc.with_ymd_and_hms(2026, 3, 9, 14, 5, 0).unwrap(),
        };
        let bars = [5000.0, 5001.0, 5002.0, 5001.0, 4999.0, 4998.0]
            .into_iter()
            .enumerate()
            .map(|(offset, close)| Bar {
                instrument: InstrumentId::Continuous(ContractRoot::Mes),
                root: ContractRoot::Mes,
                timeframe: Timeframe::OneMinute,
                timestamp: Utc.with_ymd_and_hms(2026, 3, 9, 14, offset as u32, 0).unwrap(),
                open: close,
                high: close,
                low: close,
                close,
                volume: 10,
            })
            .collect::<Vec<_>>();
        let config = BacktestConfig {
            risk_rules: PropRuleSettings {
                max_contracts: 1,
                daily_loss_limit: 500.0,
                flatten_deadline_utc: NaiveTime::from_hms_opt(20, 0, 0).unwrap(),
                manual_ack_required: true,
                enforce_account_guards: true,
                enforce_flatten_deadline: true,
                require_delivery_channel: false,
            },
            channels: Vec::new(),
            roll_days_before_expiry: 8,
            simulation_settings: SimulationSettings::default(),
        };
        let mut replay = BacktestReplay::new(
            MovingAverageCrossoverStrategy::new(2, 3),
            bars,
            request,
            StaticPropRuleGuard::new(config.risk_rules),
            config,
        );

        assert_eq!(replay.processed_bars(), 0);
        assert!(replay.latest_bar().is_none());

        assert!(replay.step().unwrap());
        assert_eq!(replay.processed_bars(), 1);
        assert_eq!(replay.visible_bars(10).len(), 1);

        while replay.step().unwrap() {}

        assert!(replay.is_finished());
        assert_eq!(replay.metrics().processed_bars, 6);
        assert_eq!(replay.metrics().generated_signals, 2);
        assert_eq!(replay.recommendations().len(), 2);
        assert_eq!(replay.events().len(), 2);
    }
}
