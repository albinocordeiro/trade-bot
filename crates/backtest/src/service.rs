use crate::replay::{build_risk_snapshot, executed_trade, position_quantity};
use crate::{BacktestMetrics, BacktestReport, ExecutedRecommendation, analyze_executed_trades};
use anyhow::Result;
use std::collections::VecDeque;
use tradebot_domain::{DeliveryChannel, PropRuleSettings, SimulationSettings};
use tradebot_engine::{
    HistoricalDataRequest, HistoricalDataSource, PropRuleGuard, QuarterlyRollPolicy, SignalPipeline,
};
use tradebot_execution::SimulatedExecutionSink;
use tradebot_strategy_sdk::Strategy;

#[derive(Clone, Debug, PartialEq)]
pub struct BacktestConfig {
    pub risk_rules: PropRuleSettings,
    pub channels: Vec<DeliveryChannel>,
    pub roll_days_before_expiry: u64,
    pub simulation_settings: SimulationSettings,
}

pub struct BacktestService {
    pipeline: SignalPipeline,
}

const SIGNAL_CONTEXT_BARS: usize = 24;

impl BacktestService {
    pub fn new(config: &BacktestConfig) -> Self {
        Self {
            pipeline: SignalPipeline::new(QuarterlyRollPolicy::new(config.roll_days_before_expiry)),
        }
    }

