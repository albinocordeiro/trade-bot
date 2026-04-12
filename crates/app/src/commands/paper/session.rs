use crate::config::AppConfig;
use crate::provider_runtime::{
    load_provider_account_snapshot, probe_provider_readiness, validate_provider_environment,
};
use anyhow::{Context, Result, bail};
use tradebot_domain::{
    ContractRoot, PaperTradingEventLevel, PaperTradingSessionStatus, SimulationSettings, Timeframe,
    TradingEnvironment, TradingProvider,
};
use tradebot_execution::{
    IbkrGatewayReadiness, TradingAccountSnapshot, trading_provider_descriptor,
};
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

    let start_result = match probe_provider_readiness(config, &session) {
        Ok(Some(readiness)) if readiness_blocks_session_start(&readiness) => {
            match format_retryable_start_message(config, &readiness) {
                Ok(message) => {
                    record_retryable_start_block(repository, session_id, &message)?;
                    bail!("{message}");
                }
                Err(error) => {
                    let message = error.to_string();
                    record_session_start_failure(repository, session_id, &message)?;
                    Err(error)
                }
            }
        }
        Ok(_) => match load_provider_account_snapshot(config, &session) {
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
            Ok(None) => {
                let message = format!(
                    "provider '{}' is not startable yet; implement its adapter before starting sessions",
                    session.provider
                );
                record_session_start_failure(repository, session_id, &message)?;
                bail!("{message}");
            }
            Err(error) => {
                let message = error.to_string();
                if is_retryable_provider_start_error(&session, &message) {
                    record_retryable_start_block(repository, session_id, &message)?;
                } else {
                    record_session_start_failure(repository, session_id, &message)?;
                }
                Err(error)
            }
        },
        Err(error) => {
            let message = error.to_string();
            record_session_start_failure(repository, session_id, &message)?;
            Err(error)
        }
    }?;

    Ok(start_result)
}

fn record_session_start_failure(
    repository: &SqliteRepository,
    session_id: i64,
    message: &str,
) -> Result<()> {
    repository.update_paper_trading_session_status(
        session_id,
        PaperTradingSessionStatus::Failed,
        Some(message),
    )?;
    repository.record_paper_trading_session_event(
        session_id,
        PaperTradingEventLevel::Error,
        &format!("Session start failed: {message}"),
    )?;
    Ok(())
}

fn record_retryable_start_block(
    repository: &SqliteRepository,
    session_id: i64,
    message: &str,
) -> Result<()> {
    repository.update_paper_trading_session_status(
        session_id,
        PaperTradingSessionStatus::Configured,
        Some(message),
    )?;
    repository.record_paper_trading_session_event(
        session_id,
        PaperTradingEventLevel::Warning,
        &format!("Session start blocked until IBKR prerequisites are met: {message}"),
    )?;
    Ok(())
}

fn readiness_blocks_session_start(readiness: &IbkrGatewayReadiness) -> bool {
    matches!(
        readiness,
        IbkrGatewayReadiness::Unreachable { .. }
            | IbkrGatewayReadiness::AuthenticatedUnknownContext { .. }
            | IbkrGatewayReadiness::WrongEnvironment { .. }
            | IbkrGatewayReadiness::AccountMismatch { .. }
    )
}

fn format_retryable_start_message(
    config: &AppConfig,
    readiness: &IbkrGatewayReadiness,
) -> Result<String> {
    let login_url = config.ibkr_config().login_url()?;
    Ok(match readiness {
        IbkrGatewayReadiness::Unreachable { .. } => format!(
            "IBKR Client Portal Gateway is unreachable. Start the local gateway, open {login_url}, sign in on this machine, then retry."
        ),
        IbkrGatewayReadiness::LoginRequired { .. } => format!(
            "IBKR Client Portal Gateway is reachable but not authenticated. Open {login_url}, sign in on this machine, then retry. If you already signed in, retry paper start so trade-bot can initialize the brokerage session."
        ),
        IbkrGatewayReadiness::BrokerageSessionInitRequired { details } => format!(
            "IBKR gateway login succeeded, but the brokerage session still needs initialization: {details}. Retry paper start so trade-bot can initialize the brokerage session."
        ),
        IbkrGatewayReadiness::AuthenticatedUnknownContext { details } => format!(
            "IBKR authenticated, but trade-bot could not verify the account context yet: {details}. Open {login_url}, confirm the intended account context, then retry."
        ),
        IbkrGatewayReadiness::WrongEnvironment { expected, actual } => format!(
            "IBKR gateway is authenticated to '{}' but this paper session expects '{}'. Open {login_url}, sign in with the correct account context, then retry.",
            actual.as_str(),
            expected.as_str()
        ),
        IbkrGatewayReadiness::AccountMismatch { configured_account, observed_accounts } => format!(
            "IBKR gateway account context does not include configured account '{}'. Observed accounts: {:?}. Update [ibkr].account_id or sign in to expose the correct account, then retry.",
            configured_account, observed_accounts
        ),
        IbkrGatewayReadiness::Ready { .. } => {
            "IBKR gateway prerequisites are satisfied.".to_string()
        }
    })
}

