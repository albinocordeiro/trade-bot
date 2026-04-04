use crate::cli::PaperCommand;
use crate::config::AppConfig;
use crate::provider_runtime::{load_provider_account_snapshot, load_provider_recent_bars};
use anyhow::{Result, bail};
use std::process::{Child, Command as ProcessCommand, Stdio};
use tradebot_domain::{Bar, OrderSide, Timeframe, TradingEnvironment, TradingProvider};
use tradebot_storage::SqliteRepository;
use tradebot_tui::PaperTradingAccountSummary;

mod display;
mod runtime;
mod session;

use display::print_account_snapshot;
use runtime::{place_paper_trading_order, run_paper_trading_runtime};
use session::{
    create_paper_trading_session_from_signature, load_required_paper_session,
    parse_paper_session_root, start_paper_trading_session,
};

pub(super) fn run_paper_command(
    command: PaperCommand,
    config: &AppConfig,
    repository: &SqliteRepository,
) -> Result<()> {
    match command {
        PaperCommand::Create { strategy_signature, provider, environment } => {
            let provider = provider
                .map(TradingProvider::from)
                .unwrap_or_else(|| config.default_paper_trading_provider());
            let environment = environment
                .map(TradingEnvironment::from)
                .unwrap_or_else(|| config.default_paper_trading_environment());
            let session = create_paper_trading_session_from_signature(
                repository,
                config,
                &strategy_signature,
                provider,
                environment,
                "cli_signature",
            )?;
            println!(
                "paper session {} created: status={} provider={} environment={} strategy={} root={} timeframe={}",
                session.id,
                session.status,
                session.provider,
                session.environment,
                session.strategy_name,
                session.root,
                session.timeframe
            );
            Ok(())
        }
        PaperCommand::List => {
            let sessions = repository.load_recent_paper_trading_sessions(10)?;
            if sessions.is_empty() {
                println!("no paper sessions recorded");
                return Ok(());
            }

            for session in sessions {
                println!(
                    "{}\t{}\t{}\t{}\t{}\t{}\t{}",
                    session.id,
                    session.status,
                    session.provider,
                    session.environment,
                    session.strategy_name,
                    session.root,
                    session.created_at
                );
            }
            Ok(())
        }
        PaperCommand::Status { session_id } => {
            let session = match session_id {
                Some(session_id) => repository.load_paper_trading_session(session_id)?,
                None => repository.load_recent_paper_trading_sessions(1)?.into_iter().next(),
            };
            let Some(session) = session else {
                bail!("no paper session found");
            };
            let events = repository.load_paper_trading_session_events(session.id, 10)?;

            println!("session_id={}", session.id);
            println!("status={}", session.status);
            println!("provider={}", session.provider);
            println!("environment={}", session.environment);
            println!("strategy_name={}", session.strategy_name);
            println!("strategy_signature={}", session.strategy_signature);
            println!("root={} timeframe={}", session.root, session.timeframe);
            println!("market_data_source={}", session.market_data_source);
            println!("created_at={}", session.created_at);
            println!("updated_at={}", session.updated_at);
            if let Some(started_at) = &session.started_at {
                println!("started_at={started_at}");
            }
            if let Some(stopped_at) = &session.stopped_at {
                println!("stopped_at={stopped_at}");
            }
            if let Some(latest_error) = &session.latest_error {
                println!("latest_error={latest_error}");
            }
            if !events.is_empty() {
                println!("recent_events:");
                for event in events {
                    println!("  [{}] {} {}", event.recorded_at, event.level, event.message);
                }
            }
            if let Some(snapshot) = load_provider_account_snapshot(config, &session)? {
                print_account_snapshot(&snapshot);
            }
            Ok(())
        }
        PaperCommand::Start { session_id } => {
            let session = start_paper_trading_session(repository, config, session_id)?;
            println!(
                "paper session {} updated: status={} provider={} environment={}",
                session.id, session.status, session.provider, session.environment
            );
            Ok(())
        }
        PaperCommand::Order { session_id, side, quantity } => {
            let submission = place_paper_trading_order(
                repository,
                config,
                session_id,
                OrderSide::from(side),
                quantity,
            )?;
            println!(
                "paper order submitted: session_id={} account_id={} contract={} side={:?} quantity={} order_id={} status={}",
                session_id,
                submission.account_id,
                submission.contract,
                submission.side,
                submission.quantity,
                submission.order_id,
                submission.order_status.as_deref().unwrap_or("unknown")
            );
            if !submission.warnings.is_empty() {
                println!("warnings:");
                for warning in &submission.warnings {
                    println!("  {warning}");
                }
            }
            Ok(())
        }
        PaperCommand::Bars { session_id, timeframe, limit } => {
            let session = load_required_paper_session(repository, session_id)?;
            let root = parse_paper_session_root(&session)?;
            let timeframe = Timeframe::from(timeframe);
            let bars = load_provider_recent_bars(config, &session, root, timeframe, limit)?;
            println!(
                "paper bars: session_id={} provider={} environment={} root={} timeframe={} count={}",
                session.id,
                session.provider,
                session.environment,
                session.root,
                timeframe.label(),
                bars.len()
            );
            for bar in bars {
                println!(
                    "{}\to={:.2}\th={:.2}\tl={:.2}\tc={:.2}\tv={}",
                    bar.timestamp.to_rfc3339(),
                    bar.open,
                    bar.high,
                    bar.low,
                    bar.close,
                    bar.volume
                );
            }
            Ok(())
        }
        PaperCommand::Run { session_id, poll_seconds, bootstrap_bars, max_polls } => {
            run_paper_trading_runtime(
                repository,
                config,
                session_id,
                poll_seconds,
                bootstrap_bars,
                max_polls,
            )
        }
        PaperCommand::Stop { session_id } => {
            let session = stop_paper_trading_session(repository, session_id)?;
            println!(
                "paper session {} updated: status={} stopped_at={}",
                session.id,
                session.status,
                session.stopped_at.unwrap_or_else(|| "n/a".to_string())
            );
            Ok(())
        }
    }
}

