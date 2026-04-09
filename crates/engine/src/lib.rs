mod continuous_contract;
mod ports;
mod prop_rules;
mod signal_pipeline;

pub use continuous_contract::{QuarterlyRollPolicy, RollBoundary};
pub use ports::{
    ExecutionContext, ExecutionReport, ExecutionSink, GuardDecision, HistoricalDataRequest,
    HistoricalDataSource, LiveDataRequest, LiveDataSource, NotificationSender, PropRuleGuard,
    SignalDecision,
};
pub use prop_rules::StaticPropRuleGuard;
pub use signal_pipeline::{SignalPipeline, SignalPipelineInput};
