use crate::{cli::Command, config::AppConfig};
use anyhow::{Result, bail};
use chrono::{DateTime, TimeZone, Utc};
use std::{collections::VecDeque, fs, path::PathBuf, sync::mpsc, thread};
use tradebot_backtest::{
    BacktestConfig, BacktestReplay, BacktestReport, BacktestService, TradeQualityMetrics,
    analyze_realized_pnls,
};
use tradebot_data::{
    DatabentoHistoricalApi, DatabentoHistoricalSource, DatabentoImportRequest, ImportedBar,
};
use tradebot_domain::{
    Bar, ContractRoot, DeliveryChannel, ReplayExecutionMode, RiskSnapshot, SimulationSettings,
    Timeframe,
};
use tradebot_engine::{
    HistoricalDataRequest, NotificationSender, QuarterlyRollPolicy, SignalPipeline,
    StaticPropRuleGuard,
};
use tradebot_execution::{AlertExecutionSink, TelegramSender, TwilioSmsSender};
use tradebot_storage::{BacktestRunMetadata, SqliteRepository, StoredMarketBar};
use tradebot_strategy_sdk::{FairValueGapConfig, FairValueGapStrategy, Strategy};
use tradebot_tui::{
    ChartTimeframe, OptimizationCandidate, OptimizationFloatRange, OptimizationIntegerRange,
    OptimizationMode, OptimizationObjective, OptimizationOutcome, OptimizationProgress,
    OptimizationSearchSpace, OptimizationSignalPreview, OptimizationTradePreview,
    OptimizationWindow, PlaybackSettings, ReplayCompareOverlay, ReplaySignalMarker,
    run_replay_dashboard,
};

const SIGNAL_CONTEXT_BARS: usize = 24;
const OPTIMIZATION_SAMPLE_COUNT: usize = 12;
const OPTIMIZATION_KEEP_COUNT: usize = 5;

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
    config: FairValueGapConfig,
    optimization_report: BacktestReport,
    optimization_raw_strategy: RawStrategySummary,
    training_objective_value: f64,
    validation_report: BacktestReport,
    validation_raw_strategy: RawStrategySummary,
    validation_objective_value: f64,
    validation_score: f64,
    validation_stability: ValidationStabilitySummary,
    training_rank: usize,
}

#[derive(Clone, Debug)]
struct WalkForwardWindow {
    request: HistoricalDataRequest,
    bars: Vec<Bar>,
    window: OptimizationWindow,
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
    }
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
    let strategy_config = config.fair_value_gap_config();
    let mut strategy = FairValueGapStrategy::new(strategy_config);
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
            strategy_settings_json: serialize_strategy_config(strategy_config)?,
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
    let mut strategy = FairValueGapStrategy::new(config.fair_value_gap_config());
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

    let initial_strategy_config = config.fair_value_gap_config();
    let initial_simulation_settings = config.replay_simulation_settings();
    let chart_timeframe = ChartTimeframe::from_source_timeframe(timeframe);
    let snapshot = repository.load_operator_snapshot()?;
    let replay_bars = bars.clone();
    let replay_request = request.clone();
    let replay = build_fair_value_gap_replay(
        bars,
        request,
        replay_backtest_config(config, initial_simulation_settings),
        initial_strategy_config,
    );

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
            build_fair_value_gap_replay(
                window_bars,
                window_request,
                replay_backtest_config(config, *simulation_settings),
                *strategy_config,
            )
        },
        |search_space, simulation_settings, progress| {
            let replay_config = replay_backtest_config(config, *simulation_settings);
            optimize_replay_candidates(
                &replay_bars,
                &replay_request,
                &replay_config,
                repository,
                search_space,
                simulation_settings,
                progress,
            )
        },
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

fn configured_replay_channels(simulation_settings: SimulationSettings) -> Vec<DeliveryChannel> {
    if simulation_settings.execution_mode == ReplayExecutionMode::FullExecutionConstraints
        && simulation_settings.require_delivery_channel
    {
        vec![DeliveryChannel::Telegram]
    } else {
        Vec::new()
    }
}

fn build_fair_value_gap_replay(
    bars: Vec<Bar>,
    request: HistoricalDataRequest,
    backtest_config: BacktestConfig,
    strategy_config: tradebot_strategy_sdk::FairValueGapConfig,
) -> BacktestReplay<FairValueGapStrategy, StaticPropRuleGuard> {
    let guard = StaticPropRuleGuard::new(backtest_config.risk_rules);
    let strategy = FairValueGapStrategy::new(strategy_config);

    BacktestReplay::new(strategy, bars, request, guard, backtest_config)
}