pub(super) fn create_paper_trading_session_from_optimized_strategy(
    repository: &SqliteRepository,
    config: &AppConfig,
    entry: &tradebot_storage::StoredOptimizedStrategyResult,
    provider: TradingProvider,
    environment: TradingEnvironment,
    creation_source: &str,
) -> Result<tradebot_storage::StoredPaperTradingSession> {
    session::create_paper_trading_session_from_optimized_strategy(
        repository,
        config,
        entry,
        provider,
        environment,
        creation_source,
    )
}

pub(super) fn stop_paper_trading_session(
    repository: &SqliteRepository,
    session_id: i64,
) -> Result<tradebot_storage::StoredPaperTradingSession> {
    session::stop_paper_trading_session(repository, session_id)
}

pub(super) fn start_paper_trading_session_for_tui(
    repository: &SqliteRepository,
    config: &AppConfig,
    session_id: i64,
) -> Result<tradebot_storage::StoredPaperTradingSession> {
    session::start_paper_trading_session(repository, config, session_id)
}

pub(super) fn load_recent_bars_for_tui(
    repository: &SqliteRepository,
    config: &AppConfig,
    session_id: i64,
    limit: usize,
) -> Result<Vec<Bar>> {
    let session = load_required_paper_session(repository, session_id)?;
    let root = parse_paper_session_root(&session)?;
    let timeframe = session::parse_paper_session_timeframe(&session)?;
    load_provider_recent_bars(config, &session, root, timeframe, limit)
}

pub(super) fn load_account_snapshot_for_tui(
    repository: &SqliteRepository,
    config: &AppConfig,
    session_id: i64,
) -> Result<Option<PaperTradingAccountSummary>> {
    let session = load_required_paper_session(repository, session_id)?;
    Ok(load_provider_account_snapshot(config, &session)?.map(|snapshot| {
        PaperTradingAccountSummary {
            connected: snapshot.connected,
            account_id: snapshot.account_id,
            cash_balance: snapshot.cash_balance,
            net_liquidation_value: snapshot.net_liquidation_value,
            position_label: snapshot
                .positions
                .iter()
                .find(|position| position.contract.root.as_str() == session.root)
                .map(|position| {
                    format!("{} {:?} x{}", position.contract, position.side, position.quantity)
                })
                .unwrap_or_else(|| "flat".to_string()),
        }
    }))
}

pub(super) fn spawn_paper_runtime_for_tui(
    config: &AppConfig,
    session_id: i64,
    poll_seconds: u64,
    bootstrap_bars: usize,
) -> Result<Child> {
    let executable = std::env::current_exe()?;
    let mut command = ProcessCommand::new(executable);

    if std::path::Path::new("tradebot.toml").exists() {
        command.arg("--config").arg("tradebot.toml");
    }

    command
        .arg("--database")
        .arg(&config.storage.database_path)
        .arg("paper")
        .arg("run")
        .arg("--session-id")
        .arg(session_id.to_string())
        .arg("--poll-seconds")
        .arg(poll_seconds.to_string())
        .arg("--bootstrap-bars")
        .arg(bootstrap_bars.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    Ok(command.spawn()?)
}
