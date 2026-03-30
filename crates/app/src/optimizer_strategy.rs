use anyhow::Result;
use tradebot_strategy_sdk::{
    FAIR_VALUE_GAP_STRATEGY_KIND, FairValueGapConfig, MOVING_AVERAGE_CROSSOVER_STRATEGY_KIND,
    MovingAverageCrossoverConfig, OPENING_BOX_REJECTION_STRATEGY_KIND, OpeningBoxRejectionConfig,
    TradeManagementConfig,
};
use tradebot_tui::{
    OptimizationFloatRange, OptimizationIntegerRange, OptimizationSearchSpace, ReplayStrategyConfig,
};

const MIN_EXIT_REWARD_TO_RISK_RATIO: f64 = 0.75;
const MAX_EXIT_REWARD_TO_RISK_RATIO: f64 = 5.0;

#[derive(Clone, Copy)]
struct OptimizerStrategyDescriptor {
    kind: &'static str,
    uses_common_trade_management: bool,
    validate: fn(&OptimizationSearchSpace) -> Result<()>,
    random_candidate: fn(OptimizationSearchSpace, &mut u64) -> ReplayStrategyConfig,
    normalize_candidate: fn(OptimizationSearchSpace, ReplayStrategyConfig) -> ReplayStrategyConfig,
    crossover_candidate: fn(
        OptimizationSearchSpace,
        ReplayStrategyConfig,
        ReplayStrategyConfig,
        &mut u64,
    ) -> ReplayStrategyConfig,
    mutate_candidate:
        fn(OptimizationSearchSpace, ReplayStrategyConfig, &mut u64) -> ReplayStrategyConfig,
    fold_seed: fn(&OptimizationSearchSpace, &mut u64),
}

const BUILT_IN_OPTIMIZER_STRATEGIES: [OptimizerStrategyDescriptor; 3] = [
    OptimizerStrategyDescriptor {
        kind: FAIR_VALUE_GAP_STRATEGY_KIND,
        uses_common_trade_management: true,
        validate: validate_fair_value_gap_search_space,
        random_candidate: random_fair_value_gap_candidate,
        normalize_candidate: normalize_fair_value_gap_candidate,
        crossover_candidate: crossover_fair_value_gap_candidate,
        mutate_candidate: mutate_fair_value_gap_candidate,
        fold_seed: fold_fair_value_gap_seed,
    },
    OptimizerStrategyDescriptor {
        kind: MOVING_AVERAGE_CROSSOVER_STRATEGY_KIND,
        uses_common_trade_management: true,
        validate: validate_moving_average_crossover_search_space,
        random_candidate: random_moving_average_crossover_candidate,
        normalize_candidate: normalize_moving_average_crossover_candidate,
        crossover_candidate: crossover_moving_average_crossover_candidate,
        mutate_candidate: mutate_moving_average_crossover_candidate,
        fold_seed: fold_moving_average_crossover_seed,
    },
    OptimizerStrategyDescriptor {
        kind: OPENING_BOX_REJECTION_STRATEGY_KIND,
        uses_common_trade_management: false,
        validate: validate_opening_box_rejection_search_space,
        random_candidate: random_opening_box_rejection_candidate,
        normalize_candidate: normalize_opening_box_rejection_candidate,
        crossover_candidate: crossover_opening_box_rejection_candidate,
        mutate_candidate: mutate_opening_box_rejection_candidate,
        fold_seed: fold_opening_box_rejection_seed,
    },
];

pub(crate) fn validate_strategy_search_space(search_space: &OptimizationSearchSpace) -> Result<()> {
    descriptor_for_search_space(search_space)
        .map(|descriptor| (descriptor.validate)(search_space))
        .unwrap_or(Ok(()))
}

