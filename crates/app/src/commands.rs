use crate::{cli::Command, config::AppConfig};
use anyhow::{Result, bail};
use chrono::{DateTime, TimeZone, Utc};
use std::{collections::VecDeque, path::PathBuf};
use tradebot_backtest::{BacktestConfig, BacktestReplay, BacktestReport, BacktestService};
use tradebot_data::{
    DatabentoHistoricalApi, DatabentoHistoricalSource, DatabentoImportRequest, ImportedBar,
};
use tradebot_domain::{ContractRoot, DeliveryChannel, RiskSnapshot, Timeframe};
use tradebot_engine::{
    HistoricalDataRequest, NotificationSender, QuarterlyRollPolicy, SignalPipeline,
    StaticPropRuleGuard,
};
use tradebot_execution::{AlertExecutionSink, TelegramSender, TwilioSmsSender};
use tradebot_storage::{SqliteRepository, StoredMarketBar};
use tradebot_strategy_sdk::MovingAverageCrossoverStrategy;
use tradebot_tui::{PlaybackSettings, run_replay_dashboard};

const SIGNAL_CONTEXT_BARS: usize = 24;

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
    let mut strategy = MovingAverageCrossoverStrategy::new(
        config.strategy.short_window,
        config.strategy.long_window,
    );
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
    let mut strategy = MovingAverageCrossoverStrategy::new(
        config.strategy.short_window,
        config.strategy.long_window,
    );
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
    let request = resolve_request(source, root, timeframe, start, end, repository)?;
    let bars = repository.load_market_bars(source, root, timeframe, request.start, request.end)?;
    if bars.is_empty() {
        bail!("No stored bars found for {source}/{}/{}", root.as_str(), timeframe.label());
    }

    let backtest_config = backtest_config(config);
    let guard = StaticPropRuleGuard::new(backtest_config.risk_rules);
    let strategy = MovingAverageCrossoverStrategy::new(
        config.strategy.short_window,
        config.strategy.long_window,
    );
    let mut replay = BacktestReplay::new(strategy, bars, request, guard, backtest_config);
    let snapshot = repository.load_operator_snapshot()?;

    run_replay_dashboard(&mut replay, &snapshot, PlaybackSettings::from_millis(playback_ms.max(1)))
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
