use tradebot_domain::{Bar, ContractId, RiskSnapshot, Signal};

#[derive(Clone, Debug, PartialEq)]
pub struct StrategyContext {
    pub front_month: ContractId,
    pub current_position: i32,
    pub risk_snapshot: RiskSnapshot,
}

pub trait Strategy {
    fn name(&self) -> &'static str;
    fn on_bar(&mut self, context: &StrategyContext, bar: &Bar) -> Option<Signal>;
}