pub(crate) fn random_candidate_config(
    search_space: OptimizationSearchSpace,
    seed: &mut u64,
) -> ReplayStrategyConfig {
    descriptor_for_search_space(&search_space)
        .map(|descriptor| (descriptor.random_candidate)(search_space, seed))
        .unwrap_or_else(|| search_space.initial_guess_config())
}

pub(crate) fn normalize_candidate_to_search_space(
    search_space: OptimizationSearchSpace,
    candidate: ReplayStrategyConfig,
) -> ReplayStrategyConfig {
    descriptor_for_search_space(&search_space)
        .map(|descriptor| (descriptor.normalize_candidate)(search_space, candidate))
        .unwrap_or_else(|| search_space.initial_guess_config())
}

pub(crate) fn crossover_candidate(
    search_space: OptimizationSearchSpace,
    left: ReplayStrategyConfig,
    right: ReplayStrategyConfig,
    seed: &mut u64,
) -> ReplayStrategyConfig {
    descriptor_for_search_space(&search_space)
        .map(|descriptor| (descriptor.crossover_candidate)(search_space, left, right, seed))
        .unwrap_or_else(|| search_space.initial_guess_config())
}

pub(crate) fn mutate_candidate(
    search_space: OptimizationSearchSpace,
    candidate: ReplayStrategyConfig,
    seed: &mut u64,
) -> ReplayStrategyConfig {
    descriptor_for_search_space(&search_space)
        .map(|descriptor| (descriptor.mutate_candidate)(search_space, candidate, seed))
        .unwrap_or_else(|| search_space.initial_guess_config())
}

pub(crate) fn fold_strategy_seed(search_space: &OptimizationSearchSpace, seed: &mut u64) {
    if let Some(descriptor) = descriptor_for_search_space(search_space) {
        (descriptor.fold_seed)(search_space, seed);
    }
}

pub(crate) fn uses_common_trade_management(search_space: &OptimizationSearchSpace) -> bool {
    descriptor_for_search_space(search_space)
        .map(|descriptor| descriptor.uses_common_trade_management)
        .unwrap_or(true)
}

fn descriptor_for_search_space(
    search_space: &OptimizationSearchSpace,
) -> Option<&'static OptimizerStrategyDescriptor> {
    BUILT_IN_OPTIMIZER_STRATEGIES
        .iter()
        .find(|descriptor| descriptor.kind == search_space.strategy_config.strategy_name())
}

fn validate_fair_value_gap_search_space(_search_space: &OptimizationSearchSpace) -> Result<()> {
    Ok(())
}

fn validate_moving_average_crossover_search_space(
    _search_space: &OptimizationSearchSpace,
) -> Result<()> {
    Ok(())
}

fn validate_opening_box_rejection_search_space(
    search_space: &OptimizationSearchSpace,
) -> Result<()> {
    if search_space.opening_box_max_retest_bars.max < 1 {
        anyhow::bail!("Opening-box retest range must allow at least one bar.");
    }
    Ok(())
}

fn random_fair_value_gap_candidate(
    search_space: OptimizationSearchSpace,
    seed: &mut u64,
) -> ReplayStrategyConfig {
    let trade_management = random_trade_management(search_space, seed);

    ReplayStrategyConfig::FairValueGap(FairValueGapConfig {
        entry_model: search_space.entry_model,
        min_gap_points: random_f64_inclusive(seed, search_space.min_gap_points),
        min_displacement_points: random_f64_inclusive(seed, search_space.min_displacement_points),
        max_gap_age_bars: random_usize_inclusive(seed, search_space.max_gap_age_bars),
        entry_level_ratio: random_f64_inclusive(seed, search_space.entry_level_ratio)
            .clamp(0.0, 1.0),
        setup_timeframe_minutes: search_space.setup_timeframe_minutes,
        confirmation_timeframe_minutes: search_space.confirmation_timeframe_minutes,
        entry_window_start_et: search_space.entry_window_start_et,
        entry_window_end_et: search_space.entry_window_end_et,
        trade_management,
    })
}

