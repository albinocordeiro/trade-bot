use crate::{
    cli::{CliTradingProvider, Command, PaperCommand},
    config::AppConfig,
    optimizer_strategy,
    paper_runtime::{BrokerOrderReceipt, LivePaperBroker, LivePaperRuntime},
};
use anyhow::{Context, Result, bail};
use chrono::{DateTime, Datelike, TimeZone, Utc};
use std::{
    cmp::Ordering,
    collections::{BTreeSet, VecDeque},
    fs,
    path::PathBuf,
    thread,
    time::Duration,
    time::Instant,
};
use tradebot_backtest::{
    BacktestConfig, BacktestReplay, BacktestReport, BacktestService, TradeQualityMetrics,
    analyze_realized_pnls,
};
use tradebot_data::{
    DatabentoHistoricalApi, DatabentoHistoricalSource, DatabentoImportRequest, ImportedBar,
};
use tradebot_domain::{
    Bar, ContractRoot, DeliveryChannel, OrderSide, PaperTradingEventLevel,
    PaperTradingSessionStatus, ReplayExecutionMode, RiskSnapshot, SimulationSettings, Timeframe,
    TradingEnvironment, TradingProvider,
};
use tradebot_engine::{
    HistoricalDataRequest, LiveDataRequest, LiveDataSource, NotificationSender,
    QuarterlyRollPolicy, SignalPipeline, StaticPropRuleGuard,
};
use tradebot_execution::{
    AlertExecutionSink, IbkrGatewayConfig, IbkrOrderSubmission, IbkrTradingSession, TelegramSender,
    TradingAccountSnapshot, TradingSession, TwilioSmsSender, trading_provider_descriptor,
};
use tradebot_storage::{
    BacktestRunMetadata, OptimizedStrategyResultRecord, OptimizerGenerationRecord,
    PaperTradingSessionRecord, SqliteRepository, StoredMarketBar, StoredOptimizedStrategyResult,
    StoredPaperTradingSession,
};
use tradebot_strategy_sdk::{Strategy, StrategyManifest, StrategyRegistry};
use tradebot_tui::{
    ChartTimeframe, OptimizationCandidate, OptimizationFloatRange, OptimizationGenerationPoint,
    OptimizationMode, OptimizationObjective, OptimizationSearchSpace, OptimizationSessionSnapshot,
    OptimizationSessionStatus, OptimizationSignalPreview, OptimizationTradePreview,
    OptimizationWindow, PlaybackSettings, ReplayCompareOverlay, ReplayOptimizer,
    ReplaySignalMarker, ReplayStrategyConfig, manifest_for_replay_strategy_config,
    replay_strategy_config_from_manifest, run_replay_dashboard, strategy_trade_management,
};

const SIGNAL_CONTEXT_BARS: usize = 24;
const OPTIMIZATION_KEEP_COUNT: usize = 5;
const OPTIMIZATION_STAGE_TWO_MIN_SURVIVORS: usize = 25;
const OPTIMIZATION_STAGE_TWO_MAX_SURVIVORS: usize = 1000;
const DEFAULT_TEST_WINDOW_MONTHS: usize = 3;
const MIN_EXIT_REWARD_TO_RISK_RATIO: f64 = 0.75;
const MAX_EXIT_REWARD_TO_RISK_RATIO: f64 = 5.0;
const MIN_PROMOTION_STABILITY_SCORE: f64 = 55.0;

#[derive(Clone, Debug)]
struct RawStrategySummary {
    raw_signal_count: usize,
    recent_signals: Vec<OptimizationSignalPreview>,
    markers: Vec<ReplaySignalMarker>,
}

#[derive(Clone, Debug)]
struct ValidationStabilitySummary {
    slice_count: usize,
    supporting_slices: usize,
    weak_slices: usize,
    stability_score: f64,
    best_slice_value: f64,
    worst_slice_value: f64,
}

#[derive(Clone, Debug)]
struct EvaluatedCandidate {
    candidate_index: usize,
    config: ReplayStrategyConfig,
    optimization_report: BacktestReport,
    optimization_raw_strategy: RawStrategySummary,
    training_objective_value: f64,
    validation_report: BacktestReport,
    validation_raw_strategy: RawStrategySummary,
    validation_objective_value: f64,
    validation_score: f64,
    validation_stability: ValidationStabilitySummary,
    test_report: BacktestReport,
    test_raw_strategy: RawStrategySummary,
    test_objective_value: f64,
    training_rank: usize,
}

#[derive(Clone, Debug)]
struct WalkForwardWindow {
    request: HistoricalDataRequest,
    bars: Vec<Bar>,
    window: OptimizationWindow,
    start_index: usize,
    end_index_exclusive: usize,
}

#[derive(Clone, Copy, Debug)]
struct TrainingObjectiveSummary {
    candidate_index: usize,
    objective_value: f64,
}

#[derive(Clone, Debug)]
struct GenerationSurvivor {
    candidate_index: usize,
    config: ReplayStrategyConfig,
}

#[derive(Clone, Debug)]
enum EvolutionPhase {
    Screening {
        population: Vec<ReplayStrategyConfig>,
        training_summaries: Vec<TrainingObjectiveSummary>,
        next_index: usize,
    },
    Validation {
        population: Vec<ReplayStrategyConfig>,
        training_summaries: Vec<TrainingObjectiveSummary>,
        survivors: Vec<GenerationSurvivor>,
        evaluated: Vec<EvaluatedCandidate>,
        next_index: usize,
    },
}

#[derive(Debug)]
struct EvolutionRuntime {
    session_key: String,
    search_space: OptimizationSearchSpace,
    simulation_settings: SimulationSettings,
    optimization_window: WalkForwardWindow,
    validation_window: WalkForwardWindow,
    test_window: WalkForwardWindow,
    validation_slices: Vec<WalkForwardWindow>,
    generation: usize,
    total_evaluations: usize,
    survivor_budget: usize,
    rng_seed: u64,
    session_started_at: Instant,
    generation_started_at: Instant,
    incumbent: Option<OptimizationCandidate>,
    elite_archive: Vec<OptimizationCandidate>,
    convergence: Vec<OptimizationGenerationPoint>,
    phase: EvolutionPhase,
}

struct EvolutionOptimizerController<'a> {
    repository: &'a SqliteRepository,
    request: HistoricalDataRequest,
    bars: Vec<Bar>,
    backtest_config: BacktestConfig,
    snapshot: Option<OptimizationSessionSnapshot>,
    initial_strategy_config: Option<ReplayStrategyConfig>,
    initial_simulation_settings: Option<SimulationSettings>,
    runtime: Option<EvolutionRuntime>,
}

pub fn run(command: Command, config: &AppConfig, repository: &SqliteRepository) -> Result<()> {
    match command {
        Command::Demo => run_demo(config, repository),
        Command::ImportDatabento { root, timeframe, start, end } => {
            let imported =
                import_databento(root.into(), timeframe.into(), start, end, config, repository)?;
            println!(
                "imported {imported} bars from Databento into {}",
                config.storage.database_path.display()
            );
            Ok(())
        }
        Command::Backtest { root, timeframe, start, end } => {
            let report = run_backtest(
                root.into(),
                timeframe.into(),
                start,
                end,
                &config.market_data.preferred_source,
                config,
                repository,
            )?;
            println!(
                "backtest stored: bars={}, signals={}, realized_pnl={:.2}",
                report.metrics.processed_bars,
                report.metrics.generated_signals,
                report.metrics.realized_pnl,
            );
            Ok(())
        }
        Command::Signals { root, timeframe, start, end } => {
            let sent = run_signal_replay(
                root.into(),
                timeframe.into(),
                start,
                end,
                &config.market_data.preferred_source,
                config,
                repository,
            )?;
            println!("signal replay stored {sent} notifications");
            Ok(())
        }
        Command::Tui { root, timeframe, start, end, playback_ms } => run_tui_replay(
            root.into(),
            timeframe.into(),
            start,
            end,
            playback_ms,
            &config.market_data.preferred_source,
            config,
            repository,
        ),
        Command::Paper { command } => run_paper_command(command, config, repository),
    }
}

