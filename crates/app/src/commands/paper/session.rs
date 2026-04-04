use crate::config::AppConfig;
use crate::provider_runtime::{load_provider_account_snapshot, validate_provider_environment};
use anyhow::{Context, Result, bail};
use tradebot_domain::{
    ContractRoot, PaperTradingEventLevel, PaperTradingSessionStatus, SimulationSettings, Timeframe,
    TradingEnvironment, TradingProvider,
};
use tradebot_execution::{TradingAccountSnapshot, trading_provider_descriptor};
use tradebot_storage::{
    PaperTradingSessionRecord, SqliteRepository, StoredOptimizedStrategyResult,
    StoredPaperTradingSession,
};
use tradebot_strategy_sdk::StrategyManifest;

use super::display::format_account_snapshot_event;

pub(super) fn create_paper_trading_session_from_signature(
    repository: &SqliteRepository,
    config: &AppConfig,
    strategy_signature: &str,
    provider: TradingProvider,
    environment: TradingEnvironment,
    creation_source: &str,
) -> Result<StoredPaperTradingSession> {
    let Some(entry) = repository.load_optimized_strategy_result_by_signature(strategy_signature)?
    else {
        bail!("no optimized strategy found for signature '{strategy_signature}'");
    };

    create_paper_trading_session_from_optimized_strategy(
        repository,
        config,
        &entry,
        provider,
        environment,
        creation_source,
    )
}

pub(super) fn create_paper_trading_session_from_optimized_strategy(
    repository: &SqliteRepository,
    config: &AppConfig,
    entry: &StoredOptimizedStrategyResult,
    provider: TradingProvider,
    environment: TradingEnvironment,
    creation_source: &str,
) -> Result<StoredPaperTradingSession> {
    validate_provider_environment(provider, environment)?;

    let status = if provider == TradingProvider::Unspecified {
        PaperTradingSessionStatus::PendingConfiguration
    } else {
        PaperTradingSessionStatus::Configured
    };
    let session = repository.create_paper_trading_session(&PaperTradingSessionRecord {
        status,
        provider,
        environment,
        market_data_source: config.paper_trading_market_data_source().to_string(),
        strategy_name: entry.strategy_name.clone(),
        strategy_signature: entry.strategy_signature.clone(),
        strategy_config_json: entry.strategy_config_json.clone(),
        simulation_settings_json: entry.simulation_settings_json.clone(),
        optimization_mode: entry.optimization_mode.clone(),
        optimization_objective: entry.optimization_objective.clone(),
        root: entry.root.clone(),
        timeframe: entry.timeframe.clone(),
        selected_recorded_at: entry.recorded_at.clone(),
        selected_test_start_at: entry.test_start_at.clone(),
        selected_test_end_at: entry.test_end_at.clone(),
    })?;

    let event_message = if status == PaperTradingSessionStatus::PendingConfiguration {
        format!(
            "Paper session created from {creation_source}; choose a broker provider before starting live execution."
        )
    } else {
        let descriptor = trading_provider_descriptor(provider);
        format!(
            "Paper session created from {creation_source} with {} in the {} environment.",
            descriptor.display_name,
            environment.as_str()
        )
    };
    repository.record_paper_trading_session_event(
        session.id,
        PaperTradingEventLevel::Info,
        &event_message,
    )?;

    Ok(session)
}

pub(super) fn start_paper_trading_session(
    repository: &SqliteRepository,
    config: &AppConfig,
    session_id: i64,
) -> Result<StoredPaperTradingSession> {
    let Some(session) = repository.load_paper_trading_session(session_id)? else {
        bail!("paper session {session_id} was not found");
    };

    let start_result = match load_provider_account_snapshot(config, &session) {
        Ok(Some(snapshot)) => {
            let updated = repository.update_paper_trading_session_status(
                session_id,
                PaperTradingSessionStatus::Running,
                None,
            )?;
            let Some(updated) = updated else {
                bail!("paper session {session_id} disappeared during start");
            };
            repository.record_paper_trading_session_event(
                session_id,
                PaperTradingEventLevel::Info,
                &format_account_snapshot_event(&snapshot),
            )?;
            Ok(updated)
        }
        Ok(None) => bail!(
            "provider '{}' is not startable yet; implement its adapter before starting sessions",
            session.provider
        ),
        Err(error) => {
            let message = error.to_string();
            repository.update_paper_trading_session_status(
                session_id,
                PaperTradingSessionStatus::Failed,
                Some(&message),
            )?;
            repository.record_paper_trading_session_event(
                session_id,
                PaperTradingEventLevel::Error,
                &format!("Session start failed: {message}"),
            )?;
            Err(error)
        }
    }?;

    Ok(start_result)
}

pub(super) fn load_required_paper_session(
    repository: &SqliteRepository,
    session_id: i64,
) -> Result<StoredPaperTradingSession> {
    repository
        .load_paper_trading_session(session_id)?
        .ok_or_else(|| anyhow::anyhow!("paper session {session_id} was not found"))
}

pub(super) fn load_session_strategy_manifest(
    session: &StoredPaperTradingSession,
) -> Result<StrategyManifest> {
    serde_json::from_str::<StrategyManifest>(&session.strategy_config_json)
        .with_context(|| format!("paper session {} has invalid strategy manifest JSON", session.id))
}

pub(super) fn parse_paper_session_root(
    session: &StoredPaperTradingSession,
) -> Result<ContractRoot> {
    match session.root.trim().to_ascii_uppercase().as_str() {
        "MES" => Ok(ContractRoot::Mes),
        "MNQ" => Ok(ContractRoot::Mnq),
        other => bail!("paper session {} uses unsupported root '{other}'", session.id),
    }
}

pub(super) fn parse_paper_session_timeframe(
    session: &StoredPaperTradingSession,
) -> Result<Timeframe> {
    match session.timeframe.trim().to_ascii_lowercase().as_str() {
        "1m" | "one_minute" => Ok(Timeframe::OneMinute),
        "5m" | "five_minutes" => Ok(Timeframe::FiveMinutes),
        other => bail!("paper session {} uses unsupported timeframe '{other}'", session.id),
    }
}

pub(super) fn ensure_runtime_starts_flat(
    root: ContractRoot,
    snapshot: &TradingAccountSnapshot,
) -> Result<()> {
    let open_positions = snapshot
        .positions
        .iter()
        .filter(|position| position.contract.root == root && position.quantity > 0)
        .map(|position| format!("{} {:?} x{}", position.contract, position.side, position.quantity))
        .collect::<Vec<_>>();
    if open_positions.is_empty() {
        return Ok(());
    }

    bail!(
        "IBKR account must be flat before starting the live paper runtime for {}. Open positions: {}",
        root,
        open_positions.join(", ")
    )
}

pub(super) fn default_session_order_quantity(session: &StoredPaperTradingSession) -> Result<i32> {
    let settings = serde_json::from_str::<SimulationSettings>(&session.simulation_settings_json)
        .with_context(|| {
            format!("paper session {} has invalid simulation settings JSON", session.id)
        })?;
    Ok(settings.order_size.max(1))
}

pub(super) fn stop_paper_trading_session(
    repository: &SqliteRepository,
    session_id: i64,
) -> Result<StoredPaperTradingSession> {
    let updated = repository.update_paper_trading_session_status(
        session_id,
        PaperTradingSessionStatus::Stopped,
        None,
    )?;
    let Some(session) = updated else {
        bail!("paper session {session_id} was not found");
    };
    repository.record_paper_trading_session_event(
        session_id,
        PaperTradingEventLevel::Info,
        "Paper session marked as stopped by the operator.",
    )?;
    Ok(session)
}