fn normalize_fair_value_gap_candidate(
    search_space: OptimizationSearchSpace,
    candidate: ReplayStrategyConfig,
) -> ReplayStrategyConfig {
    let ReplayStrategyConfig::FairValueGap(config) = candidate else {
        return search_space.initial_guess_config();
    };
    let (min_gap_min, min_gap_max) = search_space.min_gap_points.normalized();
    let (displacement_min, displacement_max) = search_space.min_displacement_points.normalized();
    let (gap_age_min, gap_age_max) = search_space.max_gap_age_bars.normalized();
    let (entry_ratio_min, entry_ratio_max) = search_space.entry_level_ratio.normalized();
    let trade_management = normalize_trade_management(
        config.trade_management.stop_loss_points,
        config.trade_management.reward_multiple(),
        search_space,
    );

    ReplayStrategyConfig::FairValueGap(FairValueGapConfig {
        entry_model: search_space.entry_model,
        min_gap_points: config.min_gap_points.clamp(min_gap_min, min_gap_max),
        min_displacement_points: config
            .min_displacement_points
            .clamp(displacement_min, displacement_max),
        max_gap_age_bars: config.max_gap_age_bars.clamp(gap_age_min, gap_age_max),
        entry_level_ratio: config
            .entry_level_ratio
            .clamp(entry_ratio_min, entry_ratio_max)
            .clamp(0.0, 1.0),
        setup_timeframe_minutes: search_space.setup_timeframe_minutes,
        confirmation_timeframe_minutes: search_space.confirmation_timeframe_minutes,
        entry_window_start_et: search_space.entry_window_start_et,
        entry_window_end_et: search_space.entry_window_end_et,
        trade_management,
    })
}

fn crossover_fair_value_gap_candidate(
    search_space: OptimizationSearchSpace,
    left: ReplayStrategyConfig,
    right: ReplayStrategyConfig,
    seed: &mut u64,
) -> ReplayStrategyConfig {
    let (ReplayStrategyConfig::FairValueGap(left), ReplayStrategyConfig::FairValueGap(right)) =
        (left, right)
    else {
        return search_space.initial_guess_config();
    };

    ReplayStrategyConfig::FairValueGap(FairValueGapConfig {
        entry_model: search_space.entry_model,
        min_gap_points: choose_f64(seed, left.min_gap_points, right.min_gap_points),
        min_displacement_points: choose_f64(
            seed,
            left.min_displacement_points,
            right.min_displacement_points,
        ),
        max_gap_age_bars: choose_usize(seed, left.max_gap_age_bars, right.max_gap_age_bars),
        entry_level_ratio: choose_f64(seed, left.entry_level_ratio, right.entry_level_ratio)
            .clamp(0.0, 1.0),
        setup_timeframe_minutes: search_space.setup_timeframe_minutes,
        confirmation_timeframe_minutes: search_space.confirmation_timeframe_minutes,
        entry_window_start_et: search_space.entry_window_start_et,
        entry_window_end_et: search_space.entry_window_end_et,
        trade_management: TradeManagementConfig {
            stop_loss_points: choose_f64(
                seed,
                left.trade_management.stop_loss_points,
                right.trade_management.stop_loss_points,
            ),
            reward_multiple: choose_f64(
                seed,
                left.trade_management.reward_multiple(),
                right.trade_management.reward_multiple(),
            ),
        },
    })
}

