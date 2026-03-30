use anyhow::{Result, anyhow};
use tradebot_strategy_sdk::{
    FAIR_VALUE_GAP_STRATEGY_KIND, FairValueGapConfig, MOVING_AVERAGE_CROSSOVER_STRATEGY_KIND,
    MovingAverageCrossoverConfig, OPENING_BOX_REJECTION_STRATEGY_KIND, OpeningBoxRejectionConfig,
    StrategyManifest, TradeManagementConfig,
};

use crate::strategy_form::ReplayStrategyConfig;

#[derive(Clone, Copy)]
struct ReplayStrategyDescriptor {
    kind: &'static str,
    default_config: fn() -> ReplayStrategyConfig,
    overview_lines: fn(ReplayStrategyConfig) -> Vec<String>,
    detail_lines: fn(ReplayStrategyConfig) -> Vec<String>,
}

const BUILT_IN_REPLAY_STRATEGIES: [ReplayStrategyDescriptor; 3] = [
    ReplayStrategyDescriptor {
        kind: FAIR_VALUE_GAP_STRATEGY_KIND,
        default_config: default_fair_value_gap_config,
        overview_lines: fair_value_gap_overview_lines,
        detail_lines: fair_value_gap_detail_lines,
    },
    ReplayStrategyDescriptor {
        kind: MOVING_AVERAGE_CROSSOVER_STRATEGY_KIND,
        default_config: default_moving_average_crossover_config,
        overview_lines: moving_average_crossover_overview_lines,
        detail_lines: moving_average_crossover_detail_lines,
    },
    ReplayStrategyDescriptor {
        kind: OPENING_BOX_REJECTION_STRATEGY_KIND,
        default_config: default_opening_box_rejection_config,
        overview_lines: opening_box_rejection_overview_lines,
        detail_lines: opening_box_rejection_detail_lines,
    },
];

const BUILT_IN_REPLAY_STRATEGY_KINDS: [&str; 3] = [
    FAIR_VALUE_GAP_STRATEGY_KIND,
    MOVING_AVERAGE_CROSSOVER_STRATEGY_KIND,
    OPENING_BOX_REJECTION_STRATEGY_KIND,
];

pub fn built_in_replay_strategy_kinds() -> &'static [&'static str] {
    &BUILT_IN_REPLAY_STRATEGY_KINDS
}

pub fn next_replay_strategy_kind(current_kind: &str) -> Option<&'static str> {
    let kinds = built_in_replay_strategy_kinds();
    let current_index = kinds.iter().position(|candidate| *candidate == current_kind)?;
    Some(kinds[(current_index + 1) % kinds.len()])
}

pub fn default_replay_strategy_config(kind: &str) -> Option<ReplayStrategyConfig> {
    descriptor_for_kind(kind).map(|descriptor| (descriptor.default_config)())
}

pub fn replay_strategy_config_from_manifest(
    manifest: &StrategyManifest,
) -> Result<ReplayStrategyConfig> {
    match manifest.kind.as_str() {
        FAIR_VALUE_GAP_STRATEGY_KIND => {
            Ok(ReplayStrategyConfig::FairValueGap(manifest.params_as()?))
        }
        OPENING_BOX_REJECTION_STRATEGY_KIND => {
            Ok(ReplayStrategyConfig::OpeningBoxRejection(manifest.params_as()?))
        }
        MOVING_AVERAGE_CROSSOVER_STRATEGY_KIND => {
            Ok(ReplayStrategyConfig::MovingAverageCrossover(manifest.params_as()?))
        }
        other => {
            Err(anyhow!("the current TUI does not support the '{}' strategy manifest yet", other))
        }
    }
}

pub fn manifest_for_replay_strategy_config(
    config: ReplayStrategyConfig,
) -> Result<StrategyManifest> {
    match config {
        ReplayStrategyConfig::FairValueGap(config) => StrategyManifest::fair_value_gap(config),
        ReplayStrategyConfig::OpeningBoxRejection(config) => {
            StrategyManifest::opening_box_rejection(config)
        }
        ReplayStrategyConfig::MovingAverageCrossover(config) => {
            StrategyManifest::moving_average_crossover(config)
        }
    }
}