fn run_paper_command(
    command: PaperCommand,
    config: &AppConfig,
    repository: &SqliteRepository,
) -> Result<()> {
    match command {
        PaperCommand::Create { strategy_signature, provider, environment } => {
            let provider = provider
                .map(trading_provider_from_cli)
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
            let bars =
                load_provider_recent_bars(config, &session, Timeframe::from(timeframe), limit)?;
            println!(
                "paper bars: session_id={} provider={} environment={} root={} timeframe={} count={}",
                session.id,
                session.provider,
                session.environment,
                session.root,
                Timeframe::from(timeframe).label(),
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

fn trading_provider_from_cli(value: CliTradingProvider) -> TradingProvider {
    TradingProvider::from(value)
}

fn run_demo(config: &AppConfig, repository: &SqliteRepository) -> Result<()> {
    let root = ContractRoot::Mes;
    let timeframe = Timeframe::OneMinute;
    let imported = seed_fixture_data(root, timeframe, repository)?;
    let report = run_backtest(
        root,
        timeframe,
        Some(fixture_start()),
        Some(fixture_end()),
        "databento_csv",
        config,
        repository,
    )?;
    let signals = run_signal_replay(
        root,
        timeframe,
        Some(fixture_start()),
        Some(fixture_end()),
        "databento_csv",
        config,
        repository,
    )?;

    println!(
        "demo complete: imported={imported}, signals={}, realized_pnl={:.2}, notifications={signals}",
        report.metrics.generated_signals, report.metrics.realized_pnl,
    );
    Ok(())
}

fn import_databento(
    root: ContractRoot,
    timeframe: Timeframe,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    config: &AppConfig,
    repository: &SqliteRepository,
) -> Result<usize> {
    let api = DatabentoHistoricalApi::new(config.secrets.databento_api_key()?.to_string());
    let imported = api.import_range(&DatabentoImportRequest {
        root,
        timeframe,
        dataset: config.databento.dataset.clone(),
        continuous_symbol: config.databento.continuous_symbol(root).to_string(),
        start,
        end,
    })?;

    if imported.is_empty() {
        bail!("Databento returned no bars for the requested range");
    }

    persist_imported_bars(repository, imported)
}

fn run_backtest(
    root: ContractRoot,
    timeframe: Timeframe,
    start: Option<DateTime<Utc>>,
    end: Option<DateTime<Utc>>,
    source: &str,
    config: &AppConfig,
    repository: &SqliteRepository,
) -> Result<BacktestReport> {
    let request = resolve_request(source, root, timeframe, start, end, repository)?;
    let source_adapter = repository.historical_source(source);
    let backtest_config = backtest_config(config);
    let service = BacktestService::new(&backtest_config);
    let guard = StaticPropRuleGuard::new(backtest_config.risk_rules);
    let strategy_manifest = config.strategy_manifest();
    let mut strategy = StrategyRegistry::default().create(&strategy_manifest)?;
    let report =
        service.run(&mut strategy, &source_adapter, request.clone(), &guard, &backtest_config)?;

    repository.record_backtest_run(
        &format!(
            "{}-{}-{}-{}",
            source,
            root.as_str().to_lowercase(),
            request.start.to_rfc3339(),
            request.end.to_rfc3339(),
        ),
        &report,
        &BacktestRunMetadata {
            strategy_name: strategy.name().to_string(),
            request: request.clone(),
            simulation_settings: backtest_config.simulation_settings,
            strategy_settings_json: serialize_strategy_manifest(&strategy_manifest)?,
            run_kind: "backtest".to_string(),
            run_group: None,
            run_rank: None,
        },
    )?;

    Ok(report)
}

fn run_signal_replay(
    root: ContractRoot,
    timeframe: Timeframe,
    start: Option<DateTime<Utc>>,
    end: Option<DateTime<Utc>>,
    source: &str,
    config: &AppConfig,
    repository: &SqliteRepository,
) -> Result<usize> {
    let request = resolve_request(source, root, timeframe, start, end, repository)?;
    let bars = repository.load_market_bars(source, root, timeframe, request.start, request.end)?;
    if bars.is_empty() {
        bail!("No stored bars found for {source}/{}/{}", root.as_str(), timeframe.label());
    }

    let rules = config.prop_rule_settings();
    let guard = StaticPropRuleGuard::new(rules);
    let pipeline =
        SignalPipeline::new(QuarterlyRollPolicy::new(config.strategy.roll_days_before_expiry));
    let mut strategy = StrategyRegistry::default().create(&config.strategy_manifest())?;
    let mut sink = configured_alert_sink(config);
    let channels = configured_delivery_channels(config);
    let mut recent_bars = VecDeque::with_capacity(SIGNAL_CONTEXT_BARS);
    let mut sent = 0usize;

    for bar in bars {
        // Keep a bounded candle window so the delivery layer can show context around the trigger.
        recent_bars.push_back(bar.clone());
        if recent_bars.len() > SIGNAL_CONTEXT_BARS {
            recent_bars.pop_front();
        }
        let context_bars = recent_bars.iter().cloned().collect::<Vec<_>>();
        let risk = RiskSnapshot::flat(rules.max_contracts, rules.daily_loss_limit);
        let Some(decision) = pipeline.process_bar(
            &mut strategy,
            &guard,
            &mut sink,
            &bar,
            &context_bars,
            0,
            risk,
            &SimulationSettings::default(),
            channels.clone(),
            rules.manual_ack_required,
        )?
        else {
            continue;
        };

        for (index, message) in decision.execution_report.notification_messages.iter().enumerate() {
            let receipt = decision.execution_report.notifications.get(index);
            repository.record_notification(message, receipt, "delivered")?;
            sent += 1;
        }
    }

    Ok(sent)
}

fn configured_alert_sink(config: &AppConfig) -> AlertExecutionSink {
    let telegram_sender = config
        .secrets
        .telegram_bot_token
        .as_deref()
        .zip(config.secrets.telegram_chat_id.as_deref())
        .map(|(bot_token, chat_id)| {
            Box::new(TelegramSender::new(bot_token, chat_id)) as Box<dyn NotificationSender>
        });
    let sms_sender = config
        .secrets
        .twilio_account_sid
        .as_deref()
        .zip(config.secrets.twilio_auth_token.as_deref())
        .zip(config.secrets.twilio_from_number.as_deref())
        .zip(config.secrets.twilio_to_number.as_deref())
        .map(|(((account_sid, auth_token), from_number), to_number)| {
            Box::new(TwilioSmsSender::new(account_sid, auth_token, from_number, to_number))
                as Box<dyn NotificationSender>
        });

    if telegram_sender.is_none() && sms_sender.is_none() {
        AlertExecutionSink::recording()
    } else {
        AlertExecutionSink::with_channels(telegram_sender, sms_sender)
    }
}

fn configured_delivery_channels(config: &AppConfig) -> Vec<DeliveryChannel> {
    let mut channels = Vec::new();

    if config.secrets.telegram_bot_token.is_some() && config.secrets.telegram_chat_id.is_some() {
        channels.push(DeliveryChannel::Telegram);
    }
    if config.secrets.twilio_account_sid.is_some()
        && config.secrets.twilio_auth_token.is_some()
        && config.secrets.twilio_from_number.is_some()
        && config.secrets.twilio_to_number.is_some()
    {
        channels.push(DeliveryChannel::Sms);
    }

    if channels.is_empty() {
        channels.push(DeliveryChannel::Telegram);
    }

    channels
}

fn create_paper_trading_session_from_signature(
    repository: &SqliteRepository,
    config: &AppConfig,
    strategy_signature: &str,
    provider: TradingProvider,
    environment: TradingEnvironment,
    creation_source: &str,
) -> Result<tradebot_storage::StoredPaperTradingSession> {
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

fn create_paper_trading_session_from_optimized_strategy(
    repository: &SqliteRepository,
    config: &AppConfig,
    entry: &StoredOptimizedStrategyResult,
    provider: TradingProvider,
    environment: TradingEnvironment,
    creation_source: &str,
) -> Result<tradebot_storage::StoredPaperTradingSession> {
    validate_provider_environment(provider, environment)?;

    // Store the exact optimized manifest/settings snapshot so future live execution does not need
    // to rediscover or recompute the strategy that the operator selected.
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

fn validate_provider_environment(
    provider: TradingProvider,
    environment: TradingEnvironment,
) -> Result<()> {
    if provider == TradingProvider::Unspecified {
        return Ok(());
    }

    let descriptor = trading_provider_descriptor(provider);
    if descriptor.supports_environment(environment) {
        return Ok(());
    }

    bail!(
        "{} does not support the {} environment in the current provider registry",
        descriptor.display_name,
        environment.as_str()
    )
}

fn start_paper_trading_session(
    repository: &SqliteRepository,
    config: &AppConfig,
    session_id: i64,
) -> Result<tradebot_storage::StoredPaperTradingSession> {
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

fn load_provider_account_snapshot(
    config: &AppConfig,
    session: &StoredPaperTradingSession,
) -> Result<Option<TradingAccountSnapshot>> {
    match session.provider {
        TradingProvider::Ibkr => {
            let mut trading_session =
                IbkrTradingSession::new(build_ibkr_gateway_config(config), session.environment)?;
            let snapshot = trading_session.sync_account()?;
            Ok(Some(snapshot))
        }
        TradingProvider::TopstepX | TradingProvider::Unspecified => Ok(None),
    }
}

fn load_provider_recent_bars(
    config: &AppConfig,
    session: &StoredPaperTradingSession,
    timeframe: Timeframe,
    limit: usize,
) -> Result<Vec<Bar>> {
    let root = parse_paper_session_root(session)?;
    let request = LiveDataRequest { root, timeframe, limit };

    match session.provider {
        TradingProvider::Ibkr => {
            let trading_session =
                IbkrTradingSession::new(build_ibkr_gateway_config(config), session.environment)?;
            trading_session.latest_bars(&request)
        }
        TradingProvider::TopstepX | TradingProvider::Unspecified => {
            bail!("provider '{}' does not support broker-backed bar polling yet", session.provider)
        }
    }
}

fn build_ibkr_gateway_config(config: &AppConfig) -> IbkrGatewayConfig {
    let ibkr = config.ibkr_config();
    IbkrGatewayConfig {
        base_url: ibkr.gateway_base_url.clone(),
        account_id: ibkr.account_id.clone(),
        operator_id: ibkr.operator_id.clone(),
        roll_days_before_expiry: config.strategy.roll_days_before_expiry,
        accept_invalid_tls: ibkr.accept_invalid_tls,
        request_timeout_seconds: ibkr.request_timeout_seconds,
        compete_brokerage_session: ibkr.compete_brokerage_session,
    }
}

impl LivePaperBroker for IbkrTradingSession {
    fn sync_account_snapshot(&mut self) -> Result<TradingAccountSnapshot> {
        self.sync_account()
    }

    fn submit_market_order(
        &mut self,
        contract: tradebot_domain::ContractId,
        side: OrderSide,
        quantity: i32,
    ) -> Result<BrokerOrderReceipt> {
        let submission = self.submit_market_order(contract, side, quantity)?;
        Ok(BrokerOrderReceipt {
            contract: submission.contract,
            side: submission.side,
            quantity: submission.quantity,
            provider_order_id: Some(submission.order_id),
            status: submission.order_status,
            note: submission.warnings.join(" | "),
        })
    }
}

fn run_paper_trading_runtime(
    repository: &SqliteRepository,
    config: &AppConfig,
    session_id: i64,
    poll_seconds: u64,
    bootstrap_bars: usize,
    max_polls: Option<usize>,
) -> Result<()> {
    let session = start_paper_trading_session(repository, config, session_id)?;
    if session.provider != TradingProvider::Ibkr {
        bail!(
            "paper runtime is only implemented for ibkr sessions right now, found '{}'",
            session.provider
        );
    }
    if session.environment != TradingEnvironment::Paper {
        bail!(
            "paper runtime currently supports only the ibkr paper environment, found '{}'",
            session.environment
        );
    }

    let root = parse_paper_session_root(&session)?;
    let timeframe = parse_paper_session_timeframe(&session)?;
    let strategy_manifest = load_session_strategy_manifest(&session)?;
    let simulation_settings =
        serde_json::from_str::<SimulationSettings>(&session.simulation_settings_json)
            .with_context(|| {
                format!("paper session {} has invalid simulation settings JSON", session.id)
            })?;
    let mut broker =
        IbkrTradingSession::new(build_ibkr_gateway_config(config), session.environment)?;
    ensure_runtime_starts_flat(root, &broker.sync_account_snapshot()?)?;

    let mut runtime = LivePaperRuntime::from_manifest(
        &strategy_manifest,
        root,
        timeframe,
        bootstrap_bars,
        config.strategy.roll_days_before_expiry,
        simulation_settings,
        config.prop_rule_settings(),
        configured_delivery_channels(config),
        config.prop_rule_settings().manual_ack_required,
    )?;
    let bootstrap = runtime.bootstrap(&mut broker)?;
    let bootstrap_message = format!(
        "Live paper runtime bootstrapped with {} historical {} bars; frontier={}",
        bootstrap.warmed_bars,
        timeframe.label(),
        bootstrap
            .last_processed_closed_bar
            .map(|timestamp| timestamp.to_rfc3339())
            .unwrap_or_else(|| "n/a".to_string())
    );
    repository.record_paper_trading_session_event(
        session.id,
        PaperTradingEventLevel::Info,
        &bootstrap_message,
    )?;
    println!("{bootstrap_message}");

    let poll_limit = max_polls.unwrap_or(usize::MAX);
    let mut polls_completed = 0usize;
    loop {
        if polls_completed >= poll_limit {
            break;
        }

        let summary = match runtime.poll_once(&mut broker) {
            Ok(summary) => summary,
            Err(error) => {
                let message = format!("Live paper runtime failed: {error}");
                repository.update_paper_trading_session_status(
                    session.id,
                    PaperTradingSessionStatus::Failed,
                    Some(&message),
                )?;
                repository.record_paper_trading_session_event(
                    session.id,
                    PaperTradingEventLevel::Error,
                    &message,
                )?;
                return Err(error);
            }
        };

        if summary.processed_bars > 0 || !summary.notes.is_empty() {
            let poll_message = format!(
                "Processed {} closed {} bars; routed_orders={}; notes={}",
                summary.processed_bars,
                timeframe.label(),
                summary.routed_orders,
                if summary.notes.is_empty() {
                    "none".to_string()
                } else {
                    summary.notes.join(" | ")
                }
            );
            repository.record_paper_trading_session_event(
                session.id,
                PaperTradingEventLevel::Info,
                &poll_message,
            )?;
            println!("{poll_message}");
        }

        polls_completed += 1;
        if polls_completed >= poll_limit {
            break;
        }
        thread::sleep(Duration::from_secs(poll_seconds.max(1)));
    }

    let stopped = stop_paper_trading_session(repository, session.id)?;
    println!(
        "paper session {} updated: status={} stopped_at={}",
        stopped.id,
        stopped.status,
        stopped.stopped_at.unwrap_or_else(|| "n/a".to_string())
    );
    Ok(())
}

fn place_paper_trading_order(
    repository: &SqliteRepository,
    config: &AppConfig,
    session_id: i64,
    side: OrderSide,
    quantity_override: Option<i32>,
) -> Result<IbkrOrderSubmission> {
    let session = load_required_paper_session(repository, session_id)?;
    if session.provider != TradingProvider::Ibkr {
        bail!(
            "paper session {} uses provider '{}' but manual order routing is only implemented for ibkr",
            session.id,
            session.provider
        );
    }
    if session.environment != TradingEnvironment::Paper {
        bail!(
            "paper session {} is in the '{}' environment; manual order routing is only enabled for paper IBKR sessions right now",
            session.id,
            session.environment
        );
    }
    if !matches!(
        session.status,
        PaperTradingSessionStatus::Configured | PaperTradingSessionStatus::Running
    ) {
        bail!(
            "paper session {} is '{}' and cannot route orders; start a configured session first",
            session.id,
            session.status
        );
    }

    let root = parse_paper_session_root(&session)?;
    let quantity = quantity_override.unwrap_or(default_session_order_quantity(&session)?).max(1);
    let contract = QuarterlyRollPolicy::new(config.strategy.roll_days_before_expiry)
        .front_month_for(root, Utc::now());
    let mut trading_session =
        IbkrTradingSession::new(build_ibkr_gateway_config(config), session.environment)?;
    match trading_session.submit_market_order(contract, side, quantity) {
        Ok(submission) => {
            repository.update_paper_trading_session_status(
                session.id,
                PaperTradingSessionStatus::Running,
                None,
            )?;
            repository.record_paper_trading_session_event(
                session.id,
                PaperTradingEventLevel::Info,
                &format_order_submission_event(&submission),
            )?;
            Ok(submission)
        }
        Err(error) => {
            repository.record_paper_trading_session_event(
                session.id,
                PaperTradingEventLevel::Error,
                &format!("Order routing failed: {error}"),
            )?;
            Err(error)
        }
    }
}

fn load_required_paper_session(
    repository: &SqliteRepository,
    session_id: i64,
) -> Result<StoredPaperTradingSession> {
    repository
        .load_paper_trading_session(session_id)?
        .ok_or_else(|| anyhow::anyhow!("paper session {session_id} was not found"))
}

fn load_session_strategy_manifest(session: &StoredPaperTradingSession) -> Result<StrategyManifest> {
    serde_json::from_str::<StrategyManifest>(&session.strategy_config_json)
        .with_context(|| format!("paper session {} has invalid strategy manifest JSON", session.id))
}

fn parse_paper_session_root(session: &StoredPaperTradingSession) -> Result<ContractRoot> {
    match session.root.trim().to_ascii_uppercase().as_str() {
        "MES" => Ok(ContractRoot::Mes),
        "MNQ" => Ok(ContractRoot::Mnq),
        other => bail!("paper session {} uses unsupported root '{other}'", session.id),
    }
}

fn parse_paper_session_timeframe(session: &StoredPaperTradingSession) -> Result<Timeframe> {
    match session.timeframe.trim().to_ascii_lowercase().as_str() {
        "1m" | "one_minute" => Ok(Timeframe::OneMinute),
        "5m" | "five_minutes" => Ok(Timeframe::FiveMinutes),
        other => bail!("paper session {} uses unsupported timeframe '{other}'", session.id),
    }
}

fn ensure_runtime_starts_flat(root: ContractRoot, snapshot: &TradingAccountSnapshot) -> Result<()> {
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

fn default_session_order_quantity(session: &StoredPaperTradingSession) -> Result<i32> {
    let settings = serde_json::from_str::<SimulationSettings>(&session.simulation_settings_json)
        .with_context(|| {
            format!("paper session {} has invalid simulation settings JSON", session.id)
        })?;
    Ok(settings.order_size.max(1))
}

fn format_order_submission_event(submission: &IbkrOrderSubmission) -> String {
    let mut message = format!(
        "Submitted IBKR paper order {} {} x{} on account {} (conid {} status={})",
        display_order_side(submission.side),
        submission.contract,
        submission.quantity,
        submission.account_id,
        submission.conid,
        submission.order_status.as_deref().unwrap_or("unknown")
    );
    if !submission.warnings.is_empty() {
        message.push_str(" warnings=");
        message.push_str(&submission.warnings.join(" | "));
    }
    message
}

fn display_order_side(side: OrderSide) -> &'static str {
    match side {
        OrderSide::Buy => "BUY",
        OrderSide::Sell => "SELL",
    }
}

fn format_account_snapshot_event(snapshot: &TradingAccountSnapshot) -> String {
    format!(
        "Connected to {} {} account {} | net_liq={} cash={} positions={}",
        snapshot.provider,
        snapshot.environment,
        snapshot.account_id.as_deref().unwrap_or("unknown"),
        display_optional_money(snapshot.net_liquidation_value),
        display_optional_money(snapshot.cash_balance),
        snapshot.positions.len()
    )
}

fn print_account_snapshot(snapshot: &TradingAccountSnapshot) {
    println!("provider_snapshot:");
    println!("  connected={}", snapshot.connected);
    if let Some(account_id) = &snapshot.account_id {
        println!("  account_id={account_id}");
    }
    if let Some(net_liq) = snapshot.net_liquidation_value {
        println!("  net_liquidation_value={net_liq:.2}");
    }
    if let Some(cash_balance) = snapshot.cash_balance {
        println!("  cash_balance={cash_balance:.2}");
    }
    if let Some(realized_pnl) = snapshot.realized_pnl {
        println!("  realized_pnl={realized_pnl:.2}");
    }
    if let Some(unrealized_pnl) = snapshot.unrealized_pnl {
        println!("  unrealized_pnl={unrealized_pnl:.2}");
    }
    println!("  positions={}", snapshot.positions.len());
}

fn display_optional_money(value: Option<f64>) -> String {
    value.map(|value| format!("{value:.2}")).unwrap_or_else(|| "n/a".to_string())
}

fn stop_paper_trading_session(
    repository: &SqliteRepository,
    session_id: i64,
) -> Result<tradebot_storage::StoredPaperTradingSession> {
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

fn run_tui_replay(
    root: ContractRoot,
    timeframe: Timeframe,
    start: Option<DateTime<Utc>>,
    end: Option<DateTime<Utc>>,
    playback_ms: u64,
    source: &str,
    config: &AppConfig,
    repository: &SqliteRepository,
) -> Result<()> {
    // Keep the strategy pipeline on the imported 1m stream and let the TUI aggregate
    // those bars into slower chart timeframes for operator review.
    let request = resolve_request(source, root, Timeframe::OneMinute, start, end, repository)?;
    let bars = repository.load_market_bars(
        source,
        root,
        Timeframe::OneMinute,
        request.start,
        request.end,
    )?;
    if bars.is_empty() {
        bail!(
            "No stored bars found for {source}/{}/{}",
            root.as_str(),
            Timeframe::OneMinute.label()
        );
    }

    let default_strategy_config =
        replay_strategy_config_from_manifest(&config.strategy_manifest())?;
    let default_simulation_settings = config.replay_simulation_settings();
    let chart_timeframe = ChartTimeframe::from_source_timeframe(timeframe);
    let snapshot = repository.load_operator_snapshot()?;
    let replay_bars = bars.clone();
    let replay_request = request.clone();
    let optimizer = EvolutionOptimizerController::new(
        repository,
        replay_bars.clone(),
        replay_request.clone(),
        replay_backtest_config(config, default_simulation_settings),
    )?;
    let initial_strategy_config =
        optimizer.initial_strategy_config().unwrap_or(default_strategy_config);
    let initial_simulation_settings =
        optimizer.initial_simulation_settings().unwrap_or(default_simulation_settings);
    let replay = build_manifest_replay(
        bars,
        request,
        replay_backtest_config(config, initial_simulation_settings),
        initial_strategy_config,
    )?;

    run_replay_dashboard(
        replay,
        &snapshot,
        PlaybackSettings::from_millis(playback_ms.max(1)),
        initial_strategy_config,
        initial_simulation_settings,
        chart_timeframe,
        |strategy_config, simulation_settings, window| {
            let (window_bars, window_request) =
                replay_window_slice(&replay_bars, &replay_request, window);
            build_manifest_replay(
                window_bars,
                window_request,
                replay_backtest_config(config, *simulation_settings),
                *strategy_config,
            )
            .expect("built-in TUI strategy config should build a replay")
        },
        optimizer,
        |base_config, candidate_config, window| {
            let (window_bars, window_request) =
                replay_window_slice(&replay_bars, &replay_request, window);
            build_replay_compare_overlay(
                &window_bars,
                &window_request,
                &replay_backtest_config(config, initial_simulation_settings),
                *base_config,
                *candidate_config,
            )
        },
        |run_name| load_run_trade_quality(repository, run_name),
        |run_name| export_run_trades_csv(repository, run_name),
        || repository.load_top_optimized_strategy_results(3),
        || repository.load_recent_paper_trading_sessions(10),
        |entry| {
            create_paper_trading_session_from_optimized_strategy(
                repository,
                config,
                entry,
                config.default_paper_trading_provider(),
                config.default_paper_trading_environment(),
                "tui_leaderboard",
            )
        },
        |session_id| stop_paper_trading_session(repository, session_id),
    )
}

fn resolve_request(
    source: &str,
    root: ContractRoot,
    timeframe: Timeframe,
    start: Option<DateTime<Utc>>,
    end: Option<DateTime<Utc>>,
    repository: &SqliteRepository,
) -> Result<HistoricalDataRequest> {
    let available = repository.market_data_range(source, root, timeframe)?;
    let start = match (start, available.as_ref()) {
        (Some(start), _) => start,
        (None, Some(range)) => range.start,
        (None, None) => {
            bail!(
                "No stored bars found for {source}/{}/{}. Run import-databento first.",
                root.as_str(),
                timeframe.label()
            )
        }
    };
    let end = match (end, available.as_ref()) {
        (Some(end), _) => end,
        (None, Some(range)) => range.end,
        (None, None) => unreachable!("start branch already handled the empty case"),
    };

    if start > end {
        bail!("start must be before end");
    }

    Ok(HistoricalDataRequest { root, timeframe, start, end })
}

fn backtest_config(config: &AppConfig) -> BacktestConfig {
    BacktestConfig {
        risk_rules: config.prop_rule_settings(),
        channels: Vec::new(),
        roll_days_before_expiry: config.strategy.roll_days_before_expiry,
        simulation_settings: SimulationSettings::default(),
    }
}

fn replay_backtest_config(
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

fn with_simulation_settings(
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

fn configured_replay_channels(simulation_settings: SimulationSettings) -> Vec<DeliveryChannel> {
    if simulation_settings.execution_mode == ReplayExecutionMode::FullExecutionConstraints
        && simulation_settings.require_delivery_channel
    {
        vec![DeliveryChannel::Telegram]
    } else {
        Vec::new()
    }
}

fn build_manifest_replay(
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

fn serialize_strategy_manifest(strategy_manifest: &StrategyManifest) -> Result<String> {
    serde_json::to_string(strategy_manifest).map_err(Into::into)
}

fn strategy_manifest_for_config(strategy_config: ReplayStrategyConfig) -> Result<StrategyManifest> {
    manifest_for_replay_strategy_config(strategy_config)
}

impl<'a> EvolutionOptimizerController<'a> {
    fn new(
        repository: &'a SqliteRepository,
        bars: Vec<Bar>,
        request: HistoricalDataRequest,
        backtest_config: BacktestConfig,
    ) -> Result<Self> {
        let snapshot = repository
            .load_optimizer_state_json()?
            .map(|payload| serde_json::from_str::<OptimizationSessionSnapshot>(&payload))
            .transpose()?
            .and_then(|mut snapshot| {
                if !snapshot_matches_current_request(&request, &snapshot)
                    || !snapshot_matches_current_split_policy(&bars, &request, &snapshot)
                {
                    return None;
                }
                hydrate_snapshot_window_indices(&bars, &mut snapshot);
                if snapshot.status == OptimizationSessionStatus::Running {
                    snapshot.status = OptimizationSessionStatus::Paused;
                    snapshot.latest_status = "Recovered the previous optimizer checkpoint in a paused state. Press s to resume.".to_string();
                }
                if snapshot.session_key.is_empty() {
                    snapshot.session_key = generate_optimizer_session_key(
                        snapshot.root.as_str(),
                        snapshot.search_space.strategy_config.strategy_name(),
                    );
                }
                Some(snapshot)
            });
        let initial_strategy_config = snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.incumbent.as_ref().map(|candidate| candidate.config));
        let initial_simulation_settings =
            snapshot.as_ref().map(|snapshot| snapshot.simulation_settings);

        Ok(Self {
            repository,
            request,
            bars,
            backtest_config,
            snapshot,
            initial_strategy_config,
            initial_simulation_settings,
            runtime: None,
        })
    }

    fn initial_strategy_config(&self) -> Option<ReplayStrategyConfig> {
        self.snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.incumbent.as_ref().map(|candidate| candidate.config))
            .or(self.initial_strategy_config)
    }

    fn initial_simulation_settings(&self) -> Option<SimulationSettings> {
        self.snapshot
            .as_ref()
            .map(|snapshot| snapshot.simulation_settings)
            .or(self.initial_simulation_settings)
    }

    fn persist_snapshot(&self) -> Result<()> {
        if let Some(snapshot) = &self.snapshot {
            self.repository.save_optimizer_state_json(&serde_json::to_string(snapshot)?)?;
        }
        Ok(())
    }

    fn reuse_archive_for(
        &self,
        search_space: OptimizationSearchSpace,
        simulation_settings: SimulationSettings,
    ) -> Option<&OptimizationSessionSnapshot> {
        self.snapshot.as_ref().filter(|snapshot| {
            snapshot.search_space.strategy_config.strategy_name()
                == search_space.strategy_config.strategy_name()
                && snapshot.simulation_settings == simulation_settings
                && snapshot.search_space == search_space
                && snapshot.root == self.request.root.as_str()
                && snapshot.timeframe == self.request.timeframe.label()
                && snapshot.request_start == self.request.start
                && snapshot.request_end == self.request.end
        })
    }

    fn runtime_matches_request(
        &self,
        search_space: OptimizationSearchSpace,
        simulation_settings: SimulationSettings,
    ) -> bool {
        self.runtime.as_ref().is_some_and(|runtime| {
            runtime.search_space == search_space
                && runtime.simulation_settings == simulation_settings
        })
    }

    fn seed_candidates_for_search(
        &self,
        search_space: OptimizationSearchSpace,
    ) -> Vec<ReplayStrategyConfig> {
        let Some(snapshot) = &self.snapshot else {
            return Vec::new();
        };
        if snapshot.search_space.strategy_config.strategy_name()
            != search_space.strategy_config.strategy_name()
        {
            return Vec::new();
        }

        let mut seeds = Vec::new();
        if let Some(incumbent) = &snapshot.incumbent {
            seeds.push(incumbent.config);
        }
        seeds.extend(snapshot.elite_candidates.iter().map(|candidate| candidate.config));
        seeds
    }

    fn build_runtime(
        &self,
        search_space: OptimizationSearchSpace,
        simulation_settings: SimulationSettings,
        continue_snapshot: Option<&OptimizationSessionSnapshot>,
    ) -> Result<EvolutionRuntime> {
        let (optimization_window, validation_window, test_window) = walk_forward_windows(
            &self.bars,
            &self.request,
            search_space.walk_forward_training_percent,
        )?;
        let validation_slices =
            split_walk_forward_window(&validation_window, search_space.validation_slice_count);
        let generation_budget = search_space.candidate_budget.count();
        let survivor_budget = optimization_stage_two_survivor_count(generation_budget);
        let seed_candidates = self.seed_candidates_for_search(search_space);
        let mut rng_seed = optimization_seed(&search_space);
        fold_usize(&mut rng_seed, generation_budget);
        let population = build_generation_population(
            search_space,
            generation_budget,
            &mut rng_seed,
            &seed_candidates,
        );

        Ok(EvolutionRuntime {
            session_key: continue_snapshot
                .map(|snapshot| snapshot.session_key.clone())
                .filter(|session_key| !session_key.is_empty())
                .unwrap_or_else(|| {
                    generate_optimizer_session_key(
                        self.request.root.as_str(),
                        search_space.strategy_config.strategy_name(),
                    )
                }),
            search_space,
            simulation_settings,
            optimization_window,
            validation_window,
            test_window,
            validation_slices,
            generation: continue_snapshot
                .map_or(1, |snapshot| snapshot.generation.saturating_add(1)),
            total_evaluations: continue_snapshot.map_or(0, |snapshot| snapshot.total_evaluations),
            survivor_budget,
            rng_seed,
            session_started_at: Instant::now(),
            generation_started_at: Instant::now(),
            incumbent: continue_snapshot.and_then(|snapshot| snapshot.incumbent.clone()),
            elite_archive: continue_snapshot
                .map(|snapshot| snapshot.elite_candidates.clone())
                .unwrap_or_default(),
            convergence: continue_snapshot
                .map(|snapshot| snapshot.convergence.clone())
                .unwrap_or_default(),
            phase: EvolutionPhase::Screening {
                population,
                training_summaries: Vec::with_capacity(generation_budget),
                next_index: 0,
            },
        })
    }

    fn refresh_snapshot(
        &mut self,
        status: OptimizationSessionStatus,
        current_phase: impl Into<String>,
        latest_status: impl Into<String>,
        generation_progress: usize,
    ) -> Result<OptimizationSessionSnapshot> {
        let runtime =
            self.runtime.as_ref().expect("runtime should exist while refreshing snapshot");
        let elapsed = runtime.session_started_at.elapsed().as_secs_f64();
        let evaluations_per_second =
            if elapsed <= f64::EPSILON { 0.0 } else { runtime.total_evaluations as f64 / elapsed };
        let snapshot = OptimizationSessionSnapshot {
            session_key: runtime.session_key.clone(),
            status,
            root: self.request.root.as_str().to_string(),
            timeframe: self.request.timeframe.label().to_string(),
            request_start: self.request.start,
            request_end: self.request.end,
            search_space: runtime.search_space,
            simulation_settings: runtime.simulation_settings,
            optimization_window: runtime.optimization_window.window.clone(),
            validation_window: runtime.validation_window.window.clone(),
            test_window: runtime.test_window.window.clone(),
            generation: runtime.generation,
            generation_budget: runtime.search_space.candidate_budget.count(),
            generation_progress,
            total_evaluations: runtime.total_evaluations,
            evaluations_per_second,
            survivor_budget: runtime.survivor_budget,
            current_phase: current_phase.into(),
            latest_status: latest_status.into(),
            incumbent: runtime.incumbent.clone(),
            elite_candidates: runtime.elite_archive.clone(),
            convergence: runtime.convergence.clone(),
        };
        self.snapshot = Some(snapshot.clone());
        self.persist_snapshot()?;
        Ok(snapshot)
    }
}

impl ReplayOptimizer for EvolutionOptimizerController<'_> {
    fn snapshot(&self) -> Option<OptimizationSessionSnapshot> {
        self.snapshot.clone()
    }

    fn start_or_resume(
        &mut self,
        search_space: OptimizationSearchSpace,
        simulation_settings: SimulationSettings,
    ) -> Result<OptimizationSessionSnapshot> {
        validate_trade_management_search_space(&search_space)?;

        let restarting_with_new_settings = self.runtime.is_some()
            && !self.runtime_matches_request(search_space, simulation_settings);

        if self.runtime.is_none() || restarting_with_new_settings {
            let reusable = self.reuse_archive_for(search_space, simulation_settings).cloned();
            self.runtime =
                Some(self.build_runtime(search_space, simulation_settings, reusable.as_ref())?);
        }

        let latest_status = if restarting_with_new_settings {
            format!(
                "Started a fresh search with the current settings. Screening {} candidates on the training window.",
                search_space.candidate_budget.count()
            )
        } else {
            format!(
                "Generation {} started. Screening {} candidates on the training window.",
                self.runtime.as_ref().map(|runtime| runtime.generation).unwrap_or(0),
                search_space.candidate_budget.count()
            )
        };

        self.refresh_snapshot(
            OptimizationSessionStatus::Running,
            "generation_screen",
            latest_status,
            0,
        )
    }

    fn pause(&mut self) -> Result<OptimizationSessionSnapshot> {
        if self.runtime.is_none() && self.snapshot.is_some() {
            let mut snapshot = self.snapshot.clone().expect("checked above");
            snapshot.status = OptimizationSessionStatus::Paused;
            snapshot.latest_status =
                "Optimizer paused. Replay the incumbent or press s to resume.".to_string();
            self.snapshot = Some(snapshot.clone());
            self.persist_snapshot()?;
            return Ok(snapshot);
        }

        let (phase, generation_progress) = match self.runtime.as_ref().map(|runtime| &runtime.phase)
        {
            Some(EvolutionPhase::Screening { next_index, .. }) => {
                ("generation_screen", *next_index)
            }
            Some(EvolutionPhase::Validation { next_index, survivors, .. }) => (
                "generation_validation",
                self.runtime.as_ref().map_or(0, |runtime| {
                    runtime.search_space.candidate_budget.count()
                        + (*next_index).min(survivors.len())
                }),
            ),
            None => ("idle", 0),
        };

        self.refresh_snapshot(
            OptimizationSessionStatus::Paused,
            phase,
            "Optimizer paused. Replay the incumbent or press s to resume.".to_string(),
            generation_progress,
        )
    }

    fn step(&mut self) -> Result<Option<OptimizationSessionSnapshot>> {
        if self.runtime.is_none() {
            return Ok(None);
        }
        let Some(snapshot) = self.snapshot.as_ref() else {
            return Ok(None);
        };
        if snapshot.status != OptimizationSessionStatus::Running {
            return Ok(None);
        }

        let mut generation_completed = false;
        let (phase_label, latest_status, generation_progress, next_phase) = {
            let runtime = self.runtime.as_mut().expect("checked above");
            match &mut runtime.phase {
                EvolutionPhase::Screening { population, training_summaries, next_index } => {
                    if *next_index < population.len() {
                        let candidate_index = *next_index;
                        let config = population[candidate_index];
                        let summary = evaluate_training_objective(
                            candidate_index,
                            config,
                            &runtime.optimization_window,
                            &self.backtest_config,
                            &runtime.search_space,
                            &runtime.simulation_settings,
                        )?;
                        training_summaries.push(summary);
                        *next_index += 1;
                        runtime.total_evaluations += 1;
                        (
                            "generation_screen".to_string(),
                            format!(
                                "Generation {} screening {}/{} training candidates.",
                                runtime.generation,
                                *next_index,
                                population.len()
                            ),
                            *next_index,
                            None,
                        )
                    } else {
                        let survivors =
                            top_training_survivors(training_summaries, runtime.survivor_budget)
                                .into_iter()
                                .map(|summary| GenerationSurvivor {
                                    candidate_index: summary.candidate_index,
                                    config: population[summary.candidate_index],
                                })
                                .collect::<Vec<_>>();
                        (
                            "generation_validation".to_string(),
                            format!(
                                "Generation {} validating the top {} survivors on validation/test windows.",
                                runtime.generation,
                                runtime.survivor_budget.min(population.len())
                            ),
                            runtime.search_space.candidate_budget.count(),
                            Some(EvolutionPhase::Validation {
                                population: population.clone(),
                                training_summaries: training_summaries.clone(),
                                survivors,
                                evaluated: Vec::new(),
                                next_index: 0,
                            }),
                        )
                    }
                }
                EvolutionPhase::Validation {
                    population: _population,
                    training_summaries,
                    survivors,
                    evaluated,
                    next_index,
                } => {
                    if *next_index < survivors.len() {
                        let survivor = survivors[*next_index].clone();
                        let mut candidate = evaluate_candidate(
                            survivor.candidate_index,
                            survivor.config,
                            &runtime.optimization_window,
                            &runtime.validation_window,
                            &runtime.test_window,
                            &runtime.validation_slices,
                            &self.backtest_config,
                            &runtime.search_space,
                            &runtime.simulation_settings,
                        )?;
                        candidate.training_rank = training_rank_for_candidate(
                            training_summaries,
                            candidate.candidate_index,
                        );
                        evaluated.push(candidate.clone());
                        runtime.total_evaluations += 1;
                        *next_index += 1;

                        let candidate_view =
                            optimization_candidate_record(candidate, &runtime.search_space);
                        merge_candidate_into_archive(
                            &mut runtime.elite_archive,
                            candidate_view,
                            runtime.search_space.mode,
                        );
                        runtime.incumbent = runtime.elite_archive.first().cloned();

                        (
                            "generation_validation".to_string(),
                            format!(
                                "Generation {} fully evaluated {}/{} survivors.",
                                runtime.generation,
                                *next_index,
                                survivors.len()
                            ),
                            runtime.search_space.candidate_budget.count() + *next_index,
                            None,
                        )
                    } else {
                        evaluated.sort_by(compare_validation_candidates);
                        let best_score = evaluated
                            .first()
                            .map(|candidate| candidate.validation_score)
                            .unwrap_or(0.0);
                        let incumbent_score = runtime
                            .elite_archive
                            .first()
                            .map(|candidate| candidate.validation_score)
                            .unwrap_or(best_score);
                        let median_score = if evaluated.is_empty() {
                            0.0
                        } else {
                            evaluated[evaluated.len() / 2].validation_score
                        };
                        let best_objective = evaluated
                            .first()
                            .map(|candidate| candidate.validation_objective_value)
                            .unwrap_or(0.0);
                        runtime.convergence.push(OptimizationGenerationPoint {
                            generation: runtime.generation,
                            best_validation_score: best_score,
                            median_validation_score: median_score,
                            best_validation_objective: best_objective,
                            incumbent_validation_score: incumbent_score,
                        });
                        generation_completed = true;

                        let seed_candidates = runtime
                            .elite_archive
                            .iter()
                            .map(|candidate| candidate.config)
                            .collect::<Vec<_>>();
                        runtime.generation = runtime.generation.saturating_add(1);
                        runtime.generation_started_at = Instant::now();
                        let population = build_generation_population(
                            runtime.search_space,
                            runtime.search_space.candidate_budget.count(),
                            &mut runtime.rng_seed,
                            &seed_candidates,
                        );
                        (
                            "generation_screen".to_string(),
                            format!(
                                "Generation {} ready. The incumbent archive has {} candidates.",
                                runtime.generation,
                                runtime.elite_archive.len()
                            ),
                            0,
                            Some(EvolutionPhase::Screening {
                                population,
                                training_summaries: Vec::with_capacity(
                                    runtime.search_space.candidate_budget.count(),
                                ),
                                next_index: 0,
                            }),
                        )
                    }
                }
            }
        };

        if let Some(next_phase) = next_phase {
            self.runtime.as_mut().expect("checked above").phase = next_phase;
        }

        if generation_completed {
            let records = {
                let runtime = self.runtime.as_mut().expect("checked above");
                persist_completed_generation_artifacts(
                    self.repository,
                    runtime,
                    &self.backtest_config,
                )?;
                optimized_strategy_result_records(runtime)?
            };
            persist_strategy_leaderboard_entries(self.repository, &records)?;
        }

        let snapshot = self.refresh_snapshot(
            OptimizationSessionStatus::Running,
            phase_label,
            latest_status,
            generation_progress,
        )?;
        Ok(Some(snapshot))
    }
}

fn evaluate_training_objective(
    candidate_index: usize,
    config: ReplayStrategyConfig,
    optimization_window: &WalkForwardWindow,
    backtest_config: &BacktestConfig,
    search_space: &OptimizationSearchSpace,
    simulation_settings: &SimulationSettings,
) -> Result<TrainingObjectiveSummary> {
    let optimization_raw_strategy = collect_raw_strategy_signals(
        &optimization_window.bars,
        backtest_config.roll_days_before_expiry,
        simulation_settings.max_contracts.max(1),
        simulation_settings.daily_loss_limit.max(0.0),
        config,
    );

    let objective_value = if search_space.mode == OptimizationMode::StrategyOnly {
        optimization_raw_strategy.raw_signal_count as f64
    } else {
        let candidate_backtest_config =
            with_simulation_settings(backtest_config, *simulation_settings);
        let mut optimization_replay = build_manifest_replay(
            optimization_window.bars.clone(),
            optimization_window.request.clone(),
            candidate_backtest_config,
            config,
        )?;
        while optimization_replay.step()? {}
        let optimization_report = optimization_replay.report();
        optimization_score(search_space, &optimization_report, &optimization_raw_strategy)
    };

    Ok(TrainingObjectiveSummary { candidate_index, objective_value })
}

fn evaluate_candidate(
    candidate_index: usize,
    config: ReplayStrategyConfig,
    optimization_window: &WalkForwardWindow,
    validation_window: &WalkForwardWindow,
    test_window: &WalkForwardWindow,
    validation_slices: &[WalkForwardWindow],
    backtest_config: &BacktestConfig,
    search_space: &OptimizationSearchSpace,
    simulation_settings: &SimulationSettings,
) -> Result<EvaluatedCandidate> {
    let optimization_raw_strategy = collect_raw_strategy_signals(
        &optimization_window.bars,
        backtest_config.roll_days_before_expiry,
        simulation_settings.max_contracts.max(1),
        simulation_settings.daily_loss_limit.max(0.0),
        config,
    );
    let validation_raw_strategy = collect_raw_strategy_signals(
        &validation_window.bars,
        backtest_config.roll_days_before_expiry,
        simulation_settings.max_contracts.max(1),
        simulation_settings.daily_loss_limit.max(0.0),
        config,
    );

    let candidate_backtest_config = with_simulation_settings(backtest_config, *simulation_settings);
    let mut optimization_replay = build_manifest_replay(
        optimization_window.bars.clone(),
        optimization_window.request.clone(),
        candidate_backtest_config,
        config,
    )?;
    while optimization_replay.step()? {}
    let optimization_report = optimization_replay.report();
    let training_objective_value =
        optimization_score(search_space, &optimization_report, &optimization_raw_strategy);

    let validation_backtest_config =
        with_simulation_settings(backtest_config, *simulation_settings);
    let mut validation_replay = build_manifest_replay(
        validation_window.bars.clone(),
        validation_window.request.clone(),
        validation_backtest_config,
        config,
    )?;
    while validation_replay.step()? {}
    let validation_report = validation_replay.report();
    let validation_objective_value =
        optimization_score(search_space, &validation_report, &validation_raw_strategy);
    let validation_stability = evaluate_validation_stability(
        validation_slices,
        search_space,
        backtest_config,
        simulation_settings,
        config,
    )?;
    let validation_score = validation_ranking_score(
        search_space,
        validation_objective_value,
        &validation_report,
        &validation_stability,
    );

    let test_backtest_config = with_simulation_settings(backtest_config, *simulation_settings);
    let mut test_replay = build_manifest_replay(
        test_window.bars.clone(),
        test_window.request.clone(),
        test_backtest_config,
        config,
    )?;
    while test_replay.step()? {}
    let test_report = test_replay.report();
    let test_raw_strategy = collect_raw_strategy_signals(
        &test_window.bars,
        backtest_config.roll_days_before_expiry,
        simulation_settings.max_contracts.max(1),
        simulation_settings.daily_loss_limit.max(0.0),
        config,
    );
    let test_objective_value = optimization_score(search_space, &test_report, &test_raw_strategy);

    Ok(EvaluatedCandidate {
        candidate_index,
        config,
        optimization_report,
        optimization_raw_strategy,
        training_objective_value,
        validation_report,
        validation_raw_strategy,
        validation_objective_value,
        validation_score,
        validation_stability,
        test_report,
        test_raw_strategy,
        test_objective_value,
        training_rank: 0,
    })
}

fn compare_validation_candidates(
    left: &EvaluatedCandidate,
    right: &EvaluatedCandidate,
) -> Ordering {
    right
        .validation_score
        .total_cmp(&left.validation_score)
        .then_with(|| left.candidate_index.cmp(&right.candidate_index))
}

fn top_training_survivors(
    training_summaries: &[TrainingObjectiveSummary],
    survivor_count: usize,
) -> Vec<TrainingObjectiveSummary> {
    let mut sorted = training_summaries.to_vec();
    sorted.sort_by(|left, right| {
        right
            .objective_value
            .total_cmp(&left.objective_value)
            .then_with(|| left.candidate_index.cmp(&right.candidate_index))
    });
    sorted.truncate(survivor_count.min(sorted.len()));
    sorted
}

fn optimization_stage_two_survivor_count(total_candidates: usize) -> usize {
    if total_candidates <= OPTIMIZATION_KEEP_COUNT {
        return total_candidates;
    }

    integer_sqrt(total_candidates)
        .clamp(OPTIMIZATION_STAGE_TWO_MIN_SURVIVORS, OPTIMIZATION_STAGE_TWO_MAX_SURVIVORS)
        .min(total_candidates)
}

fn integer_sqrt(value: usize) -> usize {
    (value as f64).sqrt().floor() as usize
}

fn training_rank_for_candidate(
    training_objectives: &[TrainingObjectiveSummary],
    candidate_index: usize,
) -> usize {
    let Some(candidate_summary) =
        training_objectives.iter().find(|summary| summary.candidate_index == candidate_index)
    else {
        return 0;
    };

    1 + training_objectives
        .iter()
        .filter(|summary| {
            summary.objective_value.total_cmp(&candidate_summary.objective_value)
                == Ordering::Greater
                || (summary.objective_value.total_cmp(&candidate_summary.objective_value)
                    == Ordering::Equal
                    && summary.candidate_index < candidate_index)
        })
        .count()
}

fn random_candidate_config(
    search_space: OptimizationSearchSpace,
    seed: &mut u64,
) -> ReplayStrategyConfig {
    optimizer_strategy::random_candidate_config(search_space, seed)
}

fn build_generation_population(
    search_space: OptimizationSearchSpace,
    generation_budget: usize,
    seed: &mut u64,
    seed_candidates: &[ReplayStrategyConfig],
) -> Vec<ReplayStrategyConfig> {
    let target_len = generation_budget.max(1);
    let mut population = Vec::with_capacity(target_len);
    let mut seen = BTreeSet::new();
    let normalized_seed_candidates = seed_candidates
        .iter()
        .copied()
        .map(|candidate| normalize_candidate_to_search_space(search_space, candidate))
        .collect::<Vec<_>>();

    for candidate in std::iter::once(search_space.initial_guess_config())
        .chain(normalized_seed_candidates.iter().copied())
    {
        if remember_candidate(&mut seen, candidate) {
            population.push(candidate);
        }
        if population.len() >= target_len {
            return population;
        }
    }

    while population.len() < target_len {
        let candidate = if normalized_seed_candidates.is_empty() {
            normalize_candidate_to_search_space(
                search_space,
                random_candidate_config(search_space, seed),
            )
        } else {
            *seed = next_random(*seed);
            match (*seed as usize) % 10 {
                0 | 1 => normalize_candidate_to_search_space(
                    search_space,
                    random_candidate_config(search_space, seed),
                ),
                2 | 3 | 4 | 5 => {
                    let parent = normalized_seed_candidates
                        [(*seed as usize) % normalized_seed_candidates.len()];
                    normalize_candidate_to_search_space(
                        search_space,
                        mutate_candidate(search_space, parent, seed),
                    )
                }
                _ => {
                    let left = normalized_seed_candidates
                        [(*seed as usize) % normalized_seed_candidates.len()];
                    *seed = next_random(*seed);
                    let right = normalized_seed_candidates
                        [(*seed as usize) % normalized_seed_candidates.len()];
                    normalize_candidate_to_search_space(
                        search_space,
                        mutate_candidate(
                            search_space,
                            crossover_candidate(search_space, left, right, seed),
                            seed,
                        ),
                    )
                }
            }
        };
        if remember_candidate(&mut seen, candidate) {
            population.push(candidate);
        }
    }

    population
}

fn normalize_candidate_to_search_space(
    search_space: OptimizationSearchSpace,
    candidate: ReplayStrategyConfig,
) -> ReplayStrategyConfig {
    optimizer_strategy::normalize_candidate_to_search_space(search_space, candidate)
}

fn validate_trade_management_search_space(search_space: &OptimizationSearchSpace) -> Result<()> {
    optimizer_strategy::validate_strategy_search_space(search_space)?;
    if !optimizer_strategy::uses_common_trade_management(search_space) {
        return Ok(());
    }

    let (_, stop_max) = search_space.stop_loss_points.normalized();
    if stop_max <= f64::EPSILON {
        bail!("Stop loss range must allow positive values.");
    }

    if feasible_reward_multiple_bounds(search_space).is_none() {
        bail!(
            "Reward multiple range does not allow any target-to-stop ratio between {:.2}x and {:.2}x. Widen the reward-multiple range or move it back inside the healthy band.",
            MIN_EXIT_REWARD_TO_RISK_RATIO,
            MAX_EXIT_REWARD_TO_RISK_RATIO
        );
    }

    Ok(())
}

#[cfg(test)]
fn normalize_trade_management(
    stop_loss_points: f64,
    reward_multiple: f64,
    search_space: OptimizationSearchSpace,
) -> tradebot_strategy_sdk::TradeManagementConfig {
    let (stop_min, stop_max) = search_space.stop_loss_points.normalized();
    let (reward_min, reward_max) = feasible_reward_multiple_bounds(&search_space)
        .unwrap_or_else(|| search_space.reward_multiple.normalized());
    let normalized_stop = stop_loss_points.clamp(stop_min.max(0.0), stop_max.max(0.0)).max(0.0);
    let normalized_reward = reward_multiple.clamp(reward_min, reward_max.max(reward_min)).max(0.0);

    tradebot_strategy_sdk::TradeManagementConfig {
        stop_loss_points: normalized_stop,
        reward_multiple: normalized_reward,
    }
}

fn feasible_reward_multiple_bounds(search_space: &OptimizationSearchSpace) -> Option<(f64, f64)> {
    let (reward_min, reward_max) = search_space.reward_multiple.normalized();
    let bounded_min = reward_min.max(MIN_EXIT_REWARD_TO_RISK_RATIO);
    let bounded_max = reward_max.min(MAX_EXIT_REWARD_TO_RISK_RATIO);

    if bounded_min <= bounded_max {
        Some((bounded_min.max(0.0), bounded_max.max(0.0)))
    } else {
        None
    }
}

fn remember_candidate(seen: &mut BTreeSet<String>, candidate: ReplayStrategyConfig) -> bool {
    let Ok(signature) = strategy_config_signature(candidate) else {
        return true;
    };
    seen.insert(signature)
}

fn strategy_config_signature(candidate: ReplayStrategyConfig) -> Result<String> {
    serialize_strategy_manifest(&strategy_manifest_for_config(candidate)?)
}

fn generate_optimizer_session_key(root: &str, strategy_name: &str) -> String {
    format!(
        "{}-{}-{}",
        root.to_lowercase(),
        strategy_name,
        Utc::now().timestamp_nanos_opt().unwrap_or_default()
    )
}

fn crossover_candidate(
    search_space: OptimizationSearchSpace,
    left: ReplayStrategyConfig,
    right: ReplayStrategyConfig,
    seed: &mut u64,
) -> ReplayStrategyConfig {
    optimizer_strategy::crossover_candidate(search_space, left, right, seed)
}

fn mutate_candidate(
    search_space: OptimizationSearchSpace,
    candidate: ReplayStrategyConfig,
    seed: &mut u64,
) -> ReplayStrategyConfig {
    optimizer_strategy::mutate_candidate(search_space, candidate, seed)
}

fn walk_forward_windows(
    bars: &[Bar],
    request: &HistoricalDataRequest,
    training_percent: usize,
) -> Result<(WalkForwardWindow, WalkForwardWindow, WalkForwardWindow)> {
    if bars.len() < 6 {
        bail!("Need at least 6 bars to run train/validation/test optimization.");
    }

    let test_start_index = final_calendar_months_start_index(bars, DEFAULT_TEST_WINDOW_MONTHS)
        .ok_or_else(|| {
            anyhow::anyhow!(
                "Could not reserve the final {} calendar months for test.",
                DEFAULT_TEST_WINDOW_MONTHS
            )
        })?;
    if test_start_index == 0 {
        bail!(
            "Need bars before the final {} calendar months so separate training and validation windows can be reserved.",
            DEFAULT_TEST_WINDOW_MONTHS
        );
    }

    let (pre_test_bars, test_bars) = bars.split_at(test_start_index);
    if pre_test_bars.len() < 2 || test_bars.is_empty() {
        bail!(
            "Optimization requires non-empty training, validation, and final-{}-months test windows.",
            DEFAULT_TEST_WINDOW_MONTHS
        );
    }

    let training_percent = training_percent.clamp(10, 90);
    let split_index =
        ((pre_test_bars.len() * training_percent) / 100).clamp(1, pre_test_bars.len() - 1);
    let training_window = build_walk_forward_window(request, bars, 0, split_index);
    let validation_window = build_walk_forward_window(request, bars, split_index, test_start_index);
    let test_window = build_walk_forward_window(request, bars, test_start_index, bars.len());

    if training_window.bars.is_empty()
        || validation_window.bars.is_empty()
        || test_window.bars.is_empty()
    {
        bail!("Walk-forward split produced an empty training, validation, or test window.");
    }

    if training_window.end_index_exclusive > validation_window.start_index
        || validation_window.end_index_exclusive > test_window.start_index
    {
        bail!("Walk-forward split must produce disjoint training, validation, and test windows.");
    }

    Ok((training_window, validation_window, test_window))
}

fn final_calendar_months_start_index(bars: &[Bar], month_count: usize) -> Option<usize> {
    if month_count == 0 {
        return Some(bars.len());
    }

    let mut distinct_months = Vec::with_capacity(month_count);
    for bar in bars.iter().rev() {
        let current_month = (bar.timestamp.year(), bar.timestamp.month());
        if distinct_months.last().copied() != Some(current_month) {
            distinct_months.push(current_month);
            if distinct_months.len() == month_count {
                return bars.iter().position(|candidate| {
                    candidate.timestamp.year() == current_month.0
                        && candidate.timestamp.month() == current_month.1
                });
            }
        }
    }

    None
}

fn hydrate_snapshot_window_indices(bars: &[Bar], snapshot: &mut OptimizationSessionSnapshot) {
    hydrate_window_indices(bars, &mut snapshot.optimization_window);
    hydrate_window_indices(bars, &mut snapshot.validation_window);
    hydrate_window_indices(bars, &mut snapshot.test_window);
}

fn snapshot_matches_current_split_policy(
    bars: &[Bar],
    request: &HistoricalDataRequest,
    snapshot: &OptimizationSessionSnapshot,
) -> bool {
    let Ok((training, validation, test)) =
        walk_forward_windows(bars, request, snapshot.search_space.walk_forward_training_percent)
    else {
        return false;
    };

    same_window(&snapshot.optimization_window, &training.window)
        && same_window(&snapshot.validation_window, &validation.window)
        && same_window(&snapshot.test_window, &test.window)
}

fn snapshot_matches_current_request(
    request: &HistoricalDataRequest,
    snapshot: &OptimizationSessionSnapshot,
) -> bool {
    snapshot.root == request.root.as_str()
        && snapshot.timeframe == request.timeframe.label()
        && snapshot.request_start == request.start
        && snapshot.request_end == request.end
}

fn same_window(left: &OptimizationWindow, right: &OptimizationWindow) -> bool {
    left.start == right.start
        && left.end == right.end
        && left.start_index == right.start_index
        && left.end_index_exclusive == right.end_index_exclusive
}

fn hydrate_window_indices(bars: &[Bar], window: &mut OptimizationWindow) {
    if window.end_index_exclusive > window.start_index && window.end_index_exclusive <= bars.len() {
        return;
    }

    let Some(start_index) = bars.iter().position(|bar| bar.timestamp == window.start) else {
        return;
    };
    let Some(end_index) = bars.iter().rposition(|bar| bar.timestamp == window.end) else {
        return;
    };

    if start_index <= end_index {
        window.start_index = start_index;
        window.end_index_exclusive = end_index + 1;
    }
}

fn build_walk_forward_window(
    request: &HistoricalDataRequest,
    source_bars: &[Bar],
    start_index: usize,
    end_index_exclusive: usize,
) -> WalkForwardWindow {
    let bars = source_bars[start_index..end_index_exclusive].to_vec();
    let start = bars.first().map(|bar| bar.timestamp).unwrap_or(request.start);
    let end = bars.last().map(|bar| bar.timestamp).unwrap_or(request.end);

    WalkForwardWindow {
        request: HistoricalDataRequest {
            root: request.root,
            timeframe: request.timeframe,
            start,
            end,
        },
        window: optimization_window(&bars, start_index, end_index_exclusive),
        bars,
        start_index,
        end_index_exclusive,
    }
}

fn optimization_window(
    bars: &[Bar],
    start_index: usize,
    end_index_exclusive: usize,
) -> OptimizationWindow {
    let Some(first_bar) = bars.first() else {
        return OptimizationWindow {
            start: Utc::now(),
            end: Utc::now(),
            label: "No bars".to_string(),
            start_index,
            end_index_exclusive,
        };
    };
    let Some(last_bar) = bars.last() else {
        return OptimizationWindow {
            start: Utc::now(),
            end: Utc::now(),
            label: "No bars".to_string(),
            start_index,
            end_index_exclusive,
        };
    };

    OptimizationWindow {
        start: first_bar.timestamp,
        end: last_bar.timestamp,
        label: format!(
            "{} -> {} ({} bars)",
            first_bar.timestamp.format("%Y-%m-%d %H:%M"),
            last_bar.timestamp.format("%Y-%m-%d %H:%M"),
            bars.len()
        ),
        start_index,
        end_index_exclusive,
    }
}

fn replay_window_slice(
    bars: &[Bar],
    request: &HistoricalDataRequest,
    window: Option<&OptimizationWindow>,
) -> (Vec<Bar>, HistoricalDataRequest) {
    let Some(window) = window else {
        return (bars.to_vec(), request.clone());
    };

    // Prefer persisted index ranges when they are available so Replay uses the exact same bars
    // the optimizer ranked, even after pause/resume or app restart.
    if window.end_index_exclusive > window.start_index && window.end_index_exclusive <= bars.len() {
        let window_bars = bars[window.start_index..window.end_index_exclusive].to_vec();
        if let (Some(first_bar), Some(last_bar)) = (window_bars.first(), window_bars.last()) {
            let start = first_bar.timestamp;
            let end = last_bar.timestamp;
            return (
                window_bars,
                HistoricalDataRequest {
                    root: request.root,
                    timeframe: request.timeframe,
                    start,
                    end,
                },
            );
        }
    }

    let window_bars = bars
        .iter()
        .filter(|bar| bar.timestamp >= window.start && bar.timestamp <= window.end)
        .cloned()
        .collect::<Vec<_>>();
    if let (Some(first_bar), Some(last_bar)) = (window_bars.first(), window_bars.last()) {
        let start = first_bar.timestamp;
        let end = last_bar.timestamp;
        (
            window_bars,
            HistoricalDataRequest { root: request.root, timeframe: request.timeframe, start, end },
        )
    } else {
        (bars.to_vec(), request.clone())
    }
}

fn optimization_score(
    search_space: &OptimizationSearchSpace,
    report: &BacktestReport,
    raw_strategy: &RawStrategySummary,
) -> f64 {
    if search_space.mode == OptimizationMode::StrategyOnly {
        return raw_strategy.raw_signal_count as f64;
    }

    match search_space.objective {
        OptimizationObjective::MostSignals => report.metrics.generated_signals as f64,
        OptimizationObjective::HighestValidationNetPnl => report.metrics.realized_pnl,
        OptimizationObjective::BestValidationPnlToDrawdown => {
            let realized_pnl = report.metrics.realized_pnl;
            let max_drawdown = report.metrics.max_drawdown;
            if max_drawdown <= 0.0 { realized_pnl } else { realized_pnl / max_drawdown }
        }
        OptimizationObjective::HighestValidationSuccessRate => {
            let closed_trades = report.metrics.closed_trades;
            if closed_trades == 0 {
                0.0
            } else {
                let win_rate = report_win_rate(report);
                let trade_floor_bonus = (closed_trades.min(20) as f64) / 20.0;
                win_rate + trade_floor_bonus
            }
        }
    }
}

fn validation_ranking_score(
    search_space: &OptimizationSearchSpace,
    objective_value: f64,
    report: &BacktestReport,
    stability: &ValidationStabilitySummary,
) -> f64 {
    let trade_floor_shortfall = validation_trade_floor_shortfall(
        report.metrics.closed_trades,
        search_space.min_validation_closed_trades,
    );
    let stability_penalty = (100.0 - stability.stability_score).max(0.0) / 100.0;

    match (search_space.mode, search_space.objective) {
        (OptimizationMode::StrategyOnly, _) => objective_value - (stability_penalty * 10.0),
        (OptimizationMode::ExecutionAware, OptimizationObjective::MostSignals) => {
            objective_value - (trade_floor_shortfall * 10.0) - (stability_penalty * 5.0)
        }
        (OptimizationMode::ExecutionAware, OptimizationObjective::HighestValidationNetPnl) => {
            objective_value - (trade_floor_shortfall * 50.0) - (stability_penalty * 20.0)
        }
        (OptimizationMode::ExecutionAware, OptimizationObjective::BestValidationPnlToDrawdown) => {
            objective_value - (trade_floor_shortfall * 2.0) - (stability_penalty * 1.0)
        }
        (OptimizationMode::ExecutionAware, OptimizationObjective::HighestValidationSuccessRate) => {
            objective_value - (trade_floor_shortfall * 35.0) - (stability_penalty * 15.0)
        }
    }
}

fn validation_trade_floor_shortfall(closed_trades: usize, min_closed_trades: usize) -> f64 {
    if min_closed_trades == 0 || closed_trades >= min_closed_trades {
        0.0
    } else {
        (min_closed_trades.saturating_sub(closed_trades) as f64) / min_closed_trades as f64
    }
}

fn split_walk_forward_window(
    window: &WalkForwardWindow,
    requested_slice_count: usize,
) -> Vec<WalkForwardWindow> {
    let slice_count = requested_slice_count.clamp(2, 6).min(window.bars.len().max(1));
    let base_len = window.bars.len() / slice_count;
    let remainder = window.bars.len() % slice_count;
    let mut slices = Vec::with_capacity(slice_count);
    let mut cursor = 0usize;

    for slice_index in 0..slice_count {
        let current_len = base_len + usize::from(slice_index < remainder);
        if current_len == 0 {
            continue;
        }

        let end = cursor + current_len;
        let bars = window.bars[cursor..end].to_vec();
        let start_at = bars.first().map(|bar| bar.timestamp).unwrap_or(window.request.start);
        let end_at = bars.last().map(|bar| bar.timestamp).unwrap_or(window.request.end);
        slices.push(WalkForwardWindow {
            request: HistoricalDataRequest {
                root: window.request.root,
                timeframe: window.request.timeframe,
                start: start_at,
                end: end_at,
            },
            window: optimization_window(
                &bars,
                window.start_index + cursor,
                window.start_index + end,
            ),
            bars,
            start_index: window.start_index + cursor,
            end_index_exclusive: window.start_index + end,
        });
        cursor = end;
    }

    slices
}

fn evaluate_validation_stability(
    slices: &[WalkForwardWindow],
    search_space: &OptimizationSearchSpace,
    backtest_config: &BacktestConfig,
    simulation_settings: &SimulationSettings,
    config: ReplayStrategyConfig,
) -> Result<ValidationStabilitySummary> {
    let mut slice_values = Vec::with_capacity(slices.len());

    for slice in slices {
        let value = if search_space.mode == OptimizationMode::StrategyOnly {
            collect_raw_strategy_signals(
                &slice.bars,
                backtest_config.roll_days_before_expiry,
                simulation_settings.max_contracts.max(1),
                simulation_settings.daily_loss_limit.max(0.0),
                config,
            )
            .raw_signal_count as f64
        } else {
            let slice_backtest_config =
                with_simulation_settings(backtest_config, *simulation_settings);
            let mut replay = build_manifest_replay(
                slice.bars.clone(),
                slice.request.clone(),
                slice_backtest_config,
                config,
            )?;
            while replay.step()? {}
            replay.report().metrics.realized_pnl
        };
        slice_values.push(value);
    }

    Ok(summarize_validation_stability(&slice_values, search_space.mode))
}

fn summarize_validation_stability(
    slice_values: &[f64],
    mode: OptimizationMode,
) -> ValidationStabilitySummary {
    if slice_values.is_empty() {
        return ValidationStabilitySummary {
            slice_count: 0,
            supporting_slices: 0,
            weak_slices: 0,
            stability_score: 0.0,
            best_slice_value: 0.0,
            worst_slice_value: 0.0,
        };
    }

    let slice_count = slice_values.len();
    let supporting_slices = match mode {
        OptimizationMode::StrategyOnly => slice_values.iter().filter(|value| **value > 0.0).count(),
        OptimizationMode::ExecutionAware => {
            slice_values.iter().filter(|value| **value > 0.0).count()
        }
    };
    let weak_slices = match mode {
        OptimizationMode::StrategyOnly => {
            slice_values.iter().filter(|value| **value <= 0.0).count()
        }
        OptimizationMode::ExecutionAware => {
            slice_values.iter().filter(|value| **value < 0.0).count()
        }
    };
    let average_value = slice_values.iter().sum::<f64>() / slice_count as f64;
    let variance = slice_values
        .iter()
        .map(|value| {
            let distance = value - average_value;
            distance * distance
        })
        .sum::<f64>()
        / slice_count as f64;
    let standard_deviation = variance.sqrt();
    let dispersion_baseline = match mode {
        OptimizationMode::StrategyOnly => average_value.abs().max(1.0),
        OptimizationMode::ExecutionAware => {
            let average_absolute =
                slice_values.iter().map(|value| value.abs()).sum::<f64>() / slice_count as f64;
            average_absolute.max(1.0)
        }
    };
    let dispersion_penalty = (standard_deviation / dispersion_baseline).min(1.5);
    let coverage_ratio = supporting_slices as f64 / slice_count as f64;
    let stability_score =
        ((coverage_ratio * 60.0) + (((1.5 - dispersion_penalty) / 1.5) * 40.0)).clamp(0.0, 100.0);

    ValidationStabilitySummary {
        slice_count,
        supporting_slices,
        weak_slices,
        stability_score,
        best_slice_value: slice_values.iter().copied().fold(f64::MIN, f64::max),
        worst_slice_value: slice_values.iter().copied().fold(f64::MAX, f64::min),
    }
}

fn collect_raw_strategy_signals(
    bars: &[Bar],
    roll_days_before_expiry: u64,
    max_contracts: i32,
    daily_loss_limit: f64,
    strategy_config: ReplayStrategyConfig,
) -> RawStrategySummary {
    let mut strategy = StrategyRegistry::default()
        .create(
            &strategy_manifest_for_config(strategy_config)
                .expect("built-in config should serialize"),
        )
        .expect("built-in config should instantiate");
    let roll_policy = QuarterlyRollPolicy::new(roll_days_before_expiry);
    let mut recent_signals = Vec::new();
    let mut markers = Vec::new();
    let risk_snapshot = RiskSnapshot::flat(max_contracts, daily_loss_limit);
    let mut raw_signal_count = 0usize;

    for bar in bars {
        let contract_chain = roll_policy.contract_chain_for(bar.root, bar.timestamp);
        let context = tradebot_strategy_sdk::StrategyContext {
            front_month: contract_chain.front_month,
            current_position: 0,
            risk_snapshot,
        };

        let Some(decision) = strategy.on_bar(&context, bar) else {
            continue;
        };
        let signal = decision.signal;

        raw_signal_count += 1;
        markers.push(ReplaySignalMarker { generated_at: signal.generated_at, side: signal.side });
        recent_signals.push(OptimizationSignalPreview {
            generated_at: signal.generated_at.format("%Y-%m-%d %H:%M").to_string(),
            side: format!("{:?}", signal.side),
            rationale: signal.rationale,
        });
        if recent_signals.len() > 5 {
            recent_signals.remove(0);
        }
    }

    RawStrategySummary { raw_signal_count, recent_signals, markers }
}

fn build_replay_compare_overlay(
    bars: &[Bar],
    _request: &HistoricalDataRequest,
    backtest_config: &BacktestConfig,
    base_config: ReplayStrategyConfig,
    candidate_config: ReplayStrategyConfig,
) -> ReplayCompareOverlay {
    // Reuse the same raw-strategy pass that powers optimization scoring so the replay overlay
    // shows the exact structural differences the optimizer ranked.
    let base_summary = collect_raw_strategy_signals(
        bars,
        backtest_config.roll_days_before_expiry,
        backtest_config.risk_rules.max_contracts,
        backtest_config.risk_rules.daily_loss_limit,
        base_config,
    );
    let candidate_summary = collect_raw_strategy_signals(
        bars,
        backtest_config.roll_days_before_expiry,
        backtest_config.risk_rules.max_contracts,
        backtest_config.risk_rules.daily_loss_limit,
        candidate_config,
    );

    ReplayCompareOverlay {
        base_label: "Previous".to_string(),
        candidate_label: "Optimized".to_string(),
        base_config,
        candidate_config,
        base_signals: base_summary.markers,
        candidate_signals: candidate_summary.markers,
    }
}

fn export_run_trades_csv(repository: &SqliteRepository, run_name: &str) -> Result<PathBuf> {
    let trades = repository.load_run_trades(run_name)?;
    let export_dir = PathBuf::from("exports");
    fs::create_dir_all(&export_dir)?;

    let output_path = export_dir.join(format!("{}-trades.csv", sanitize_filename(run_name)));
    let mut writer = csv::Writer::from_path(&output_path)?;
    writer.write_record([
        "entry_time",
        "exit_time",
        "contract",
        "side",
        "quantity",
        "entry_price",
        "exit_price",
        "gross_realized_pnl",
        "commissions_paid",
        "realized_pnl",
        "exit_reason",
    ])?;

    for trade in trades {
        writer.write_record([
            trade.entry_time,
            trade.exit_time,
            trade.contract,
            trade.side,
            trade.quantity.to_string(),
            format!("{:.2}", trade.entry_price),
            format!("{:.2}", trade.exit_price),
            format!("{:.2}", trade.gross_realized_pnl),
            format!("{:.2}", trade.commissions_paid),
            format!("{:.2}", trade.realized_pnl),
            trade.exit_reason,
        ])?;
    }

    writer.flush()?;
    Ok(output_path)
}

fn load_run_trade_quality(
    repository: &SqliteRepository,
    run_name: &str,
) -> Result<TradeQualityMetrics> {
    let trades = repository.load_run_trades(run_name)?;
    Ok(analyze_realized_pnls(trades.into_iter().map(|trade| trade.realized_pnl)))
}

fn sanitize_filename(raw: &str) -> String {
    raw.chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '-' || character == '_' {
                character
            } else {
                '_'
            }
        })
        .collect()
}

fn optimization_seed(search_space: &OptimizationSearchSpace) -> u64 {
    let mut seed = 0x9E37_79B9_7F4A_7C15_u64;

    fold_str(&mut seed, search_space.strategy_config.strategy_name());
    fold_usize(&mut seed, search_space.walk_forward_training_percent);
    fold_usize(&mut seed, search_space.validation_slice_count);
    fold_usize(&mut seed, search_space.min_validation_closed_trades);
    optimizer_strategy::fold_strategy_seed(search_space, &mut seed);
    fold_float_range(&mut seed, search_space.stop_loss_points);
    fold_float_range(&mut seed, search_space.reward_multiple);

    seed
}

fn fold_float_range(seed: &mut u64, range: OptimizationFloatRange) {
    for value in [range.min, range.max, range.guess] {
        *seed ^= value.to_bits().rotate_left(13);
        *seed = next_random(*seed);
    }
}

fn fold_usize(seed: &mut u64, value: usize) {
    *seed ^= (value as u64).rotate_left(11);
    *seed = next_random(*seed);
}

fn fold_str(seed: &mut u64, value: &str) {
    for byte in value.bytes() {
        *seed ^= (byte as u64).rotate_left(5);
        *seed = next_random(*seed);
    }
}

fn next_random(seed: u64) -> u64 {
    let mut next = seed;
    next ^= next << 13;
    next ^= next >> 7;
    next ^= next << 17;
    next
}

fn report_win_rate(report: &BacktestReport) -> f64 {
    if report.trades.is_empty() {
        return 0.0;
    }

    let winners = report.trades.iter().filter(|trade| trade.realized_pnl > 0.0).count();
    (winners as f64 / report.trades.len() as f64) * 100.0
}

fn average_trade_net_pnl(report: &BacktestReport) -> f64 {
    if report.trades.is_empty() {
        return 0.0;
    }

    report.trades.iter().map(|trade| trade.realized_pnl).sum::<f64>() / report.trades.len() as f64
}

fn recent_trade_preview(report: &BacktestReport) -> Vec<OptimizationTradePreview> {
    report
        .trades
        .iter()
        .rev()
        .take(5)
        .map(|trade| OptimizationTradePreview {
            entry_time: trade.entry_time.format("%Y-%m-%d %H:%M").to_string(),
            contract: trade.contract.clone(),
            side: format!("{:?}", trade.side),
            realized_pnl: trade.realized_pnl,
            exit_reason: trade.exit_reason.clone(),
        })
        .collect()
}

fn dominant_block_reason(report: &BacktestReport) -> Option<String> {
    let mut counts = std::collections::BTreeMap::<String, usize>::new();

    for recommendation in &report.recommendations {
        if recommendation.allowed {
            continue;
        }

        let reason =
            recommendation.notes.first().cloned().unwrap_or_else(|| "signal blocked".to_string());
        *counts.entry(reason).or_default() += 1;
    }

    counts.into_iter().max_by_key(|(_, count)| *count).map(|(reason, _)| reason)
}

fn optimization_candidate_record(
    evaluation: EvaluatedCandidate,
    search_space: &OptimizationSearchSpace,
) -> OptimizationCandidate {
    OptimizationCandidate {
        training_rank: evaluation.training_rank,
        config: evaluation.config,
        score: evaluation.training_objective_value,
        validation_score: evaluation.validation_score,
        objective_value: evaluation.training_objective_value,
        validation_objective_value: evaluation.validation_objective_value,
        realized_pnl: evaluation.optimization_report.metrics.realized_pnl,
        gross_realized_pnl: evaluation.optimization_report.metrics.gross_realized_pnl,
        commissions_paid: evaluation.optimization_report.metrics.commissions_paid,
        max_drawdown: evaluation.optimization_report.metrics.max_drawdown,
        closed_trades: evaluation.optimization_report.metrics.closed_trades,
        generated_signals: evaluation.optimization_report.metrics.generated_signals,
        blocked_signals: evaluation.optimization_report.metrics.blocked_signals,
        win_rate: evaluation.optimization_report.metrics.trade_quality.win_rate,
        payoff_ratio: evaluation.optimization_report.metrics.trade_quality.payoff_ratio,
        profit_factor: evaluation.optimization_report.metrics.trade_quality.profit_factor,
        expectancy: evaluation.optimization_report.metrics.trade_quality.expectancy,
        average_trade_net_pnl: average_trade_net_pnl(&evaluation.optimization_report),
        saved_run_name: String::new(),
        validation_run_name: String::new(),
        test_run_name: String::new(),
        dominant_blocker: dominant_block_reason(&evaluation.optimization_report),
        raw_signal_count: evaluation.optimization_raw_strategy.raw_signal_count,
        validation_raw_signal_count: evaluation.validation_raw_strategy.raw_signal_count,
        test_raw_signal_count: evaluation.test_raw_strategy.raw_signal_count,
        recent_signals: evaluation.optimization_raw_strategy.recent_signals,
        validation_recent_signals: evaluation.validation_raw_strategy.recent_signals,
        test_recent_signals: evaluation.test_raw_strategy.recent_signals,
        trade_preview: recent_trade_preview(&evaluation.optimization_report),
        validation_trade_preview: recent_trade_preview(&evaluation.validation_report),
        test_trade_preview: recent_trade_preview(&evaluation.test_report),
        validation_realized_pnl: evaluation.validation_report.metrics.realized_pnl,
        validation_gross_realized_pnl: evaluation.validation_report.metrics.gross_realized_pnl,
        validation_commissions_paid: evaluation.validation_report.metrics.commissions_paid,
        validation_max_drawdown: evaluation.validation_report.metrics.max_drawdown,
        validation_closed_trades: evaluation.validation_report.metrics.closed_trades,
        validation_generated_signals: evaluation.validation_report.metrics.generated_signals,
        validation_blocked_signals: evaluation.validation_report.metrics.blocked_signals,
        validation_win_rate: evaluation.validation_report.metrics.trade_quality.win_rate,
        validation_payoff_ratio: evaluation.validation_report.metrics.trade_quality.payoff_ratio,
        validation_profit_factor: evaluation.validation_report.metrics.trade_quality.profit_factor,
        validation_expectancy: evaluation.validation_report.metrics.trade_quality.expectancy,
        validation_average_trade_net_pnl: average_trade_net_pnl(&evaluation.validation_report),
        validation_dominant_blocker: dominant_block_reason(&evaluation.validation_report),
        validation_slice_count: evaluation.validation_stability.slice_count,
        validation_supporting_slices: evaluation.validation_stability.supporting_slices,
        validation_weak_slices: evaluation.validation_stability.weak_slices,
        validation_stability_score: evaluation.validation_stability.stability_score,
        validation_best_slice_value: evaluation.validation_stability.best_slice_value,
        validation_worst_slice_value: evaluation.validation_stability.worst_slice_value,
        min_validation_closed_trades: search_space.min_validation_closed_trades,
        validation_trade_floor_met: evaluation.validation_report.metrics.closed_trades
            >= search_space.min_validation_closed_trades,
        test_objective_value: evaluation.test_objective_value,
        test_realized_pnl: evaluation.test_report.metrics.realized_pnl,
        test_gross_realized_pnl: evaluation.test_report.metrics.gross_realized_pnl,
        test_commissions_paid: evaluation.test_report.metrics.commissions_paid,
        test_max_drawdown: evaluation.test_report.metrics.max_drawdown,
        test_closed_trades: evaluation.test_report.metrics.closed_trades,
        test_generated_signals: evaluation.test_report.metrics.generated_signals,
        test_blocked_signals: evaluation.test_report.metrics.blocked_signals,
        test_win_rate: evaluation.test_report.metrics.trade_quality.win_rate,
        test_payoff_ratio: evaluation.test_report.metrics.trade_quality.payoff_ratio,
        test_profit_factor: evaluation.test_report.metrics.trade_quality.profit_factor,
        test_expectancy: evaluation.test_report.metrics.trade_quality.expectancy,
        test_average_trade_net_pnl: average_trade_net_pnl(&evaluation.test_report),
        test_dominant_blocker: dominant_block_reason(&evaluation.test_report),
    }
}

fn optimized_strategy_result_record(
    runtime: &EvolutionRuntime,
    candidate: &OptimizationCandidate,
) -> Result<OptimizedStrategyResultRecord> {
    Ok(OptimizedStrategyResultRecord {
        strategy_name: candidate.config.strategy_name().to_string(),
        strategy_signature: strategy_config_signature(candidate.config)?,
        strategy_config_json: serde_json::to_string(&candidate.config)?,
        simulation_settings_json: serde_json::to_string(&runtime.simulation_settings)?,
        optimization_mode: runtime.search_space.mode.label().to_string(),
        optimization_objective: runtime.search_space.objective.label().to_string(),
        root: runtime.test_window.request.root.as_str().to_string(),
        timeframe: runtime.test_window.request.timeframe.label().to_string(),
        test_start_at: runtime.test_window.request.start.to_rfc3339(),
        test_end_at: runtime.test_window.request.end.to_rfc3339(),
        validation_score: candidate.validation_score,
        validation_objective_value: candidate.validation_objective_value,
        test_objective_value: candidate.test_objective_value,
        test_realized_pnl: candidate.test_realized_pnl,
        test_gross_realized_pnl: candidate.test_gross_realized_pnl,
        test_commissions_paid: candidate.test_commissions_paid,
        test_max_drawdown: candidate.test_max_drawdown,
        test_closed_trades: candidate.test_closed_trades,
        test_generated_signals: candidate.test_generated_signals,
        test_blocked_signals: candidate.test_blocked_signals,
        test_win_rate: candidate.test_win_rate,
        test_profit_factor: candidate.test_profit_factor,
        test_expectancy: candidate.test_expectancy,
        test_average_trade_net_pnl: candidate.test_average_trade_net_pnl,
    })
}

fn optimized_strategy_result_records(
    runtime: &EvolutionRuntime,
) -> Result<Vec<OptimizedStrategyResultRecord>> {
    runtime
        .elite_archive
        .iter()
        .map(|candidate| optimized_strategy_result_record(runtime, candidate))
        .collect()
}

#[derive(Clone, Debug)]
struct IncumbentDiagnosticRuns {
    training_run_name: String,
    validation_run_name: String,
    test_run_name: String,
}

fn persist_completed_generation_artifacts(
    repository: &SqliteRepository,
    runtime: &mut EvolutionRuntime,
    backtest_config: &BacktestConfig,
) -> Result<()> {
    let Some(completed_generation) = runtime.convergence.last().map(|point| point.generation)
    else {
        return Ok(());
    };
    let Some(incumbent_config) = runtime.incumbent.as_ref().map(|candidate| candidate.config)
    else {
        return Ok(());
    };

    // Re-run the incumbent once per completed generation and persist those windows as named runs.
    // This gives us durable trade-level diagnostics even after the optimizer moves on.
    let run_names = persist_incumbent_generation_runs(
        repository,
        runtime,
        backtest_config,
        completed_generation,
        incumbent_config,
    )?;
    attach_incumbent_run_names(runtime, incumbent_config, &run_names);

    repository.record_optimizer_generation(&optimizer_generation_record(runtime)?)?;
    Ok(())
}

fn persist_incumbent_generation_runs(
    repository: &SqliteRepository,
    runtime: &EvolutionRuntime,
    backtest_config: &BacktestConfig,
    completed_generation: usize,
    config: ReplayStrategyConfig,
) -> Result<IncumbentDiagnosticRuns> {
    let strategy_manifest = strategy_manifest_for_config(config)?;
    let strategy_settings_json = serialize_strategy_manifest(&strategy_manifest)?;

    Ok(IncumbentDiagnosticRuns {
        training_run_name: persist_optimizer_diagnostic_run(
            repository,
            runtime,
            backtest_config,
            config,
            &strategy_settings_json,
            completed_generation,
            "train",
            &runtime.optimization_window,
            "optimizer_train",
        )?,
        validation_run_name: persist_optimizer_diagnostic_run(
            repository,
            runtime,
            backtest_config,
            config,
            &strategy_settings_json,
            completed_generation,
            "validation",
            &runtime.validation_window,
            "optimizer_validation",
        )?,
        test_run_name: persist_optimizer_diagnostic_run(
            repository,
            runtime,
            backtest_config,
            config,
            &strategy_settings_json,
            completed_generation,
            "test",
            &runtime.test_window,
            "optimizer_test",
        )?,
    })
}

fn persist_optimizer_diagnostic_run(
    repository: &SqliteRepository,
    runtime: &EvolutionRuntime,
    backtest_config: &BacktestConfig,
    config: ReplayStrategyConfig,
    strategy_settings_json: &str,
    completed_generation: usize,
    window_label: &str,
    window: &WalkForwardWindow,
    run_kind: &str,
) -> Result<String> {
    let mut replay = build_manifest_replay(
        window.bars.clone(),
        window.request.clone(),
        with_simulation_settings(backtest_config, runtime.simulation_settings),
        config,
    )?;
    while replay.step()? {}
    let report = replay.report();
    let run_name = optimizer_diagnostic_run_name(
        runtime.session_key.as_str(),
        completed_generation,
        window_label,
    );

    repository.record_backtest_run(
        &run_name,
        &report,
        &BacktestRunMetadata {
            strategy_name: config.strategy_name().to_string(),
            request: window.request.clone(),
            simulation_settings: runtime.simulation_settings,
            strategy_settings_json: strategy_settings_json.to_string(),
            run_kind: run_kind.to_string(),
            run_group: Some(format!("optimizer:{}", runtime.session_key)),
            run_rank: None,
        },
    )?;

    Ok(run_name)
}

fn optimizer_diagnostic_run_name(
    session_key: &str,
    completed_generation: usize,
    window_label: &str,
) -> String {
    format!("optimizer-{session_key}-gen-{completed_generation}-{window_label}")
}

fn attach_incumbent_run_names(
    runtime: &mut EvolutionRuntime,
    config: ReplayStrategyConfig,
    run_names: &IncumbentDiagnosticRuns,
) {
    if let Some(incumbent) =
        runtime.incumbent.as_mut().filter(|candidate| candidate.config == config)
    {
        incumbent.saved_run_name = run_names.training_run_name.clone();
        incumbent.validation_run_name = run_names.validation_run_name.clone();
        incumbent.test_run_name = run_names.test_run_name.clone();
    }

    if let Some(archive_candidate) =
        runtime.elite_archive.iter_mut().find(|candidate| candidate.config == config)
    {
        archive_candidate.saved_run_name = run_names.training_run_name.clone();
        archive_candidate.validation_run_name = run_names.validation_run_name.clone();
        archive_candidate.test_run_name = run_names.test_run_name.clone();
    }
}

fn optimizer_generation_record(runtime: &EvolutionRuntime) -> Result<OptimizerGenerationRecord> {
    let point = runtime
        .convergence
        .last()
        .expect("generation history requires at least one convergence point");
    let incumbent = runtime.incumbent.as_ref().expect("generation history requires an incumbent");

    Ok(OptimizerGenerationRecord {
        session_key: runtime.session_key.clone(),
        strategy_name: incumbent.config.strategy_name().to_string(),
        optimization_mode: runtime.search_space.mode.label().to_string(),
        optimization_objective: runtime.search_space.objective.label().to_string(),
        root: runtime.test_window.request.root.as_str().to_string(),
        timeframe: runtime.test_window.request.timeframe.label().to_string(),
        request_start_at: runtime.optimization_window.request.start.to_rfc3339(),
        request_end_at: runtime.test_window.request.end.to_rfc3339(),
        generation: point.generation,
        generation_budget: runtime.search_space.candidate_budget.count(),
        survivor_budget: runtime.survivor_budget,
        total_evaluations: runtime.total_evaluations,
        best_validation_score: point.best_validation_score,
        median_validation_score: point.median_validation_score,
        best_validation_objective: point.best_validation_objective,
        incumbent_validation_score: point.incumbent_validation_score,
        incumbent_strategy_signature: strategy_config_signature(incumbent.config)?,
        incumbent_config_json: serde_json::to_string(&incumbent.config)?,
        incumbent_validation_realized_pnl: incumbent.validation_realized_pnl,
        incumbent_validation_closed_trades: incumbent.validation_closed_trades,
        incumbent_validation_run_name: incumbent.validation_run_name.clone(),
        incumbent_test_realized_pnl: incumbent.test_realized_pnl,
        incumbent_test_closed_trades: incumbent.test_closed_trades,
        incumbent_test_generated_signals: incumbent.test_generated_signals,
        incumbent_test_blocked_signals: incumbent.test_blocked_signals,
        incumbent_test_profit_factor: incumbent.test_profit_factor,
        incumbent_test_expectancy: incumbent.test_expectancy,
        incumbent_test_average_trade_net_pnl: incumbent.test_average_trade_net_pnl,
        incumbent_test_run_name: incumbent.test_run_name.clone(),
        incumbent_test_trade_preview_json: serde_json::to_string(&incumbent.test_trade_preview)?,
        incumbent_test_recent_signals_json: serde_json::to_string(&incumbent.test_recent_signals)?,
    })
}

fn persist_strategy_leaderboard_entries(
    repository: &SqliteRepository,
    records: &[OptimizedStrategyResultRecord],
) -> Result<()> {
    for record in records {
        repository.upsert_optimized_strategy_result(record)?;
    }
    Ok(())
}

fn merge_candidate_into_archive(
    archive: &mut Vec<OptimizationCandidate>,
    candidate: OptimizationCandidate,
    optimization_mode: OptimizationMode,
) {
    archive.push(candidate);
    archive.sort_by(|left, right| match optimization_mode {
        OptimizationMode::StrategyOnly => right
            .validation_score
            .total_cmp(&left.validation_score)
            .then_with(|| left.training_rank.cmp(&right.training_rank)),
        OptimizationMode::ExecutionAware => candidate_promotion_ready(right)
            .cmp(&candidate_promotion_ready(left))
            .then_with(|| candidate_health_score(right).cmp(&candidate_health_score(left)))
            .then_with(|| right.validation_score.total_cmp(&left.validation_score))
            .then_with(|| left.training_rank.cmp(&right.training_rank)),
    });
    let mut seen = BTreeSet::new();
    archive.retain(|candidate| {
        let Ok(signature) = strategy_config_signature(candidate.config) else {
            return true;
        };
        seen.insert(signature)
    });
    archive.truncate(OPTIMIZATION_KEEP_COUNT);
}

fn candidate_health_score(candidate: &OptimizationCandidate) -> usize {
    let mut score = 0usize;

    if candidate.validation_trade_floor_met {
        score += 1;
    }
    if candidate.validation_stability_score >= MIN_PROMOTION_STABILITY_SCORE {
        score += 1;
    }
    if candidate.validation_realized_pnl > 0.0 {
        score += 1;
    }
    if candidate.validation_closed_trades > 0 && candidate.validation_profit_factor > 1.0 {
        score += 1;
    }
    if candidate.validation_closed_trades > 0 && candidate.validation_expectancy > 0.0 {
        score += 1;
    }
    if candidate.test_realized_pnl > 0.0 {
        score += 1;
    }
    if candidate.test_closed_trades > 0 && candidate.test_profit_factor > 1.0 {
        score += 1;
    }
    if candidate.test_closed_trades > 0 && candidate.test_expectancy > 0.0 {
        score += 1;
    }
    if candidate_exit_ratio(candidate).is_some_and(|ratio| {
        ratio >= MIN_EXIT_REWARD_TO_RISK_RATIO && ratio <= MAX_EXIT_REWARD_TO_RISK_RATIO
    }) {
        score += 1;
    }

    score
}

fn candidate_promotion_ready(candidate: &OptimizationCandidate) -> bool {
    candidate.validation_trade_floor_met
        && candidate.validation_stability_score >= MIN_PROMOTION_STABILITY_SCORE
        && candidate.validation_realized_pnl > 0.0
        && candidate.validation_closed_trades > 0
        && candidate.validation_profit_factor > 1.0
        && candidate.validation_expectancy > 0.0
        && candidate.test_closed_trades > 0
        && candidate.test_realized_pnl > 0.0
        && candidate.test_profit_factor > 1.0
        && candidate.test_expectancy > 0.0
        && candidate_exit_ratio(candidate).is_some_and(|ratio| {
            ratio >= MIN_EXIT_REWARD_TO_RISK_RATIO && ratio <= MAX_EXIT_REWARD_TO_RISK_RATIO
        })
}

fn candidate_exit_ratio(candidate: &OptimizationCandidate) -> Option<f64> {
    let trade_management = strategy_trade_management(candidate.config);

    if trade_management.stop_loss_points <= f64::EPSILON
        || trade_management.reward_multiple() <= f64::EPSILON
    {
        None
    } else {
        Some(trade_management.reward_multiple())
    }
}

fn seed_fixture_data(
    root: ContractRoot,
    timeframe: Timeframe,
    repository: &SqliteRepository,
) -> Result<usize> {
    let source = DatabentoHistoricalSource::new(fixtures_dir());
    let request =
        HistoricalDataRequest { root, timeframe, start: fixture_start(), end: fixture_end() };
    persist_imported_bars(repository, source.load_imported_bars(&request)?)
}

fn persist_imported_bars(
    repository: &SqliteRepository,
    imported_bars: Vec<ImportedBar>,
) -> Result<usize> {
    let mut count = 0usize;
    for imported in imported_bars {
        repository.upsert_market_bar(&StoredMarketBar {
            source: imported.source,
            vendor_symbol: imported.vendor_symbol,
            raw_payload: imported.raw_payload,
            bar: imported.bar,
        })?;
        count += 1;
    }

    Ok(count)
}

fn fixture_start() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 3, 9, 14, 0, 0).single().expect("valid fixture start")
}

fn fixture_end() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 3, 9, 14, 15, 0).single().expect("valid fixture end")
}

fn fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/databento")
}

#[cfg(test)]
mod tests {
    use super::{
        EvolutionOptimizerController, MAX_EXIT_REWARD_TO_RISK_RATIO, MIN_EXIT_REWARD_TO_RISK_RATIO,
        ValidationStabilitySummary, build_generation_population, hydrate_window_indices,
        normalize_trade_management, optimization_seed, replay_window_slice,
        snapshot_matches_current_split_policy, summarize_validation_stability,
        validate_trade_management_search_space, validation_ranking_score, walk_forward_windows,
    };
    use chrono::{Datelike, Duration, NaiveTime, TimeZone, Utc};
    use std::{collections::BTreeSet, fs, path::PathBuf};
    use tradebot_backtest::{BacktestMetrics, BacktestReport, TradeQualityMetrics};
    use tradebot_domain::{
        Bar, ContractRoot, InstrumentId, PropRuleSettings, ReplayExecutionMode, RiskSnapshot,
        SimulationSettings, Timeframe,
    };
    use tradebot_engine::HistoricalDataRequest;
    use tradebot_storage::SqliteRepository;
    use tradebot_strategy_sdk::FairValueGapConfig;
    use tradebot_tui::{
        OptimizationCandidate, OptimizationCandidateBudget, OptimizationFloatRange,
        OptimizationGenerationPoint, OptimizationIntegerRange, OptimizationMode,
        OptimizationObjective, OptimizationSearchSpace, OptimizationSessionSnapshot,
        OptimizationSessionStatus, OptimizationWindow, ReplayOptimizer, ReplayStrategyConfig,
    };

    #[test]
    fn validation_stability_rewards_consistent_positive_slices() {
        let stable =
            summarize_validation_stability(&[8.0, 7.0, 9.0], OptimizationMode::ExecutionAware);
        let unstable =
            summarize_validation_stability(&[12.0, -8.0, 2.0], OptimizationMode::ExecutionAware);

        assert_eq!(stable.slice_count, 3);
        assert_eq!(stable.supporting_slices, 3);
        assert!(stable.stability_score > unstable.stability_score);
    }

    #[test]
    fn validation_ranking_penalizes_thin_and_unstable_candidates() {
        let search_space = OptimizationSearchSpace {
            strategy_config: ReplayStrategyConfig::FairValueGap(FairValueGapConfig::default()),
            mode: OptimizationMode::ExecutionAware,
            objective: OptimizationObjective::HighestValidationNetPnl,
            candidate_budget: OptimizationCandidateBudget::Thousand,
            walk_forward_training_percent: 70,
            validation_slice_count: 3,
            min_validation_closed_trades: 5,
            entry_model: tradebot_strategy_sdk::FairValueGapEntryModel::StandardRetest,
            setup_timeframe_minutes: 5,
            confirmation_timeframe_minutes: 1,
            entry_window_start_et: chrono::NaiveTime::from_hms_opt(9, 30, 0).unwrap(),
            entry_window_end_et: chrono::NaiveTime::from_hms_opt(11, 0, 0).unwrap(),
            min_gap_points: OptimizationFloatRange { min: 1.0, max: 3.0, guess: 2.0 },
            min_displacement_points: OptimizationFloatRange { min: 2.0, max: 6.0, guess: 4.0 },
            max_gap_age_bars: OptimizationIntegerRange { min: 6, max: 24, guess: 12 },
            entry_level_ratio: OptimizationFloatRange { min: 0.0, max: 1.0, guess: 0.5 },
            opening_box_breakout_buffer_points: OptimizationFloatRange {
                min: 0.0,
                max: 1.0,
                guess: 0.25,
            },
            opening_box_midpoint_tolerance_points: OptimizationFloatRange {
                min: 0.0,
                max: 1.5,
                guess: 0.5,
            },
            opening_box_rejection_confirmation_buffer_points: OptimizationFloatRange {
                min: 0.0,
                max: 1.0,
                guess: 0.25,
            },
            opening_box_min_rejection_body_points: OptimizationFloatRange {
                min: 0.0,
                max: 2.0,
                guess: 0.5,
            },
            opening_box_rejection_wick_buffer_points: OptimizationFloatRange {
                min: 0.0,
                max: 1.0,
                guess: 0.25,
            },
            opening_box_max_retest_bars: OptimizationIntegerRange { min: 4, max: 40, guess: 20 },
            short_window: OptimizationIntegerRange { min: 4, max: 12, guess: 8 },
            long_window: OptimizationIntegerRange { min: 8, max: 24, guess: 16 },
            stop_loss_points: OptimizationFloatRange { min: 4.0, max: 12.0, guess: 8.0 },
            reward_multiple: OptimizationFloatRange { min: 0.75, max: 2.25, guess: 1.5 },
        };
        let thin_report = report(20.0, 12.0, 1);
        let robust_report = report(20.0, 12.0, 6);
        let thin_stability = ValidationStabilitySummary {
            slice_count: 3,
            supporting_slices: 1,
            weak_slices: 2,
            stability_score: 30.0,
            best_slice_value: 18.0,
            worst_slice_value: -10.0,
        };
        let robust_stability = ValidationStabilitySummary {
            slice_count: 3,
            supporting_slices: 3,
            weak_slices: 0,
            stability_score: 85.0,
            best_slice_value: 9.0,
            worst_slice_value: 5.0,
        };

        let thin_score =
            validation_ranking_score(&search_space, 20.0, &thin_report, &thin_stability);
        let robust_score =
            validation_ranking_score(&search_space, 20.0, &robust_report, &robust_stability);

        assert!(thin_score < 20.0);
        assert!(robust_score > thin_score);
    }

    #[test]
    fn walk_forward_windows_are_disjoint_and_cover_the_full_request() {
        let bars = sample_optimizer_bars();
        let request = HistoricalDataRequest {
            root: ContractRoot::Mnq,
            timeframe: Timeframe::OneMinute,
            start: bars.first().expect("sample bars").timestamp,
            end: bars.last().expect("sample bars").timestamp,
        };

        let (training, validation, test) =
            walk_forward_windows(&bars, &request, 70).expect("walk-forward split");

        assert_eq!(training.start_index, 0);
        assert_eq!(training.end_index_exclusive, validation.start_index);
        assert_eq!(validation.end_index_exclusive, test.start_index);
        assert_eq!(test.end_index_exclusive, bars.len());
        assert_eq!(training.bars.len() + validation.bars.len() + test.bars.len(), bars.len());
        assert_eq!(test.window.start.month(), 1);
        assert_eq!(test.window.start.year(), 2026);
    }

    #[test]
    fn replay_window_slice_matches_the_exact_optimizer_window_bars() {
        let bars = sample_optimizer_bars();
        let request = HistoricalDataRequest {
            root: ContractRoot::Mnq,
            timeframe: Timeframe::OneMinute,
            start: bars.first().expect("sample bars").timestamp,
            end: bars.last().expect("sample bars").timestamp,
        };
        let (_training, validation, test) =
            walk_forward_windows(&bars, &request, 70).expect("walk-forward split");

        let (validation_replay_bars, validation_replay_request) =
            replay_window_slice(&bars, &request, Some(&validation.window));
        let (test_replay_bars, test_replay_request) =
            replay_window_slice(&bars, &request, Some(&test.window));

        assert_eq!(
            validation_replay_bars.iter().map(|bar| bar.timestamp).collect::<Vec<_>>(),
            validation.bars.iter().map(|bar| bar.timestamp).collect::<Vec<_>>()
        );
        assert_eq!(validation_replay_request.start, validation.request.start);
        assert_eq!(validation_replay_request.end, validation.request.end);
        assert_eq!(
            test_replay_bars.iter().map(|bar| bar.timestamp).collect::<Vec<_>>(),
            test.bars.iter().map(|bar| bar.timestamp).collect::<Vec<_>>()
        );
        assert_eq!(test_replay_request.start, test.request.start);
        assert_eq!(test_replay_request.end, test.request.end);
    }

    #[test]
    fn legacy_timestamp_only_windows_can_recover_exact_bar_indices() {
        let bars = sample_optimizer_bars();
        let mut window = tradebot_tui::OptimizationWindow {
            start: bars[5].timestamp,
            end: bars[9].timestamp,
            label: "legacy".to_string(),
            start_index: 0,
            end_index_exclusive: 0,
        };

        hydrate_window_indices(&bars, &mut window);

        assert_eq!(window.start_index, 5);
        assert_eq!(window.end_index_exclusive, 10);
    }

    #[test]
    fn snapshot_with_old_test_split_is_not_reused_under_new_policy() {
        let bars = sample_optimizer_bars();
        let request = HistoricalDataRequest {
            root: ContractRoot::Mnq,
            timeframe: Timeframe::OneMinute,
            start: bars.first().expect("sample bars").timestamp,
            end: bars.last().expect("sample bars").timestamp,
        };
        let (_training, _validation, test) =
            walk_forward_windows(&bars, &request, 70).expect("walk-forward split");
        let mut snapshot = OptimizationSessionSnapshot {
            session_key: "session-test".to_string(),
            status: OptimizationSessionStatus::Paused,
            root: request.root.as_str().to_string(),
            timeframe: request.timeframe.label().to_string(),
            request_start: request.start,
            request_end: request.end,
            search_space: sample_search_space(OptimizationObjective::HighestValidationNetPnl),
            simulation_settings: SimulationSettings::default(),
            optimization_window: OptimizationWindow {
                start: bars.first().expect("sample bars").timestamp,
                end: bars[30].timestamp,
                label: "train".to_string(),
                start_index: 0,
                end_index_exclusive: 31,
            },
            validation_window: OptimizationWindow {
                start: bars[31].timestamp,
                end: bars[60].timestamp,
                label: "validation".to_string(),
                start_index: 31,
                end_index_exclusive: 61,
            },
            test_window: OptimizationWindow {
                start: bars[61].timestamp,
                end: bars[90].timestamp,
                label: "test".to_string(),
                start_index: 61,
                end_index_exclusive: 91,
            },
            generation: 1,
            generation_budget: 1000,
            generation_progress: 0,
            total_evaluations: 0,
            evaluations_per_second: 0.0,
            survivor_budget: 31,
            current_phase: "generation_screen".to_string(),
            latest_status: "stale".to_string(),
            incumbent: None,
            elite_candidates: Vec::new(),
            convergence: vec![OptimizationGenerationPoint {
                generation: 1,
                best_validation_score: 0.0,
                median_validation_score: 0.0,
                best_validation_objective: 0.0,
                incumbent_validation_score: 0.0,
            }],
        };
        snapshot.test_window.start = bars.last().expect("sample bars").timestamp;
        snapshot.test_window.end = bars.last().expect("sample bars").timestamp;
        snapshot.test_window.start_index = bars.len() - 1;
        snapshot.test_window.end_index_exclusive = bars.len();

        assert_ne!(snapshot.test_window.start, test.window.start);
        assert!(!snapshot_matches_current_split_policy(&bars, &request, &snapshot));
    }

    #[test]
    fn start_or_resume_rebuilds_runtime_when_objective_changes() {
        let path = temporary_sqlite_path("objective-restart");
        let repository = SqliteRepository::new(&path).expect("temporary sqlite repository");
        let bars = sample_optimizer_bars();
        let request = HistoricalDataRequest {
            root: ContractRoot::Mnq,
            timeframe: Timeframe::OneMinute,
            start: bars.first().map(|bar| bar.timestamp).expect("sample bars").to_owned(),
            end: bars.last().map(|bar| bar.timestamp).expect("sample bars").to_owned(),
        };
        let mut controller =
            EvolutionOptimizerController::new(&repository, bars, request, sample_backtest_config())
                .expect("controller");

        let first_search = sample_search_space(OptimizationObjective::MostSignals);
        controller
            .start_or_resume(first_search, SimulationSettings::default())
            .expect("start first search");
        controller.pause().expect("pause first search");

        let mut second_search = sample_search_space(OptimizationObjective::HighestValidationNetPnl);
        second_search.stop_loss_points = OptimizationFloatRange { min: 3.0, max: 6.0, guess: 4.5 };
        second_search.reward_multiple = OptimizationFloatRange { min: 1.5, max: 3.0, guess: 2.0 };

        let restarted = controller
            .start_or_resume(second_search, SimulationSettings::default())
            .expect("restart with updated settings");

        assert_eq!(restarted.search_space.objective, second_search.objective);
        assert_eq!(restarted.search_space.stop_loss_points, second_search.stop_loss_points);
        assert_eq!(restarted.search_space.reward_multiple, second_search.reward_multiple);
        assert_eq!(restarted.generation, 1);
        assert!(restarted.latest_status.contains("fresh search with the current settings"));

        drop(controller);
        drop(repository);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn stale_optimizer_snapshot_does_not_seed_initial_session_state() {
        let path = temporary_sqlite_path("stale-optimizer-snapshot");
        let repository = SqliteRepository::new(&path).expect("temporary sqlite repository");
        let bars = sample_optimizer_bars();
        let request = HistoricalDataRequest {
            root: ContractRoot::Mnq,
            timeframe: Timeframe::OneMinute,
            start: bars.first().map(|bar| bar.timestamp).expect("sample bars"),
            end: bars.last().map(|bar| bar.timestamp).expect("sample bars"),
        };
        let mut stale_snapshot =
            sample_optimizer_snapshot(&bars, OptimizationObjective::MostSignals);
        stale_snapshot.root = ContractRoot::Mes.as_str().to_string();
        stale_snapshot.timeframe = Timeframe::FiveMinutes.label().to_string();
        stale_snapshot.simulation_settings = SimulationSettings {
            execution_mode: ReplayExecutionMode::FullExecutionConstraints,
            max_contracts: 7,
            daily_loss_limit: 1_234.0,
            flatten_deadline_utc: NaiveTime::from_hms_opt(18, 0, 0).unwrap(),
            require_delivery_channel: false,
            ..SimulationSettings::default()
        };
        repository
            .save_optimizer_state_json(&serde_json::to_string(&stale_snapshot).expect("serialize"))
            .expect("persist stale snapshot");

        let controller =
            EvolutionOptimizerController::new(&repository, bars, request, sample_backtest_config())
                .expect("controller");

        assert!(controller.initial_strategy_config().is_none());
        assert!(controller.initial_simulation_settings().is_none());

        drop(controller);
        drop(repository);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn generation_population_clamps_seed_trade_management_to_current_ranges() {
        let search_space = sample_search_space(OptimizationObjective::HighestValidationNetPnl);
        let mut tightened = search_space;
        tightened.stop_loss_points = OptimizationFloatRange { min: 5.0, max: 6.0, guess: 5.5 };
        tightened.reward_multiple = OptimizationFloatRange { min: 1.2, max: 1.4, guess: 1.3 };
        let seed_candidate = ReplayStrategyConfig::FairValueGap(FairValueGapConfig {
            trade_management: tradebot_strategy_sdk::TradeManagementConfig {
                stop_loss_points: 30.0,
                reward_multiple: 0.1,
            },
            ..FairValueGapConfig::default()
        });
        let mut rng_seed = optimization_seed(&tightened);
        let population =
            build_generation_population(tightened, 32, &mut rng_seed, &[seed_candidate]);

        for candidate in population {
            match candidate {
                ReplayStrategyConfig::FairValueGap(config) => {
                    assert!((5.0..=6.0).contains(&config.trade_management.stop_loss_points));
                    assert!((1.2..=1.4).contains(&config.trade_management.reward_multiple()));
                    let ratio = config.trade_management.reward_multiple();
                    assert!(
                        (MIN_EXIT_REWARD_TO_RISK_RATIO..=MAX_EXIT_REWARD_TO_RISK_RATIO)
                            .contains(&ratio)
                    );
                }
                _ => panic!("expected fair value gap population"),
            }
        }
    }

    #[test]
    fn invalid_trade_management_ranges_are_rejected() {
        let mut search_space = sample_search_space(OptimizationObjective::HighestValidationNetPnl);
        search_space.reward_multiple = OptimizationFloatRange { min: 0.1, max: 0.5, guess: 0.3 };

        let error = validate_trade_management_search_space(&search_space)
            .expect_err("pathological stop/target ranges should be rejected");
        assert!(error.to_string().contains("target-to-stop ratio between 0.75x and 5.00x"));
    }

    #[test]
    fn normalize_trade_management_clamps_extreme_exit_geometry() {
        let mut search_space = sample_search_space(OptimizationObjective::HighestValidationNetPnl);
        search_space.stop_loss_points =
            OptimizationFloatRange { min: 4.0, max: 150.0, guess: 12.0 };
        search_space.reward_multiple = OptimizationFloatRange { min: 0.2, max: 10.0, guess: 0.4 };

        let normalized = normalize_trade_management(150.0, 0.2, search_space);
        let ratio = normalized.reward_multiple();

        assert!((4.0..=150.0).contains(&normalized.stop_loss_points));
        assert!((0.75..=5.0).contains(&normalized.reward_multiple()));
        assert!((MIN_EXIT_REWARD_TO_RISK_RATIO..=MAX_EXIT_REWARD_TO_RISK_RATIO).contains(&ratio));
    }

    #[test]
    fn generation_population_varies_trade_management_candidates() {
        let search_space = sample_search_space(OptimizationObjective::HighestValidationNetPnl);
        let mut rng_seed = optimization_seed(&search_space);
        let population = build_generation_population(
            search_space,
            64,
            &mut rng_seed,
            &[search_space.initial_guess_config()],
        );

        let distinct_trade_management = population
            .into_iter()
            .map(|candidate| match candidate {
                ReplayStrategyConfig::FairValueGap(config) => (
                    config.trade_management.stop_loss_points.to_bits(),
                    config.trade_management.reward_multiple().to_bits(),
                ),
                _ => panic!("expected fair value gap population"),
            })
            .collect::<BTreeSet<_>>();

        assert!(distinct_trade_management.len() > 4);
    }

    fn report(realized_pnl: f64, max_drawdown: f64, closed_trades: usize) -> BacktestReport {
        BacktestReport {
            metrics: BacktestMetrics {
                processed_bars: 100,
                generated_signals: 10,
                blocked_signals: 2,
                executed_orders: 4,
                closed_trades,
                gross_realized_pnl: realized_pnl,
                realized_pnl,
                unrealized_pnl: 0.0,
                commissions_paid: 0.0,
                max_drawdown,
                trade_quality: TradeQualityMetrics::default(),
            },
            latest_risk: RiskSnapshot::flat(1, 500.0),
            open_position: None,
            recommendations: Vec::new(),
            trades: Vec::new(),
        }
    }

    fn sample_search_space(objective: OptimizationObjective) -> OptimizationSearchSpace {
        OptimizationSearchSpace {
            strategy_config: ReplayStrategyConfig::FairValueGap(FairValueGapConfig::default()),
            mode: OptimizationMode::ExecutionAware,
            objective,
            candidate_budget: OptimizationCandidateBudget::Thousand,
            walk_forward_training_percent: 70,
            validation_slice_count: 3,
            min_validation_closed_trades: 5,
            entry_model: tradebot_strategy_sdk::FairValueGapEntryModel::StandardRetest,
            setup_timeframe_minutes: 5,
            confirmation_timeframe_minutes: 1,
            entry_window_start_et: chrono::NaiveTime::from_hms_opt(9, 30, 0).unwrap(),
            entry_window_end_et: chrono::NaiveTime::from_hms_opt(11, 0, 0).unwrap(),
            min_gap_points: OptimizationFloatRange { min: 1.0, max: 3.0, guess: 2.0 },
            min_displacement_points: OptimizationFloatRange { min: 2.0, max: 6.0, guess: 4.0 },
            max_gap_age_bars: OptimizationIntegerRange { min: 6, max: 24, guess: 12 },
            entry_level_ratio: OptimizationFloatRange { min: 0.0, max: 1.0, guess: 0.5 },
            opening_box_breakout_buffer_points: OptimizationFloatRange {
                min: 0.0,
                max: 1.0,
                guess: 0.25,
            },
            opening_box_midpoint_tolerance_points: OptimizationFloatRange {
                min: 0.0,
                max: 1.5,
                guess: 0.5,
            },
            opening_box_rejection_confirmation_buffer_points: OptimizationFloatRange {
                min: 0.0,
                max: 1.0,
                guess: 0.25,
            },
            opening_box_min_rejection_body_points: OptimizationFloatRange {
                min: 0.0,
                max: 2.0,
                guess: 0.5,
            },
            opening_box_rejection_wick_buffer_points: OptimizationFloatRange {
                min: 0.0,
                max: 1.0,
                guess: 0.25,
            },
            opening_box_max_retest_bars: OptimizationIntegerRange { min: 4, max: 40, guess: 20 },
            short_window: OptimizationIntegerRange { min: 4, max: 12, guess: 8 },
            long_window: OptimizationIntegerRange { min: 8, max: 24, guess: 16 },
            stop_loss_points: OptimizationFloatRange { min: 4.0, max: 12.0, guess: 8.0 },
            reward_multiple: OptimizationFloatRange { min: 0.75, max: 2.25, guess: 1.5 },
        }
    }

    fn sample_optimizer_bars() -> Vec<Bar> {
        let root = ContractRoot::Mnq;
        let start = Utc.with_ymd_and_hms(2025, 10, 20, 14, 30, 0).unwrap();

        (0..160)
            .map(|index| {
                let timestamp = start + Duration::days(index);
                let base = 20_000.0 + index as f64;
                Bar {
                    instrument: InstrumentId::Continuous(root),
                    root,
                    timeframe: Timeframe::OneMinute,
                    timestamp,
                    open: base,
                    high: base + 2.0,
                    low: base - 2.0,
                    close: base + ((index % 3) as f64 - 1.0),
                    volume: 1_000 + index as u64,
                }
            })
            .collect()
    }

    fn sample_optimizer_snapshot(
        bars: &[Bar],
        objective: OptimizationObjective,
    ) -> OptimizationSessionSnapshot {
        let request = HistoricalDataRequest {
            root: ContractRoot::Mnq,
            timeframe: Timeframe::OneMinute,
            start: bars.first().map(|bar| bar.timestamp).expect("sample bars"),
            end: bars.last().map(|bar| bar.timestamp).expect("sample bars"),
        };
        let search_space = sample_search_space(objective);
        let generation_budget = search_space.candidate_budget.count();
        let (training, validation, test) =
            walk_forward_windows(bars, &request, search_space.walk_forward_training_percent)
                .expect("sample walk-forward windows");

        OptimizationSessionSnapshot {
            session_key: "sample-session".to_string(),
            status: OptimizationSessionStatus::Paused,
            root: request.root.as_str().to_string(),
            timeframe: request.timeframe.label().to_string(),
            request_start: request.start,
            request_end: request.end,
            search_space,
            simulation_settings: SimulationSettings::default(),
            optimization_window: training.window,
            validation_window: validation.window,
            test_window: test.window,
            generation: 1,
            generation_budget,
            generation_progress: 1,
            total_evaluations: 1,
            evaluations_per_second: 0.0,
            survivor_budget: 1,
            current_phase: "validation".to_string(),
            latest_status: "loaded".to_string(),
            incumbent: Some(sample_candidate(ReplayStrategyConfig::FairValueGap(
                FairValueGapConfig::default(),
            ))),
            elite_candidates: Vec::new(),
            convergence: vec![OptimizationGenerationPoint {
                generation: 1,
                best_validation_score: 1.0,
                median_validation_score: 1.0,
                best_validation_objective: 1.0,
                incumbent_validation_score: 1.0,
            }],
        }
    }

    fn sample_candidate(config: ReplayStrategyConfig) -> OptimizationCandidate {
        OptimizationCandidate {
            training_rank: 1,
            config,
            score: 1.0,
            validation_score: 1.0,
            objective_value: 1.0,
            validation_objective_value: 1.0,
            realized_pnl: 1.0,
            gross_realized_pnl: 1.0,
            commissions_paid: 0.0,
            max_drawdown: 0.0,
            closed_trades: 1,
            generated_signals: 1,
            blocked_signals: 0,
            win_rate: 100.0,
            payoff_ratio: 1.0,
            profit_factor: 1.0,
            expectancy: 1.0,
            average_trade_net_pnl: 1.0,
            saved_run_name: "saved".to_string(),
            validation_run_name: "validation".to_string(),
            test_run_name: "test".to_string(),
            dominant_blocker: None,
            raw_signal_count: 1,
            validation_raw_signal_count: 1,
            test_raw_signal_count: 1,
            recent_signals: Vec::new(),
            validation_recent_signals: Vec::new(),
            test_recent_signals: Vec::new(),
            trade_preview: Vec::new(),
            validation_trade_preview: Vec::new(),
            test_trade_preview: Vec::new(),
            validation_realized_pnl: 1.0,
            validation_gross_realized_pnl: 1.0,
            validation_commissions_paid: 0.0,
            validation_max_drawdown: 0.0,
            validation_closed_trades: 1,
            validation_generated_signals: 1,
            validation_blocked_signals: 0,
            validation_win_rate: 100.0,
            validation_payoff_ratio: 1.0,
            validation_profit_factor: 1.0,
            validation_expectancy: 1.0,
            validation_average_trade_net_pnl: 1.0,
            validation_dominant_blocker: None,
            validation_slice_count: 1,
            validation_supporting_slices: 1,
            validation_weak_slices: 0,
            validation_stability_score: 1.0,
            validation_best_slice_value: 1.0,
            validation_worst_slice_value: 1.0,
            min_validation_closed_trades: 1,
            validation_trade_floor_met: true,
            test_objective_value: 1.0,
            test_realized_pnl: 1.0,
            test_gross_realized_pnl: 1.0,
            test_commissions_paid: 0.0,
            test_max_drawdown: 0.0,
            test_closed_trades: 1,
            test_generated_signals: 1,
            test_blocked_signals: 0,
            test_win_rate: 100.0,
            test_payoff_ratio: 1.0,
            test_profit_factor: 1.0,
            test_expectancy: 1.0,
            test_average_trade_net_pnl: 1.0,
            test_dominant_blocker: None,
        }
    }

    fn sample_backtest_config() -> tradebot_backtest::BacktestConfig {
        tradebot_backtest::BacktestConfig {
            risk_rules: PropRuleSettings {
                max_contracts: 1,
                daily_loss_limit: 500.0,
                flatten_deadline_utc: NaiveTime::from_hms_opt(20, 0, 0).unwrap(),
                manual_ack_required: false,
                enforce_account_guards: true,
                enforce_flatten_deadline: true,
                require_delivery_channel: false,
            },
            channels: Vec::new(),
            roll_days_before_expiry: 3,
            simulation_settings: SimulationSettings {
                execution_mode: ReplayExecutionMode::VisualStrategyOnly,
                ..SimulationSettings::default()
            },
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