fn mutate_fair_value_gap_candidate(
    search_space: OptimizationSearchSpace,
    candidate: ReplayStrategyConfig,
    seed: &mut u64,
) -> ReplayStrategyConfig {
    let ReplayStrategyConfig::FairValueGap(config) = candidate else {
        return search_space.initial_guess_config();
    };

    ReplayStrategyConfig::FairValueGap(FairValueGapConfig {
        entry_model: search_space.entry_model,
        min_gap_points: mutated_f64(seed, config.min_gap_points, search_space.min_gap_points),
        min_displacement_points: mutated_f64(
            seed,
            config.min_displacement_points,
            search_space.min_displacement_points,
        ),
        max_gap_age_bars: mutated_usize(
            seed,
            config.max_gap_age_bars,
            search_space.max_gap_age_bars,
        ),
        entry_level_ratio: mutated_f64(
            seed,
            config.entry_level_ratio,
            search_space.entry_level_ratio,
        )
        .clamp(0.0, 1.0),
        setup_timeframe_minutes: search_space.setup_timeframe_minutes,
        confirmation_timeframe_minutes: search_space.confirmation_timeframe_minutes,
        entry_window_start_et: search_space.entry_window_start_et,
        entry_window_end_et: search_space.entry_window_end_et,
        trade_management: TradeManagementConfig {
            stop_loss_points: mutated_f64(
                seed,
                config.trade_management.stop_loss_points,
                search_space.stop_loss_points,
            ),
            reward_multiple: mutated_f64(
                seed,
                config.trade_management.reward_multiple(),
                search_space.reward_multiple,
            ),
        },
    })
}

fn fold_fair_value_gap_seed(search_space: &OptimizationSearchSpace, seed: &mut u64) {
    fold_float_range(seed, search_space.min_gap_points);
    fold_float_range(seed, search_space.min_displacement_points);
    fold_integer_range(seed, search_space.max_gap_age_bars);
    fold_float_range(seed, search_space.entry_level_ratio);
}

fn random_opening_box_rejection_candidate(
    search_space: OptimizationSearchSpace,
    seed: &mut u64,
) -> ReplayStrategyConfig {
    let minimum_reward_to_risk = match search_space.strategy_config {
        ReplayStrategyConfig::OpeningBoxRejection(config) => config.minimum_reward_to_risk.max(2.0),
        _ => OpeningBoxRejectionConfig::default().minimum_reward_to_risk,
    };

    ReplayStrategyConfig::OpeningBoxRejection(OpeningBoxRejectionConfig {
        breakout_buffer_points: random_f64_inclusive(
            seed,
            search_space.opening_box_breakout_buffer_points,
        ),
        midpoint_tolerance_points: random_f64_inclusive(
            seed,
            search_space.opening_box_midpoint_tolerance_points,
        ),
        rejection_confirmation_buffer_points: random_f64_inclusive(
            seed,
            search_space.opening_box_rejection_confirmation_buffer_points,
        ),
        minimum_rejection_body_points: random_f64_inclusive(
            seed,
            search_space.opening_box_min_rejection_body_points,
        ),
        rejection_wick_buffer_points: random_f64_inclusive(
            seed,
            search_space.opening_box_rejection_wick_buffer_points,
        ),
        max_retest_bars: random_usize_inclusive(seed, search_space.opening_box_max_retest_bars),
        minimum_reward_to_risk,
    })
}

fn normalize_opening_box_rejection_candidate(
    search_space: OptimizationSearchSpace,
    candidate: ReplayStrategyConfig,
) -> ReplayStrategyConfig {
    let ReplayStrategyConfig::OpeningBoxRejection(config) = candidate else {
        return search_space.initial_guess_config();
    };
    let (breakout_min, breakout_max) = search_space.opening_box_breakout_buffer_points.normalized();
    let (midpoint_min, midpoint_max) =
        search_space.opening_box_midpoint_tolerance_points.normalized();
    let (reclaim_min, reclaim_max) =
        search_space.opening_box_rejection_confirmation_buffer_points.normalized();
    let (body_min, body_max) = search_space.opening_box_min_rejection_body_points.normalized();
    let (wick_min, wick_max) = search_space.opening_box_rejection_wick_buffer_points.normalized();
    let (retest_min, retest_max) = search_space.opening_box_max_retest_bars.normalized();

    ReplayStrategyConfig::OpeningBoxRejection(OpeningBoxRejectionConfig {
        breakout_buffer_points: config.breakout_buffer_points.clamp(breakout_min, breakout_max),
        midpoint_tolerance_points: config
            .midpoint_tolerance_points
            .clamp(midpoint_min, midpoint_max),
        rejection_confirmation_buffer_points: config
            .rejection_confirmation_buffer_points
            .clamp(reclaim_min, reclaim_max),
        minimum_rejection_body_points: config
            .minimum_rejection_body_points
            .clamp(body_min, body_max),
        rejection_wick_buffer_points: config.rejection_wick_buffer_points.clamp(wick_min, wick_max),
        max_retest_bars: config.max_retest_bars.clamp(retest_min, retest_max),
        minimum_reward_to_risk: config.minimum_reward_to_risk.max(2.0),
    })
}

