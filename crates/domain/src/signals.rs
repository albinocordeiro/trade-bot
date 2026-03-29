use crate::{ContractId, ContractRoot, DeliveryChannel, Timeframe};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum SignalSide {
    Long,
    Short,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Signal {
    pub strategy_name: String,
    pub root: ContractRoot,
    pub timeframe: Timeframe,
    pub side: SignalSide,
    pub confidence: f64,
    pub rationale: String,
    pub generated_at: DateTime<Utc>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StrategyDecision {
    pub signal: Signal,
    pub stop_loss: Option<f64>,
    pub take_profit: Option<f64>,
}

impl StrategyDecision {
    pub fn from_signal(signal: Signal) -> Self {
        Self { signal, stop_loss: None, take_profit: None }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TradeRecommendation {
    pub signal: Signal,
    pub tradable_contract: ContractId,
    pub entry_reference: f64,
    pub stop_loss: Option<f64>,
    pub take_profit: Option<f64>,
    pub manual_ack_required: bool,
    pub channels: Vec<DeliveryChannel>,
}
