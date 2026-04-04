use super::{
    optimization, paper,
    shared::{
        backtest_config, build_manifest_replay, replay_backtest_config, serialize_strategy_manifest,
    },
};
use crate::config::AppConfig;
use anyhow::{Result, bail};
use chrono::{DateTime, Utc};
use std::{collections::VecDeque, fs, path::PathBuf};
use tradebot_backtest::{
    BacktestConfig, BacktestReport, BacktestService, TradeQualityMetrics, analyze_realized_pnls,
};
use tradebot_domain::{ContractRoot, DeliveryChannel, RiskSnapshot, SimulationSettings, Timeframe};
use tradebot_engine::{
    HistoricalDataRequest, NotificationSender, QuarterlyRollPolicy, SignalPipeline,
    StaticPropRuleGuard,
};
use tradebot_execution::{AlertExecutionSink, TelegramSender, TwilioSmsSender};
use tradebot_storage::{BacktestRunMetadata, SqliteRepository};
use tradebot_strategy_sdk::StrategyRegistry;
use tradebot_tui::{
    ChartTimeframe, PlaybackSettings, ReplayCompareOverlay, ReplayStrategyConfig,
    replay_strategy_config_from_manifest, run_replay_dashboard,
};

const SIGNAL_CONTEXT_BARS: usize = 24;

pub(super) fn run_demo(config: &AppConfig, repository: &SqliteRepository) -> Result<()> {
    let root = ContractRoot::Mes;
    let timeframe = Timeframe::OneMinute;
    let imported = optimization::seed_fixture_data(root, timeframe, repository)?;
    let report = run_backtest(
        root,
        timeframe,
        Some(optimization::fixture_start()),
        Some(optimization::fixture_end()),
        "databento_csv",
        config,
        repository,
    )?;
    let signals = run_signal_replay(
        root,
        timeframe,
        Some(optimization::fixture_start()),
        Some(optimization::fixture_end()),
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

pub(super) fn run_backtest(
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

pub(super) fn run_signal_replay(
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

pub(super) fn configured_delivery_channels(config: &AppConfig) -> Vec<DeliveryChannel> {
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

pub(super) fn run_tui_replay(
    root: ContractRoot,
    timeframe: Timeframe,
    start: Option<DateTime<Utc>>,
    end: Option<DateTime<Utc>>,
    playback_ms: u64,
    source: &str,
    config: &AppConfig,
    repository: &SqliteRepository,
) -> Result<()> {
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
    let optimizer = optimization::EvolutionOptimizerController::new(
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
                optimization::replay_window_slice(&replay_bars, &replay_request, window);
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
            let (window_bars, _window_request) =
                optimization::replay_window_slice(&replay_bars, &replay_request, window);
            build_replay_compare_overlay(
                &window_bars,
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
            paper::create_paper_trading_session_from_optimized_strategy(
                repository,
                config,
                entry,
                config.default_paper_trading_provider(),
                config.default_paper_trading_environment(),
                "tui_leaderboard",
            )
        },
        |session_id| paper::stop_paper_trading_session(repository, session_id),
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

fn build_replay_compare_overlay(
    bars: &[tradebot_domain::Bar],
    backtest_config: &BacktestConfig,
    base_config: ReplayStrategyConfig,
    candidate_config: ReplayStrategyConfig,
) -> ReplayCompareOverlay {
    let base_summary = optimization::collect_raw_strategy_signals(
        bars,
        backtest_config.roll_days_before_expiry,
        backtest_config.risk_rules.max_contracts,
        backtest_config.risk_rules.daily_loss_limit,
        base_config,
    );
    let candidate_summary = optimization::collect_raw_strategy_signals(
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