fn serialize_strategy_config(strategy_config: FairValueGapConfig) -> Result<String> {
    serde_json::to_string(&strategy_config).map_err(Into::into)
}

fn optimize_replay_candidates(
    bars: &[Bar],
    request: &HistoricalDataRequest,
    backtest_config: &BacktestConfig,
    repository: &SqliteRepository,
    search_space: &OptimizationSearchSpace,
    simulation_settings: &SimulationSettings,
    progress: &mut dyn FnMut(OptimizationProgress),
) -> Result<OptimizationOutcome> {
    let (optimization_window, validation_window) =
        walk_forward_windows(bars, request, search_space.walk_forward_training_percent)?;
    let candidate_configs = optimization_candidates(*search_space, OPTIMIZATION_SAMPLE_COUNT);
    let total_candidates = candidate_configs.len();
    progress(OptimizationProgress {
        completed_candidates: 0,
        total_candidates,
        status: format!("Preparing {} candidates on the training window.", total_candidates),
    });
    let validation_slices =
        split_walk_forward_window(&validation_window, search_space.validation_slice_count);
    let mut evaluated = evaluate_candidates_concurrently(
        candidate_configs,
        &optimization_window,
        &validation_window,
        &validation_slices,
        backtest_config,
        search_space,
        simulation_settings,
        progress,
    )?;

    let mut training_order = (0..evaluated.len()).collect::<Vec<_>>();
    training_order.sort_by(|left, right| {
        evaluated[*right]
            .training_objective_value
            .total_cmp(&evaluated[*left].training_objective_value)
    });
    for (rank, index) in training_order.into_iter().enumerate() {
        evaluated[index].training_rank = rank + 1;
    }

    evaluated.sort_by(|left, right| right.validation_score.total_cmp(&left.validation_score));

    let run_group = format!("optimization-{}", Utc::now().format("%Y%m%d%H%M%S"));
    let mut saved_runs = Vec::new();
    let mut candidates = Vec::new();

    for (index, evaluation) in evaluated.into_iter().take(OPTIMIZATION_KEEP_COUNT).enumerate() {
        let EvaluatedCandidate {
            config,
            optimization_report,
            optimization_raw_strategy,
            training_objective_value,
            validation_report,
            validation_raw_strategy,
            validation_objective_value,
            validation_score,
            validation_stability,
            training_rank,
        } = evaluation;
        let rank = index + 1;
        let training_run_name = format!(
            "{}-{}-{}-rank-{}",
            run_group,
            optimization_window.request.root.as_str().to_lowercase(),
            optimization_window.request.start.format("%Y%m%d%H%M"),
            rank
        );
        let validation_run_name = format!("{training_run_name}-validation");
        let optimization_summary = repository.record_backtest_run(
            &training_run_name,
            &optimization_report,
            &BacktestRunMetadata {
                strategy_name: FairValueGapStrategy::new(config).name().to_string(),
                request: optimization_window.request.clone(),
                simulation_settings: *simulation_settings,
                strategy_settings_json: serialize_strategy_config(config)?,
                run_kind: "optimization_candidate".to_string(),
                run_group: Some(run_group.clone()),
                run_rank: Some(rank),
            },
        )?;
        let validation_summary = repository.record_backtest_run(
            &validation_run_name,
            &validation_report,
            &BacktestRunMetadata {
                strategy_name: FairValueGapStrategy::new(config).name().to_string(),
                request: validation_window.request.clone(),
                simulation_settings: *simulation_settings,
                strategy_settings_json: serialize_strategy_config(config)?,
                run_kind: "optimization_validation".to_string(),
                run_group: Some(run_group.clone()),
                run_rank: Some(rank),
            },
        )?;

        candidates.push(OptimizationCandidate {
            training_rank,
            config,
            score: training_objective_value,
            validation_score,
            objective_value: training_objective_value,
            validation_objective_value,
            realized_pnl: optimization_report.metrics.realized_pnl,
            gross_realized_pnl: optimization_report.metrics.gross_realized_pnl,
            commissions_paid: optimization_report.metrics.commissions_paid,
            max_drawdown: optimization_report.metrics.max_drawdown,
            closed_trades: optimization_report.metrics.closed_trades,
            generated_signals: optimization_report.metrics.generated_signals,
            blocked_signals: optimization_report.metrics.blocked_signals,
            win_rate: optimization_report.metrics.trade_quality.win_rate,
            payoff_ratio: optimization_report.metrics.trade_quality.payoff_ratio,
            profit_factor: optimization_report.metrics.trade_quality.profit_factor,
            expectancy: optimization_report.metrics.trade_quality.expectancy,
            average_trade_net_pnl: average_trade_net_pnl(&optimization_report),
            saved_run_name: training_run_name,
            validation_run_name,
            dominant_blocker: dominant_block_reason(&optimization_report),
            raw_signal_count: optimization_raw_strategy.raw_signal_count,
            validation_raw_signal_count: validation_raw_strategy.raw_signal_count,
            recent_signals: optimization_raw_strategy.recent_signals,
            validation_recent_signals: validation_raw_strategy.recent_signals,
            trade_preview: recent_trade_preview(&optimization_report),
            validation_trade_preview: recent_trade_preview(&validation_report),
            validation_realized_pnl: validation_report.metrics.realized_pnl,
            validation_gross_realized_pnl: validation_report.metrics.gross_realized_pnl,
            validation_commissions_paid: validation_report.metrics.commissions_paid,
            validation_max_drawdown: validation_report.metrics.max_drawdown,
            validation_closed_trades: validation_report.metrics.closed_trades,
            validation_generated_signals: validation_report.metrics.generated_signals,
            validation_blocked_signals: validation_report.metrics.blocked_signals,
            validation_win_rate: validation_report.metrics.trade_quality.win_rate,
            validation_payoff_ratio: validation_report.metrics.trade_quality.payoff_ratio,
            validation_profit_factor: validation_report.metrics.trade_quality.profit_factor,
            validation_expectancy: validation_report.metrics.trade_quality.expectancy,
            validation_average_trade_net_pnl: average_trade_net_pnl(&validation_report),
            validation_dominant_blocker: dominant_block_reason(&validation_report),
            validation_slice_count: validation_stability.slice_count,
            validation_supporting_slices: validation_stability.supporting_slices,
            validation_weak_slices: validation_stability.weak_slices,
            validation_stability_score: validation_stability.stability_score,
            validation_best_slice_value: validation_stability.best_slice_value,
            validation_worst_slice_value: validation_stability.worst_slice_value,
            min_validation_closed_trades: search_space.min_validation_closed_trades,
            validation_trade_floor_met: validation_report.metrics.closed_trades
                >= search_space.min_validation_closed_trades,
        });
        saved_runs.push(optimization_summary);
        saved_runs.push(validation_summary);
    }

    Ok(OptimizationOutcome {
        mode: search_space.mode,
        objective: search_space.objective,
        optimization_window: optimization_window.window,
        validation_window: validation_window.window,
        candidates,
        saved_runs,
    })
}

