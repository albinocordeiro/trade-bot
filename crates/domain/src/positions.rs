use crate::ContractId;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum PositionSide {
    Long,
    Short,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PaperPosition {
    pub contract: ContractId,
    pub side: PositionSide,
    pub quantity: i32,
    pub average_price: f64,
    pub realized_pnl: f64,
    pub unrealized_pnl: f64,
}
