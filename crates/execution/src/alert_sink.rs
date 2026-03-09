use crate::senders::{RecordingNotificationSender, TelegramSender, TwilioSmsSender};
use anyhow::Result;
use tradebot_domain::{
    Bar, DeliveryChannel, NotificationMessage, RiskSnapshot, TradeRecommendation,
};
use tradebot_engine::{ExecutionReport, ExecutionSink, NotificationSender};

pub struct AlertExecutionSink {
    telegram: Option<Box<dyn NotificationSender>>,
    sms: Option<Box<dyn NotificationSender>>,
}

impl AlertExecutionSink {
    pub fn recording() -> Self {
        Self {
            telegram: Some(Box::new(RecordingNotificationSender::new(DeliveryChannel::Telegram))),
            sms: Some(Box::new(RecordingNotificationSender::new(DeliveryChannel::Sms))),
        }
    }

    pub fn with_telegram(sender: TelegramSender) -> Self {
        Self { telegram: Some(Box::new(sender)), sms: None }
    }

    pub fn with_sms(sender: TwilioSmsSender) -> Self {
        Self { telegram: None, sms: Some(Box::new(sender)) }
    }

    pub fn with_channels(
        telegram: Option<Box<dyn NotificationSender>>,
        sms: Option<Box<dyn NotificationSender>>,
    ) -> Self {
        Self { telegram, sms }
    }

    fn render_message(
        recommendation: &TradeRecommendation,
        risk_snapshot: &RiskSnapshot,
        channel: DeliveryChannel,
    ) -> NotificationMessage {
        let subject = format!(
            "{} {} {}",
            recommendation.signal.strategy_name,
            recommendation.tradable_contract,
            match recommendation.signal.side {
                tradebot_domain::SignalSide::Long => "LONG",
                tradebot_domain::SignalSide::Short => "SHORT",
            }
        );

        let body = format!(
            concat!(
                "Contract: {}\n",
                "Bias: {:?}\n",
                "Entry: {:.2}\n",
                "Stop: {}\n",
                "Target: {}\n",
                "Confidence: {:.2}\n",
                "Manual Ack: {}\n",
                "Remaining Loss Buffer: {:.2}\n",
                "Rationale: {}"
            ),
            recommendation.tradable_contract,
            recommendation.signal.side,
            recommendation.entry_reference,
            recommendation
                .stop_loss
                .map(|value| format!("{value:.2}"))
                .unwrap_or_else(|| "n/a".to_string()),
            recommendation
                .take_profit
                .map(|value| format!("{value:.2}"))
                .unwrap_or_else(|| "n/a".to_string()),
            recommendation.signal.confidence,
            recommendation.manual_ack_required,
            risk_snapshot.remaining_loss_buffer,
            recommendation.signal.rationale,
        );

        NotificationMessage { channel, subject, body }
    }
}

impl ExecutionSink for AlertExecutionSink {
    fn execute(
        &mut self,
        recommendation: &TradeRecommendation,
        _trigger_bar: &Bar,
        risk_snapshot: &RiskSnapshot,
    ) -> Result<ExecutionReport> {
        let mut notification_messages = Vec::new();
        let mut notifications = Vec::new();

        for channel in &recommendation.channels {
            let message = Self::render_message(recommendation, risk_snapshot, *channel);
            notification_messages.push(message.clone());
            let receipt = match channel {
                DeliveryChannel::Telegram => {
                    self.telegram.as_ref().map(|sender| sender.send(&message)).transpose()?
                }
                DeliveryChannel::Sms => {
                    self.sms.as_ref().map(|sender| sender.send(&message)).transpose()?
                }
            };

            if let Some(receipt) = receipt {
                notifications.push(receipt);
            }
        }

        Ok(ExecutionReport {
            order_intents: Vec::new(),
            notification_messages,
            notifications,
            notes: vec!["recommendation delivered".to_string()],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::AlertExecutionSink;
    use chrono::{NaiveTime, TimeZone, Utc};
    use tradebot_domain::{
        Bar, ContractId, ContractMonth, ContractRoot, DeliveryChannel, InstrumentId,
        PropRuleSettings, RiskSnapshot, Signal, SignalSide, Timeframe, TradeRecommendation,
    };
    use tradebot_engine::ExecutionSink;

    #[test]
    fn records_notification_receipts() {
        let mut sink = AlertExecutionSink::recording();
        let bar = Bar {
            instrument: InstrumentId::Continuous(ContractRoot::Mes),
            root: ContractRoot::Mes,
            timeframe: Timeframe::OneMinute,
            timestamp: Utc.with_ymd_and_hms(2026, 3, 9, 14, 0, 0).unwrap(),
            open: 100.0,
            high: 101.0,
            low: 99.0,
            close: 100.0,
            volume: 100,
        };
        let recommendation = TradeRecommendation {
            signal: Signal {
                strategy_name: "ma".into(),
                root: ContractRoot::Mes,
                timeframe: Timeframe::OneMinute,
                side: SignalSide::Long,
                confidence: 0.8,
                rationale: "test".into(),
                generated_at: bar.timestamp,
            },
            tradable_contract: ContractId {
                root: ContractRoot::Mes,
                month: ContractMonth { year: 2026, month: 3 },
            },
            entry_reference: 100.0,
            stop_loss: Some(99.0),
            take_profit: Some(101.0),
            manual_ack_required: true,
            channels: vec![DeliveryChannel::Telegram, DeliveryChannel::Sms],
        };
        let report = sink.execute(&recommendation, &bar, &RiskSnapshot::flat(2, 500.0)).unwrap();

        assert_eq!(report.notifications.len(), 2);
        assert_eq!(report.notification_messages.len(), 2);
        assert_eq!(
            PropRuleSettings {
                max_contracts: 2,
                daily_loss_limit: 500.0,
                flatten_deadline_utc: NaiveTime::from_hms_opt(20, 0, 0).unwrap(),
                manual_ack_required: true,
            }
            .max_contracts,
            2
        );
    }
}