fn crossover_opening_box_rejection_candidate(
    search_space: OptimizationSearchSpace,
    left: ReplayStrategyConfig,
    right: ReplayStrategyConfig,
    seed: &mut u64,
) -> ReplayStrategyConfig {
    let (
        ReplayStrategyConfig::OpeningBoxRejection(left),
        ReplayStrategyConfig::OpeningBoxRejection(right),
    ) = (left, right)
    else {
        return search_space.initial_guess_config();
    };

    ReplayStrategyConfig::OpeningBoxRejection(OpeningBoxRejectionConfig {
        breakout_buffer_points: choose_f64(
            seed,
            left.breakout_buffer_points,
            right.breakout_buffer_points,
        ),
        midpoint_tolerance_points: choose_f64(
            seed,
            left.midpoint_tolerance_points,
            right.midpoint_tolerance_points,
        ),
        rejection_confirmation_buffer_points: choose_f64(
            seed,
            left.rejection_confirmation_buffer_points,
            right.rejection_confirmation_buffer_points,
        ),
        minimum_rejection_body_points: choose_f64(
            seed,
            left.minimum_rejection_body_points,
            right.minimum_rejection_body_points,
        ),
        rejection_wick_buffer_points: choose_f64(
            seed,
            left.rejection_wick_buffer_points,
            right.rejection_wick_buffer_points,
        ),
        max_retest_bars: choose_usize(seed, left.max_retest_bars, right.max_retest_bars),
        minimum_reward_to_risk: choose_f64(
            seed,
            left.minimum_reward_to_risk,
            right.minimum_reward_to_risk,
        )
        .max(2.0),
    })
}

fn mutate_opening_box_rejection_candidate(
    search_space: OptimizationSearchSpace,
    candidate: ReplayStrategyConfig,
    seed: &mut u64,
) -> ReplayStrategyConfig {
    let ReplayStrategyConfig::OpeningBoxRejection(config) = candidate else {
        return search_space.initial_guess_config();
    };

    ReplayStrategyConfig::OpeningBoxRejection(OpeningBoxRejectionConfig {
        breakout_buffer_points: mutated_f64(
            seed,
            config.breakout_buffer_points,
            search_space.opening_box_breakout_buffer_points,
        ),
        midpoint_tolerance_points: mutated_f64(
            seed,
            config.midpoint_tolerance_points,
            search_space.opening_box_midpoint_tolerance_points,
        ),
        rejection_confirmation_buffer_points: mutated_f64(
            seed,
            config.rejection_confirmation_buffer_points,
            search_space.opening_box_rejection_confirmation_buffer_points,
        ),
        minimum_rejection_body_points: mutated_f64(
            seed,
            config.minimum_rejection_body_points,
            search_space.opening_box_min_rejection_body_points,
        ),
        rejection_wick_buffer_points: mutated_f64(
            seed,
            config.rejection_wick_buffer_points,
            search_space.opening_box_rejection_wick_buffer_points,
        ),
        max_retest_bars: mutated_usize(
            seed,
            config.max_retest_bars,
            search_space.opening_box_max_retest_bars,
        ),
        minimum_reward_to_risk: config.minimum_reward_to_risk.max(2.0),
    })
}

