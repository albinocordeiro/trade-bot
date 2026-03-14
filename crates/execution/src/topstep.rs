use anyhow::{Result, bail};
use tradebot_domain::TradeRecommendation;
use tradebot_engine::{ExecutionContext, ExecutionReport, ExecutionSink};

#[derive(Default)]
pub struct TopstepExecutionSink;

impl ExecutionSink for TopstepExecutionSink {
    fn execute(
        &mut self,
        _recommendation: &TradeRecommendation,
        _context: ExecutionContext<'_>,
    ) -> Result<ExecutionReport> {
        // This boundary exists so phase 2 can add ProjectX execution without reshaping the engine.
        bail!("Topstep execution is intentionally left as phase-2 tech debt")
    }
}
