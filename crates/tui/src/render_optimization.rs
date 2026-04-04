use crate::{
    render::{button_line, draw_scrollable_text_panel},
    render_runs::{format_signed, format_signed_usize},
    strategy_catalog::strategy_config_detail_lines,
    strategy_optimization::{
        MAX_EXIT_REWARD_TO_RISK_RATIO, MIN_EXIT_REWARD_TO_RISK_RATIO, OptimizationCandidate,
        OptimizationMode, OptimizationPanelFocus, StrategyOptimizationState, candidate_exit_ratio,
        candidate_promotion_ready, candidate_status_label,
    },
};
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    prelude::Stylize,
    style::{Color, Style},
    text::{Line, Text},
    widgets::{Block, Borders, Gauge, Paragraph, Sparkline, Wrap},
};

pub(crate) fn draw_strategy_optimization_body(
    frame: &mut ratatui::Frame<'_>,
    area: Rect,
    optimization_form: &StrategyOptimizationState,
) {
    let columns = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(38), Constraint::Percentage(62)])
        .split(area);

    let lines = optimization_form
        .field_views()
        .into_iter()
        .map(|field| {
            let prefix = if field.selected { "> " } else { "  " };
            if matches!(
                field.field,
                crate::strategy_optimization::OptimizationField::OptimizeButton
                    | crate::strategy_optimization::OptimizationField::ReplayIncumbentButton
            ) {
                button_line(
                    prefix,
                    if matches!(
                        field.field,
                        crate::strategy_optimization::OptimizationField::OptimizeButton
                    ) {
                        "Optimize / Resume"
                    } else {
                        "Replay Incumbent"
                    },
                    field.selected,
                    if matches!(
                        field.field,
                        crate::strategy_optimization::OptimizationField::OptimizeButton
                    ) {
                        Color::Blue
                    } else {
                        Color::Green
                    },
                )
            } else if field.selected {
                Line::from(format!("{prefix}{}: {}", field.field.label(), field.value))
                    .style(Style::default().fg(Color::Yellow).bold())
            } else {
                Line::from(format!("{prefix}{}: {}", field.field.label(), field.value))
            }
        })
        .collect::<Vec<_>>();

    draw_scrollable_text_panel(
        frame,
        columns[0],
        &format!("Strategy Optimization ({})", optimization_form.strategy_config().strategy_name()),
        lines,
        optimization_form.form_scroll_offset(columns[0].height.saturating_sub(2) as usize),
        optimization_form.focused_panel() == OptimizationPanelFocus::Form,
    );

    let workspace = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(16), Constraint::Min(16)])
        .split(columns[1]);
    let top = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(58), Constraint::Percentage(42)])
        .split(workspace[0]);
    let bottom = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(44), Constraint::Percentage(56)])
        .split(workspace[1]);

    draw_scrollable_text_panel(
        frame,
        top[0],
        "Optimizer Session",
        optimizer_session_lines(optimization_form),
        optimization_form.panel_scroll_offset(OptimizationPanelFocus::Session),
        optimization_form.focused_panel() == OptimizationPanelFocus::Session,
    );
    draw_convergence_panel(frame, top[1], optimization_form);

    let visible_candidates = optimization_form.visible_candidates_with_rank();
    let visible_candidate_count = visible_candidates.len();
    let total_candidate_count = optimization_form.total_candidate_count();
    let mut candidate_lines = validation_first_candidate_intro_lines(
        optimization_form.mode(),
        optimization_form.objective().label(),
        optimization_form.archive_filter().label(),
        optimization_form.archive_sort().label(),
        visible_candidate_count,
        total_candidate_count,
        optimization_form.optimized_candidates(),
    );
    candidate_lines.push(
        Line::from(format!(
            "Showing {visible_candidate_count}/{total_candidate_count} candidates | filter {} | sort {}",
            optimization_form.archive_filter().label(),
            optimization_form.archive_sort().label()
        ))
        .style(Style::default().fg(Color::Yellow).bold()),
    );
    candidate_lines.push(
        Line::from(
            "Archive controls: f cycle status bucket | o cycle sort | ] focus archive | j/k choose | Enter replay.",
        )
        .style(Style::default().fg(Color::Cyan)),
    );
    candidate_lines.push(Line::from(""));
    candidate_lines.extend(
        visible_candidates
            .iter()
            .enumerate()
            .flat_map(|(index, (rank, candidate))| {
                ranked_candidate_lines(
                    rank + 1,
                    candidate,
                    index == optimization_form.selected_archive_index(),
                    optimization_form.mode(),
                )
            })
            .collect::<Vec<_>>(),
    );
    if total_candidate_count == 0 {
        candidate_lines
            .push(Line::from("No elite candidates yet. Start the optimizer to build the archive."));
    } else if visible_candidates.is_empty() {
        candidate_lines.push(Line::from(format!(
            "No candidates match the '{}' filter right now. Press f to inspect another status bucket.",
            optimization_form.archive_filter().label()
        )));
    }
    draw_scrollable_text_panel(
        frame,
        bottom[0],
        &format!(
            "Validation-First Archive ({} • {})",
            optimization_form.mode().label(),
            optimization_form.archive_filter().label()
        ),
        candidate_lines,
        optimization_form.panel_scroll_offset(OptimizationPanelFocus::Archive),
        optimization_form.focused_panel() == OptimizationPanelFocus::Archive,
    );
    draw_scrollable_text_panel(
        frame,
        bottom[1],
        "Selected Candidate",
        selected_candidate_detail_lines(
            optimization_form.objective().label(),
            optimization_form.mode(),
            optimization_form.optimization_window_label(),
            optimization_form.validation_window_label(),
            optimization_form.test_window_label(),
            optimization_form.selected_candidate_rank(),
            optimization_form.archive_filter().label(),
            visible_candidate_count,
            total_candidate_count,
            optimization_form.selected_candidate(),
        ),
        optimization_form.panel_scroll_offset(OptimizationPanelFocus::Incumbent),
        optimization_form.focused_panel() == OptimizationPanelFocus::Incumbent,
    );
}

