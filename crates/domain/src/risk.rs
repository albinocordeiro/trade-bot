use chrono::NaiveTime;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct RiskSnapshot {
    pub daily_realized_pnl: f64,
    pub daily_unrealized_pnl: f64,
    pub open_contracts: i32,
    pub max_contracts: i32,
    pub remaining_loss_buffer: f64,
    pub trading_enabled: bool,
}

impl RiskSnapshot {
    pub fn flat(max_contracts: i32, daily_loss_limit: f64) -> Self {
        Self {
            daily_realized_pnl: 0.0,
            daily_unrealized_pnl: 0.0,
            open_contracts: 0,
            max_contracts,
            remaining_loss_buffer: daily_loss_limit,
            trading_enabled: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PropRuleSettings {
    pub max_contracts: i32,
    pub daily_loss_limit: f64,
    pub flatten_deadline_utc: NaiveTime,
    pub manual_ack_required: bool,
    pub enforce_account_guards: bool,
    pub enforce_flatten_deadline: bool,
    pub require_delivery_channel: bool,
}
