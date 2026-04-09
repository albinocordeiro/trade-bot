use super::{
    optimization, paper,
    shared::{
        backtest_config, build_manifest_replay, replay_backtest_config, serialize_strategy_manifest,
    },
};
use crate::config::AppConfig;
use anyhow::{Result, bail};
use chrono::{DateTime, Utc};
use std::{collections::VecDeque, fmt::Write as _, fs, path::PathBuf};
use tradebot_backtest::{
    BacktestConfig, BacktestReport, BacktestService, TradeQualityMetrics, analyze_realized_pnls,
};
use tradebot_domain::{ContractRoot, DeliveryChannel, RiskSnapshot, SimulationSettings, Timeframe};
use tradebot_engine::{
    HistoricalDataRequest, NotificationSender, QuarterlyRollPolicy, SignalPipeline,
    StaticPropRuleGuard,
};
use tradebot_execution::{AlertExecutionSink, TelegramSender, TwilioSmsSender};
use tradebot_storage::{BacktestRunMetadata, SqliteRepository, StoredRunSummary};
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
        let simulation_settings = SimulationSettings::default();
        let Some(decision) = pipeline.process_bar(
            &mut strategy,
            &guard,
            &mut sink,
            tradebot_engine::SignalPipelineInput {
                bar: &bar,
                context_bars: &context_bars,
                current_position: 0,
                risk_snapshot: risk,
                simulation_settings: &simulation_settings,
                channels: channels.clone(),
                manual_ack_required: rules.manual_ack_required,
            },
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

#[allow(clippy::too_many_arguments)]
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
        |run_name| export_run_journal_markdown(repository, run_name),
        || repository.load_top_optimized_strategy_results(3),
        || repository.load_recent_paper_trading_sessions(10),
        |session_id| repository.load_paper_trading_session_events(session_id, 20),
        |session_id| paper::load_recent_bars_for_tui(repository, config, session_id, 80),
        |session_id| paper::load_account_snapshot_for_tui(repository, config, session_id),
        |session_id| paper::load_gateway_summary_for_tui(repository, config, session_id),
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
        |session_id| paper::start_gateway_for_tui(repository, config, session_id),
        |session_id| paper::open_gateway_login_for_tui(repository, config, session_id),
        |session_id| paper::start_paper_trading_session_for_tui(repository, config, session_id),
        |session_id| paper::spawn_paper_runtime_for_tui(config, session_id, 5, 200),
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

fn export_run_journal_markdown(repository: &SqliteRepository, run_name: &str) -> Result<PathBuf> {
    let recent_runs = repository.load_recent_runs(100)?;
    let Some(selected_index) = recent_runs.iter().position(|run| run.name == run_name) else {
        bail!("Could not find saved run {run_name} in recent history.");
    };

    let selected_run = &recent_runs[selected_index];
    let comparison_run = recent_runs.get(selected_index + 1);
    let walk_forward_peer = find_walk_forward_peer(&recent_runs, selected_run);
    let trade_quality = load_run_trade_quality(repository, run_name).ok();

    let export_dir = PathBuf::from("exports");
    fs::create_dir_all(&export_dir)?;

    let output_path = export_dir.join(format!("{}-journal.md", sanitize_filename(run_name)));
    fs::write(
        &output_path,
        build_run_journal_markdown(
            selected_run,
            comparison_run,
            walk_forward_peer,
            trade_quality.as_ref(),
        ),
    )?;
    Ok(output_path)
}

fn build_run_journal_markdown(
    selected_run: &StoredRunSummary,
    comparison_run: Option<&StoredRunSummary>,
    walk_forward_peer: Option<&StoredRunSummary>,
    trade_quality: Option<&TradeQualityMetrics>,
) -> String {
    let mut markdown = String::new();

    writeln!(&mut markdown, "# Research Journal Snapshot: {}", selected_run.name).unwrap();
    writeln!(&mut markdown).unwrap();
    writeln!(&mut markdown, "## Snapshot").unwrap();
    writeln!(&mut markdown, "- Saved: {}", selected_run.created_at).unwrap();
    writeln!(&mut markdown, "- Kind: {}", human_run_kind_label(&selected_run.run_kind)).unwrap();
    writeln!(&mut markdown, "- Strategy: {}", selected_run.strategy_name).unwrap();
    writeln!(&mut markdown, "- Market: {} {}", selected_run.root, selected_run.timeframe).unwrap();
    writeln!(&mut markdown, "- Range: {} -> {}", selected_run.start_at, selected_run.end_at)
        .unwrap();
    if let Some(rank) = selected_run.run_rank {
        writeln!(&mut markdown, "- Optimization rank: #{rank}").unwrap();
    }
    if let Some(group) = &selected_run.run_group {
        writeln!(&mut markdown, "- Run group: {group}").unwrap();
    }

    writeln!(&mut markdown).unwrap();
    writeln!(&mut markdown, "## Performance").unwrap();
    writeln!(
        &mut markdown,
        "- Net PnL: {:.2} (gross {:.2}, fees {:.2})",
        selected_run.realized_pnl, selected_run.gross_realized_pnl, selected_run.commissions_paid
    )
    .unwrap();
    writeln!(&mut markdown, "- Max drawdown: {:.2}", selected_run.max_drawdown).unwrap();
    writeln!(
        &mut markdown,
        "- Signals: {} | Closed trades: {} | Bars processed: {}",
        selected_run.generated_signals, selected_run.closed_trades, selected_run.processed_bars
    )
    .unwrap();

    writeln!(&mut markdown).unwrap();
    writeln!(&mut markdown, "## Trade Quality").unwrap();
    match trade_quality {
        Some(metrics) if selected_run.closed_trades > 0 => {
            writeln!(
                &mut markdown,
                "- Win rate: {:.1}% | Expectancy: {:.2} | Profit factor: {:.2} | Payoff ratio: {:.2}",
                metrics.win_rate, metrics.expectancy, metrics.profit_factor, metrics.payoff_ratio
            )
            .unwrap();
            writeln!(
                &mut markdown,
                "- Average winner: {:.2} | Average loser: {:.2}",
                metrics.average_winner, metrics.average_loser
            )
            .unwrap();
            writeln!(
                &mut markdown,
                "- Streaks: wins {} | losses {}",
                metrics.max_win_streak, metrics.max_loss_streak
            )
            .unwrap();
        }
        Some(_) => {
            writeln!(&mut markdown, "- No closed trades were stored for this run yet.").unwrap();
        }
        None => {
            writeln!(&mut markdown, "- Trade quality metrics were unavailable for this run.")
                .unwrap();
        }
    }

    writeln!(&mut markdown).unwrap();
    writeln!(&mut markdown, "## Walk-Forward Context").unwrap();
    match walk_forward_peer {
        Some(peer) => {
            writeln!(
                &mut markdown,
                "- Peer run: {} ({})",
                peer.name,
                human_run_kind_label(&peer.run_kind)
            )
            .unwrap();
            writeln!(
                &mut markdown,
                "- Peer net PnL: {:.2} | drawdown {:.2} | trades {} | signals {}",
                peer.realized_pnl, peer.max_drawdown, peer.closed_trades, peer.generated_signals
            )
            .unwrap();
            writeln!(
                &mut markdown,
                "- Train/validate net delta: {}",
                format_signed(selected_run.realized_pnl - peer.realized_pnl)
            )
            .unwrap();
        }
        None => {
            writeln!(&mut markdown, "- No walk-forward peer was found for this saved run.")
                .unwrap();
        }
    }

    writeln!(&mut markdown).unwrap();
    writeln!(&mut markdown, "## Comparison vs Previous Saved Run").unwrap();
    match comparison_run {
        Some(previous_run) => {
            writeln!(&mut markdown, "- Baseline: {}", previous_run.name).unwrap();
            writeln!(
                &mut markdown,
                "- Net PnL delta: {}",
                format_signed(selected_run.realized_pnl - previous_run.realized_pnl)
            )
            .unwrap();
            writeln!(
                &mut markdown,
                "- Drawdown delta: {}",
                format_signed(selected_run.max_drawdown - previous_run.max_drawdown)
            )
            .unwrap();
            writeln!(
                &mut markdown,
                "- Closed trades delta: {}",
                format_signed_usize(selected_run.closed_trades, previous_run.closed_trades)
            )
            .unwrap();
            writeln!(
                &mut markdown,
                "- Signals delta: {}",
                format_signed_usize(selected_run.generated_signals, previous_run.generated_signals)
            )
            .unwrap();
        }
        None => {
            writeln!(&mut markdown, "- No older saved run was available for comparison.").unwrap();
        }
    }

    writeln!(&mut markdown).unwrap();
    writeln!(&mut markdown, "## Research Prompts").unwrap();
    writeln!(&mut markdown, "- What chart events explain the net PnL result on this run?").unwrap();
    writeln!(
        &mut markdown,
        "- Does the drawdown profile justify the delta versus the previous saved run?"
    )
    .unwrap();
    writeln!(
        &mut markdown,
        "- What should change before promoting this setup to the next validation step?"
    )
    .unwrap();

    markdown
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

fn find_walk_forward_peer<'a>(
    runs: &'a [StoredRunSummary],
    selected_run: &StoredRunSummary,
) -> Option<&'a StoredRunSummary> {
    let run_group = selected_run.run_group.as_ref()?;
    let run_rank = selected_run.run_rank?;

    runs.iter().find(|run| {
        run.name != selected_run.name
            && run.run_group.as_ref() == Some(run_group)
            && run.run_rank == Some(run_rank)
    })
}

