use crate::config::AppConfig;
use anyhow::Result;
use tradebot_backtest::{BacktestConfig, BacktestReplay};
use tradebot_domain::{Bar, DeliveryChannel, ReplayExecutionMode, SimulationSettings};
use tradebot_engine::{HistoricalDataRequest, StaticPropRuleGuard};
use tradebot_strategy_sdk::{Strategy, StrategyManifest, StrategyRegistry};
use tradebot_tui::{ReplayStrategyConfig, manifest_for_replay_strategy_config};

pub(super) fn backtest_config(config: &AppConfig) -> BacktestConfig {
    BacktestConfig {
        risk_rules: config.prop_rule_settings(),
        channels: Vec::new(),
        roll_days_before_expiry: config.strategy.roll_days_before_expiry,
        simulation_settings: SimulationSettings::default(),
    }
}

pub(super) fn replay_backtest_config(
    config: &AppConfig,
    simulation_settings: SimulationSettings,
) -> BacktestConfig {
    let mut risk_rules = config.prop_rule_settings();
    risk_rules.max_contracts = simulation_settings.max_contracts.max(1);
    risk_rules.daily_loss_limit = simulation_settings.daily_loss_limit.max(0.0);
    risk_rules.flatten_deadline_utc = simulation_settings.flatten_deadline_utc;

    if simulation_settings.execution_mode == ReplayExecutionMode::VisualStrategyOnly {
        risk_rules.enforce_account_guards = false;
        risk_rules.enforce_flatten_deadline = false;
        risk_rules.require_delivery_channel = false;
    } else {
        risk_rules.enforce_account_guards = true;
        risk_rules.enforce_flatten_deadline = true;
        risk_rules.require_delivery_channel = simulation_settings.require_delivery_channel;
    }

    BacktestConfig {
        risk_rules,
        channels: configured_replay_channels(simulation_settings),
        roll_days_before_expiry: config.strategy.roll_days_before_expiry,
        simulation_settings,
    }
}

pub(super) fn with_simulation_settings(
    backtest_config: &BacktestConfig,
    simulation_settings: SimulationSettings,
) -> BacktestConfig {
    let mut configured = backtest_config.clone();
    configured.simulation_settings = simulation_settings;
    configured.risk_rules.max_contracts = simulation_settings.max_contracts.max(1);
    configured.risk_rules.daily_loss_limit = simulation_settings.daily_loss_limit.max(0.0);
    configured.risk_rules.flatten_deadline_utc = simulation_settings.flatten_deadline_utc;

    if simulation_settings.execution_mode == ReplayExecutionMode::VisualStrategyOnly {
        configured.risk_rules.enforce_account_guards = false;
        configured.risk_rules.enforce_flatten_deadline = false;
        configured.risk_rules.require_delivery_channel = false;
        configured.channels.clear();
    } else {
        configured.risk_rules.enforce_account_guards = true;
        configured.risk_rules.enforce_flatten_deadline = true;
        configured.risk_rules.require_delivery_channel =
            simulation_settings.require_delivery_channel;
        configured.channels = configured_replay_channels(simulation_settings);
    }

    configured
}

pub(super) fn build_manifest_replay(
    bars: Vec<Bar>,
    request: HistoricalDataRequest,
    backtest_config: BacktestConfig,
    strategy_config: ReplayStrategyConfig,
) -> Result<BacktestReplay<Box<dyn Strategy>, StaticPropRuleGuard>> {
    let guard = StaticPropRuleGuard::new(backtest_config.risk_rules);
    let manifest = manifest_for_replay_strategy_config(strategy_config)?;
    let strategy = StrategyRegistry::default().create(&manifest)?;

    Ok(BacktestReplay::new(strategy, bars, request, guard, backtest_config))
}

pub(super) fn serialize_strategy_manifest(strategy_manifest: &StrategyManifest) -> Result<String> {
    serde_json::to_string(strategy_manifest).map_err(Into::into)
}

pub(super) fn strategy_manifest_for_config(
    strategy_config: ReplayStrategyConfig,
) -> Result<StrategyManifest> {
    manifest_for_replay_strategy_config(strategy_config)
}

fn configured_replay_channels(simulation_settings: SimulationSettings) -> Vec<DeliveryChannel> {
    if simulation_settings.execution_mode == ReplayExecutionMode::FullExecutionConstraints
        && simulation_settings.require_delivery_channel
    {
        vec![DeliveryChannel::Telegram]
    } else {
        Vec::new()
    }
}