    pub fn run<S, H, G>(
        &self,
        strategy: &mut S,
        source: &H,
        request: HistoricalDataRequest,
        guard: &G,
        config: &BacktestConfig,
    ) -> Result<BacktestReport>
    where
        S: Strategy,
        H: HistoricalDataSource,
        G: PropRuleGuard,
    {
        let bars = source.load_bars(&request)?;
        let mut paper_sink = SimulatedExecutionSink::new(config.simulation_settings);
        let mut recommendations = Vec::new();
        let mut peak_equity = 0.0_f64;
        let mut max_drawdown = 0.0_f64;
        let mut blocked_signals = 0;
        let mut generated_signals = 0;
        let mut executed_orders = 0;
        let mut recent_bars = VecDeque::with_capacity(SIGNAL_CONTEXT_BARS);

        for bar in &bars {
            // Retain a small rolling context so the notification layer can render the setup visually.
            recent_bars.push_back(bar.clone());
            if recent_bars.len() > SIGNAL_CONTEXT_BARS {
                recent_bars.pop_front();
            }
            let context_bars = recent_bars.iter().cloned().collect::<Vec<_>>();

            paper_sink.mark_to_market(bar);
            let state = paper_sink.snapshot();
            let risk_snapshot = build_risk_snapshot(&state, &config.risk_rules);
            let current_position = state.position.as_ref().map(position_quantity).unwrap_or(0);

            // Feed every bar through the same strategy and guard stack used by forward testing.
            if let Some(decision) = self.pipeline.process_bar(
                strategy,
                guard,
                &mut paper_sink,
                tradebot_engine::SignalPipelineInput {
                    bar,
                    context_bars: &context_bars,
                    current_position,
                    risk_snapshot,
                    simulation_settings: &config.simulation_settings,
                    channels: config.channels.clone(),
                    manual_ack_required: config.risk_rules.manual_ack_required,
                },
            )? {
                generated_signals += 1;
                if !decision.guard_decision.allowed {
                    blocked_signals += 1;
                }
                executed_orders += decision.execution_report.order_intents.len();
                recommendations.push(ExecutedRecommendation {
                    generated_at: decision.recommendation.signal.generated_at,
                    contract: decision.recommendation.tradable_contract.to_string(),
                    side: decision.recommendation.signal.side,
                    allowed: decision.guard_decision.allowed,
                    notes: decision.execution_report.notes,
                });
            }

            let state = paper_sink.snapshot();
            let equity = state.realized_pnl + state.unrealized_pnl;
            peak_equity = peak_equity.max(equity);
            max_drawdown = max_drawdown.max(peak_equity - equity);
        }

        let final_state = paper_sink.snapshot();
        let latest_risk = build_risk_snapshot(&final_state, &config.risk_rules);
        let trades = paper_sink.trades().iter().map(executed_trade).collect::<Vec<_>>();
        let trade_quality = analyze_executed_trades(&trades);

        Ok(BacktestReport {
            metrics: BacktestMetrics {
                processed_bars: bars.len(),
                generated_signals,
                blocked_signals,
                executed_orders,
                closed_trades: final_state.trades_executed,
                gross_realized_pnl: final_state.gross_realized_pnl,
                realized_pnl: final_state.realized_pnl,
                unrealized_pnl: final_state.unrealized_pnl,
                commissions_paid: final_state.commissions_paid,
                max_drawdown,
                trade_quality,
            },
            latest_risk,
            open_position: final_state.position,
            recommendations,
            trades,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{BacktestConfig, BacktestService};
    use chrono::{NaiveTime, TimeZone, Utc};
    use tradebot_domain::{
        ContractRoot, DeliveryChannel, PropRuleSettings, SimulationSettings, Timeframe,
    };
    use tradebot_engine::{HistoricalDataRequest, StaticPropRuleGuard};
    use tradebot_strategy_sdk::MovingAverageCrossoverStrategy;

    struct TestSource;

    impl tradebot_engine::HistoricalDataSource for TestSource {
        fn load_bars(
            &self,
            request: &HistoricalDataRequest,
        ) -> anyhow::Result<Vec<tradebot_domain::Bar>> {
            let mut bars = Vec::new();
            let closes = [5000.0, 5001.0, 5002.0, 5001.0, 4999.0, 4998.0];

            for (offset, close) in closes.iter().enumerate() {
                bars.push(tradebot_domain::Bar {
                    instrument: tradebot_domain::InstrumentId::Continuous(request.root),
                    root: request.root,
                    timeframe: request.timeframe,
                    timestamp: Utc.with_ymd_and_hms(2026, 3, 9, 14, offset as u32, 0).unwrap(),
                    open: *close,
                    high: *close,
                    low: *close,
                    close: *close,
                    volume: 10,
                });
            }

            Ok(bars)
        }
    }

    #[test]
    fn backtest_is_deterministic() {
        let config = BacktestConfig {
            risk_rules: PropRuleSettings {
                max_contracts: 1,
                daily_loss_limit: 500.0,
                flatten_deadline_utc: NaiveTime::from_hms_opt(20, 0, 0).unwrap(),
                manual_ack_required: true,
                enforce_account_guards: true,
                enforce_flatten_deadline: true,
                require_delivery_channel: true,
            },
            channels: vec![DeliveryChannel::Telegram],
            roll_days_before_expiry: 8,
            simulation_settings: SimulationSettings::default(),
        };
        let service = BacktestService::new(&config);
        let request = HistoricalDataRequest {
            root: ContractRoot::Mes,
            timeframe: Timeframe::OneMinute,
            start: Utc.with_ymd_and_hms(2026, 3, 9, 14, 0, 0).unwrap(),
            end: Utc.with_ymd_and_hms(2026, 3, 9, 14, 5, 0).unwrap(),
        };

        let mut strategy_a = MovingAverageCrossoverStrategy::new(2, 3);
        let mut strategy_b = MovingAverageCrossoverStrategy::new(2, 3);
        let guard = StaticPropRuleGuard::new(config.risk_rules);

        let report_a =
            service.run(&mut strategy_a, &TestSource, request.clone(), &guard, &config).unwrap();
        let report_b = service.run(&mut strategy_b, &TestSource, request, &guard, &config).unwrap();

        assert_eq!(report_a.metrics, report_b.metrics);
        assert_eq!(report_a.recommendations, report_b.recommendations);
    }
}