fn evaluate_candidates_concurrently(
    candidate_configs: Vec<FairValueGapConfig>,
    optimization_window: &WalkForwardWindow,
    validation_window: &WalkForwardWindow,
    validation_slices: &[WalkForwardWindow],
    backtest_config: &BacktestConfig,
    search_space: &OptimizationSearchSpace,
    simulation_settings: &SimulationSettings,
    progress: &mut dyn FnMut(OptimizationProgress),
) -> Result<Vec<EvaluatedCandidate>> {
    let total_candidates = candidate_configs.len();
    let (sender, receiver) = mpsc::channel();
    let mut handles = Vec::with_capacity(total_candidates);

    for (index, config) in candidate_configs.into_iter().enumerate() {
        let sender = sender.clone();
        let optimization_window = optimization_window.clone();
        let validation_window = validation_window.clone();
        let validation_slices = validation_slices.to_vec();
        let backtest_config = backtest_config.clone();
        let search_space = *search_space;
        let simulation_settings = *simulation_settings;

        handles.push(thread::spawn(move || {
            let result = evaluate_candidate(
                config,
                &optimization_window,
                &validation_window,
                &validation_slices,
                &backtest_config,
                &search_space,
                &simulation_settings,
            );
            let _ = sender.send((index, result));
        }));
    }
    drop(sender);

    let mut finished = 0usize;
    let mut ordered_results = vec![None; total_candidates];
    while finished < total_candidates {
        let (index, result) =
            receiver.recv().map_err(|error| anyhow::anyhow!("optimizer worker failed: {error}"))?;
        finished += 1;
        progress(OptimizationProgress {
            completed_candidates: finished,
            total_candidates,
            status: format!(
                "Completed candidate {}/{}. Ranking will start after all workers finish.",
                finished, total_candidates
            ),
        });
        ordered_results[index] = Some(result?);
    }

    for handle in handles {
        handle.join().map_err(|_| anyhow::anyhow!("optimizer worker thread panicked"))?;
    }

    ordered_results
        .into_iter()
        .map(|entry| entry.ok_or_else(|| anyhow::anyhow!("missing optimizer result")))
        .collect()
}