pub fn strategy_config_overview_lines(config: ReplayStrategyConfig) -> Vec<String> {
    descriptor_for_config(config)
        .map(|descriptor| (descriptor.overview_lines)(config))
        .unwrap_or_default()
}

pub fn strategy_config_detail_lines(config: ReplayStrategyConfig) -> Vec<String> {
    descriptor_for_config(config)
        .map(|descriptor| (descriptor.detail_lines)(config))
        .unwrap_or_default()
}

pub fn strategy_trade_management(config: ReplayStrategyConfig) -> TradeManagementConfig {
    match config {
        ReplayStrategyConfig::FairValueGap(config) => config.trade_management,
        ReplayStrategyConfig::OpeningBoxRejection(config) => TradeManagementConfig {
            stop_loss_points: config.rejection_wick_buffer_points.max(0.25),
            reward_multiple: config.minimum_reward_to_risk.max(2.0),
        },
        ReplayStrategyConfig::MovingAverageCrossover(config) => config.trade_management,
    }
}

fn descriptor_for_kind(kind: &str) -> Option<&'static ReplayStrategyDescriptor> {
    BUILT_IN_REPLAY_STRATEGIES.iter().find(|descriptor| descriptor.kind == kind)
}

fn descriptor_for_config(
    config: ReplayStrategyConfig,
) -> Option<&'static ReplayStrategyDescriptor> {
    descriptor_for_kind(config.strategy_name())
}

fn default_fair_value_gap_config() -> ReplayStrategyConfig {
    ReplayStrategyConfig::FairValueGap(FairValueGapConfig::default())
}

fn default_moving_average_crossover_config() -> ReplayStrategyConfig {
    ReplayStrategyConfig::MovingAverageCrossover(MovingAverageCrossoverConfig::default())
}

fn default_opening_box_rejection_config() -> ReplayStrategyConfig {
    ReplayStrategyConfig::OpeningBoxRejection(OpeningBoxRejectionConfig::default())
}

fn fair_value_gap_overview_lines(config: ReplayStrategyConfig) -> Vec<String> {
    let ReplayStrategyConfig::FairValueGap(config) = config else {
        return Vec::new();
    };

    vec![
        format!("Entry model: {}", config.entry_model.label()),
        format!(
            "FVG frames: setup {}m | confirm {}m",
            config.setup_timeframe_minutes, config.confirmation_timeframe_minutes
        ),
        format!(
            "Entry window (ET): {} -> {}",
            config.entry_window_start_et.format("%H:%M:%S"),
            config.entry_window_end_et.format("%H:%M:%S")
        ),
        format!(
            "Strategy exits: stop {:.2} | R multiple {:.2}x",
            config.trade_management.stop_loss_points,
            config.trade_management.reward_multiple()
        ),
    ]
}

fn fair_value_gap_detail_lines(config: ReplayStrategyConfig) -> Vec<String> {
    let ReplayStrategyConfig::FairValueGap(config) = config else {
        return Vec::new();
    };

    vec![
        format!("Entry model: {}", config.entry_model.label()),
        format!(
            "Gap {:.2} | displacement {:.2} | max age {} | entry ratio {:.2}",
            config.min_gap_points,
            config.min_displacement_points,
            config.max_gap_age_bars,
            config.entry_level_ratio
        ),
        format!(
            "Setup {}m | confirm {}m | ET {} -> {}",
            config.setup_timeframe_minutes,
            config.confirmation_timeframe_minutes,
            config.entry_window_start_et.format("%H:%M:%S"),
            config.entry_window_end_et.format("%H:%M:%S")
        ),
        format!(
            "Stop {:.2} | reward {:.2}x",
            config.trade_management.stop_loss_points,
            config.trade_management.reward_multiple()
        ),
    ]
}

fn moving_average_crossover_overview_lines(config: ReplayStrategyConfig) -> Vec<String> {
    let ReplayStrategyConfig::MovingAverageCrossover(config) = config else {
        return Vec::new();
    };

    vec![
        format!("Moving averages: short {} | long {}", config.short_window, config.long_window),
        format!(
            "Strategy exits: stop {:.2} | R multiple {:.2}x",
            config.trade_management.stop_loss_points,
            config.trade_management.reward_multiple()
        ),
    ]
}