fn fold_opening_box_rejection_seed(search_space: &OptimizationSearchSpace, seed: &mut u64) {
    fold_float_range(seed, search_space.opening_box_breakout_buffer_points);
    fold_float_range(seed, search_space.opening_box_midpoint_tolerance_points);
    fold_float_range(seed, search_space.opening_box_rejection_confirmation_buffer_points);
    fold_float_range(seed, search_space.opening_box_min_rejection_body_points);
    fold_float_range(seed, search_space.opening_box_rejection_wick_buffer_points);
    fold_integer_range(seed, search_space.opening_box_max_retest_bars);
}

fn random_moving_average_crossover_candidate(
    search_space: OptimizationSearchSpace,
    seed: &mut u64,
) -> ReplayStrategyConfig {
    let trade_management = random_trade_management(search_space, seed);
    let short_window = random_usize_inclusive(seed, search_space.short_window).max(1);

    ReplayStrategyConfig::MovingAverageCrossover(MovingAverageCrossoverConfig {
        short_window,
        long_window: random_usize_inclusive(seed, search_space.long_window).max(short_window + 1),
        trade_management,
    })
}

fn normalize_moving_average_crossover_candidate(
    search_space: OptimizationSearchSpace,
    candidate: ReplayStrategyConfig,
) -> ReplayStrategyConfig {
    let ReplayStrategyConfig::MovingAverageCrossover(config) = candidate else {
        return search_space.initial_guess_config();
    };
    let (short_min, short_max) = search_space.short_window.normalized();
    let normalized_short = config.short_window.clamp(short_min, short_max).max(1);
    let (long_min, long_max) = search_space.long_window.normalized();
    let normalized_long = config
        .long_window
        .clamp(long_min.max(normalized_short + 1), long_max.max(normalized_short + 1))
        .max(normalized_short + 1);
    let trade_management = normalize_trade_management(
        config.trade_management.stop_loss_points,
        config.trade_management.reward_multiple(),
        search_space,
    );

    ReplayStrategyConfig::MovingAverageCrossover(MovingAverageCrossoverConfig {
        short_window: normalized_short,
        long_window: normalized_long,
        trade_management,
    })
}

fn crossover_moving_average_crossover_candidate(
    search_space: OptimizationSearchSpace,
    left: ReplayStrategyConfig,
    right: ReplayStrategyConfig,
    seed: &mut u64,
) -> ReplayStrategyConfig {
    let (
        ReplayStrategyConfig::MovingAverageCrossover(left),
        ReplayStrategyConfig::MovingAverageCrossover(right),
    ) = (left, right)
    else {
        return search_space.initial_guess_config();
    };
    let short_window = choose_usize(seed, left.short_window, right.short_window).max(1);

    ReplayStrategyConfig::MovingAverageCrossover(MovingAverageCrossoverConfig {
        short_window,
        long_window: choose_usize(seed, left.long_window, right.long_window).max(short_window + 1),
        trade_management: TradeManagementConfig {
            stop_loss_points: choose_f64(
                seed,
                left.trade_management.stop_loss_points,
                right.trade_management.stop_loss_points,
            ),
            reward_multiple: choose_f64(
                seed,
                left.trade_management.reward_multiple(),
                right.trade_management.reward_multiple(),
            ),
        },
    })
}

fn mutate_moving_average_crossover_candidate(
    search_space: OptimizationSearchSpace,
    candidate: ReplayStrategyConfig,
    seed: &mut u64,
) -> ReplayStrategyConfig {
    let ReplayStrategyConfig::MovingAverageCrossover(config) = candidate else {
        return search_space.initial_guess_config();
    };
    let short_window = mutated_usize(seed, config.short_window, search_space.short_window).max(1);

    ReplayStrategyConfig::MovingAverageCrossover(MovingAverageCrossoverConfig {
        short_window,
        long_window: mutated_usize(seed, config.long_window, search_space.long_window)
            .max(short_window + 1),
        trade_management: TradeManagementConfig {
            stop_loss_points: mutated_f64(
                seed,
                config.trade_management.stop_loss_points,
                search_space.stop_loss_points,
            ),
            reward_multiple: mutated_f64(
                seed,
                config.trade_management.reward_multiple(),
                search_space.reward_multiple,
            ),
        },
    })
}

