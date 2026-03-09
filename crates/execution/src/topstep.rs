use anyhow::{Result, bail};
use tradebot_domain::{Bar, RiskSnapshot, TradeRecommendation};
use tradebot_engine::{ExecutionReport, ExecutionSink};

#[derive(Default)]
pub struct TopstepExecutionSink;

impl ExecutionSink for TopstepExecutionSink {
    fn execute(
        &mut self,
        _recommendation: &TradeRecommendation,
        _trigger_bar: &Bar,
        _risk_snapshot: &RiskSnapshot,
    ) -> Result<ExecutionReport> {
        // This boundary exists so phase 2 can add ProjectX execution without reshaping the engine.
        bail!("Topstep execution is intentionally left as phase-2 tech debt")
    }
}
