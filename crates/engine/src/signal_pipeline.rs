use crate::{
    QuarterlyRollPolicy,
    ports::{ExecutionContext, ExecutionReport, ExecutionSink, PropRuleGuard, SignalDecision},
};
use anyhow::Result;
use tradebot_domain::{
    Bar, DeliveryChannel, RiskSnapshot, SignalSide, SimulationSettings, TradeRecommendation,
};
use tradebot_strategy_sdk::{Strategy, StrategyContext};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SignalPipeline {
    roll_policy: QuarterlyRollPolicy,
}

pub struct SignalPipelineInput<'a> {
    pub bar: &'a Bar,
    pub context_bars: &'a [Bar],
    pub current_position: i32,
    pub risk_snapshot: RiskSnapshot,
    pub simulation_settings: &'a SimulationSettings,
    pub channels: Vec<DeliveryChannel>,
    pub manual_ack_required: bool,
}

impl SignalPipeline {
    pub fn new(roll_policy: QuarterlyRollPolicy) -> Self {
        Self { roll_policy }
    }

    pub fn process_bar<S, G, E>(
        &self,
        strategy: &mut S,
        guard: &G,
        execution_sink: &mut E,
        input: SignalPipelineInput<'_>,
    ) -> Result<Option<SignalDecision>>
    where
        S: Strategy,
        G: PropRuleGuard,
        E: ExecutionSink,
    {
        let contract_chain =
            self.roll_policy.contract_chain_for(input.bar.root, input.bar.timestamp);
        let context = StrategyContext {
            front_month: contract_chain.front_month,
            current_position: input.current_position,
            risk_snapshot: input.risk_snapshot,
        };

        // Keep the strategy pure with respect to market structure.
        let Some(decision) = strategy.on_bar(&context, input.bar) else {
            return Ok(None);
        };

        let stop_loss = decision.stop_loss.or_else(|| {
            simulated_stop_loss(input.bar.close, decision.signal.side, input.simulation_settings)
        });
        let take_profit = decision.take_profit.or_else(|| {
            simulated_take_profit(input.bar.close, decision.signal.side, input.simulation_settings)
        });

        // Map the continuous research signal onto the current tradable contract at the boundary.
        let recommendation = TradeRecommendation {
            signal: decision.signal,
            tradable_contract: contract_chain.front_month,
            entry_reference: input.bar.close,
            stop_loss,
            take_profit,
            manual_ack_required: input.manual_ack_required,
            channels: input.channels,
        };

        let guard_decision = guard.evaluate(&recommendation, input.bar, &context.risk_snapshot);
        let execution_report = if guard_decision.allowed {
            execution_sink.execute(
                &recommendation,
                ExecutionContext {
                    trigger_bar: input.bar,
                    context_bars: input.context_bars,
                    risk_snapshot: &context.risk_snapshot,
                },
            )?
        } else {
            ExecutionReport::idle(guard_decision.reasons.join(", "))
        };

        Ok(Some(SignalDecision { recommendation, guard_decision, execution_report }))
    }
}

fn simulated_stop_loss(
    entry_reference: f64,
    side: SignalSide,
    settings: &SimulationSettings,
) -> Option<f64> {
    if settings.stop_loss_points > 0.0 {
        Some(match side {
            SignalSide::Long => entry_reference - settings.stop_loss_points,
            SignalSide::Short => entry_reference + settings.stop_loss_points,
        })
    } else {
        None
    }
}

fn simulated_take_profit(
    entry_reference: f64,
    side: SignalSide,
    settings: &SimulationSettings,
) -> Option<f64> {
    if settings.take_profit_points > 0.0 {
        Some(match side {
            SignalSide::Long => entry_reference + settings.take_profit_points,
            SignalSide::Short => entry_reference - settings.take_profit_points,
        })
    } else {
        None
    }
}
