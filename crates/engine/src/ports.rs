use anyhow::Result;
use chrono::{DateTime, Utc};
use tradebot_domain::{
    Bar, ContractRoot, NotificationMessage, NotificationReceipt, OrderIntent, RiskSnapshot,
    Timeframe, TradeRecommendation,
};

#[derive(Clone, Debug, PartialEq)]
pub struct HistoricalDataRequest {
    pub root: ContractRoot,
    pub timeframe: Timeframe,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
}

pub trait HistoricalDataSource {
    fn load_bars(&self, request: &HistoricalDataRequest) -> Result<Vec<Bar>>;
}

#[derive(Clone, Debug, PartialEq)]
pub struct LiveDataRequest {
    pub root: ContractRoot,
    pub timeframe: Timeframe,
    pub limit: usize,
}

pub trait LiveDataSource {
    fn latest_bars(&self, request: &LiveDataRequest) -> Result<Vec<Bar>>;
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExecutionReport {
    pub order_intents: Vec<OrderIntent>,
    pub notification_messages: Vec<NotificationMessage>,
    pub notifications: Vec<NotificationReceipt>,
    pub notes: Vec<String>,
}

impl ExecutionReport {
    pub fn idle(note: impl Into<String>) -> Self {
        Self {
            order_intents: Vec::new(),
            notification_messages: Vec::new(),
            notifications: Vec::new(),
            notes: vec![note.into()],
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ExecutionContext<'a> {
    pub trigger_bar: &'a Bar,
    pub context_bars: &'a [Bar],
    pub risk_snapshot: &'a RiskSnapshot,
}

pub trait ExecutionSink {
    fn execute(
        &mut self,
        recommendation: &TradeRecommendation,
        context: ExecutionContext<'_>,
    ) -> Result<ExecutionReport>;
}

pub trait NotificationSender {
    fn send(&self, message: &NotificationMessage) -> Result<NotificationReceipt>;
}

#[derive(Clone, Debug, PartialEq)]
pub struct GuardDecision {
    pub allowed: bool,
    pub reasons: Vec<String>,
}

impl GuardDecision {
    pub fn allowed() -> Self {
        Self { allowed: true, reasons: Vec::new() }
    }

    pub fn denied(reason: impl Into<String>) -> Self {
        Self { allowed: false, reasons: vec![reason.into()] }
    }
}

pub trait PropRuleGuard {
    fn evaluate(
        &self,
        recommendation: &TradeRecommendation,
        trigger_bar: &Bar,
        risk_snapshot: &RiskSnapshot,
    ) -> GuardDecision;
}

#[derive(Clone, Debug, PartialEq)]
pub struct SignalDecision {
    pub recommendation: TradeRecommendation,
    pub guard_decision: GuardDecision,
    pub execution_report: ExecutionReport,
}