fn is_retryable_provider_start_error(session: &StoredPaperTradingSession, message: &str) -> bool {
    session.provider == TradingProvider::Ibkr
        && (message.contains("IBKR Client Portal Gateway")
            || message.contains("IBKR brokerage session")
            || message.contains("/iserver/auth/")
            || message.contains("sign in"))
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

#[cfg(test)]
mod tests {
    use super::{
        create_paper_trading_session_from_optimized_strategy, format_retryable_start_message,
        readiness_blocks_session_start, record_retryable_start_block, start_paper_trading_session,
        stop_paper_trading_session,
    };
    use crate::config::AppConfig;
    use chrono::Utc;
    use std::{fs, path::PathBuf};
    use tradebot_domain::{
        PaperTradingEventLevel, PaperTradingProvider, PaperTradingSessionStatus, TradingEnvironment,
    };
    use tradebot_execution::IbkrGatewayReadiness;
    use tradebot_storage::{
        OptimizedStrategyResultRecord, PaperTradingSessionRecord, SqliteRepository,
    };

    #[test]
    fn create_from_optimized_strategy_records_pending_configuration_guidance() {
        let path = temporary_sqlite_path("paper-create-pending-configuration");
        let repository = SqliteRepository::new(&path).expect("temporary sqlite repository");
        let entry = repository
            .upsert_optimized_strategy_result(&sample_optimized_strategy_result("pending-config"))
            .expect("optimized result");

        let session = create_paper_trading_session_from_optimized_strategy(
            &repository,
            &AppConfig::default(),
            &entry,
            PaperTradingProvider::Unspecified,
            TradingEnvironment::Paper,
            "operator_dashboard",
        )
        .expect("paper session");

        assert_eq!(session.status, PaperTradingSessionStatus::PendingConfiguration);
        let events = repository
            .load_paper_trading_session_events(session.id, 5)
            .expect("load creation events");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].level, PaperTradingEventLevel::Info);
        assert!(
            events[0].message.contains("choose a broker provider before starting live execution")
        );

        drop(repository);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn start_marks_non_startable_provider_as_failed_and_records_error_event() {
        let path = temporary_sqlite_path("paper-start-non-startable-provider");
        let repository = SqliteRepository::new(&path).expect("temporary sqlite repository");
        let session = repository
            .create_paper_trading_session(&sample_session_record(
                PaperTradingSessionStatus::Configured,
                PaperTradingProvider::TopstepX,
                TradingEnvironment::Evaluation,
            ))
            .expect("paper session");

        let error = start_paper_trading_session(&repository, &AppConfig::default(), session.id)
            .expect_err("non-startable provider should fail");
        let message = error.to_string();

        assert!(message.contains("provider 'topstepx' is not startable yet"));
        let updated = repository
            .load_paper_trading_session(session.id)
            .expect("reload session")
            .expect("persisted session");
        assert_eq!(updated.status, PaperTradingSessionStatus::Failed);
        assert_eq!(updated.latest_error.as_deref(), Some(message.as_str()));

        let events = repository
            .load_paper_trading_session_events(session.id, 5)
            .expect("load failure events");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].level, PaperTradingEventLevel::Error);
        assert_eq!(events[0].message, format!("Session start failed: {message}"));

        drop(repository);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn stop_records_operator_event_for_session_history() {
        let path = temporary_sqlite_path("paper-stop-records-event");
        let repository = SqliteRepository::new(&path).expect("temporary sqlite repository");
        let session = repository
            .create_paper_trading_session(&sample_session_record(
                PaperTradingSessionStatus::Running,
                PaperTradingProvider::Ibkr,
                TradingEnvironment::Paper,
            ))
            .expect("paper session");

        let stopped = stop_paper_trading_session(&repository, session.id).expect("stop session");

        assert_eq!(stopped.status, PaperTradingSessionStatus::Stopped);
        let events =
            repository.load_paper_trading_session_events(session.id, 5).expect("load stop events");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].level, PaperTradingEventLevel::Info);
        assert_eq!(events[0].message, "Paper session marked as stopped by the operator.");

        drop(repository);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn retryable_ibkr_start_blocks_keep_session_configured_and_record_warning() {
        let path = temporary_sqlite_path("paper-start-retryable-prereq");
        let repository = SqliteRepository::new(&path).expect("temporary sqlite repository");
        let session = repository
            .create_paper_trading_session(&sample_session_record(
                PaperTradingSessionStatus::Configured,
                PaperTradingProvider::Ibkr,
                TradingEnvironment::Paper,
            ))
            .expect("paper session");

        let message = format_retryable_start_message(
            &AppConfig::default(),
            &IbkrGatewayReadiness::LoginRequired {
                authenticated: false,
                connected: true,
                message: Some("reauthentication required".to_string()),
            },
        )
        .expect("retryable message");
        record_retryable_start_block(&repository, session.id, &message).expect("retryable block");

        let updated = repository
            .load_paper_trading_session(session.id)
            .expect("reload session")
            .expect("persisted session");
        assert_eq!(updated.status, PaperTradingSessionStatus::Configured);
        assert_eq!(updated.latest_error.as_deref(), Some(message.as_str()));

        let events = repository
            .load_paper_trading_session_events(session.id, 5)
            .expect("load retryable events");
        assert_eq!(events[0].level, PaperTradingEventLevel::Warning);
        assert!(
            events[0].message.contains("Session start blocked until IBKR prerequisites are met")
        );

        drop(repository);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn brokerage_init_required_does_not_block_session_start_gate() {
        assert!(!readiness_blocks_session_start(
            &IbkrGatewayReadiness::BrokerageSessionInitRequired {
                details: "gateway login is valid".to_string(),
            }
        ));
    }

    fn sample_optimized_strategy_result(signature: &str) -> OptimizedStrategyResultRecord {
        OptimizedStrategyResultRecord {
            strategy_name: "moving_average_crossover".to_string(),
            strategy_signature: signature.to_string(),
            strategy_config_json: "{}".to_string(),
            simulation_settings_json: "{}".to_string(),
            optimization_mode: "execution-aware".to_string(),
            optimization_objective: "validation pnl".to_string(),
            root: "MNQ".to_string(),
            timeframe: "1m".to_string(),
            test_start_at: "2026-04-04T13:00:00Z".to_string(),
            test_end_at: "2026-04-04T14:00:00Z".to_string(),
            validation_score: 1.0,
            validation_objective_value: 1.0,
            test_objective_value: 1.0,
            test_realized_pnl: 1.0,
            test_gross_realized_pnl: 1.0,
            test_commissions_paid: 0.0,
            test_max_drawdown: 0.0,
            test_closed_trades: 1,
            test_generated_signals: 1,
            test_blocked_signals: 0,
            test_win_rate: 1.0,
            test_profit_factor: 1.0,
            test_expectancy: 1.0,
            test_average_trade_net_pnl: 1.0,
        }
    }

    fn sample_session_record(
        status: PaperTradingSessionStatus,
        provider: PaperTradingProvider,
        environment: TradingEnvironment,
    ) -> PaperTradingSessionRecord {
        PaperTradingSessionRecord {
            status,
            provider,
            environment,
            market_data_source: "demo".to_string(),
            strategy_name: "moving_average_crossover".to_string(),
            strategy_signature: "sig".to_string(),
            strategy_config_json: "{}".to_string(),
            simulation_settings_json: "{}".to_string(),
            optimization_mode: "execution-aware".to_string(),
            optimization_objective: "validation pnl".to_string(),
            root: "MNQ".to_string(),
            timeframe: "1m".to_string(),
            selected_recorded_at: "2026-04-04T13:54:00Z".to_string(),
            selected_test_start_at: "2026-04-04T13:00:00Z".to_string(),
            selected_test_end_at: "2026-04-04T14:00:00Z".to_string(),
        }
    }

    fn temporary_sqlite_path(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "tradebot-{label}-{}-{}.sqlite",
            std::process::id(),
            Utc::now().timestamp_nanos_opt().unwrap_or_default()
        ))
    }
}