fn fold_moving_average_crossover_seed(search_space: &OptimizationSearchSpace, seed: &mut u64) {
    fold_integer_range(seed, search_space.short_window);
    fold_integer_range(seed, search_space.long_window);
}

fn random_trade_management(
    search_space: OptimizationSearchSpace,
    seed: &mut u64,
) -> TradeManagementConfig {
    let (stop_min, stop_max) = search_space.stop_loss_points.normalized();
    let stop_range = OptimizationFloatRange {
        min: stop_min.max(0.0),
        max: stop_max.max(0.0),
        guess: search_space.stop_loss_points.guess.clamp(stop_min.max(0.0), stop_max.max(0.0)),
    };
    let stop_loss_points = random_f64_inclusive(seed, stop_range).max(0.0);

    let (reward_min, reward_max) = feasible_reward_multiple_bounds(&search_space)
        .unwrap_or_else(|| search_space.reward_multiple.normalized());
    let reward_range = OptimizationFloatRange {
        min: reward_min,
        max: reward_max,
        guess: search_space.reward_multiple.guess.clamp(reward_min, reward_max.max(reward_min)),
    };
    let reward_multiple = random_f64_inclusive(seed, reward_range).max(0.0);

    TradeManagementConfig { stop_loss_points, reward_multiple }
}

fn normalize_trade_management(
    stop_loss_points: f64,
    reward_multiple: f64,
    search_space: OptimizationSearchSpace,
) -> TradeManagementConfig {
    let (stop_min, stop_max) = search_space.stop_loss_points.normalized();
    let (reward_min, reward_max) = feasible_reward_multiple_bounds(&search_space)
        .unwrap_or_else(|| search_space.reward_multiple.normalized());
    let normalized_stop = stop_loss_points.clamp(stop_min.max(0.0), stop_max.max(0.0)).max(0.0);
    let normalized_reward = reward_multiple.clamp(reward_min, reward_max.max(reward_min)).max(0.0);

    TradeManagementConfig { stop_loss_points: normalized_stop, reward_multiple: normalized_reward }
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

fn choose_f64(seed: &mut u64, left: f64, right: f64) -> f64 {
    *seed = next_random(*seed);
    if (*seed & 1) == 0 { left } else { right }
}

fn choose_usize(seed: &mut u64, left: usize, right: usize) -> usize {
    *seed = next_random(*seed);
    if (*seed & 1) == 0 { left } else { right }
}

fn mutated_f64(seed: &mut u64, current: f64, range: OptimizationFloatRange) -> f64 {
    let (min, max) = range.normalized();
    let span = (max - min).abs();
    if span <= f64::EPSILON {
        return min;
    }

    *seed = next_random(*seed);
    let drift = (((*seed as f64) / (u64::MAX as f64)) - 0.5) * span * 0.35;
    (current + drift).clamp(min, max)
}

fn mutated_usize(seed: &mut u64, current: usize, range: OptimizationIntegerRange) -> usize {
    let (min, max) = range.normalized();
    if min >= max {
        return min;
    }

    *seed = next_random(*seed);
    let span = max.saturating_sub(min).max(1);
    let step = ((*seed as usize) % span.max(2)).saturating_sub(span / 2);
    current.saturating_add(step).clamp(min, max)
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

fn next_random(seed: u64) -> u64 {
    let mut next = seed;
    next ^= next << 13;
    next ^= next >> 7;
    next ^= next << 17;
    next
}