fn human_run_kind_label(run_kind: &str) -> &'static str {
    match run_kind {
        "optimization_candidate" => "optimization candidate",
        "optimization_validation" => "optimization validation",
        "backtest" => "backtest",
        _ => "saved run",
    }
}

fn format_signed(value: f64) -> String {
    if value >= 0.0 { format!("+{value:.2}") } else { format!("{value:.2}") }
}

fn format_signed_usize(current: usize, previous: usize) -> String {
    if current >= previous {
        format!("+{}", current - previous)
    } else {
        format!("-{}", previous - current)
    }
}

#[cfg(test)]
mod tests {
    use super::{build_run_journal_markdown, find_walk_forward_peer};
    use tradebot_backtest::TradeQualityMetrics;
    use tradebot_storage::StoredRunSummary;

    #[test]
    fn journal_markdown_includes_baseline_and_walk_forward_context() {
        let selected_run = stored_run("candidate", "optimization_validation", 250.0, 40.0, 14, 6);
        let previous_run = stored_run("baseline", "backtest", 200.0, 55.0, 16, 3);
        let walk_forward_peer =
            stored_run("train-peer", "optimization_candidate", 180.0, 35.0, 12, 5);
        let markdown = build_run_journal_markdown(
            &selected_run,
            Some(&previous_run),
            Some(&walk_forward_peer),
            Some(&TradeQualityMetrics {
                win_rate: 60.0,
                average_winner: 25.0,
                average_loser: 11.5,
                payoff_ratio: 2.2,
                profit_factor: 1.8,
                expectancy: 12.5,
                max_win_streak: 3,
                max_loss_streak: 1,
            }),
        );

        assert!(markdown.contains("# Research Journal Snapshot: candidate"));
        assert!(markdown.contains("## Walk-Forward Context"));
        assert!(markdown.contains("Train/validate net delta: +70.00"));
        assert!(markdown.contains("## Comparison vs Previous Saved Run"));
        assert!(markdown.contains("Net PnL delta: +50.00"));
        assert!(markdown.contains("## Research Prompts"));
    }

