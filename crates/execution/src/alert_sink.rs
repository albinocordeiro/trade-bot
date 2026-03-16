use crate::{
    senders::{RecordingNotificationSender, TelegramSender, TwilioSmsSender},
    signal_card::{SignalCardSpec, render_signal_card_png},
    signal_message::{SignalPresentation, build_signal_presentation},
};
use anyhow::Result;
use tradebot_domain::{
    DeliveryChannel, NotificationMedia, NotificationMessage, TradeRecommendation,
};
use tradebot_engine::{ExecutionContext, ExecutionReport, ExecutionSink, NotificationSender};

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

    // Build the customer-facing copy once so every delivery channel stays consistent.
    fn build_message(
        recommendation: &TradeRecommendation,
        context: ExecutionContext<'_>,
        channel: DeliveryChannel,
        presentation: &SignalPresentation,
        notes: &mut Vec<String>,
    ) -> NotificationMessage {
        let media = if channel == DeliveryChannel::Telegram {
            match render_signal_card_png(&SignalCardSpec {
                title: &presentation.title,
                eyebrow: &presentation.eyebrow,
                summary: &presentation.summary,
                metric_line: &presentation.metric_line,
                footer: &presentation.footer,
                side: recommendation.signal.side,
                entry_reference: recommendation.entry_reference,
                stop_loss: recommendation.stop_loss,
                take_profit: recommendation.take_profit,
                bars: context.context_bars,
            }) {
                Ok(bytes) => Some(NotificationMedia {
                    filename: format!(
                        "{}-{}.png",
                        recommendation.tradable_contract.to_string().to_ascii_lowercase(),
                        recommendation.signal.generated_at.format("%Y%m%dT%H%M%SZ")
                    ),
                    content_type: "image/png".to_string(),
                    bytes,
                }),
                Err(error) => {
                    notes.push(format!("signal card rendering fell back to text: {error}"));
                    None
                }
            }
        } else {
            None
        };

        NotificationMessage {
            channel,
            subject: presentation.title.clone(),
            body: presentation.body_text(),
            media,
            signal_card: Some(
                presentation.to_signal_card_payload(recommendation, context.context_bars),
            ),
        }
    }
}

impl ExecutionSink for AlertExecutionSink {
    fn execute(
        &mut self,
        recommendation: &TradeRecommendation,
        context: ExecutionContext<'_>,
    ) -> Result<ExecutionReport> {
        let presentation =
            build_signal_presentation(recommendation, context.trigger_bar, context.risk_snapshot);
        let mut notification_messages = Vec::new();
        let mut notifications = Vec::new();
        let mut notes = vec!["recommendation delivered".to_string()];

        // Render channel payloads as late as possible so transport-specific fallbacks stay local.
        for channel in &recommendation.channels {
            let message =
                Self::build_message(recommendation, context, *channel, &presentation, &mut notes);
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
            notes,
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
    use tradebot_engine::{ExecutionContext, ExecutionSink};

    #[test]
    fn records_notification_receipts_and_card_payload() {
        let mut sink = AlertExecutionSink::recording();
        let bars = (0..8)
            .map(|offset| Bar {
                instrument: InstrumentId::Continuous(ContractRoot::Mes),
                root: ContractRoot::Mes,
                timeframe: Timeframe::OneMinute,
                timestamp: Utc.with_ymd_and_hms(2026, 3, 9, 14, offset, 0).unwrap(),
                open: 100.0 + offset as f64,
                high: 101.0 + offset as f64,
                low: 99.0 + offset as f64,
                close: 100.5 + offset as f64,
                volume: 100,
            })
            .collect::<Vec<_>>();
        let bar = bars.last().cloned().unwrap();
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
        let report = sink
            .execute(
                &recommendation,
                ExecutionContext {
                    trigger_bar: &bar,
                    context_bars: &bars,
                    risk_snapshot: &RiskSnapshot::flat(2, 500.0),
                },
            )
            .unwrap();

        assert_eq!(report.notifications.len(), 2);
        assert_eq!(report.notification_messages.len(), 2);
        assert!(report.notification_messages[0].media.is_some());
        assert!(report.notification_messages[1].media.is_none());
        assert_eq!(
            PropRuleSettings {
                max_contracts: 2,
                daily_loss_limit: 500.0,
                flatten_deadline_utc: NaiveTime::from_hms_opt(20, 0, 0).unwrap(),
                manual_ack_required: true,
                enforce_account_guards: true,
                enforce_flatten_deadline: true,
                require_delivery_channel: true,
            }
            .max_contracts,
            2
        );
    }
}
