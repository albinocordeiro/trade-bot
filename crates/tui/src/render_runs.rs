use crate::run_comparison::RunComparisonState;
use ratatui::{
    layout::{Constraint, Direction, Layout},
    prelude::Stylize,
    style::{Color, Style},
    text::{Line, Text},
    widgets::{Block, Borders, Paragraph, Wrap},
};
use tradebot_backtest::TradeQualityMetrics;
use tradebot_storage::StoredRunSummary;

pub(crate) fn draw_runs_body(
    frame: &mut ratatui::Frame<'_>,
    area: ratatui::layout::Rect,
    run_comparison: &RunComparisonState,
) {
    let chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(42), Constraint::Percentage(58)])
        .split(area);

    let run_list = if run_comparison.runs().is_empty() {
        vec![Line::from(
            "No saved runs yet. Backtests and optimization candidates will appear here.",
        )]
    } else {
        run_comparison
            .runs()
            .iter()
            .enumerate()
            .flat_map(|(index, run)| {
                let prefix = if index == run_comparison.selected_index() { "> " } else { "  " };
                let label = format!(
                    "{prefix}{name} ({kind})",
                    name = run.name,
                    kind = human_run_kind(&run.run_kind)
                );
                let summary = format!(
                    "    net {net:.2} | drawdown {drawdown:.2} | trades {trades} | {timeframe}",
                    net = run.realized_pnl,
                    drawdown = run.max_drawdown,
                    trades = run.closed_trades,
                    timeframe = run.timeframe
                );

                let style = if index == run_comparison.selected_index() {
                    Style::default().fg(Color::Yellow).bold()
                } else {
                    Style::default()
                };

                vec![Line::from(label).style(style), Line::from(summary), Line::from("")]
            })
            .collect::<Vec<_>>()
    };

    frame.render_widget(
        Paragraph::new(Text::from(run_list))
            .block(Block::default().borders(Borders::ALL).title("Saved Runs"))
            .wrap(Wrap { trim: false }),
        chunks[0],
    );

    let detail_lines = match run_comparison.selected_run() {
        Some(selected_run) => selected_run_lines(
            selected_run,
            run_comparison.comparison_run(),
            run_comparison.walk_forward_peer(),
            run_comparison.selected_trade_quality(),
        ),
        None => vec![Line::from("Select or create a run to inspect detailed metrics here.")],
    };

    frame.render_widget(
        Paragraph::new(Text::from(detail_lines))
            .block(Block::default().borders(Borders::ALL).title("Run Comparison"))
            .wrap(Wrap { trim: false }),
        chunks[1],
    );
}

fn selected_run_lines(
    selected_run: &StoredRunSummary,
    comparison_run: Option<&StoredRunSummary>,
    walk_forward_peer: Option<&StoredRunSummary>,
    trade_quality: Option<&TradeQualityMetrics>,
) -> Vec<Line<'static>> {
    let mut lines = vec![
        Line::from(selected_run.name.clone()).style(Style::default().fg(Color::Yellow).bold()),
        Line::from(format!(
            "Saved: {} | Kind: {}",
            selected_run.created_at,
            human_run_kind(&selected_run.run_kind)
        )),
        Line::from(format!(
            "Strategy: {} | Market: {} {}",
            selected_run.strategy_name, selected_run.root, selected_run.timeframe
        )),
        Line::from(format!("Range: {} -> {}", selected_run.start_at, selected_run.end_at)),
        Line::from(format!(
            "Net {:.2} | Gross {:.2} | Fees {:.2}",
            selected_run.realized_pnl,
            selected_run.gross_realized_pnl,
            selected_run.commissions_paid
        )),
        Line::from(format!(
            "Drawdown {:.2} | Signals {} | Trades {} | Bars {}",
            selected_run.max_drawdown,
            selected_run.generated_signals,
            selected_run.closed_trades,
            selected_run.processed_bars
        )),
    ];

    lines.push(Line::from(""));
    lines.push(Line::from("Trade quality:").style(Style::default().bold()));
    match trade_quality {
        Some(metrics) if selected_run.closed_trades > 0 => {
            lines.push(Line::from(format!(
                "Success {:.1}% | expectancy {:.2} | profit factor {:.2} | payoff {:.2}",
                metrics.win_rate, metrics.expectancy, metrics.profit_factor, metrics.payoff_ratio
            )));
            lines.push(Line::from(format!(
                "Avg winner {:.2} | avg loser {:.2}",
                metrics.average_winner, metrics.average_loser
            )));
            lines.push(Line::from(format!(
                "Streaks: wins {} | losses {}",
                metrics.max_win_streak, metrics.max_loss_streak
            )));
        }
        Some(_) => {
            lines.push(Line::from("No closed trades were stored for this run yet."));
        }
        None => {
            lines.push(Line::from("Trade quality is loading or unavailable for this run."));
        }
    }

    if let Some(rank) = selected_run.run_rank {
        lines.push(Line::from(""));
        lines.push(Line::from(format!("Optimization rank: #{rank}")));
    }
    if let Some(group) = &selected_run.run_group {
        lines.push(Line::from(format!("Run group: {group}")));
    }

    if let Some(peer) = walk_forward_peer {
        lines.push(Line::from(""));
        lines.push(Line::from("Walk-forward pair:").style(Style::default().bold()));
        lines.push(Line::from(format!(
            "Peer run: {} ({})",
            peer.name,
            human_run_kind(&peer.run_kind)
        )));
        lines.push(Line::from(format!(
            "Peer net {:.2} | drawdown {:.2} | trades {} | signals {}",
            peer.realized_pnl, peer.max_drawdown, peer.closed_trades, peer.generated_signals
        )));
        lines.push(Line::from(format!(
            "Train/validate net delta: {}",
            format_signed(selected_run.realized_pnl - peer.realized_pnl)
        )));
    }

    lines.push(Line::from(""));
    lines.push(Line::from("Comparison vs next older saved run:").style(Style::default().bold()));

    match comparison_run {
        Some(previous_run) => {
            lines.push(Line::from(format!("Baseline: {}", previous_run.name)));
            lines.push(Line::from(format!(
                "Net PnL delta: {}",
                format_signed(selected_run.realized_pnl - previous_run.realized_pnl)
            )));
            lines.push(Line::from(format!(
                "Drawdown delta: {}",
                format_signed(selected_run.max_drawdown - previous_run.max_drawdown)
            )));
            lines.push(Line::from(format!(
                "Closed trades delta: {}",
                format_signed_usize(selected_run.closed_trades, previous_run.closed_trades)
            )));
            lines.push(Line::from(format!(
                "Signals delta: {}",
                format_signed_usize(selected_run.generated_signals, previous_run.generated_signals)
            )));
        }
        None => {
            lines.push(Line::from(
                "No older run is available yet. Save another run to compare improvements.",
            ));
        }
    }

    lines
}

fn human_run_kind(run_kind: &str) -> &'static str {
    match run_kind {
        "optimization_candidate" => "optimization candidate",
        "optimization_validation" => "optimization validation",
        "backtest" => "backtest",
        _ => "saved run",
    }
}

pub(crate) fn format_signed(value: f64) -> String {
    if value >= 0.0 { format!("+{value:.2}") } else { format!("{value:.2}") }
}

pub(crate) fn format_signed_usize(current: usize, previous: usize) -> String {
    if current >= previous {
        format!("+{}", current - previous)
    } else {
        format!("-{}", previous - current)
    }
}
