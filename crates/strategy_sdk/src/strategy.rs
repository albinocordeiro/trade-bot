use chrono::{DateTime, Utc};
use tradebot_domain::{Bar, ContractId, RiskSnapshot, SignalSide, StrategyDecision};

#[derive(Clone, Debug, PartialEq)]
pub struct StrategyContext {
    pub front_month: ContractId,
    pub current_position: i32,
    pub risk_snapshot: RiskSnapshot,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StrategyOverlaySnapshot {
    pub fair_value_gaps: Vec<FairValueGapOverlay>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FairValueGapOverlay {
    pub detected_at: DateTime<Utc>,
    pub lower_bound: f64,
    pub upper_bound: f64,
    pub side: SignalSide,
    pub kind: FairValueGapOverlayKind,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FairValueGapOverlayKind {
    Primary,
    PrimaryRespected,
    Inverse,
    Secondary,
    SecondaryInverse,
}

pub trait Strategy {
    fn name(&self) -> &'static str;
    fn on_bar(&mut self, context: &StrategyContext, bar: &Bar) -> Option<StrategyDecision>;

    fn overlay_snapshot(&self) -> StrategyOverlaySnapshot {
        StrategyOverlaySnapshot::default()
    }
}

impl<T> Strategy for Box<T>
where
    T: Strategy + ?Sized,
{
    fn name(&self) -> &'static str {
        (**self).name()
    }

    fn on_bar(&mut self, context: &StrategyContext, bar: &Bar) -> Option<StrategyDecision> {
        (**self).on_bar(context, bar)
    }

    fn overlay_snapshot(&self) -> StrategyOverlaySnapshot {
        (**self).overlay_snapshot()
    }
}
