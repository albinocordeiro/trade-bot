use super::test_support::*;
use super::*;
use chrono::{Datelike, NaiveTime};
use std::{collections::BTreeSet, fs};
use tradebot_domain::{ContractRoot, ReplayExecutionMode, SimulationSettings, Timeframe};
use tradebot_engine::HistoricalDataRequest;
use tradebot_storage::SqliteRepository;
use tradebot_strategy_sdk::FairValueGapConfig;
use tradebot_tui::{
    OptimizationCandidateBudget, OptimizationFloatRange, OptimizationGenerationPoint,
    OptimizationIntegerRange, OptimizationMode, OptimizationObjective, OptimizationSearchSpace,
    OptimizationSessionSnapshot, OptimizationSessionStatus, OptimizationWindow, ReplayOptimizer,
    ReplayStrategyConfig,
};

#[test]
fn validation_stability_rewards_consistent_positive_slices() {
    let stable =
        eval::summarize_validation_stability(&[8.0, 7.0, 9.0], OptimizationMode::ExecutionAware);
    let unstable =
        eval::summarize_validation_stability(&[12.0, -8.0, 2.0], OptimizationMode::ExecutionAware);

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
        eval::validation_ranking_score(&search_space, 20.0, &thin_report, &thin_stability);
    let robust_score =
        eval::validation_ranking_score(&search_space, 20.0, &robust_report, &robust_stability);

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
        eval::walk_forward_windows(&bars, &request, 70).expect("walk-forward split");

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
        eval::walk_forward_windows(&bars, &request, 70).expect("walk-forward split");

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

    eval::hydrate_window_indices(&bars, &mut window);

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
        eval::walk_forward_windows(&bars, &request, 70).expect("walk-forward split");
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
    assert!(!eval::snapshot_matches_current_split_policy(&bars, &request, &snapshot));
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
    let mut stale_snapshot = sample_optimizer_snapshot(&bars, OptimizationObjective::MostSignals);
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
    let mut rng_seed = eval::optimization_seed(&tightened);
    let population =
        eval::build_generation_population(tightened, 32, &mut rng_seed, &[seed_candidate]);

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

    let error = eval::validate_trade_management_search_space(&search_space)
        .expect_err("pathological stop/target ranges should be rejected");
    assert!(error.to_string().contains("target-to-stop ratio between 0.75x and 5.00x"));
}

#[test]
fn normalize_trade_management_clamps_extreme_exit_geometry() {
    let mut search_space = sample_search_space(OptimizationObjective::HighestValidationNetPnl);
    search_space.stop_loss_points = OptimizationFloatRange { min: 4.0, max: 150.0, guess: 12.0 };
    search_space.reward_multiple = OptimizationFloatRange { min: 0.2, max: 10.0, guess: 0.4 };

    let normalized = eval::normalize_trade_management(150.0, 0.2, search_space);
    let ratio = normalized.reward_multiple();

    assert!((4.0..=150.0).contains(&normalized.stop_loss_points));
    assert!((0.75..=5.0).contains(&normalized.reward_multiple()));
    assert!((MIN_EXIT_REWARD_TO_RISK_RATIO..=MAX_EXIT_REWARD_TO_RISK_RATIO).contains(&ratio));
}

#[test]
fn generation_population_varies_trade_management_candidates() {
    let search_space = sample_search_space(OptimizationObjective::HighestValidationNetPnl);
    let mut rng_seed = eval::optimization_seed(&search_space);
    let population = eval::build_generation_population(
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
