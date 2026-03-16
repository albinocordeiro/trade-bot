use crate::ports::{GuardDecision, PropRuleGuard};
use tradebot_domain::{Bar, PropRuleSettings, RiskSnapshot, TradeRecommendation};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StaticPropRuleGuard {
    settings: PropRuleSettings,
}

impl StaticPropRuleGuard {
    pub fn new(settings: PropRuleSettings) -> Self {
        Self { settings }
    }
}

impl PropRuleGuard for StaticPropRuleGuard {
    fn evaluate(
        &self,
        recommendation: &TradeRecommendation,
        trigger_bar: &Bar,
        risk_snapshot: &RiskSnapshot,
    ) -> GuardDecision {
        // Reject signals once the account has lost its available daily buffer.
        if self.settings.enforce_account_guards
            && (!risk_snapshot.trading_enabled || risk_snapshot.remaining_loss_buffer <= 0.0)
        {
            return GuardDecision::denied("daily loss guard breached");
        }

        // Reject signals that would exceed the phase-1 max contracts envelope.
        if self.settings.enforce_account_guards
            && risk_snapshot.open_contracts >= self.settings.max_contracts
        {
            return GuardDecision::denied("max contract exposure reached");
        }

        // Prevent new trades after the local flatten deadline so semi-auto operation stays simple.
        if self.settings.enforce_flatten_deadline
            && trigger_bar.timestamp.time() >= self.settings.flatten_deadline_utc
        {
            return GuardDecision::denied("flatten deadline reached");
        }

        // Live trading should only emit actionable recommendations when an outbound route exists.
        if self.settings.require_delivery_channel && recommendation.channels.is_empty() {
            return GuardDecision::denied("no delivery channel configured");
        }

        GuardDecision::allowed()
    }
}

#[cfg(test)]
mod tests {
    use super::StaticPropRuleGuard;
    use crate::ports::PropRuleGuard;
    use chrono::{NaiveTime, TimeZone, Utc};
    use tradebot_domain::{
        Bar, ContractId, ContractMonth, ContractRoot, DeliveryChannel, InstrumentId,
        PropRuleSettings, RiskSnapshot, Signal, SignalSide, Timeframe, TradeRecommendation,
    };

    #[test]
    fn blocks_after_flatten_deadline() {
        let settings = PropRuleSettings {
            max_contracts: 2,
            daily_loss_limit: 500.0,
            flatten_deadline_utc: NaiveTime::from_hms_opt(20, 0, 0).unwrap(),
            manual_ack_required: true,
            enforce_account_guards: true,
            enforce_flatten_deadline: true,
            require_delivery_channel: true,
        };
        let guard = StaticPropRuleGuard::new(settings);
        let bar = Bar {
            instrument: InstrumentId::Continuous(ContractRoot::Mes),
            root: ContractRoot::Mes,
            timeframe: Timeframe::OneMinute,
            timestamp: Utc.with_ymd_and_hms(2026, 3, 9, 20, 5, 0).unwrap(),
            open: 10.0,
            high: 10.0,
            low: 10.0,
            close: 10.0,
            volume: 1,
        };
        let recommendation = TradeRecommendation {
            signal: Signal {
                strategy_name: "test".into(),
                root: ContractRoot::Mes,
                timeframe: Timeframe::OneMinute,
                side: SignalSide::Long,
                confidence: 0.9,
                rationale: "test".into(),
                generated_at: bar.timestamp,
            },
            tradable_contract: ContractId {
                root: ContractRoot::Mes,
                month: ContractMonth { year: 2026, month: 3 },
            },
            entry_reference: 10.0,
            stop_loss: None,
            take_profit: None,
            manual_ack_required: true,
            channels: vec![DeliveryChannel::Telegram],
        };

        let decision = guard.evaluate(&recommendation, &bar, &RiskSnapshot::flat(2, 500.0));

        assert!(!decision.allowed);
    }

    #[test]
    fn allows_paper_replay_without_delivery_channels() {
        let settings = PropRuleSettings {
            max_contracts: 2,
            daily_loss_limit: 500.0,
            flatten_deadline_utc: NaiveTime::from_hms_opt(20, 0, 0).unwrap(),
            manual_ack_required: true,
            enforce_account_guards: false,
            enforce_flatten_deadline: true,
            require_delivery_channel: false,
        };
        let guard = StaticPropRuleGuard::new(settings);
        let bar = Bar {
            instrument: InstrumentId::Continuous(ContractRoot::Mes),
            root: ContractRoot::Mes,
            timeframe: Timeframe::OneMinute,
            timestamp: Utc.with_ymd_and_hms(2026, 3, 9, 14, 5, 0).unwrap(),
            open: 10.0,
            high: 10.0,
            low: 10.0,
            close: 10.0,
            volume: 1,
        };
        let recommendation = TradeRecommendation {
            signal: Signal {
                strategy_name: "test".into(),
                root: ContractRoot::Mes,
                timeframe: Timeframe::OneMinute,
                side: SignalSide::Long,
                confidence: 0.9,
                rationale: "test".into(),
                generated_at: bar.timestamp,
            },
            tradable_contract: ContractId {
                root: ContractRoot::Mes,
                month: ContractMonth { year: 2026, month: 3 },
            },
            entry_reference: 10.0,
            stop_loss: None,
            take_profit: None,
            manual_ack_required: true,
            channels: Vec::new(),
        };

        let decision = guard.evaluate(&recommendation, &bar, &RiskSnapshot::flat(2, 500.0));

        assert!(decision.allowed);
    }
}