fn ranked_candidate_lines(
    index: usize,
    candidate: &OptimizationCandidate,
    selected: bool,
    optimization_mode: OptimizationMode,
) -> Vec<Line<'static>> {
    let actionable_signals = candidate.generated_signals.saturating_sub(candidate.blocked_signals);
    let prefix = if selected { "> " } else { "  " };
    let instability = candidate_instability_label(candidate, optimization_mode);
    let status = candidate_status_label(candidate);
    let validation_delta = candidate.validation_score - candidate.score;
    let (summary, secondary, tertiary, quaternary) = match optimization_mode {
        OptimizationMode::StrategyOnly => (
            format!(
                "{prefix}[{status}] archive row #{rank} | validation score {validation:.2} | validation objective {validation_objective:.2} | training objective {training_objective:.2}",
                status = status,
                rank = index + 1,
                validation = candidate.validation_score,
                validation_objective = candidate.validation_objective_value,
                training_objective = candidate.score,
            ),
            format!(
                "    raw signals: validation {validate_raw} | training {train_raw} | training rank #{train_rank}",
                validate_raw = candidate.validation_raw_signal_count,
                train_raw = candidate.raw_signal_count,
                train_rank = candidate.training_rank
            ),
            instability,
            format!(
                "    validation slices {support}/{count} supporting | stability {stability:.0}% | validation minus training score {delta:+.2}",
                support = candidate.validation_supporting_slices,
                count = candidate.validation_slice_count,
                delta = validation_delta,
                stability = candidate.validation_stability_score,
            ),
        ),
        OptimizationMode::ExecutionAware => (
            format!(
                "{prefix}[{status}] archive row #{rank} | validation score {validation:.2} | validation objective {validation_objective:.2} | training objective {training_objective:.2}",
                status = status,
                rank = index + 1,
                validation = candidate.validation_score,
                validation_objective = candidate.validation_objective_value,
                training_objective = candidate.score,
            ),
            format!(
                "    validation net PnL {validate_net:.2} | validation drawdown {validate_drawdown:.2} | training rank #{train_rank}",
                validate_net = candidate.validation_realized_pnl,
                validate_drawdown = candidate.validation_max_drawdown,
                train_rank = candidate.training_rank
            ),
            format!(
                "    actionable signals: validation {validation_actionable} | training {actionable} | {instability}",
                validation_actionable = candidate
                    .validation_generated_signals
                    .saturating_sub(candidate.validation_blocked_signals),
                actionable = actionable_signals,
                instability = instability,
            ),
            format!(
                "    validation win rate {win:.1}% | profit factor {pf:.2} | expectancy {expectancy:.2} | stability {stability:.0}%",
                win = candidate.validation_win_rate,
                pf = candidate.validation_profit_factor,
                expectancy = candidate.validation_expectancy,
                stability = candidate.validation_stability_score,
            ),
        ),
    };

    let style = if selected { Style::default().fg(Color::Yellow).bold() } else { Style::default() };
    let tertiary_style = if tertiary.starts_with("Watch") {
        Style::default().fg(Color::LightRed).bold()
    } else {
        Style::default()
    };

    vec![
        Line::from(summary).style(style),
        Line::from(secondary),
        Line::from(tertiary).style(tertiary_style),
        Line::from(quaternary),
        Line::from(""),
    ]
}

fn optimizer_session_lines(optimization_form: &StrategyOptimizationState) -> Vec<Line<'static>> {
    let Some(session) = optimization_form.optimizer_session() else {
        return vec![
            Line::from("1. Set the range start and end for each parameter."),
            Line::from("2. Set an initial guess inside each range."),
            Line::from("3. Choose strategy-only or execution-aware scoring."),
            Line::from("4. Choose the generation budget and validation trade floor."),
            Line::from("5. Press Optimize or s to start the evolutionary search."),
            Line::from(
                "6. In execution-aware mode, the archive prefers candidates that clear validation/test health checks before comparing validation scores. Replay uses the held-out final 3-month test window.",
            ),
            Line::from(""),
            Line::from(format!("Selected field: {}", optimization_form.selected_field().label()))
                .style(Style::default().fg(Color::Yellow).bold()),
            Line::from(optimization_form.selected_field_help()),
        ];
    };

    let total_budget = session.generation_budget + session.survivor_budget;
    let progress_ratio = if total_budget == 0 {
        0.0
    } else {
        session.generation_progress as f64 / total_budget as f64
    };
    let incumbent_summary = session
        .incumbent
        .as_ref()
        .map(|candidate| {
            format!(
                "Current best: {} | validation score {:.2} | validation objective {:.2} | train objective {:.2}",
                if candidate_promotion_ready(candidate) { "promotion-ready" } else { "not ready" },
                candidate.validation_score,
                candidate.validation_objective_value,
                candidate.score
            )
        })
        .unwrap_or_else(|| "Current best: waiting for the first validated survivor.".to_string());

    vec![
        Line::from(format!(
            "Status: {} | Strategy {}",
            session.status.label(),
            session.search_space.strategy_config.strategy_name()
        ))
        .style(Style::default().fg(Color::Cyan).bold()),
        Line::from(format!(
            "Generation {} | phase {} | progress {}/{}",
            session.generation, session.current_phase, session.generation_progress, total_budget
        )),
        Line::from(format!(
            "Evaluations: total {} | per-second {:.2} | survivors {}",
            session.total_evaluations, session.evaluations_per_second, session.survivor_budget
        )),
        Line::from(format!(
            "Windows: train {} | validation {} | test {}",
            optimization_form.optimization_window_label(),
            optimization_form.validation_window_label(),
            optimization_form.test_window_label()
        )),
        Line::from(format!("Ranking rule: {}", validation_ranking_rule(optimization_form.mode()))),
        Line::from(format!(
            "Generation completion: {:.0}%",
            progress_ratio.clamp(0.0, 1.0) * 100.0
        )),
        Line::from(format!(
            "Archive sort: {} (press o to cycle ranking views)",
            optimization_form.archive_sort().label()
        )),
        Line::from(format!(
            "Archive filter: {} (press f to cycle status buckets)",
            optimization_form.archive_filter().label()
        )),
        Line::from(incumbent_summary).style(Style::default().fg(Color::Yellow).bold()),
        Line::from(session.latest_status.clone()),
        Line::from(""),
        Line::from(
            "Pause with s, replay the incumbent from the held-out 3-month test window, then return here and press s again to keep evolving from the current winner.",
        ),
    ]
}

