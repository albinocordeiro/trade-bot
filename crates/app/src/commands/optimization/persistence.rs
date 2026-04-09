use super::controller::EvolutionRuntime;
use super::eval::{
    average_trade_net_pnl, dominant_block_reason, recent_trade_preview, strategy_config_signature,
};
use super::*;

pub(super) fn optimization_candidate_record(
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

pub(super) fn optimized_strategy_result_record(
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

pub(super) fn optimized_strategy_result_records(
    runtime: &EvolutionRuntime,
) -> Result<Vec<OptimizedStrategyResultRecord>> {
    runtime
        .elite_archive
        .iter()
        .map(|candidate| optimized_strategy_result_record(runtime, candidate))
        .collect()
}

#[derive(Clone, Debug)]
pub(super) struct IncumbentDiagnosticRuns {
    training_run_name: String,
    validation_run_name: String,
    test_run_name: String,
}

pub(super) fn persist_completed_generation_artifacts(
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

pub(super) fn persist_incumbent_generation_runs(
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

#[allow(clippy::too_many_arguments)]
pub(super) fn persist_optimizer_diagnostic_run(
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

pub(super) fn optimizer_diagnostic_run_name(
    session_key: &str,
    completed_generation: usize,
    window_label: &str,
) -> String {
    format!("optimizer-{session_key}-gen-{completed_generation}-{window_label}")
}

pub(super) fn attach_incumbent_run_names(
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

pub(super) fn optimizer_generation_record(
    runtime: &EvolutionRuntime,
) -> Result<OptimizerGenerationRecord> {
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

pub(super) fn persist_strategy_leaderboard_entries(
    repository: &SqliteRepository,
    records: &[OptimizedStrategyResultRecord],
) -> Result<()> {
    for record in records {
        repository.upsert_optimized_strategy_result(record)?;
    }
    Ok(())
}

pub(super) fn merge_candidate_into_archive(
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

pub(super) fn candidate_health_score(candidate: &OptimizationCandidate) -> usize {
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
        (MIN_EXIT_REWARD_TO_RISK_RATIO..=MAX_EXIT_REWARD_TO_RISK_RATIO).contains(&ratio)
    }) {
        score += 1;
    }

    score
}

pub(super) fn candidate_promotion_ready(candidate: &OptimizationCandidate) -> bool {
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
            (MIN_EXIT_REWARD_TO_RISK_RATIO..=MAX_EXIT_REWARD_TO_RISK_RATIO).contains(&ratio)
        })
}

pub(super) fn candidate_exit_ratio(candidate: &OptimizationCandidate) -> Option<f64> {
    let trade_management = strategy_trade_management(candidate.config);

    if trade_management.stop_loss_points <= f64::EPSILON
        || trade_management.reward_multiple() <= f64::EPSILON
    {
        None
    } else {
        Some(trade_management.reward_multiple())
    }
}

pub(super) fn seed_fixture_data(
    root: ContractRoot,
    timeframe: Timeframe,
    repository: &SqliteRepository,
) -> Result<usize> {
    let source = DatabentoHistoricalSource::new(fixtures_dir());
    let request =
        HistoricalDataRequest { root, timeframe, start: fixture_start(), end: fixture_end() };
    persist_imported_bars(repository, source.load_imported_bars(&request)?)
}

pub(super) fn persist_imported_bars(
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

pub(super) fn fixture_start() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 3, 9, 14, 0, 0).single().expect("valid fixture start")
}

pub(super) fn fixture_end() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 3, 9, 14, 15, 0).single().expect("valid fixture end")
}

pub(super) fn fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/databento")
}
