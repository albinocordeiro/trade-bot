use anyhow::{Context, Result, anyhow};
use chrono::NaiveTime;
use serde::Deserialize;
use std::{
    env, fs,
    path::{Path, PathBuf},
};
use tradebot_domain::{
    ContractRoot, PaperTradingProvider, PropRuleSettings, ReplayExecutionMode, SimulationSettings,
    TradingEnvironment,
};
use tradebot_strategy_sdk::{
    CURRENT_STRATEGY_MANIFEST_VERSION, FAIR_VALUE_GAP_STRATEGY_KIND, FairValueGapConfig,
    FairValueGapEntryModel, MOVING_AVERAGE_CROSSOVER_STRATEGY_KIND, MovingAverageCrossoverConfig,
    OPENING_BOX_REJECTION_STRATEGY_KIND, OpeningBoxRejectionConfig, StrategyManifest,
    TradeManagementConfig,
};

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub storage: StorageConfig,
    pub market_data: MarketDataConfig,
    pub databento: DatabentoConfig,
    pub ibkr: IbkrConfig,
    pub paper_trading: PaperTradingConfig,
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
            enforce_account_guards: true,
            enforce_flatten_deadline: true,
            require_delivery_channel: true,
        }
    }

    pub fn replay_simulation_settings(&self) -> SimulationSettings {
        SimulationSettings {
            execution_mode: ReplayExecutionMode::VisualStrategyOnly,
            max_contracts: self.risk.max_contracts,
            daily_loss_limit: self.risk.daily_loss_limit,
            flatten_deadline_utc: self.risk.flatten_deadline_utc,
            require_delivery_channel: true,
            ..SimulationSettings::default()
        }
    }

    pub fn strategy_manifest(&self) -> StrategyManifest {
        self.strategy.manifest.clone()
    }

    pub fn default_paper_trading_provider(&self) -> PaperTradingProvider {
        self.paper_trading.default_provider
    }

    pub fn default_paper_trading_environment(&self) -> TradingEnvironment {
        self.paper_trading.default_environment
    }

    pub fn paper_trading_market_data_source(&self) -> &str {
        self.paper_trading
            .market_data_source
            .as_deref()
            .unwrap_or(&self.market_data.preferred_source)
    }

    pub fn ibkr_config(&self) -> &IbkrConfig {
        &self.ibkr
    }

    #[cfg(test)]
    pub fn fair_value_gap_config(&self) -> Result<FairValueGapConfig> {
        if self.strategy.manifest.kind != FAIR_VALUE_GAP_STRATEGY_KIND {
            return Err(anyhow!(
                "the current TUI and optimization flows require a '{}' strategy manifest, found '{}'",
                FAIR_VALUE_GAP_STRATEGY_KIND,
                self.strategy.manifest.kind
            ));
        }

        self.strategy.manifest.params_as()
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
pub struct IbkrConfig {
    pub gateway_base_url: String,
    pub account_id: Option<String>,
    pub operator_id: String,
    pub accept_invalid_tls: bool,
    pub request_timeout_seconds: u64,
    pub compete_brokerage_session: bool,
    pub gateway_command: Option<String>,
    pub gateway_args: Vec<String>,
    pub gateway_working_directory: Option<PathBuf>,
    pub gateway_start_timeout_seconds: u64,
    pub open_login_browser: bool,
}

impl Default for IbkrConfig {
    fn default() -> Self {
        Self {
            gateway_base_url: "https://localhost:5152/v1/api".to_string(),
            account_id: None,
            operator_id: "tradebot".to_string(),
            accept_invalid_tls: true,
            request_timeout_seconds: 10,
            compete_brokerage_session: false,
            gateway_command: None,
            gateway_args: Vec::new(),
            gateway_working_directory: None,
            gateway_start_timeout_seconds: 15,
            open_login_browser: false,
        }
    }
}

impl IbkrConfig {
    pub fn gateway_origin(&self) -> Result<String> {
        gateway_origin_from_base_url(&self.gateway_base_url)
    }

    pub fn login_url(&self) -> Result<String> {
        self.gateway_origin()
    }

    pub fn gateway_start_timeout_seconds(&self) -> u64 {
        self.gateway_start_timeout_seconds.max(1)
    }

    pub fn should_open_login_browser(&self, cli_override: bool) -> bool {
        cli_override || self.open_login_browser
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
pub struct PaperTradingConfig {
    pub default_provider: PaperTradingProvider,
    pub default_environment: TradingEnvironment,
    pub market_data_source: Option<String>,
}

impl Default for PaperTradingConfig {
    fn default() -> Self {
        Self {
            default_provider: PaperTradingProvider::Unspecified,
            default_environment: TradingEnvironment::Paper,
            market_data_source: None,
        }
    }
}

fn gateway_origin_from_base_url(base_url: &str) -> Result<String> {
    let trimmed = base_url.trim().trim_end_matches('/');
    let Some(scheme_separator) = trimmed.find("://") else {
        return Err(anyhow!(
            "IBKR gateway_base_url '{}' must include a URL scheme such as https://",
            base_url
        ));
    };

    let path_start = trimmed[scheme_separator + 3..]
        .find('/')
        .map(|relative_index| scheme_separator + 3 + relative_index)
        .unwrap_or(trimmed.len());
    let origin = &trimmed[..path_start];
    if origin.is_empty() || origin.ends_with("://") {
        return Err(anyhow!("IBKR gateway_base_url '{}' does not contain a valid host", base_url));
    }

    Ok(origin.to_string())
}

#[derive(Clone, Debug)]
pub struct StrategyConfig {
    pub roll_days_before_expiry: u64,
    pub manifest: StrategyManifest,
}

impl Default for StrategyConfig {
    fn default() -> Self {
        Self { roll_days_before_expiry: 8, manifest: StrategyManifest::default() }
    }
}

impl<'de> Deserialize<'de> for StrategyConfig {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = RawStrategyConfig::deserialize(deserializer)?;
        Ok(Self {
            roll_days_before_expiry: raw.roll_days_before_expiry,
            manifest: raw.into_manifest().map_err(serde::de::Error::custom)?,
        })
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
struct RawStrategyConfig {
    roll_days_before_expiry: u64,
    kind: Option<String>,
    version: Option<u32>,
    params: Option<serde_json::Value>,
    short_window: Option<usize>,
    long_window: Option<usize>,
    stop_loss_points: Option<f64>,
    reward_multiple: Option<f64>,
    take_profit_points: Option<f64>,
    entry_model: Option<FairValueGapEntryModel>,
    min_gap_points: Option<f64>,
    min_displacement_points: Option<f64>,
    max_gap_age_bars: Option<usize>,
    entry_level_ratio: Option<f64>,
    setup_timeframe_minutes: Option<usize>,
    confirmation_timeframe_minutes: Option<usize>,
    #[serde(default, deserialize_with = "deserialize_optional_naive_time")]
    entry_window_start_et: Option<NaiveTime>,
    #[serde(default, deserialize_with = "deserialize_optional_naive_time")]
    entry_window_end_et: Option<NaiveTime>,
}

impl Default for RawStrategyConfig {
    fn default() -> Self {
        Self {
            roll_days_before_expiry: 8,
            kind: None,
            version: None,
            params: None,
            short_window: None,
            long_window: None,
            stop_loss_points: None,
            reward_multiple: None,
            take_profit_points: None,
            entry_model: None,
            min_gap_points: None,
            min_displacement_points: None,
            max_gap_age_bars: None,
            entry_level_ratio: None,
            setup_timeframe_minutes: None,
            confirmation_timeframe_minutes: None,
            entry_window_start_et: None,
            entry_window_end_et: None,
        }
    }
}

impl RawStrategyConfig {
    fn into_manifest(self) -> Result<StrategyManifest> {
        if self.kind.is_some() || self.version.is_some() || self.params.is_some() {
            return self.into_explicit_manifest();
        }

        // Preserve the old moving-average config shape so existing crossover configs keep
        // selecting the intended strategy after the manifest boundary is introduced.
        if self.short_window.is_some() || self.long_window.is_some() {
            let default_config = MovingAverageCrossoverConfig::default();
            return StrategyManifest::moving_average_crossover(MovingAverageCrossoverConfig {
                short_window: self.short_window.unwrap_or(default_config.short_window),
                long_window: self.long_window.unwrap_or(default_config.long_window),
                trade_management: legacy_trade_management(
                    self.stop_loss_points,
                    self.reward_multiple,
                    self.take_profit_points,
                    default_config.trade_management,
                ),
            });
        }

        // Fall back to the legacy flat fair-value-gap fields so existing operator configs
        // continue to load while the app migrates to manifest-backed strategy selection.
        self.legacy_fair_value_gap_manifest(CURRENT_STRATEGY_MANIFEST_VERSION)
    }

    fn into_explicit_manifest(self) -> Result<StrategyManifest> {
        let RawStrategyConfig {
            roll_days_before_expiry: _,
            kind,
            version,
            params,
            short_window,
            long_window,
            stop_loss_points,
            reward_multiple,
            take_profit_points,
            entry_model,
            min_gap_points,
            min_displacement_points,
            max_gap_age_bars,
            entry_level_ratio,
            setup_timeframe_minutes,
            confirmation_timeframe_minutes,
            entry_window_start_et,
            entry_window_end_et,
        } = self;
        let legacy_config = RawStrategyConfig {
            roll_days_before_expiry: 0,
            kind: None,
            version: None,
            params: None,
            short_window,
            long_window,
            stop_loss_points,
            reward_multiple,
            take_profit_points,
            entry_model,
            min_gap_points,
            min_displacement_points,
            max_gap_age_bars,
            entry_level_ratio,
            setup_timeframe_minutes,
            confirmation_timeframe_minutes,
            entry_window_start_et,
            entry_window_end_et,
        };

        let Some(kind) = kind else {
            return Err(anyhow!(
                "strategy manifest metadata requires a kind when explicit params are provided"
            ));
        };
        let version = version.unwrap_or(CURRENT_STRATEGY_MANIFEST_VERSION);

        if let Some(params) = params {
            if legacy_config.has_any_legacy_fields() {
                return Err(anyhow!(
                    "strategy manifest '{}' cannot mix explicit params with legacy flat fields",
                    kind
                ));
            }

            return Ok(StrategyManifest { kind, version, params });
        }

        match kind.as_str() {
            FAIR_VALUE_GAP_STRATEGY_KIND => legacy_config.legacy_fair_value_gap_manifest(version),
            MOVING_AVERAGE_CROSSOVER_STRATEGY_KIND => {
                legacy_config.legacy_moving_average_crossover_manifest(version)
            }
            OPENING_BOX_REJECTION_STRATEGY_KIND => {
                StrategyManifest::new(kind, version, OpeningBoxRejectionConfig::default())
            }
            other => {
                Err(anyhow!("strategy manifest kind '{}' requires an explicit params block", other))
            }
        }
    }

    fn legacy_fair_value_gap_manifest(self, version: u32) -> Result<StrategyManifest> {
        if self.has_legacy_moving_average_fields() {
            return Err(anyhow!(
                "strategy kind '{}' cannot be inferred from moving-average fields",
                FAIR_VALUE_GAP_STRATEGY_KIND
            ));
        }

        StrategyManifest::new(
            FAIR_VALUE_GAP_STRATEGY_KIND,
            version,
            self.legacy_fair_value_gap_config(),
        )
    }

    fn legacy_moving_average_crossover_manifest(self, version: u32) -> Result<StrategyManifest> {
        if self.has_legacy_fair_value_gap_fields() {
            return Err(anyhow!(
                "strategy kind '{}' cannot be inferred from fair-value-gap fields",
                MOVING_AVERAGE_CROSSOVER_STRATEGY_KIND
            ));
        }

        StrategyManifest::new(
            MOVING_AVERAGE_CROSSOVER_STRATEGY_KIND,
            version,
            self.legacy_moving_average_crossover_config(),
        )
    }

    fn legacy_fair_value_gap_config(&self) -> FairValueGapConfig {
        let default_config = FairValueGapConfig::default();
        FairValueGapConfig {
            entry_model: self.entry_model.unwrap_or(default_config.entry_model),
            min_gap_points: self.min_gap_points.unwrap_or(default_config.min_gap_points),
            min_displacement_points: self
                .min_displacement_points
                .unwrap_or(default_config.min_displacement_points),
            max_gap_age_bars: self.max_gap_age_bars.unwrap_or(default_config.max_gap_age_bars),
            entry_level_ratio: self.entry_level_ratio.unwrap_or(default_config.entry_level_ratio),
            setup_timeframe_minutes: self
                .setup_timeframe_minutes
                .unwrap_or(default_config.setup_timeframe_minutes),
            confirmation_timeframe_minutes: self
                .confirmation_timeframe_minutes
                .unwrap_or(default_config.confirmation_timeframe_minutes),
            entry_window_start_et: self
                .entry_window_start_et
                .unwrap_or(default_config.entry_window_start_et),
            entry_window_end_et: self
                .entry_window_end_et
                .unwrap_or(default_config.entry_window_end_et),
            trade_management: legacy_trade_management(
                self.stop_loss_points,
                self.reward_multiple,
                self.take_profit_points,
                default_config.trade_management,
            ),
        }
    }

    fn legacy_moving_average_crossover_config(&self) -> MovingAverageCrossoverConfig {
        let default_config = MovingAverageCrossoverConfig::default();
        MovingAverageCrossoverConfig {
            short_window: self.short_window.unwrap_or(default_config.short_window),
            long_window: self.long_window.unwrap_or(default_config.long_window),
            trade_management: legacy_trade_management(
                self.stop_loss_points,
                self.reward_multiple,
                self.take_profit_points,
                default_config.trade_management,
            ),
        }
    }

    fn has_any_legacy_fields(&self) -> bool {
        self.has_legacy_moving_average_fields()
            || self.has_legacy_fair_value_gap_fields()
            || self.has_legacy_trade_management_fields()
    }

    fn has_legacy_trade_management_fields(&self) -> bool {
        self.stop_loss_points.is_some()
            || self.reward_multiple.is_some()
            || self.take_profit_points.is_some()
    }

    fn has_legacy_moving_average_fields(&self) -> bool {
        self.short_window.is_some() || self.long_window.is_some()
    }

    fn has_legacy_fair_value_gap_fields(&self) -> bool {
        self.entry_model.is_some()
            || self.min_gap_points.is_some()
            || self.min_displacement_points.is_some()
            || self.max_gap_age_bars.is_some()
            || self.entry_level_ratio.is_some()
            || self.setup_timeframe_minutes.is_some()
            || self.confirmation_timeframe_minutes.is_some()
            || self.entry_window_start_et.is_some()
            || self.entry_window_end_et.is_some()
    }
}

fn legacy_trade_management(
    stop_loss_points: Option<f64>,
    reward_multiple: Option<f64>,
    take_profit_points: Option<f64>,
    defaults: TradeManagementConfig,
) -> TradeManagementConfig {
    let stop_loss_points = stop_loss_points.unwrap_or(defaults.stop_loss_points).max(0.0);
    let reward_multiple = match (reward_multiple, take_profit_points) {
        (Some(reward_multiple), _) => reward_multiple.max(0.0),
        (None, Some(take_profit_points)) if stop_loss_points > f64::EPSILON => {
            (take_profit_points.max(0.0) / stop_loss_points).max(0.0)
        }
        _ => defaults.reward_multiple,
    };

    TradeManagementConfig { stop_loss_points, reward_multiple }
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

fn deserialize_optional_naive_time<'de, D>(
    deserializer: D,
) -> std::result::Result<Option<NaiveTime>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Option::<String>::deserialize(deserializer)?;
    value
        .map(|time| NaiveTime::parse_from_str(&time, "%H:%M:%S"))
        .transpose()
        .map_err(serde::de::Error::custom)
}

#[cfg(test)]
mod tests {
    use super::{AppConfig, SecretConfig};
    use chrono::NaiveTime;
    use std::collections::HashMap;
    use tradebot_domain::{PaperTradingProvider, TradingEnvironment};
    use tradebot_strategy_sdk::{
        FAIR_VALUE_GAP_STRATEGY_KIND, FairValueGapConfig, FairValueGapEntryModel,
        MOVING_AVERAGE_CROSSOVER_STRATEGY_KIND, MovingAverageCrossoverConfig,
        TradeManagementConfig,
    };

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

            [ibkr]
            gateway_base_url = "https://localhost:5001/v1/api"
            account_id = "DU1111111"
            operator_id = "desk-ops"
            accept_invalid_tls = false
            request_timeout_seconds = 25
            compete_brokerage_session = true
            gateway_command = "/Applications/IBKR Gateway/bin/run.sh"
            gateway_args = ["root/conf.yaml"]
            gateway_working_directory = "/Applications/IBKR Gateway"
            gateway_start_timeout_seconds = 30
            open_login_browser = true

            [paper_trading]
            default_provider = "topstepx"
            default_environment = "live"
            market_data_source = "databento_live"

            [strategy]
            roll_days_before_expiry = 6
            entry_model = "inverse_retest"
            min_gap_points = 1.5
            min_displacement_points = 3.5
            max_gap_age_bars = 10
            entry_level_ratio = 0.25
            setup_timeframe_minutes = 5
            confirmation_timeframe_minutes = 1
            entry_window_start_et = "09:30:00"
            entry_window_end_et = "11:00:00"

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
        assert_eq!(config.ibkr.gateway_base_url, "https://localhost:5001/v1/api");
        assert_eq!(config.ibkr.account_id.as_deref(), Some("DU1111111"));
        assert_eq!(config.ibkr.operator_id, "desk-ops");
        assert!(!config.ibkr.accept_invalid_tls);
        assert_eq!(config.ibkr.request_timeout_seconds, 25);
        assert!(config.ibkr.compete_brokerage_session);
        assert_eq!(
            config.ibkr.gateway_command.as_deref(),
            Some("/Applications/IBKR Gateway/bin/run.sh")
        );
        assert_eq!(config.ibkr.gateway_args, vec!["root/conf.yaml".to_string()]);
        assert_eq!(
            config.ibkr.gateway_working_directory.as_deref(),
            Some(std::path::Path::new("/Applications/IBKR Gateway"))
        );
        assert_eq!(config.ibkr.gateway_start_timeout_seconds(), 30);
        assert!(config.ibkr.open_login_browser);
        assert_eq!(config.default_paper_trading_provider(), PaperTradingProvider::TopstepX);
        assert_eq!(config.default_paper_trading_environment(), TradingEnvironment::Live);
        assert_eq!(config.paper_trading_market_data_source(), "databento_live");
        let strategy_config = config.fair_value_gap_config().unwrap();

        assert_eq!(config.strategy.manifest.kind, FAIR_VALUE_GAP_STRATEGY_KIND);
        assert_eq!(strategy_config.entry_model, FairValueGapEntryModel::InverseRetest);
        assert_eq!(strategy_config.min_gap_points, 1.5);
        assert_eq!(strategy_config.max_gap_age_bars, 10);
        assert_eq!(strategy_config.setup_timeframe_minutes, 5);
        assert_eq!(strategy_config.confirmation_timeframe_minutes, 1);
        assert_eq!(
            strategy_config.entry_window_start_et,
            NaiveTime::from_hms_opt(9, 30, 0).unwrap()
        );
        assert_eq!(strategy_config.entry_window_end_et, NaiveTime::from_hms_opt(11, 0, 0).unwrap());
        assert_eq!(config.risk.max_contracts, 2);
    }

    #[test]
    fn parses_primary_secondary_inverse_continuation_entry_model() {
        let config = toml::from_str::<AppConfig>(
            r#"
            [strategy]
            entry_model = "primary_respect_secondary_inverse_continuation"
            "#,
        )
        .unwrap();

        assert_eq!(
            config.fair_value_gap_config().unwrap().entry_model,
            FairValueGapEntryModel::PrimaryRespectSecondaryInverseContinuation
        );
    }

    #[test]
    fn parses_ibkr_and_evaluation_paper_trading_defaults() {
        let config = toml::from_str::<AppConfig>(
            r#"
            [ibkr]
            account_id = "DU7654321"

            [paper_trading]
            default_provider = "ibkr"
            default_environment = "evaluation"
            "#,
        )
        .unwrap();

        assert_eq!(config.ibkr.account_id.as_deref(), Some("DU7654321"));
        assert_eq!(config.default_paper_trading_provider(), PaperTradingProvider::Ibkr);
        assert_eq!(config.default_paper_trading_environment(), TradingEnvironment::Evaluation);
    }

    #[test]
    fn derives_ibkr_gateway_origin_and_login_url_from_base_url() {
        let config = toml::from_str::<AppConfig>(
            r#"
            [ibkr]
            gateway_base_url = "https://localhost:5001/v1/api/"
            "#,
        )
        .unwrap();

        assert_eq!(config.ibkr.gateway_origin().unwrap(), "https://localhost:5001");
        assert_eq!(config.ibkr.login_url().unwrap(), "https://localhost:5001");
    }

    #[test]
    fn parses_manifest_strategy_config() {
        let config = toml::from_str::<AppConfig>(
            r#"
            [strategy]
            roll_days_before_expiry = 5
            kind = "fair_value_gap"
            version = 1

            [strategy.params]
            entry_model = "standard_retest"
            min_gap_points = 2.5
            min_displacement_points = 5.0
            max_gap_age_bars = 8
            entry_level_ratio = 0.4
            setup_timeframe_minutes = 5
            confirmation_timeframe_minutes = 1
            entry_window_start_et = "09:45:00"
            entry_window_end_et = "10:45:00"
            "#,
        )
        .unwrap();

        assert_eq!(config.strategy.roll_days_before_expiry, 5);
        assert_eq!(config.strategy.manifest.kind, FAIR_VALUE_GAP_STRATEGY_KIND);
        assert_eq!(
            config.fair_value_gap_config().unwrap(),
            FairValueGapConfig {
                min_gap_points: 2.5,
                min_displacement_points: 5.0,
                max_gap_age_bars: 8,
                entry_level_ratio: 0.4,
                setup_timeframe_minutes: 5,
                confirmation_timeframe_minutes: 1,
                entry_window_start_et: NaiveTime::from_hms_opt(9, 45, 0).unwrap(),
                entry_window_end_et: NaiveTime::from_hms_opt(10, 45, 0).unwrap(),
                ..FairValueGapConfig::default()
            }
        );
    }

    #[test]
    fn parses_legacy_moving_average_strategy_config() {
        let config = toml::from_str::<AppConfig>(
            r#"
            [strategy]
            roll_days_before_expiry = 8
            short_window = 9
            long_window = 21
            "#,
        )
        .unwrap();

        assert_eq!(config.strategy.manifest.kind, MOVING_AVERAGE_CROSSOVER_STRATEGY_KIND);
        assert_eq!(
            config.strategy.manifest.params_as::<MovingAverageCrossoverConfig>().unwrap(),
            MovingAverageCrossoverConfig {
                short_window: 9,
                long_window: 21,
                ..MovingAverageCrossoverConfig::default()
            }
        );
    }

    #[test]
    fn parses_explicit_manifest_with_legacy_fair_value_gap_fields() {
        let config = toml::from_str::<AppConfig>(
            r#"
            [strategy]
            roll_days_before_expiry = 6
            kind = "fair_value_gap"
            version = 1
            entry_model = "inverse_retest"
            min_gap_points = 1.75
            min_displacement_points = 3.25
            max_gap_age_bars = 9
            entry_level_ratio = 0.25
            setup_timeframe_minutes = 10
            confirmation_timeframe_minutes = 5
            entry_window_start_et = "09:35:00"
            entry_window_end_et = "10:50:00"
            stop_loss_points = 11.0
            reward_multiple = 1.9
            "#,
        )
        .unwrap();

        assert_eq!(config.strategy.roll_days_before_expiry, 6);
        assert_eq!(config.strategy.manifest.kind, FAIR_VALUE_GAP_STRATEGY_KIND);
        let strategy = config.fair_value_gap_config().unwrap();
        assert_eq!(strategy.entry_model, FairValueGapEntryModel::InverseRetest);
        assert_eq!(strategy.min_gap_points, 1.75);
        assert_eq!(strategy.min_displacement_points, 3.25);
        assert_eq!(strategy.max_gap_age_bars, 9);
        assert_eq!(strategy.entry_level_ratio, 0.25);
        assert_eq!(strategy.setup_timeframe_minutes, 10);
        assert_eq!(strategy.confirmation_timeframe_minutes, 5);
        assert_eq!(strategy.entry_window_start_et, NaiveTime::from_hms_opt(9, 35, 0).unwrap());
        assert_eq!(strategy.entry_window_end_et, NaiveTime::from_hms_opt(10, 50, 0).unwrap());
        assert_eq!(strategy.trade_management.stop_loss_points, 11.0);
        assert_eq!(strategy.trade_management.reward_multiple, 1.9);
    }

    #[test]
    fn parses_explicit_manifest_with_legacy_moving_average_fields() {
        let config = toml::from_str::<AppConfig>(
            r#"
            [strategy]
            kind = "moving_average_crossover"
            version = 1
            short_window = 9
            long_window = 21
            stop_loss_points = 11.0
            reward_multiple = 1.9
            "#,
        )
        .unwrap();

        assert_eq!(config.strategy.manifest.kind, MOVING_AVERAGE_CROSSOVER_STRATEGY_KIND);
        let strategy =
            config.strategy.manifest.params_as::<MovingAverageCrossoverConfig>().unwrap();
        assert_eq!(
            strategy,
            MovingAverageCrossoverConfig {
                short_window: 9,
                long_window: 21,
                trade_management: TradeManagementConfig {
                    stop_loss_points: 11.0,
                    reward_multiple: 1.9,
                },
            }
        );
    }

    #[test]
    fn rejects_mixed_explicit_manifest_and_legacy_fields() {
        let error = toml::from_str::<AppConfig>(
            r#"
            [strategy]
            kind = "fair_value_gap"
            version = 1
            min_gap_points = 2.0

            [strategy.params]
            entry_model = "standard_retest"
            "#,
        )
        .expect_err("mixed manifest config should be rejected");

        assert!(error.to_string().contains("cannot mix explicit params"));
    }

    #[test]
    fn defaults_explicit_moving_average_manifest_without_legacy_fields() {
        let config = toml::from_str::<AppConfig>(
            r#"
            [strategy]
            kind = "moving_average_crossover"
            version = 1
            "#,
        )
        .unwrap();

        assert_eq!(config.strategy.manifest.kind, MOVING_AVERAGE_CROSSOVER_STRATEGY_KIND);
        assert_eq!(
            config.strategy.manifest.params_as::<MovingAverageCrossoverConfig>().unwrap(),
            MovingAverageCrossoverConfig::default()
        );
    }

    #[test]
    fn legacy_take_profit_points_are_converted_to_reward_multiple() {
        let config = toml::from_str::<AppConfig>(
            r#"
            [strategy]
            stop_loss_points = 10.0
            take_profit_points = 25.0
            "#,
        )
        .unwrap();

        let strategy = config.fair_value_gap_config().unwrap();
        assert_eq!(strategy.trade_management.stop_loss_points, 10.0);
        assert_eq!(strategy.trade_management.reward_multiple, 2.5);
        assert_eq!(strategy.trade_management.take_profit_points(), 25.0);
    }

    #[test]
    fn explicit_reward_multiple_is_preferred_over_legacy_take_profit_points() {
        let config = toml::from_str::<AppConfig>(
            r#"
            [strategy]
            stop_loss_points = 10.0
            reward_multiple = 1.8
            take_profit_points = 25.0
            "#,
        )
        .unwrap();

        let strategy = config.fair_value_gap_config().unwrap();
        assert_eq!(strategy.trade_management.stop_loss_points, 10.0);
        assert_eq!(strategy.trade_management.reward_multiple, 1.8);
        assert_eq!(strategy.trade_management.take_profit_points(), 18.0);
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