fn draw_convergence_panel(
    frame: &mut ratatui::Frame<'_>,
    area: Rect,
    optimization_form: &StrategyOptimizationState,
) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Length(4),
            Constraint::Length(4),
            Constraint::Min(3),
        ])
        .split(area);

    frame.render_widget(Block::default().borders(Borders::ALL).title("Convergence"), area);

    let Some(session) = optimization_form.optimizer_session() else {
        frame.render_widget(
            Paragraph::new(Text::from(vec![
                Line::from("Best and median validation scores per generation will appear here once the search starts."),
                Line::from("A rising best-score line with a stabilizing median line usually means the search is converging."),
            ]))
            .wrap(Wrap { trim: false }),
            chunks[3],
        );
        return;
    };

    let total_budget = session.generation_budget + session.survivor_budget;
    let ratio = if total_budget == 0 {
        0.0
    } else {
        session.generation_progress as f64 / total_budget as f64
    };
    frame.render_widget(
        Gauge::default()
            .block(Block::default().title("Generation Progress"))
            .gauge_style(Style::default().fg(Color::Blue).bold())
            .ratio(ratio.clamp(0.0, 1.0))
            .label(format!("{}/{}", session.generation_progress, total_budget)),
        chunks[0],
    );

    let best_series = sparkline_points(
        session.convergence.iter().map(|point| point.best_validation_score).collect::<Vec<_>>(),
    );
    frame.render_widget(
        Sparkline::default()
            .block(Block::default().title("Best Validation Score / Generation"))
            .data(&best_series)
            .style(Style::default().fg(Color::Yellow)),
        chunks[1],
    );

    let median_series = sparkline_points(
        session.convergence.iter().map(|point| point.median_validation_score).collect::<Vec<_>>(),
    );
    frame.render_widget(
        Sparkline::default()
            .block(Block::default().title("Median Validation Score / Generation"))
            .data(&median_series)
            .style(Style::default().fg(Color::Cyan)),
        chunks[2],
    );

    let latest_point = session.convergence.last();
    let detail_lines = vec![
        Line::from(format!(
            "Generations completed: {} | archive size {}",
            session.convergence.len(),
            session.elite_candidates.len()
        )),
        Line::from(match latest_point {
            Some(point) => format!(
                "Latest generation: best {:.2} | median {:.2} | incumbent {:.2}",
                point.best_validation_score,
                point.median_validation_score,
                point.incumbent_validation_score
            ),
            None => "Latest generation: waiting for the first completed generation.".to_string(),
        }),
    ];
    frame.render_widget(
        Paragraph::new(Text::from(detail_lines)).wrap(Wrap { trim: false }),
        chunks[3],
    );
}

fn sparkline_points(values: Vec<f64>) -> Vec<u64> {
    if values.is_empty() {
        return vec![0];
    }
    let min = values.iter().copied().fold(f64::INFINITY, |current, value| current.min(value));
    let max = values.iter().copied().fold(f64::NEG_INFINITY, |current, value| current.max(value));
    if (max - min).abs() < f64::EPSILON {
        return vec![50; values.len()];
    }

    values.into_iter().map(|value| (((value - min) / (max - min)) * 100.0).round() as u64).collect()
}