fn evaluate_candidate(
    config: FairValueGapConfig,
    optimization_window: &WalkForwardWindow,
    validation_window: &WalkForwardWindow,
    validation_slices: &[WalkForwardWindow],
    backtest_config: &BacktestConfig,
    search_space: &OptimizationSearchSpace,
    simulation_settings: &SimulationSettings,
) -> Result<EvaluatedCandidate> {
    let optimization_raw_strategy = collect_raw_strategy_signals(
        &optimization_window.bars,
        backtest_config.roll_days_before_expiry,
        backtest_config.risk_rules.max_contracts,
        backtest_config.risk_rules.daily_loss_limit,
        config,
    );
    let validation_raw_strategy = collect_raw_strategy_signals(
        &validation_window.bars,
        backtest_config.roll_days_before_expiry,
        backtest_config.risk_rules.max_contracts,
        backtest_config.risk_rules.daily_loss_limit,
        config,
    );

    let mut candidate_backtest_config = backtest_config.clone();
    candidate_backtest_config.simulation_settings = *simulation_settings;
    let mut optimization_replay = build_fair_value_gap_replay(
        optimization_window.bars.clone(),
        optimization_window.request.clone(),
        candidate_backtest_config,
        config,
    );
    while optimization_replay.step()? {}
    let optimization_report = optimization_replay.report();
    let training_objective_value =
        optimization_score(search_space, &optimization_report, &optimization_raw_strategy);

    let mut validation_backtest_config = backtest_config.clone();
    validation_backtest_config.simulation_settings = *simulation_settings;
    let mut validation_replay = build_fair_value_gap_replay(
        validation_window.bars.clone(),
        validation_window.request.clone(),
        validation_backtest_config,
        config,
    );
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

    Ok(EvaluatedCandidate {
        config,
        optimization_report,
        optimization_raw_strategy,
        training_objective_value,
        validation_report,
        validation_raw_strategy,
        validation_objective_value,
        validation_score,
        validation_stability,
        training_rank: 0,
    })
}

fn optimization_candidates(
    search_space: OptimizationSearchSpace,
    sample_count: usize,
) -> Vec<FairValueGapConfig> {
    let mut candidates = vec![search_space.initial_guess_config()];
    let mut seed = optimization_seed(&search_space);

    while candidates.len() < sample_count.max(1) {
        candidates.push(FairValueGapConfig {
            entry_model: search_space.entry_model,
            min_gap_points: random_f64_inclusive(&mut seed, search_space.min_gap_points),
            min_displacement_points: random_f64_inclusive(
                &mut seed,
                search_space.min_displacement_points,
            ),
            max_gap_age_bars: random_usize_inclusive(&mut seed, search_space.max_gap_age_bars),
            entry_level_ratio: random_f64_inclusive(&mut seed, search_space.entry_level_ratio)
                .clamp(0.0, 1.0),
            setup_timeframe_minutes: search_space.setup_timeframe_minutes,
            confirmation_timeframe_minutes: search_space.confirmation_timeframe_minutes,
            entry_window_start_et: search_space.entry_window_start_et,
            entry_window_end_et: search_space.entry_window_end_et,
        });
    }

    candidates
}

fn walk_forward_windows(
    bars: &[Bar],
    request: &HistoricalDataRequest,
    training_percent: usize,
) -> Result<(WalkForwardWindow, WalkForwardWindow)> {
    if bars.len() < 4 {
        bail!("Need at least 4 bars to run walk-forward optimization.");
    }

    let training_percent = training_percent.clamp(10, 90);
    let split_index = ((bars.len() * training_percent) / 100).clamp(1, bars.len() - 1);
    let (training_bars, validation_bars) = bars.split_at(split_index);

    if training_bars.is_empty() || validation_bars.is_empty() {
        bail!("Walk-forward split produced an empty training or validation window.");
    }

    Ok((
        WalkForwardWindow {
            request: HistoricalDataRequest {
                root: request.root,
                timeframe: request.timeframe,
                start: training_bars.first().map(|bar| bar.timestamp).unwrap_or(request.start),
                end: training_bars.last().map(|bar| bar.timestamp).unwrap_or(request.end),
            },
            bars: training_bars.to_vec(),
            window: optimization_window(training_bars),
        },
        WalkForwardWindow {
            request: HistoricalDataRequest {
                root: request.root,
                timeframe: request.timeframe,
                start: validation_bars.first().map(|bar| bar.timestamp).unwrap_or(request.start),
                end: validation_bars.last().map(|bar| bar.timestamp).unwrap_or(request.end),
            },
            bars: validation_bars.to_vec(),
            window: optimization_window(validation_bars),
        },
    ))
}

