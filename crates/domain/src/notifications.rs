use crate::{Bar, SignalSide};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum DeliveryChannel {
    Telegram,
    Sms,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NotificationMedia {
    pub filename: String,
    pub content_type: String,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SignalCardPayload {
    pub title: String,
    pub eyebrow: String,
    pub summary: String,
    pub metric_line: String,
    pub footer: String,
    pub side: SignalSide,
    pub entry_reference: f64,
    pub stop_loss: Option<f64>,
    pub take_profit: Option<f64>,
    pub context_bars: Vec<Bar>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NotificationMessage {
    pub channel: DeliveryChannel,
    pub subject: String,
    pub body: String,
    pub media: Option<NotificationMedia>,
    pub signal_card: Option<SignalCardPayload>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NotificationReceipt {
    pub channel: DeliveryChannel,
    pub provider_message_id: Option<String>,
    pub delivered_at: DateTime<Utc>,
}