fn selected_candidate_detail_lines(
    objective_label: &str,
    optimization_mode: OptimizationMode,
    optimization_window_label: &str,
    validation_window_label: &str,
    test_window_label: &str,
    selected_candidate_index: usize,
    archive_filter_label: &str,
    archive_sort_label: &str,
    visible_candidate_count: usize,
    total_candidate_count: usize,
    candidate: Option<&OptimizationCandidate>,
) -> Vec<Line<'static>> {
    let Some(candidate) = candidate else {
        return if total_candidate_count == 0 {
            vec![Line::from(
                "No optimized candidate is available yet. Start the optimizer and wait for the first validated survivor.",
            )]
        } else {
            vec![Line::from(format!(
                "No candidate is selected because the '{}' archive filter is showing 0 of {} candidates. Press f to cycle buckets.",
                archive_filter_label, total_candidate_count
            ))]
        };
    };
    let actionable_signals = candidate.generated_signals.saturating_sub(candidate.blocked_signals);
    let instability_label = candidate_instability_label(candidate, optimization_mode);
    let candidate_status = candidate_status_label(candidate);
    let promotion_status =
        Line::from(format!("Status: {candidate_status}")).style(candidate_status_style(candidate));
    let next_action =
        Line::from(next_action_copy(candidate)).style(Style::default().fg(Color::Cyan));

    let mut lines = vec![
        Line::from(
            "This pane explains why the selected candidate deserves replay, rejection, or paper-trading follow-up.",
        )
        .style(Style::default().fg(Color::Cyan)),
        Line::from(
            "Archive row is this candidate's position inside the current visible archive after the active sort/filter. Training rank is shown separately to help spot overfitting.",
        ),
        Line::from("Abbreviations: PnL = profit and loss, PF = profit factor, EXP = expectancy (average net PnL per trade)."),
        Line::from(""),
        Line::from(format!("Scope: {} | Objective: {objective_label}", optimization_mode.label()))
            .style(Style::default().fg(Color::Yellow).bold()),
        Line::from(format!(
            "Archive row #{} | training rank #{}",
            selected_candidate_index + 1,
            candidate.training_rank
        )),
        Line::from(format!("Strategy: {}", candidate.config.strategy_name())),
        Line::from(format!("Train window: {optimization_window_label}")),
        Line::from(format!("Validation window: {validation_window_label}")),
        Line::from(format!("Test window: {test_window_label}")),
        Line::from(""),
        promotion_status.clone(),
        next_action,
        Line::from(
            "Action rail: focus Archive with ] | j/k choose candidate | Enter replay selected | f cycle status buckets | o cycle archive sort.",
        )
        .style(Style::default().fg(Color::Yellow)),
        Line::from(
            "Promotion rail: after replay confirms the chart, open Leaderboard and press p to create a paper session from a saved result.",
        )
        .style(Style::default().fg(Color::Green)),
        Line::from(format!(
            "Decision scorecard: validation {:.2} | test {:.2} | stability {:.0}% | trades {} validation / {} test",
            candidate.validation_score,
            candidate.test_objective_value,
            candidate.validation_stability_score,
            candidate.validation_closed_trades,
            candidate.test_closed_trades
        ))
        .style(Style::default().bold()),
        Line::from(validation_ranking_rule(optimization_mode)).style(Style::default().bold()),
        Line::from(match optimization_mode {
            OptimizationMode::StrategyOnly =>
                "Criteria used: validation raw-signal count first, then slice-stability penalties."
                    .to_string(),
            OptimizationMode::ExecutionAware =>
                "Criteria used: promotion-ready candidates first, then validation score after trade-count and stability penalties."
                    .to_string(),
        })
        .style(Style::default().bold()),
        Line::from("Replay goal: inspect the untouched 3-month test window first, then toggle across the exact disjoint validation and training windows with w.").style(Style::default().bold()),
        Line::from(instability_label.clone()).style(
            if instability_label.starts_with("Watch") {
                Style::default().fg(Color::LightRed).bold()
            } else {
                Style::default().fg(Color::Green)
            },
        ),
        Line::from(format!(
            "Delta: raw signals {} | net PnL {} | drawdown {}",
            format_signed_usize(candidate.validation_raw_signal_count, candidate.raw_signal_count),
            format_signed(candidate.validation_realized_pnl - candidate.realized_pnl),
            format_signed(candidate.validation_max_drawdown - candidate.max_drawdown)
        )),
        Line::from(format!(
            "Validation trust: floor {floor} ({status}) | slices {support}/{count} supporting | stable {stability:.0}%",
            floor = candidate.min_validation_closed_trades,
            status = if candidate.validation_trade_floor_met { "met" } else { "not met" },
            support = candidate.validation_supporting_slices,
            count = candidate.validation_slice_count,
            stability = candidate.validation_stability_score,
        )),
        Line::from(format!(
            "Validation slice range: best {:.2} | worst {:.2}",
            candidate.validation_best_slice_value, candidate.validation_worst_slice_value
        )),
        Line::from(format!(
            "Delta: block rate {:+.1}% | actionable {}",
            (block_rate(
                candidate.validation_generated_signals,
                candidate.validation_blocked_signals
            ) - block_rate(candidate.generated_signals, candidate.blocked_signals))
                * 100.0,
            format_signed_usize(
                candidate
                    .validation_generated_signals
                    .saturating_sub(candidate.validation_blocked_signals),
                actionable_signals
            )
        )),
    ];
    let mut config_lines = strategy_config_detail_lines(candidate.config)
        .into_iter()
        .map(|line| Line::from(format!("Config: {line}")))
        .collect::<Vec<_>>();
    config_lines.push(Line::from(format!(
        "Config summary: stop/target geometry {}",
        if candidate_exit_ratio(candidate).is_some() {
            "within tracked bounds"
        } else {
            "needs attention"
        }
    )));
    config_lines.push(Line::from(""));
    lines.splice(4..4, config_lines);

    match optimization_mode {
        OptimizationMode::StrategyOnly => {
            lines.push(Line::from(format!(
                "Test objective {:.2} | Test raw signals {}",
                candidate.test_objective_value, candidate.test_raw_signal_count
            )));
            lines.push(Line::from(format!(
                "Test success rate {:.1}% | Closed trades {} | Avg trade {:.2}",
                candidate.test_win_rate,
                candidate.test_closed_trades,
                candidate.test_average_trade_net_pnl
            )));
            lines.push(Line::from(format!(
                "Test payoff {:.2} | Profit factor {:.2} | Expectancy {:.2}",
                candidate.test_payoff_ratio,
                candidate.test_profit_factor,
                candidate.test_expectancy
            )));
            lines.push(Line::from(""));
            lines.push(Line::from(format!(
                "Validation score {:.2} | Validation objective {:.2} | Validation raw signals {}",
                candidate.validation_score,
                candidate.validation_objective_value,
                candidate.validation_raw_signal_count
            )));
            lines.push(Line::from(format!(
                "Validation success rate {:.1}% | Closed trades {} | Avg trade {:.2}",
                candidate.validation_win_rate,
                candidate.validation_closed_trades,
                candidate.validation_average_trade_net_pnl
            )));
            lines.push(Line::from(format!(
                "Validation payoff {:.2} | Profit factor {:.2} | Expectancy {:.2}",
                candidate.validation_payoff_ratio,
                candidate.validation_profit_factor,
                candidate.validation_expectancy
            )));
            lines.push(Line::from(format!(
                "Training score {:.2} | Training objective {:.2} | Training raw signals {} | delta {:+.2}",
                candidate.score,
                candidate.objective_value,
                candidate.raw_signal_count,
                candidate.validation_score - candidate.score
            )));
            lines.push(Line::from(format!(
                "Train success rate {:.1}% | Closed trades {} | Avg trade {:.2}",
                candidate.win_rate, candidate.closed_trades, candidate.average_trade_net_pnl
            )));
            lines.push(Line::from(format!(
                "Train payoff {:.2} | Profit factor {:.2} | Expectancy {:.2}",
                candidate.payoff_ratio, candidate.profit_factor, candidate.expectancy
            )));
            lines.push(Line::from(""));
            lines.push(Line::from("Validation strategy signals:").style(Style::default().bold()));
            if candidate.validation_recent_signals.is_empty() {
                lines.push(Line::from(
                    "No validation-window strategy signals were produced for this candidate.",
                ));
            } else {
                lines.extend(candidate.validation_recent_signals.iter().map(|signal| {
                    Line::from(format!(
                        "{} {} | {}",
                        signal.generated_at, signal.side, signal.rationale
                    ))
                }));
            }
            lines.push(Line::from(""));
            lines.push(Line::from("Training strategy signals:").style(Style::default().bold()));
            if candidate.recent_signals.is_empty() {
                lines.push(Line::from("No training-window strategy signals were produced."));
            } else {
                lines.extend(candidate.recent_signals.iter().map(|signal| {
                    Line::from(format!(
                        "{} {} | {}",
                        signal.generated_at, signal.side, signal.rationale
                    ))
                }));
            }
        }
        OptimizationMode::ExecutionAware => {
            lines.push(Line::from(format!(
                "Test objective {:.2} | Test net PnL {:.2} | Test drawdown {:.2}",
                candidate.test_objective_value,
                candidate.test_realized_pnl,
                candidate.test_max_drawdown,
            )));
            lines.push(Line::from(format!(
                "Test success rate {:.1}% | Closed trades {} | Avg trade {:.2}",
                candidate.test_win_rate,
                candidate.test_closed_trades,
                candidate.test_average_trade_net_pnl
            )));
            lines.push(Line::from(format!(
                "Test payoff {:.2} | Profit factor {:.2} | Expectancy {:.2}",
                candidate.test_payoff_ratio,
                candidate.test_profit_factor,
                candidate.test_expectancy
            )));
            lines.push(Line::from(format!(
                "Test signals {} | Actionable {} | Blocked {}",
                candidate.test_generated_signals,
                candidate.test_generated_signals.saturating_sub(candidate.test_blocked_signals),
                candidate.test_blocked_signals
            )));
            lines.push(Line::from(""));
            lines.push(Line::from(format!(
                "Validation score {:.2} | Validation objective {:.2} | Validation net PnL {:.2} | Validation drawdown {:.2}",
                candidate.validation_score,
                candidate.validation_objective_value,
                candidate.validation_realized_pnl,
                candidate.validation_max_drawdown,
            )));
            lines.push(Line::from(format!(
                "Validation success rate {:.1}% | Closed trades {} | Avg trade {:.2}",
                candidate.validation_win_rate,
                candidate.validation_closed_trades,
                candidate.validation_average_trade_net_pnl
            )));
            lines.push(Line::from(format!(
                "Validation payoff {:.2} | Profit factor {:.2} | Expectancy {:.2}",
                candidate.validation_payoff_ratio,
                candidate.validation_profit_factor,
                candidate.validation_expectancy
            )));
            lines.push(Line::from(format!(
                "Validation signals {} | Actionable {} | Blocked {}",
                candidate.validation_generated_signals,
                candidate
                    .validation_generated_signals
                    .saturating_sub(candidate.validation_blocked_signals),
                candidate.validation_blocked_signals
            )));
            lines.push(Line::from(format!(
                "Training score {:.2} | Training objective {:.2} | Training net PnL {:.2} | Training drawdown {:.2} | delta {:+.2}",
                candidate.score,
                candidate.objective_value,
                candidate.realized_pnl,
                candidate.max_drawdown,
                candidate.validation_score - candidate.score
            )));
            lines.push(Line::from(format!(
                "Train success rate {:.1}% | Closed trades {} | Avg trade {:.2}",
                candidate.win_rate, candidate.closed_trades, candidate.average_trade_net_pnl
            )));
            lines.push(Line::from(format!(
                "Train payoff {:.2} | Profit factor {:.2} | Expectancy {:.2}",
                candidate.payoff_ratio, candidate.profit_factor, candidate.expectancy
            )));
            lines.push(Line::from(format!(
                "Train signals {} | Actionable {} | Blocked {}",
                candidate.generated_signals, actionable_signals, candidate.blocked_signals
            )));
            if let Some(blocker) = &candidate.dominant_blocker {
                lines.push(
                    Line::from(format!("Main blocker: {blocker}"))
                        .style(Style::default().fg(Color::LightRed).bold()),
                );
            }
            if let Some(blocker) = &candidate.validation_dominant_blocker {
                lines.push(
                    Line::from(format!("Validation blocker: {blocker}"))
                        .style(Style::default().fg(Color::LightRed).bold()),
                );
            }
        }
    }
    lines.push(Line::from(""));
    lines.extend(validation_guardrail_lines(candidate));
    lines.push(Line::from(""));
    lines.push(button_line("  ", "Replay Current Incumbent", false, Color::Green));
    lines.push(Line::from(
        "  Press Enter on Replay incumbent to load the current best and start on the held-out 3-month test window. Press w in Replay to switch windows.",
    ));

    lines
}