fn moving_average_crossover_detail_lines(config: ReplayStrategyConfig) -> Vec<String> {
    let ReplayStrategyConfig::MovingAverageCrossover(config) = config else {
        return Vec::new();
    };

    vec![
        format!("Short window {} | long window {}", config.short_window, config.long_window),
        format!(
            "Stop {:.2} | reward {:.2}x",
            config.trade_management.stop_loss_points,
            config.trade_management.reward_multiple()
        ),
    ]
}

fn opening_box_rejection_overview_lines(config: ReplayStrategyConfig) -> Vec<String> {
    let ReplayStrategyConfig::OpeningBoxRejection(config) = config else {
        return Vec::new();
    };

    vec![
        "Opening box: fixed 08:00-08:15 ET".to_string(),
        format!(
            "Breakout {:.2} | midpoint tol {:.2}",
            config.breakout_buffer_points, config.midpoint_tolerance_points
        ),
        format!(
            "Reclaim {:.2} | min body {:.2}",
            config.rejection_confirmation_buffer_points, config.minimum_rejection_body_points
        ),
        format!(
            "Wick buffer {:.2} | max retest {}",
            config.rejection_wick_buffer_points, config.max_retest_bars
        ),
        format!("Targets prior RTH high/low | minimum RR {:.2}x", config.minimum_reward_to_risk),
    ]
}

fn opening_box_rejection_detail_lines(config: ReplayStrategyConfig) -> Vec<String> {
    let ReplayStrategyConfig::OpeningBoxRejection(config) = config else {
        return Vec::new();
    };

    vec![
        "Opening box: 08:00-08:15 ET | prior session: RTH".to_string(),
        format!(
            "Breakout buffer {:.2} | midpoint tolerance {:.2}",
            config.breakout_buffer_points, config.midpoint_tolerance_points
        ),
        format!(
            "Reclaim buffer {:.2} | min rejection body {:.2}",
            config.rejection_confirmation_buffer_points, config.minimum_rejection_body_points
        ),
        format!(
            "Rejection wick buffer {:.2} | max retest {} bars",
            config.rejection_wick_buffer_points, config.max_retest_bars
        ),
        format!(
            "Entries only when prior-session target clears {:.2}R",
            config.minimum_reward_to_risk
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::{
        built_in_replay_strategy_kinds, manifest_for_replay_strategy_config,
        next_replay_strategy_kind, replay_strategy_config_from_manifest,
        strategy_config_detail_lines,
    };
    use crate::strategy_form::ReplayStrategyConfig;
    use tradebot_strategy_sdk::{
        FairValueGapConfig, MovingAverageCrossoverConfig, OpeningBoxRejectionConfig,
    };

    #[test]
    fn supported_replay_strategies_round_trip_through_manifests() {
        for config in [
            ReplayStrategyConfig::FairValueGap(FairValueGapConfig::default()),
            ReplayStrategyConfig::MovingAverageCrossover(MovingAverageCrossoverConfig::default()),
            ReplayStrategyConfig::OpeningBoxRejection(OpeningBoxRejectionConfig::default()),
        ] {
            let manifest = manifest_for_replay_strategy_config(config).unwrap();
            let restored = replay_strategy_config_from_manifest(&manifest).unwrap();

            assert_eq!(restored, config);
        }
    }

    #[test]
    fn cycling_strategy_kinds_wraps_back_to_the_start() {
        let kinds = built_in_replay_strategy_kinds();

        assert_eq!(next_replay_strategy_kind(kinds[0]).unwrap(), kinds[1]);
        assert_eq!(next_replay_strategy_kind(kinds[1]).unwrap(), kinds[2]);
        assert_eq!(next_replay_strategy_kind(kinds[2]).unwrap(), kinds[0]);
    }

    #[test]
    fn detail_lines_include_strategy_specific_values() {
        let lines = strategy_config_detail_lines(ReplayStrategyConfig::MovingAverageCrossover(
            MovingAverageCrossoverConfig { short_window: 5, long_window: 21, ..Default::default() },
        ));

        assert!(lines.iter().any(|line| line.contains("Short window 5 | long window 21")));
    }
}
