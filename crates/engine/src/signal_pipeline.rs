use crate::{
    QuarterlyRollPolicy,
    ports::{ExecutionContext, ExecutionReport, ExecutionSink, PropRuleGuard, SignalDecision},
};
use anyhow::Result;
use tradebot_domain::{Bar, DeliveryChannel, RiskSnapshot, TradeRecommendation};
use tradebot_strategy_sdk::{Strategy, StrategyContext};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SignalPipeline {
    roll_policy: QuarterlyRollPolicy,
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
        bar: &Bar,
        context_bars: &[Bar],
        current_position: i32,
        risk_snapshot: RiskSnapshot,
        channels: Vec<DeliveryChannel>,
        manual_ack_required: bool,
    ) -> Result<Option<SignalDecision>>
    where
        S: Strategy,
        G: PropRuleGuard,
        E: ExecutionSink,
    {
        let contract_chain = self.roll_policy.contract_chain_for(bar.root, bar.timestamp);
        let context = StrategyContext {
            front_month: contract_chain.front_month,
            current_position,
            risk_snapshot,
        };

        // Keep the strategy pure with respect to market structure.
        let Some(signal) = strategy.on_bar(&context, bar) else {
            return Ok(None);
        };

        // Map the continuous research signal onto the current tradable contract at the boundary.
        let recommendation = TradeRecommendation {
            signal,
            tradable_contract: contract_chain.front_month,
            entry_reference: bar.close,
            stop_loss: Some(bar.close * 0.995),
            take_profit: Some(bar.close * 1.01),
            manual_ack_required,
            channels,
        };

        let guard_decision = guard.evaluate(&recommendation, bar, &context.risk_snapshot);
        let execution_report = if guard_decision.allowed {
            execution_sink.execute(
                &recommendation,
                ExecutionContext {
                    trigger_bar: bar,
                    context_bars,
                    risk_snapshot: &context.risk_snapshot,
                },
            )?
        } else {
            ExecutionReport::idle(guard_decision.reasons.join(", "))
        };

        Ok(Some(SignalDecision { recommendation, guard_decision, execution_report }))
    }
}
