use anyhow::{Result, anyhow};
use chrono::Utc;
use reqwest::blocking::{Client, multipart};
use serde::Serialize;
use tradebot_domain::{DeliveryChannel, NotificationMessage, NotificationReceipt};
use tradebot_engine::NotificationSender;

pub struct RecordingNotificationSender {
    channel: DeliveryChannel,
}

impl RecordingNotificationSender {
    pub fn new(channel: DeliveryChannel) -> Self {
        Self { channel }
    }
}

impl NotificationSender for RecordingNotificationSender {
    fn send(&self, _message: &NotificationMessage) -> Result<NotificationReceipt> {
        Ok(NotificationReceipt {
            channel: self.channel,
            provider_message_id: Some("recorded".to_string()),
            delivered_at: Utc::now(),
        })
    }
}

pub struct TelegramSender {
    bot_token: String,
    chat_id: String,
    client: Client,
}

impl TelegramSender {
    pub fn new(bot_token: impl Into<String>, chat_id: impl Into<String>) -> Self {
        Self { bot_token: bot_token.into(), chat_id: chat_id.into(), client: Client::new() }
    }

    fn send_text(&self, message: &NotificationMessage) -> Result<NotificationReceipt> {
        let url = format!("https://api.telegram.org/bot{}/sendMessage", self.bot_token);
        let payload =
            TelegramTextRequest { chat_id: self.chat_id.clone(), text: telegram_caption(message) };

        let response = self.client.post(url).json(&payload).send()?;
        if !response.status().is_success() {
            return Err(anyhow!("telegram delivery failed with status {}", response.status()));
        }

        Ok(NotificationReceipt {
            channel: DeliveryChannel::Telegram,
            provider_message_id: None,
            delivered_at: Utc::now(),
        })
    }

    fn send_photo(&self, message: &NotificationMessage) -> Result<NotificationReceipt> {
        let media = message
            .media
            .as_ref()
            .ok_or_else(|| anyhow!("telegram photo delivery requires media bytes"))?;
        let url = format!("https://api.telegram.org/bot{}/sendPhoto", self.bot_token);
        let form = multipart::Form::new()
            .text("chat_id", self.chat_id.clone())
            .text("caption", telegram_caption(message))
            .part(
                "photo",
                multipart::Part::bytes(media.bytes.clone())
                    .file_name(media.filename.clone())
                    .mime_str(&media.content_type)?,
            );

        let response = self.client.post(url).multipart(form).send()?;
        if !response.status().is_success() {
            return Err(anyhow!(
                "telegram photo delivery failed with status {}",
                response.status()
            ));
        }

        Ok(NotificationReceipt {
            channel: DeliveryChannel::Telegram,
            provider_message_id: None,
            delivered_at: Utc::now(),
        })
    }
}

#[derive(Serialize)]
struct TelegramTextRequest {
    chat_id: String,
    text: String,
}

impl NotificationSender for TelegramSender {
    fn send(&self, message: &NotificationMessage) -> Result<NotificationReceipt> {
        if message.media.is_some() { self.send_photo(message) } else { self.send_text(message) }
    }
}

pub struct TwilioSmsSender {
    account_sid: String,
    auth_token: String,
    from_number: String,
    to_number: String,
    client: Client,
}

impl TwilioSmsSender {
    pub fn new(
        account_sid: impl Into<String>,
        auth_token: impl Into<String>,
        from_number: impl Into<String>,
        to_number: impl Into<String>,
    ) -> Self {
        Self {
            account_sid: account_sid.into(),
            auth_token: auth_token.into(),
            from_number: from_number.into(),
            to_number: to_number.into(),
            client: Client::new(),
        }
    }
}

impl NotificationSender for TwilioSmsSender {
    fn send(&self, message: &NotificationMessage) -> Result<NotificationReceipt> {
        let url = format!(
            "https://api.twilio.com/2010-04-01/Accounts/{}/Messages.json",
            self.account_sid
        );
        let body = sms_body(message);
        let response = self
            .client
            .post(url)
            .basic_auth(&self.account_sid, Some(&self.auth_token))
            .form(&[
                ("To", self.to_number.as_str()),
                ("From", self.from_number.as_str()),
                ("Body", body.as_str()),
            ])
            .send()?;

        if !response.status().is_success() {
            return Err(anyhow!("twilio delivery failed with status {}", response.status()));
        }

        Ok(NotificationReceipt {
            channel: DeliveryChannel::Sms,
            provider_message_id: None,
            delivered_at: Utc::now(),
        })
    }
}

fn telegram_caption(message: &NotificationMessage) -> String {
    format!("{}\n\n{}", message.subject, message.body)
}

fn sms_body(message: &NotificationMessage) -> String {
    format!("{}\n\n{}", message.subject, message.body)
}