fn validation_first_candidate_intro_lines(
    optimization_mode: OptimizationMode,
    objective_label: &str,
    archive_filter_label: &str,
    archive_sort_label: &str,
    visible_candidate_count: usize,
    total_candidate_count: usize,
) -> Vec<Line<'static>> {
    vec![
        Line::from(
            "These candidates are sourced from validation-first optimizer survivors, but the visible order follows the current archive sort.",
        )
            .style(Style::default().fg(Color::Cyan)),
        Line::from(format!(
            "Archive filter: {archive_filter_label} (press f to cycle) | sort: {archive_sort_label} (press o to cycle)."
        )),
        Line::from(format!(
            "Showing {visible_candidate_count} of {total_candidate_count} archived candidates in the current status bucket."
        )),
        Line::from(
            "Focus Archive with ] and use j/k to move the highlighted candidate before pressing Enter to replay it.",
        ),
        Line::from(
            "Archive row numbers reflect the current visible order. Training rank is shown only as context.",
        ),
        Line::from(format!(
            "The three headline numbers are: validation score | validation objective | training objective. Objective = {}.",
            objective_label
        )),
        Line::from(
            "The optimizer first screens all candidates on training, then fully validates/tests only the strongest training survivors.",
        ),
        Line::from(
            "The final 3 calendar months are held out as test data, and train/validation/test remain disjoint windows throughout optimization and replay.",
        ),
        Line::from(validation_ranking_rule(optimization_mode)),
        Line::from(""),
    ]
}

