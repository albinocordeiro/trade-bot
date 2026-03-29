use crate::{
    replay_compare::{ReplayCompareOverlay, ReplaySignalMarker},
    strategy_form::ChartTimeframe,
};
use chrono::{DateTime, Timelike, Utc};
use std::collections::HashMap;
use tradebot_backtest::{ExecutedRecommendation, ExecutedTrade};
use tradebot_domain::{Bar, PositionSide, SignalSide};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum TradeEntryMarker {
    Long,
    Short,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum TradeExitReason {
    StopLoss,
    TakeProfit,
    ReverseSignal,
    Other,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct TradeExitMarker {
    pub(crate) side: PositionSide,
    pub(crate) reason: TradeExitReason,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ActiveTradeLevels {
    pub(crate) entry_price: f64,
    pub(crate) stop_loss: Option<f64>,
    pub(crate) take_profit: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ChartBar {
    pub(crate) timestamp: DateTime<Utc>,
    pub(crate) open: f64,
    pub(crate) high: f64,
    pub(crate) low: f64,
    pub(crate) close: f64,
    pub(crate) volume: u64,
    pub(crate) replay_signal_marker: Option<SignalSide>,
    pub(crate) compare_base_marker: Option<SignalSide>,
    pub(crate) compare_candidate_marker: Option<SignalSide>,
    pub(crate) trade_entry_marker: Option<TradeEntryMarker>,
    pub(crate) trade_exit_marker: Option<TradeExitMarker>,
}

pub(crate) fn aggregate_chart_bars(
    bars: &[Bar],
    recommendations: &[ExecutedRecommendation],
    compare_overlay: Option<&ReplayCompareOverlay>,
    trades: &[ExecutedTrade],
    timeframe: ChartTimeframe,
) -> Vec<ChartBar> {
    let interval_minutes = timeframe.minutes();
    let mut aggregated = Vec::<ChartBar>::new();
    let Some(visible_start_bucket) =
        bars.first().map(|bar| bucket_start(bar.timestamp, interval_minutes))
    else {
        return aggregated;
    };
    let visible_end_bucket = bars
        .last()
        .map(|bar| bucket_start(bar.timestamp, interval_minutes))
        .unwrap_or(visible_start_bucket);
    let replay_markers = recommendation_marker_index(
        recommendations,
        visible_start_bucket,
        visible_end_bucket,
        interval_minutes,
    );
    let compare_base_markers = compare_overlay.map(|overlay| {
        compare_marker_index(
            &overlay.base_signals,
            visible_start_bucket,
            visible_end_bucket,
            interval_minutes,
        )
    });
    let compare_candidate_markers = compare_overlay.map(|overlay| {
        compare_marker_index(
            &overlay.candidate_signals,
            visible_start_bucket,
            visible_end_bucket,
            interval_minutes,
        )
    });
    let trade_entry_markers = trade_entry_marker_index(
        trades,
        visible_start_bucket,
        visible_end_bucket,
        interval_minutes,
    );
    let trade_exit_markers =
        trade_exit_marker_index(trades, visible_start_bucket, visible_end_bucket, interval_minutes);

    for bar in bars {
        let bucket = bucket_start(bar.timestamp, interval_minutes);
        let replay_marker = replay_markers.get(&bucket).copied();
        let compare_base_marker =
            compare_base_markers.as_ref().and_then(|markers| markers.get(&bucket).copied());
        let compare_candidate_marker =
            compare_candidate_markers.as_ref().and_then(|markers| markers.get(&bucket).copied());
        let trade_entry_marker = trade_entry_markers.get(&bucket).copied();
        let trade_exit_marker = trade_exit_markers.get(&bucket).copied();

        match aggregated.last_mut() {
            Some(current_bucket) if current_bucket.timestamp == bucket => {
                current_bucket.high = current_bucket.high.max(bar.high);
                current_bucket.low = current_bucket.low.min(bar.low);
                current_bucket.close = bar.close;
                current_bucket.volume += bar.volume;
                if replay_marker.is_some() {
                    current_bucket.replay_signal_marker = replay_marker;
                }
                if compare_base_marker.is_some() {
                    current_bucket.compare_base_marker = compare_base_marker;
                }
                if compare_candidate_marker.is_some() {
                    current_bucket.compare_candidate_marker = compare_candidate_marker;
                }
                if trade_entry_marker.is_some() {
                    current_bucket.trade_entry_marker = trade_entry_marker;
                }
                if trade_exit_marker.is_some() {
                    current_bucket.trade_exit_marker = trade_exit_marker;
                }
            }
            _ => aggregated.push(ChartBar {
                timestamp: bucket,
                open: bar.open,
                high: bar.high,
                low: bar.low,
                close: bar.close,
                volume: bar.volume,
                replay_signal_marker: replay_marker,
                compare_base_marker,
                compare_candidate_marker,
                trade_entry_marker,
                trade_exit_marker,
            }),
        }
    }

    aggregated
}

fn recommendation_marker_index(
    recommendations: &[ExecutedRecommendation],
    visible_start_bucket: DateTime<Utc>,
    visible_end_bucket: DateTime<Utc>,
    interval_minutes: usize,
) -> HashMap<DateTime<Utc>, SignalSide> {
    let mut markers = HashMap::new();
    recommendations
        .iter()
        .rev()
        .take_while(|recommendation| recommendation.generated_at >= visible_start_bucket)
        .for_each(|recommendation| {
            let bucket = bucket_start(recommendation.generated_at, interval_minutes);
            if bucket > visible_end_bucket || markers.contains_key(&bucket) {
                return;
            }
            markers.insert(bucket, recommendation.side);
        });
    markers
}

fn compare_marker_index(
    markers: &[ReplaySignalMarker],
    visible_start_bucket: DateTime<Utc>,
    visible_end_bucket: DateTime<Utc>,
    interval_minutes: usize,
) -> HashMap<DateTime<Utc>, SignalSide> {
    let mut indexed = HashMap::new();
    markers.iter().rev().take_while(|marker| marker.generated_at >= visible_start_bucket).for_each(
        |marker| {
            let bucket = bucket_start(marker.generated_at, interval_minutes);
            if bucket > visible_end_bucket || indexed.contains_key(&bucket) {
                return;
            }
            indexed.insert(bucket, marker.side);
        },
    );
    indexed
}

fn trade_entry_marker_index(
    trades: &[ExecutedTrade],
    visible_start_bucket: DateTime<Utc>,
    visible_end_bucket: DateTime<Utc>,
    interval_minutes: usize,
) -> HashMap<DateTime<Utc>, TradeEntryMarker> {
    let mut indexed = HashMap::new();
    trades.iter().rev().take_while(|trade| trade.entry_time >= visible_start_bucket).for_each(
        |trade| {
            let bucket = bucket_start(trade.entry_time, interval_minutes);
            if bucket > visible_end_bucket || indexed.contains_key(&bucket) {
                return;
            }
            indexed.insert(
                bucket,
                match trade.side {
                    PositionSide::Long => TradeEntryMarker::Long,
                    PositionSide::Short => TradeEntryMarker::Short,
                },
            );
        },
    );
    indexed
}

fn trade_exit_marker_index(
    trades: &[ExecutedTrade],
    visible_start_bucket: DateTime<Utc>,
    visible_end_bucket: DateTime<Utc>,
    interval_minutes: usize,
) -> HashMap<DateTime<Utc>, TradeExitMarker> {
    let mut indexed = HashMap::new();
    trades.iter().rev().take_while(|trade| trade.exit_time >= visible_start_bucket).for_each(
        |trade| {
            let bucket = bucket_start(trade.exit_time, interval_minutes);
            if bucket > visible_end_bucket || indexed.contains_key(&bucket) {
                return;
            }
            indexed.insert(
                bucket,
                TradeExitMarker {
                    side: trade.side,
                    reason: match trade.exit_reason.as_str() {
                        "stop loss" => TradeExitReason::StopLoss,
                        "take profit" => TradeExitReason::TakeProfit,
                        "reverse signal" => TradeExitReason::ReverseSignal,
                        _ => TradeExitReason::Other,
                    },
                },
            );
        },
    );
    indexed
}

fn bucket_start(timestamp: DateTime<Utc>, interval_minutes: usize) -> DateTime<Utc> {
    let truncated_minute = (timestamp.minute() as usize / interval_minutes) * interval_minutes;

    timestamp
        .with_second(0)
        .and_then(|value| value.with_nanosecond(0))
        .and_then(|value| value.with_minute(truncated_minute as u32))
        .unwrap_or(timestamp)
}

#[cfg(test)]
mod tests {
    use super::aggregate_chart_bars;
    use crate::{
        replay_compare::{ReplayCompareOverlay, ReplaySignalMarker},
        strategy_form::{ChartTimeframe, ReplayStrategyConfig},
    };
    use chrono::{TimeZone, Utc};
    use tradebot_backtest::ExecutedRecommendation;
    use tradebot_domain::{Bar, ContractRoot, InstrumentId, SignalSide, Timeframe};
    use tradebot_strategy_sdk::FairValueGapConfig;

    #[test]
    fn aggregates_one_minute_bars_into_larger_candles() {
        let bars = vec![
            test_bar(0, 100.0, 101.0, 99.0, 100.5),
            test_bar(1, 100.5, 102.0, 100.0, 101.5),
            test_bar(6, 101.5, 103.0, 101.0, 102.0),
        ];

        let aggregated = aggregate_chart_bars(&bars, &[], None, &[], ChartTimeframe::FiveMinutes);

        assert_eq!(aggregated.len(), 2);
        assert_eq!(aggregated[0].timestamp, Utc.with_ymd_and_hms(2026, 3, 9, 14, 0, 0).unwrap());
        assert_eq!(aggregated[0].open, 100.0);
        assert_eq!(aggregated[0].high, 102.0);
        assert_eq!(aggregated[0].low, 99.0);
        assert_eq!(aggregated[0].close, 101.5);
    }

    #[test]
    fn carries_latest_signal_marker_into_the_aggregated_bucket() {
        let bars =
            vec![test_bar(10, 100.0, 101.0, 99.0, 100.5), test_bar(11, 100.5, 102.0, 100.0, 101.5)];
        let recommendations = vec![ExecutedRecommendation {
            generated_at: bars[1].timestamp,
            contract: "MESM6".into(),
            side: SignalSide::Short,
            allowed: true,
            notes: Vec::new(),
        }];

        let aggregated =
            aggregate_chart_bars(&bars, &recommendations, None, &[], ChartTimeframe::FiveMinutes);

        assert_eq!(aggregated[0].replay_signal_marker, Some(SignalSide::Short));
    }

    #[test]
    fn carries_compare_markers_into_the_aggregated_bucket() {
        let bars =
            vec![test_bar(10, 100.0, 101.0, 99.0, 100.5), test_bar(11, 100.5, 102.0, 100.0, 101.5)];
        let compare_overlay = ReplayCompareOverlay {
            base_label: "Previous".to_string(),
            candidate_label: "Optimized".to_string(),
            base_config: ReplayStrategyConfig::FairValueGap(FairValueGapConfig::default()),
            candidate_config: ReplayStrategyConfig::FairValueGap(FairValueGapConfig::default()),
            base_signals: vec![ReplaySignalMarker {
                generated_at: bars[0].timestamp,
                side: SignalSide::Long,
            }],
            candidate_signals: vec![ReplaySignalMarker {
                generated_at: bars[1].timestamp,
                side: SignalSide::Short,
            }],
        };

        let aggregated = aggregate_chart_bars(
            &bars,
            &[],
            Some(&compare_overlay),
            &[],
            ChartTimeframe::FiveMinutes,
        );

        assert_eq!(aggregated[0].compare_base_marker, Some(SignalSide::Long));
        assert_eq!(aggregated[0].compare_candidate_marker, Some(SignalSide::Short));
    }

    fn test_bar(minute: u32, open: f64, high: f64, low: f64, close: f64) -> Bar {
        Bar {
            instrument: InstrumentId::Continuous(ContractRoot::Mes),
            root: ContractRoot::Mes,
            timeframe: Timeframe::OneMinute,
            timestamp: Utc.with_ymd_and_hms(2026, 3, 9, 14, minute, 0).unwrap(),
            open,
            high,
            low,
            close,
            volume: 100,
        }
    }
}
