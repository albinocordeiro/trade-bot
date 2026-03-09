use anyhow::{Context, Result, anyhow};
use chrono::NaiveTime;
use serde::Deserialize;
use std::{
    env, fs,
    path::{Path, PathBuf},
};
use tradebot_domain::{ContractRoot, PropRuleSettings};

#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub storage: StorageConfig,
    pub market_data: MarketDataConfig,
    pub databento: DatabentoConfig,
    pub strategy: StrategyConfig,
    pub risk: RiskConfig,
    #[serde(skip, default)]
    pub secrets: SecretConfig,
}

impl AppConfig {
    pub fn load(config_path: Option<&Path>, database_override: Option<PathBuf>) -> Result<Self> {
        let path = config_path.unwrap_or_else(|| Path::new("tradebot.toml"));
        let mut config = if path.exists() {
            toml::from_str::<AppConfig>(
                &fs::read_to_string(path)
                    .with_context(|| format!("failed to read config {}", path.display()))?,
            )
            .with_context(|| format!("failed to parse config {}", path.display()))?
        } else {
            Self::default()
        };

        if let Some(database_path) = database_override {
            config.storage.database_path = database_path;
        }
        config.secrets = SecretConfig::from_env();
        Ok(config)
    }

    pub fn prop_rule_settings(&self) -> PropRuleSettings {
        PropRuleSettings {
            max_contracts: self.risk.max_contracts,
            daily_loss_limit: self.risk.daily_loss_limit,
            flatten_deadline_utc: self.risk.flatten_deadline_utc,
            manual_ack_required: self.risk.manual_ack_required,
        }
    }
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            storage: StorageConfig::default(),
            market_data: MarketDataConfig::default(),
            databento: DatabentoConfig::default(),
            strategy: StrategyConfig::default(),
            risk: RiskConfig::default(),
            secrets: SecretConfig::default(),
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
pub struct StorageConfig {
    pub database_path: PathBuf,
}

impl Default for StorageConfig {
    fn default() -> Self {
        Self { database_path: PathBuf::from("tradebot.sqlite") }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
pub struct MarketDataConfig {
    pub preferred_source: String,
}

impl Default for MarketDataConfig {
    fn default() -> Self {
        Self { preferred_source: "databento_historical".to_string() }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
pub struct DatabentoConfig {
    pub dataset: String,
    pub mes_continuous_symbol: String,
    pub mnq_continuous_symbol: String,
}

impl DatabentoConfig {
    pub fn continuous_symbol(&self, root: ContractRoot) -> &str {
        match root {
            ContractRoot::Mes => &self.mes_continuous_symbol,
            ContractRoot::Mnq => &self.mnq_continuous_symbol,
        }
    }
}

impl Default for DatabentoConfig {
    fn default() -> Self {
        Self {
            dataset: "GLBX.MDP3".to_string(),
            mes_continuous_symbol: "MES.c.0".to_string(),
            mnq_continuous_symbol: "MNQ.c.0".to_string(),
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
pub struct StrategyConfig {
    pub roll_days_before_expiry: u64,
    pub short_window: usize,
    pub long_window: usize,
}

impl Default for StrategyConfig {
    fn default() -> Self {
        Self { roll_days_before_expiry: 8, short_window: 2, long_window: 3 }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
pub struct RiskConfig {
    pub max_contracts: i32,
    pub daily_loss_limit: f64,
    #[serde(deserialize_with = "deserialize_naive_time")]
    pub flatten_deadline_utc: NaiveTime,
    pub manual_ack_required: bool,
}

impl Default for RiskConfig {
    fn default() -> Self {
        Self {
            max_contracts: 1,
            daily_loss_limit: 500.0,
            flatten_deadline_utc: NaiveTime::from_hms_opt(20, 0, 0).expect("valid default time"),
            manual_ack_required: true,
        }
    }
}

#[derive(Clone, Debug, Default)]
#[allow(dead_code)]
pub struct SecretConfig {
    pub databento_api_key: Option<String>,
    pub telegram_bot_token: Option<String>,
    pub telegram_chat_id: Option<String>,
    pub twilio_account_sid: Option<String>,
    pub twilio_auth_token: Option<String>,
    pub twilio_from_number: Option<String>,
    pub twilio_to_number: Option<String>,
}

impl SecretConfig {
    pub fn from_env() -> Self {
        Self::from_lookup(|key| env::var(key).ok())
    }

    fn from_lookup<F>(mut lookup: F) -> Self
    where
        F: FnMut(&str) -> Option<String>,
    {
        Self {
            databento_api_key: lookup("DATABENTO_API_KEY"),
            telegram_bot_token: lookup("TELEGRAM_BOT_TOKEN"),
            telegram_chat_id: lookup("TELEGRAM_CHAT_ID"),
            twilio_account_sid: lookup("TWILIO_ACCOUNT_SID"),
            twilio_auth_token: lookup("TWILIO_AUTH_TOKEN"),
            twilio_from_number: lookup("TWILIO_FROM_NUMBER"),
            twilio_to_number: lookup("TWILIO_TO_NUMBER"),
        }
    }

    pub fn databento_api_key(&self) -> Result<&str> {
        self.databento_api_key.as_deref().ok_or_else(|| {
            anyhow!("DATABENTO_API_KEY is not set. Export it before running import-databento.")
        })
    }
}

fn deserialize_naive_time<'de, D>(deserializer: D) -> std::result::Result<NaiveTime, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = String::deserialize(deserializer)?;
    NaiveTime::parse_from_str(&value, "%H:%M:%S").map_err(serde::de::Error::custom)
}

#[cfg(test)]
mod tests {
    use super::{AppConfig, SecretConfig};
    use std::collections::HashMap;

    #[test]
    fn parses_toml_overrides() {
        let config = toml::from_str::<AppConfig>(
            r#"
            [storage]
            database_path = "/tmp/custom.sqlite"

            [market_data]
            preferred_source = "databento_csv"

            [databento]
            dataset = "GLBX.MDP3"
            mes_continuous_symbol = "MES.c.0"
            mnq_continuous_symbol = "MNQ.c.0"

            [strategy]
            roll_days_before_expiry = 6
            short_window = 3
            long_window = 8

            [risk]
            max_contracts = 2
            daily_loss_limit = 750.0
            flatten_deadline_utc = "19:45:00"
            manual_ack_required = false
            "#,
        )
        .unwrap();

        assert_eq!(config.storage.database_path.to_string_lossy(), "/tmp/custom.sqlite");
        assert_eq!(config.market_data.preferred_source, "databento_csv");
        assert_eq!(config.strategy.long_window, 8);
        assert_eq!(config.risk.max_contracts, 2);
    }

    #[test]
    fn collects_secrets_from_lookup() {
        let values = HashMap::from([
            ("DATABENTO_API_KEY", "db-key".to_string()),
            ("TELEGRAM_BOT_TOKEN", "bot-token".to_string()),
        ]);
        let secrets = SecretConfig::from_lookup(|key| values.get(key).cloned());

        assert_eq!(secrets.databento_api_key.as_deref(), Some("db-key"));
        assert_eq!(secrets.telegram_bot_token.as_deref(), Some("bot-token"));
        assert!(secrets.telegram_chat_id.is_none());
    }
}
