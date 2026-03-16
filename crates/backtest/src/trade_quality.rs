use crate::ExecutedTrade;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TradeQualityMetrics {
    pub win_rate: f64,
    pub average_winner: f64,
    pub average_loser: f64,
    pub payoff_ratio: f64,
    pub profit_factor: f64,
    pub expectancy: f64,
    pub max_win_streak: usize,
    pub max_loss_streak: usize,
}

pub fn analyze_executed_trades(trades: &[ExecutedTrade]) -> TradeQualityMetrics {
    analyze_realized_pnls(trades.iter().map(|trade| trade.realized_pnl))
}

pub fn analyze_realized_pnls<I>(realized_pnls: I) -> TradeQualityMetrics
where
    I: IntoIterator<Item = f64>,
{
    let mut wins = Vec::new();
    let mut losses = Vec::new();
    let mut current_win_streak = 0usize;
    let mut current_loss_streak = 0usize;
    let mut max_win_streak = 0usize;
    let mut max_loss_streak = 0usize;
    let mut trade_count = 0usize;
    let mut total_realized_pnl = 0.0_f64;

    for realized_pnl in realized_pnls {
        trade_count += 1;
        total_realized_pnl += realized_pnl;

        if realized_pnl > 0.0 {
            wins.push(realized_pnl);
            current_win_streak += 1;
            current_loss_streak = 0;
        } else if realized_pnl < 0.0 {
            losses.push(realized_pnl.abs());
            current_loss_streak += 1;
            current_win_streak = 0;
        } else {
            current_win_streak = 0;
            current_loss_streak = 0;
        }

        max_win_streak = max_win_streak.max(current_win_streak);
        max_loss_streak = max_loss_streak.max(current_loss_streak);
    }

    if trade_count == 0 {
        return TradeQualityMetrics::default();
    }

    let average_winner =
        if wins.is_empty() { 0.0 } else { wins.iter().sum::<f64>() / wins.len() as f64 };
    let average_loser =
        if losses.is_empty() { 0.0 } else { losses.iter().sum::<f64>() / losses.len() as f64 };
    let payoff_ratio = if average_loser <= 0.0 { 0.0 } else { average_winner / average_loser };
    let gross_profit = wins.iter().sum::<f64>();
    let gross_loss = losses.iter().sum::<f64>();
    let profit_factor = if gross_loss <= 0.0 {
        if gross_profit > 0.0 { gross_profit } else { 0.0 }
    } else {
        gross_profit / gross_loss
    };

    TradeQualityMetrics {
        win_rate: (wins.len() as f64 / trade_count as f64) * 100.0,
        average_winner,
        average_loser,
        payoff_ratio,
        profit_factor,
        expectancy: total_realized_pnl / trade_count as f64,
        max_win_streak,
        max_loss_streak,
    }
}

#[cfg(test)]
mod tests {
    use super::{TradeQualityMetrics, analyze_realized_pnls};

    #[test]
    fn zero_trades_return_zero_metrics() {
        assert_eq!(analyze_realized_pnls(Vec::<f64>::new()), TradeQualityMetrics::default());
    }

    #[test]
    fn computes_trade_quality_metrics_from_realized_pnl_sequence() {
        let metrics = analyze_realized_pnls(vec![10.0, -5.0, 8.0, -4.0, -3.0]);

        assert_eq!(metrics.win_rate, 40.0);
        assert_eq!(metrics.average_winner, 9.0);
        assert_eq!(metrics.average_loser, 4.0);
        assert_eq!(metrics.payoff_ratio, 2.25);
        assert_eq!(metrics.profit_factor, 18.0 / 12.0);
        assert_eq!(metrics.expectancy, 6.0 / 5.0);
        assert_eq!(metrics.max_win_streak, 1);
        assert_eq!(metrics.max_loss_streak, 2);
    }
}