fn archive_status_summary_line(candidates: &[OptimizationCandidate]) -> String {
    let summary = OptimizationCandidateStatus::ALL
        .into_iter()
        .map(|status| {
            let count = candidates
                .iter()
                .filter(|candidate| optimization_candidate_status(candidate) == status)
                .count();
            format!("{} {count}", status.label())
        })
        .collect::<Vec<_>>()
        .join(" | ");
    format!("Status buckets: {summary}")
}

fn validation_ranking_rule(optimization_mode: OptimizationMode) -> &'static str {
    match optimization_mode {
        OptimizationMode::StrategyOnly => {
            "Final validation score starts from validation raw-signal count and then subtracts instability penalties."
        }
        OptimizationMode::ExecutionAware => {
            "The archive prefers candidates that clear validation/test health checks and sane exit geometry, then ranks them by validation score after trade-count and stability penalties."
        }
    }
}

pub(crate) fn walk_forward_summary_line(
    optimization_form: &StrategyOptimizationState,
) -> Line<'static> {
    let Some(candidate) = optimization_form.applied_candidate() else {
        return Line::from(
            "Walk-forward: apply an optimized candidate to keep its train/validation/test context in Replay.",
        );
    };

    Line::from(format!(
        "Walk-forward: {} replaying {} | train {:.2} on {} | validate {:.2} on {} | test {:.2} on {}",
        candidate.config.strategy_name(),
        optimization_form.applied_replay_focus().label(),
        candidate.score,
        optimization_form.optimization_window_label(),
        candidate.validation_score,
        optimization_form.validation_window_label(),
        candidate.test_objective_value,
        optimization_form.test_window_label()
    ))
}

fn candidate_instability_label(
    candidate: &OptimizationCandidate,
    optimization_mode: OptimizationMode,
) -> String {
    match optimization_mode {
        OptimizationMode::StrategyOnly => {
            if candidate.validation_stability_score < MIN_PROMOTION_STABILITY_SCORE {
                "Watch: validation signal distribution is uneven across slices.".to_string()
            } else if candidate.validation_supporting_slices * 2 < candidate.validation_slice_count
            {
                "Watch: most validation slices produced weak signal coverage.".to_string()
            } else {
                "Stable: validation signal flow stays reasonably consistent across slices."
                    .to_string()
            }
        }
        OptimizationMode::ExecutionAware => {
            if !candidate.validation_trade_floor_met {
                format!(
                    "Watch: validation closed only {} trades, below the floor of {}.",
                    candidate.validation_closed_trades, candidate.min_validation_closed_trades
                )
            } else if candidate.validation_stability_score < MIN_PROMOTION_STABILITY_SCORE {
                "Watch: validation trade outcomes are unstable across slices.".to_string()
            } else {
                "Stable: validation trade outcomes stayed reasonably consistent across slices."
                    .to_string()
            }
        }
    }
}

fn candidate_status_label(candidate: &OptimizationCandidate) -> &'static str {
    candidate_status(candidate).label()
}

fn candidate_status_style(candidate: &OptimizationCandidate) -> Style {
    match candidate_status_label(candidate) {
        "promotion-ready" => Style::default().fg(Color::Green).bold(),
        "needs-review" => Style::default().fg(Color::Yellow).bold(),
        _ => Style::default().fg(Color::LightRed).bold(),
    }
}

fn next_action_copy(candidate: &OptimizationCandidate) -> String {
    match candidate_status_label(candidate) {
        "promotion-ready" => {
            "Next action: replay the held-out test window, then create a paper session if the chart still looks clean.".to_string()
        }
        "thin-evidence" => {
            "Next action: do not promote yet — this candidate needs more validation trades or a broader evaluation window.".to_string()
        }
        "unstable" => {
            "Next action: compare validation slices and reject promotion until stability improves.".to_string()
        }
        "fails-held-out-test" => {
            "Next action: replay for diagnosis, but reject paper promotion until the held-out test improves.".to_string()
        }
        "invalid-exit-geometry" => {
            "Next action: fix stop/target geometry before trusting or promoting this candidate.".to_string()
        }
        _ => {
            "Next action: replay and compare this candidate before deciding whether it deserves paper promotion.".to_string()
        }
    }
}

