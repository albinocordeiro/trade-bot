use super::*;
use chrono::{Duration, NaiveTime, TimeZone, Utc};
use std::path::PathBuf;
use tradebot_backtest::{BacktestMetrics, BacktestReport, TradeQualityMetrics};
use tradebot_domain::{
    Bar, ContractRoot, InstrumentId, PropRuleSettings, ReplayExecutionMode, RiskSnapshot,
    SimulationSettings, Timeframe,
};
use tradebot_engine::HistoricalDataRequest;
use tradebot_strategy_sdk::FairValueGapConfig;
use tradebot_tui::{
    OptimizationCandidate, OptimizationCandidateBudget, OptimizationFloatRange,
    OptimizationGenerationPoint, OptimizationIntegerRange, OptimizationMode, OptimizationObjective,
    OptimizationSearchSpace, OptimizationSessionSnapshot, OptimizationSessionStatus,
    ReplayStrategyConfig,
};

pub(super) fn report(realized_pnl: f64, max_drawdown: f64, closed_trades: usize) -> BacktestReport {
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

pub(super) fn sample_search_space(objective: OptimizationObjective) -> OptimizationSearchSpace {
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

pub(super) fn sample_optimizer_bars() -> Vec<Bar> {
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

pub(super) fn sample_optimizer_snapshot(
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
        eval::walk_forward_windows(bars, &request, search_space.walk_forward_training_percent)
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

pub(super) fn sample_candidate(config: ReplayStrategyConfig) -> OptimizationCandidate {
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

pub(super) fn sample_backtest_config() -> tradebot_backtest::BacktestConfig {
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

pub(super) fn temporary_sqlite_path(label: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "tradebot-{label}-{}-{}.sqlite",
        std::process::id(),
        Utc::now().timestamp_nanos_opt().unwrap_or_default()
    ))
}
