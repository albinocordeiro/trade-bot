use crate::{
    ReplayStrategyConfig, strategy_config_detail_lines,
    strategy_leaderboard::StrategyLeaderboardState,
};
use ratatui::{
    layout::{Constraint, Direction, Layout},
    prelude::Stylize,
    style::{Color, Style},
    text::{Line, Text},
    widgets::{Block, Borders, Paragraph, Wrap},
};
use tradebot_storage::StoredOptimizedStrategyResult;

pub(crate) fn draw_strategy_leaderboard_body(
    frame: &mut ratatui::Frame<'_>,
    area: ratatui::layout::Rect,
    strategy_leaderboard: &StrategyLeaderboardState,
) {
    let chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(42), Constraint::Percentage(58)])
        .split(area);

    let rank_lines = if strategy_leaderboard.entries().is_empty() {
        vec![Line::from(
            "No optimized strategies have been recorded yet. Let Strategy Optimization produce archive candidates first.",
        )]
    } else {
        strategy_leaderboard
            .entries()
            .iter()
            .enumerate()
            .flat_map(|(index, entry)| {
                let selected = index == strategy_leaderboard.selected_index();
                let prefix = if selected { "> " } else { "  " };
                let style = if selected {
                    Style::default().fg(Color::Yellow).bold()
                } else {
                    Style::default()
                };

                vec![
                    Line::from(format!(
                        "{prefix}#{} {}",
                        index + 1,
                        entry.strategy_name.replace('_', " ")
                    ))
                    .style(style),
                    Line::from(format!(
                        "    test net {:.2} | drawdown {:.2} | PF {:.2} | trades {}",
                        entry.test_realized_pnl,
                        entry.test_max_drawdown,
                        entry.test_profit_factor,
                        entry.test_closed_trades
                    )),
                    Line::from(""),
                ]
            })
            .collect::<Vec<_>>()
    };

    frame.render_widget(
        Paragraph::new(Text::from(rank_lines))
            .block(Block::default().borders(Borders::ALL).title("Top Optimized Strategies"))
            .wrap(Wrap { trim: false }),
        chunks[0],
    );

    let detail_lines = strategy_leaderboard
        .selected_entry()
        .map(strategy_leaderboard_detail_lines)
        .unwrap_or_else(|| {
            vec![Line::from("Select or store an optimized strategy to inspect it here.")]
        });

    frame.render_widget(
        Paragraph::new(Text::from(detail_lines))
            .block(Block::default().borders(Borders::ALL).title("Leaderboard Detail"))
            .wrap(Wrap { trim: false }),
        chunks[1],
    );
}

fn strategy_leaderboard_detail_lines(entry: &StoredOptimizedStrategyResult) -> Vec<Line<'static>> {
    let mut lines = vec![
        Line::from(entry.strategy_name.clone()).style(Style::default().fg(Color::Yellow).bold()),
        Line::from(format!(
            "Recorded: {} | Mode: {} | Objective: {}",
            entry.recorded_at, entry.optimization_mode, entry.optimization_objective
        )),
        Line::from(format!(
            "Market: {} {} | Test window: {} -> {}",
            entry.root, entry.timeframe, entry.test_start_at, entry.test_end_at
        )),
        Line::from(format!(
            "Validation score {:.2} | validation objective {:.2} | test objective {:.2}",
            entry.validation_score, entry.validation_objective_value, entry.test_objective_value
        )),
        Line::from(format!(
            "Test net {:.2} | gross {:.2} | fees {:.2} | drawdown {:.2}",
            entry.test_realized_pnl,
            entry.test_gross_realized_pnl,
            entry.test_commissions_paid,
            entry.test_max_drawdown
        )),
        Line::from(format!(
            "Trades {} | signals {} | blocked {} | win {:.1}% | PF {:.2} | expectancy {:.2}",
            entry.test_closed_trades,
            entry.test_generated_signals,
            entry.test_blocked_signals,
            entry.test_win_rate,
            entry.test_profit_factor,
            entry.test_expectancy
        )),
        Line::from(format!("Average trade net PnL: {:.2}", entry.test_average_trade_net_pnl)),
        Line::from(""),
        Line::from("Strategy config:").style(Style::default().bold()),
    ];

    lines.extend(strategy_leaderboard_config_lines(entry));
    lines
}

fn strategy_leaderboard_config_lines(entry: &StoredOptimizedStrategyResult) -> Vec<Line<'static>> {
    match serde_json::from_str::<ReplayStrategyConfig>(&entry.strategy_config_json) {
        Ok(config) => std::iter::once(Line::from(format!("Kind: {}", config.strategy_name())))
            .chain(strategy_config_detail_lines(config).into_iter().map(Line::from))
            .collect(),
        Err(_) => vec![
            Line::from("Stored strategy config could not be decoded."),
            Line::from(entry.strategy_config_json.clone()),
        ],
    }
}