fn block_rate(generated_signals: usize, blocked_signals: usize) -> f64 {
    if generated_signals == 0 { 0.0 } else { blocked_signals as f64 / generated_signals as f64 }
}

fn validation_guardrail_lines(candidate: &OptimizationCandidate) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    let basic_trade_floor = 5usize;

    if candidate.validation_closed_trades < basic_trade_floor {
        lines.push(
            Line::from(format!(
                "Guardrail: validation uses only {} closed trades. Treat this result as thin evidence.",
                candidate.validation_closed_trades
            ))
            .style(Style::default().fg(Color::LightRed).bold()),
        );
    }
    if candidate.min_validation_closed_trades > basic_trade_floor
        && !candidate.validation_trade_floor_met
    {
        lines.push(
            Line::from(format!(
                "Guardrail: validation did not meet the configured trade floor of {} closed trades.",
                candidate.min_validation_closed_trades
            ))
            .style(Style::default().fg(Color::LightRed).bold()),
        );
    }
    if candidate.validation_stability_score < MIN_PROMOTION_STABILITY_SCORE {
        lines.push(
            Line::from(format!(
                "Guardrail: validation stability is only {stability:.0}% across {count} slices.",
                stability = candidate.validation_stability_score,
                count = candidate.validation_slice_count
            ))
            .style(Style::default().fg(Color::LightRed).bold()),
        );
    }
    if candidate.validation_realized_pnl <= 0.0 {
        lines.push(
            Line::from(format!(
                "Guardrail: validation net PnL is {:.2}. The candidate did not prove profitability out of sample.",
                candidate.validation_realized_pnl
            ))
            .style(Style::default().fg(Color::LightRed).bold()),
        );
    }
    if candidate.validation_closed_trades > 0 && candidate.validation_profit_factor < 1.0 {
        lines.push(
            Line::from(format!(
                "Guardrail: validation profit factor is {:.2}, so gross losses still outweigh gross profits.",
                candidate.validation_profit_factor
            ))
            .style(Style::default().fg(Color::LightRed).bold()),
        );
    }
    if candidate.validation_closed_trades > 0 && candidate.validation_expectancy <= 0.0 {
        lines.push(
            Line::from(format!(
                "Guardrail: validation expectancy is {:.2} per trade, so average trade quality is still non-positive.",
                candidate.validation_expectancy
            ))
            .style(Style::default().fg(Color::LightRed).bold()),
        );
    }
    if candidate.test_closed_trades == 0 {
        lines.push(
            Line::from(
                "Guardrail: the held-out 3-month test window closed no trades, so there is no forward-style confirmation yet.",
            )
            .style(Style::default().fg(Color::LightRed).bold()),
        );
    } else {
        if candidate.test_realized_pnl <= 0.0 {
            lines.push(
                Line::from(format!(
                    "Guardrail: test net PnL is {:.2}. The candidate did not stay profitable on the untouched 3-month test window.",
                    candidate.test_realized_pnl
                ))
                .style(Style::default().fg(Color::LightRed).bold()),
            );
        }
        if candidate.test_profit_factor <= 1.0 {
            lines.push(
                Line::from(format!(
                    "Guardrail: test profit factor is {:.2}, so forward-style gross losses still outweigh gross profits.",
                    candidate.test_profit_factor
                ))
                .style(Style::default().fg(Color::LightRed).bold()),
            );
        }
        if candidate.test_expectancy <= 0.0 {
            lines.push(
                Line::from(format!(
                    "Guardrail: test expectancy is {:.2} per trade, so average trade quality did not hold up on the untouched 3-month test window.",
                    candidate.test_expectancy
                ))
                .style(Style::default().fg(Color::LightRed).bold()),
            );
        }
    }
    match candidate_exit_ratio(candidate) {
        Some(ratio)
            if !(MIN_EXIT_REWARD_TO_RISK_RATIO..=MAX_EXIT_REWARD_TO_RISK_RATIO)
                .contains(&ratio) =>
        {
            lines.push(
                Line::from(format!(
                    "Guardrail: target/stop ratio is {:.2}x, outside the optimizer health band of {:.2}x to {:.2}x.",
                    ratio,
                    MIN_EXIT_REWARD_TO_RISK_RATIO,
                    MAX_EXIT_REWARD_TO_RISK_RATIO
                ))
                .style(Style::default().fg(Color::LightRed).bold()),
            );
        }
        None => {
            lines.push(
                Line::from(
                    "Guardrail: stop and target must both be positive before this candidate is considered promotion-ready.",
                )
                .style(Style::default().fg(Color::LightRed).bold()),
            );
        }
        Some(_) => {}
    }

    if lines.is_empty() {
        lines.push(
            Line::from(
                "Guardrail: validation and test both cleared the basic checks for trade count, expectancy, profit factor, and exit geometry.",
            )
            .style(Style::default().fg(Color::Green)),
        );
    }

    lines
}

#[cfg(test)]
mod tests {
    use super::{
        candidate_status_label, next_action_copy, ranked_candidate_lines,
        selected_candidate_detail_lines, sparkline_points, validation_first_candidate_intro_lines,
        validation_ranking_rule,
    };
    use crate::{
        OptimizationCandidate, ReplayStrategyConfig, strategy_optimization::OptimizationMode,
    };
    use tradebot_strategy_sdk::FairValueGapConfig;

    #[test]
    fn sparkline_points_handle_flat_and_scaled_series() {
        assert_eq!(sparkline_points(vec![]), vec![0]);
        assert_eq!(sparkline_points(vec![7.0, 7.0]), vec![50, 50]);
        assert_eq!(sparkline_points(vec![10.0, 15.0, 20.0]), vec![0, 50, 100]);
    }