    #[test]
    fn walk_forward_peer_matches_same_group_and_rank() {
        let selected_run = stored_run("validate", "optimization_validation", 250.0, 40.0, 14, 6);
        let peer = stored_run("train", "optimization_candidate", 180.0, 35.0, 12, 5);
        let unrelated = StoredRunSummary {
            name: "other".to_string(),
            run_group: Some("wf-2".to_string()),
            ..stored_run("other", "backtest", 10.0, 5.0, 2, 1)
        };

        let runs = vec![selected_run.clone(), peer.clone(), unrelated];
        let matched = find_walk_forward_peer(&runs, &selected_run);

        assert_eq!(matched.map(|run| run.name.as_str()), Some("train"));
    }

    fn stored_run(
        name: &str,
        run_kind: &str,
        realized_pnl: f64,
        max_drawdown: f64,
        generated_signals: usize,
        closed_trades: usize,
    ) -> StoredRunSummary {
        StoredRunSummary {
            name: name.to_string(),
            created_at: "2026-03-29T00:00:00Z".to_string(),
            run_kind: run_kind.to_string(),
            run_group: Some("wf-1".to_string()),
            run_rank: Some(2),
            strategy_name: "fair_value_gap".to_string(),
            root: "MES".to_string(),
            timeframe: "1m".to_string(),
            start_at: "2026-03-09T14:00:00Z".to_string(),
            end_at: "2026-03-09T15:00:00Z".to_string(),
            processed_bars: 60,
            realized_pnl,
            gross_realized_pnl: realized_pnl + 12.0,
            unrealized_pnl: 0.0,
            commissions_paid: 2.0,
            max_drawdown,
            generated_signals,
            closed_trades,
        }
    }
}
