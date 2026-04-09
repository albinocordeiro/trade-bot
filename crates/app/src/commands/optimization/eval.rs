use super::*;

pub(super) fn evaluate_training_objective(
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

#[allow(clippy::too_many_arguments)]
pub(super) fn evaluate_candidate(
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

pub(super) fn compare_validation_candidates(
    left: &EvaluatedCandidate,
    right: &EvaluatedCandidate,
) -> Ordering {
    right
        .validation_score
        .total_cmp(&left.validation_score)
        .then_with(|| left.candidate_index.cmp(&right.candidate_index))
}

pub(super) fn top_training_survivors(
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

pub(super) fn optimization_stage_two_survivor_count(total_candidates: usize) -> usize {
    if total_candidates <= OPTIMIZATION_KEEP_COUNT {
        return total_candidates;
    }

    integer_sqrt(total_candidates)
        .clamp(OPTIMIZATION_STAGE_TWO_MIN_SURVIVORS, OPTIMIZATION_STAGE_TWO_MAX_SURVIVORS)
        .min(total_candidates)
}

pub(super) fn integer_sqrt(value: usize) -> usize {
    (value as f64).sqrt().floor() as usize
}

pub(super) fn training_rank_for_candidate(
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

pub(super) fn random_candidate_config(
    search_space: OptimizationSearchSpace,
    seed: &mut u64,
) -> ReplayStrategyConfig {
    optimizer_strategy::random_candidate_config(search_space, seed)
}

pub(super) fn build_generation_population(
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
                2..=5 => {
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

pub(super) fn normalize_candidate_to_search_space(
    search_space: OptimizationSearchSpace,
    candidate: ReplayStrategyConfig,
) -> ReplayStrategyConfig {
    optimizer_strategy::normalize_candidate_to_search_space(search_space, candidate)
}

pub(super) fn validate_trade_management_search_space(
    search_space: &OptimizationSearchSpace,
) -> Result<()> {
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
pub(super) fn normalize_trade_management(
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

pub(super) fn feasible_reward_multiple_bounds(
    search_space: &OptimizationSearchSpace,
) -> Option<(f64, f64)> {
    let (reward_min, reward_max) = search_space.reward_multiple.normalized();
    let bounded_min = reward_min.max(MIN_EXIT_REWARD_TO_RISK_RATIO);
    let bounded_max = reward_max.min(MAX_EXIT_REWARD_TO_RISK_RATIO);

    if bounded_min <= bounded_max {
        Some((bounded_min.max(0.0), bounded_max.max(0.0)))
    } else {
        None
    }
}

pub(super) fn remember_candidate(
    seen: &mut BTreeSet<String>,
    candidate: ReplayStrategyConfig,
) -> bool {
    let Ok(signature) = strategy_config_signature(candidate) else {
        return true;
    };
    seen.insert(signature)
}

pub(super) fn strategy_config_signature(candidate: ReplayStrategyConfig) -> Result<String> {
    serialize_strategy_manifest(&strategy_manifest_for_config(candidate)?)
}

pub(super) fn generate_optimizer_session_key(root: &str, strategy_name: &str) -> String {
    format!(
        "{}-{}-{}",
        root.to_lowercase(),
        strategy_name,
        Utc::now().timestamp_nanos_opt().unwrap_or_default()
    )
}

pub(super) fn crossover_candidate(
    search_space: OptimizationSearchSpace,
    left: ReplayStrategyConfig,
    right: ReplayStrategyConfig,
    seed: &mut u64,
) -> ReplayStrategyConfig {
    optimizer_strategy::crossover_candidate(search_space, left, right, seed)
}

pub(super) fn mutate_candidate(
    search_space: OptimizationSearchSpace,
    candidate: ReplayStrategyConfig,
    seed: &mut u64,
) -> ReplayStrategyConfig {
    optimizer_strategy::mutate_candidate(search_space, candidate, seed)
}

pub(super) fn walk_forward_windows(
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

pub(super) fn final_calendar_months_start_index(bars: &[Bar], month_count: usize) -> Option<usize> {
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

pub(super) fn hydrate_snapshot_window_indices(
    bars: &[Bar],
    snapshot: &mut OptimizationSessionSnapshot,
) {
    hydrate_window_indices(bars, &mut snapshot.optimization_window);
    hydrate_window_indices(bars, &mut snapshot.validation_window);
    hydrate_window_indices(bars, &mut snapshot.test_window);
}

pub(super) fn snapshot_matches_current_split_policy(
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

pub(super) fn snapshot_matches_current_request(
    request: &HistoricalDataRequest,
    snapshot: &OptimizationSessionSnapshot,
) -> bool {
    snapshot.root == request.root.as_str()
        && snapshot.timeframe == request.timeframe.label()
        && snapshot.request_start == request.start
        && snapshot.request_end == request.end
}

pub(super) fn same_window(left: &OptimizationWindow, right: &OptimizationWindow) -> bool {
    left.start == right.start
        && left.end == right.end
        && left.start_index == right.start_index
        && left.end_index_exclusive == right.end_index_exclusive
}

pub(super) fn hydrate_window_indices(bars: &[Bar], window: &mut OptimizationWindow) {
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

pub(super) fn build_walk_forward_window(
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

pub(super) fn optimization_window(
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

pub(super) fn replay_window_slice(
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

pub(super) fn optimization_score(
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

pub(super) fn validation_ranking_score(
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

pub(super) fn validation_trade_floor_shortfall(
    closed_trades: usize,
    min_closed_trades: usize,
) -> f64 {
    if min_closed_trades == 0 || closed_trades >= min_closed_trades {
        0.0
    } else {
        (min_closed_trades.saturating_sub(closed_trades) as f64) / min_closed_trades as f64
    }
}

pub(super) fn split_walk_forward_window(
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

pub(super) fn evaluate_validation_stability(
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

pub(super) fn summarize_validation_stability(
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

pub(super) fn collect_raw_strategy_signals(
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

pub(super) fn optimization_seed(search_space: &OptimizationSearchSpace) -> u64 {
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

pub(super) fn fold_float_range(seed: &mut u64, range: OptimizationFloatRange) {
    for value in [range.min, range.max, range.guess] {
        *seed ^= value.to_bits().rotate_left(13);
        *seed = next_random(*seed);
    }
}

pub(super) fn fold_usize(seed: &mut u64, value: usize) {
    *seed ^= (value as u64).rotate_left(11);
    *seed = next_random(*seed);
}

pub(super) fn fold_str(seed: &mut u64, value: &str) {
    for byte in value.bytes() {
        *seed ^= (byte as u64).rotate_left(5);
        *seed = next_random(*seed);
    }
}

pub(super) fn next_random(seed: u64) -> u64 {
    let mut next = seed;
    next ^= next << 13;
    next ^= next >> 7;
    next ^= next << 17;
    next
}

pub(super) fn report_win_rate(report: &BacktestReport) -> f64 {
    if report.trades.is_empty() {
        return 0.0;
    }

    let winners = report.trades.iter().filter(|trade| trade.realized_pnl > 0.0).count();
    (winners as f64 / report.trades.len() as f64) * 100.0
}

pub(super) fn average_trade_net_pnl(report: &BacktestReport) -> f64 {
    if report.trades.is_empty() {
        return 0.0;
    }

    report.trades.iter().map(|trade| trade.realized_pnl).sum::<f64>() / report.trades.len() as f64
}

pub(super) fn recent_trade_preview(report: &BacktestReport) -> Vec<OptimizationTradePreview> {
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

pub(super) fn dominant_block_reason(report: &BacktestReport) -> Option<String> {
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