    #[test]
    fn validation_ranking_rule_matches_mode_copy() {
        assert!(
            validation_ranking_rule(OptimizationMode::StrategyOnly)
                .contains("validation raw-signal count")
        );
        assert!(
            validation_ranking_rule(OptimizationMode::ExecutionAware)
                .contains("validation/test health checks")
        );
    }

    #[test]
    fn archive_status_summary_line_reports_bucket_counts() {
        let ready = sample_candidate();
        let mut unstable = sample_candidate();
        unstable.validation_stability_score = 10.0;

        let summary = archive_status_summary_line(&[ready, unstable]);

        assert!(summary.contains("promotion-ready 1"));
        assert!(summary.contains("unstable 1"));
        assert!(summary.contains("fails-held-out-test 0"));
    }

    #[test]
    fn candidate_status_label_surfaces_key_decision_states() {
        let mut candidate = sample_candidate();
        assert_eq!(candidate_status_label(&candidate), "promotion-ready");

        candidate.validation_trade_floor_met = false;
        assert_eq!(candidate_status_label(&candidate), "thin-evidence");

        let mut candidate = sample_candidate();
        candidate.validation_stability_score = 20.0;
        assert_eq!(candidate_status_label(&candidate), "unstable");

        let mut candidate = sample_candidate();
        candidate.test_realized_pnl = -1.0;
        assert_eq!(candidate_status_label(&candidate), "fails-held-out-test");

        let mut candidate = sample_candidate();
        if let ReplayStrategyConfig::FairValueGap(mut cfg) = candidate.config {
            cfg.trade_management.stop_loss_points = 0.0;
            candidate.config = ReplayStrategyConfig::FairValueGap(cfg);
        }
        assert_eq!(candidate_status_label(&candidate), "invalid-exit-geometry");
    }

    #[test]
    fn next_action_copy_matches_candidate_status() {
        let candidate = sample_candidate();
        assert!(next_action_copy(&candidate).contains("create a paper session"));

        let mut unstable = sample_candidate();
        unstable.validation_stability_score = 10.0;
        assert!(next_action_copy(&unstable).contains("stability"));
    }

    #[test]
    fn archive_copy_tracks_visible_order_instead_of_validation_rank_wording() {
        let summary =
            ranked_candidate_lines(1, &sample_candidate(), true, OptimizationMode::ExecutionAware);
        assert!(summary[0].to_string().contains("archive row #2"));
        assert!(!summary[0].to_string().contains("validation rank"));

        let details = selected_candidate_detail_lines(
            "Validation score",
            OptimizationMode::ExecutionAware,
            "train",
            "validate",
            "test",
            1,
            Some(&sample_candidate()),
        );
        assert!(
            details
                .iter()
                .any(|line| line.to_string().contains("Archive row #2 | training rank #1"))
        );
        assert!(details.iter().any(|line| line.to_string().contains("current visible archive")));
    }

    #[test]
    fn archive_intro_copy_mentions_visible_sort_order() {
        let intro = validation_first_candidate_intro_lines(
            OptimizationMode::ExecutionAware,
            "Validation score",
            "Decision priority",
        );
        assert!(intro[0].to_string().contains("visible order follows the current archive sort"));
        assert!(
            intro[3].to_string().contains("Archive row numbers reflect the current visible order")
        );
    }

    fn sample_candidate() -> OptimizationCandidate {
        OptimizationCandidate {
            training_rank: 1,
            config: ReplayStrategyConfig::FairValueGap(FairValueGapConfig::default()),
            score: 10.0,
            validation_score: 12.0,
            objective_value: 10.0,
            validation_objective_value: 12.0,
            realized_pnl: 100.0,
            gross_realized_pnl: 110.0,
            commissions_paid: 10.0,
            max_drawdown: 20.0,
            closed_trades: 12,
            generated_signals: 15,
            blocked_signals: 2,
            win_rate: 60.0,
            payoff_ratio: 1.5,
            profit_factor: 1.8,
            expectancy: 5.0,
            average_trade_net_pnl: 4.0,
            saved_run_name: String::new(),
            validation_run_name: String::new(),
            test_run_name: String::new(),
            dominant_blocker: None,
            raw_signal_count: 15,
            validation_raw_signal_count: 14,
            test_raw_signal_count: 13,
            recent_signals: vec![],
            validation_recent_signals: vec![],
            test_recent_signals: vec![],
            trade_preview: vec![],
            validation_trade_preview: vec![],
            test_trade_preview: vec![],
            validation_realized_pnl: 90.0,
            validation_gross_realized_pnl: 100.0,
            validation_commissions_paid: 10.0,
            validation_max_drawdown: 18.0,
            validation_closed_trades: 10,
            validation_generated_signals: 14,
            validation_blocked_signals: 1,
            validation_win_rate: 58.0,
            validation_payoff_ratio: 1.4,
            validation_profit_factor: 1.6,
            validation_expectancy: 4.5,
            validation_average_trade_net_pnl: 4.1,
            validation_dominant_blocker: None,
            validation_slice_count: 3,
            validation_supporting_slices: 3,
            validation_weak_slices: 0,
            validation_stability_score: 80.0,
            validation_best_slice_value: 12.0,
            validation_worst_slice_value: 8.0,
            min_validation_closed_trades: 5,
            validation_trade_floor_met: true,
            test_objective_value: 11.0,
            test_realized_pnl: 70.0,
            test_gross_realized_pnl: 78.0,
            test_commissions_paid: 8.0,
            test_max_drawdown: 16.0,
            test_closed_trades: 8,
            test_generated_signals: 13,
            test_blocked_signals: 1,
            test_win_rate: 57.0,
            test_payoff_ratio: 1.3,
            test_profit_factor: 1.5,
            test_expectancy: 3.8,
            test_average_trade_net_pnl: 3.4,
            test_dominant_blocker: None,
        }
    }
}