fn optimization_window(bars: &[Bar]) -> OptimizationWindow {
    let Some(first_bar) = bars.first() else {
        return OptimizationWindow {
            start: Utc::now(),
            end: Utc::now(),
            label: "No bars".to_string(),
        };
    };
    let Some(last_bar) = bars.last() else {
        return OptimizationWindow {
            start: Utc::now(),
            end: Utc::now(),
            label: "No bars".to_string(),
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

    let window_bars = bars
        .iter()
        .filter(|bar| bar.timestamp >= window.start && bar.timestamp <= window.end)
        .cloned()
        .collect::<Vec<_>>();

    let window_request = HistoricalDataRequest {
        root: request.root,
        timeframe: request.timeframe,
        start: window.start,
        end: window.end,
    };

    if window_bars.is_empty() {
        (bars.to_vec(), request.clone())
    } else {
        (window_bars, window_request)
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
            window: optimization_window(&bars),
            bars,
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
    config: FairValueGapConfig,
) -> Result<ValidationStabilitySummary> {
    let mut slice_values = Vec::with_capacity(slices.len());

    for slice in slices {
        let value = if search_space.mode == OptimizationMode::StrategyOnly {
            collect_raw_strategy_signals(
                &slice.bars,
                backtest_config.roll_days_before_expiry,
                backtest_config.risk_rules.max_contracts,
                backtest_config.risk_rules.daily_loss_limit,
                config,
            )
            .raw_signal_count as f64
        } else {
            let mut slice_backtest_config = backtest_config.clone();
            slice_backtest_config.simulation_settings = *simulation_settings;
            let mut replay = build_fair_value_gap_replay(
                slice.bars.clone(),
                slice.request.clone(),
                slice_backtest_config,
                config,
            );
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
    strategy_config: FairValueGapConfig,
) -> RawStrategySummary {
    let mut strategy = FairValueGapStrategy::new(strategy_config);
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

        let Some(signal) = strategy.on_bar(&context, bar) else {
            continue;
        };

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
    base_config: FairValueGapConfig,
    candidate_config: FairValueGapConfig,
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

    fold_usize(&mut seed, search_space.walk_forward_training_percent);
    fold_usize(&mut seed, search_space.validation_slice_count);
    fold_usize(&mut seed, search_space.min_validation_closed_trades);
    fold_float_range(&mut seed, search_space.min_gap_points);
    fold_float_range(&mut seed, search_space.min_displacement_points);
    fold_integer_range(&mut seed, search_space.max_gap_age_bars);
    fold_float_range(&mut seed, search_space.entry_level_ratio);

    seed
}

fn fold_float_range(seed: &mut u64, range: OptimizationFloatRange) {
    for value in [range.min, range.max, range.guess] {
        *seed ^= value.to_bits().rotate_left(13);
        *seed = next_random(*seed);
    }
}

fn fold_integer_range(seed: &mut u64, range: OptimizationIntegerRange) {
    for value in [range.min as u64, range.max as u64, range.guess as u64] {
        *seed ^= value.rotate_left(7);
        *seed = next_random(*seed);
    }
}

fn fold_usize(seed: &mut u64, value: usize) {
    *seed ^= (value as u64).rotate_left(11);
    *seed = next_random(*seed);
}

fn next_random(seed: u64) -> u64 {
    let mut next = seed;
    next ^= next << 13;
    next ^= next >> 7;
    next ^= next << 17;
    next
}

fn random_f64_inclusive(seed: &mut u64, range: OptimizationFloatRange) -> f64 {
    let (min, max) = range.normalized();
    if (max - min).abs() < f64::EPSILON {
        return min;
    }

    *seed = next_random(*seed);
    let ratio = (*seed as f64) / (u64::MAX as f64);
    min + (max - min) * ratio
}

fn random_usize_inclusive(seed: &mut u64, range: OptimizationIntegerRange) -> usize {
    let (min, max) = range.normalized();
    if min >= max {
        return min;
    }

    *seed = next_random(*seed);
    let span = max - min + 1;
    min + (*seed as usize % span)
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
        ValidationStabilitySummary, summarize_validation_stability, validation_ranking_score,
    };
    use tradebot_backtest::{BacktestMetrics, BacktestReport, TradeQualityMetrics};
    use tradebot_domain::RiskSnapshot;
    use tradebot_tui::{
        OptimizationFloatRange, OptimizationIntegerRange, OptimizationMode, OptimizationObjective,
        OptimizationSearchSpace,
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
            mode: OptimizationMode::ExecutionAware,
            objective: OptimizationObjective::HighestValidationNetPnl,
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
}
