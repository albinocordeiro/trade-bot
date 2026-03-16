use chrono::NaiveTime;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum ReplayExecutionMode {
    VisualStrategyOnly,
    FullExecutionConstraints,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SimulationSettings {
    pub initial_balance: f64,
    pub order_size: i32,
    pub stop_loss_points: f64,
    pub take_profit_points: f64,
    pub slippage_points: f64,
    pub commission_per_contract: f64,
    pub execution_mode: ReplayExecutionMode,
    pub max_contracts: i32,
    pub daily_loss_limit: f64,
    pub flatten_deadline_utc: NaiveTime,
    pub require_delivery_channel: bool,
}

impl Default for SimulationSettings {
    fn default() -> Self {
        Self {
            initial_balance: 10_000.0,
            order_size: 1,
            stop_loss_points: 8.0,
            take_profit_points: 12.0,
            slippage_points: 0.0,
            commission_per_contract: 0.0,
            execution_mode: ReplayExecutionMode::FullExecutionConstraints,
            max_contracts: 1,
            daily_loss_limit: 500.0,
            flatten_deadline_utc: NaiveTime::from_hms_opt(20, 0, 0).expect("valid default time"),
            require_delivery_channel: true,
        }
    }
}
