use crate::bar_aggregation::{
    ActiveTradeLevels, ChartBar, TradeEntryMarker, TradeExitMarker, TradeExitReason,
};
use chrono::{DateTime, Timelike, Utc};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
    widgets::{Block, Borders, Widget},
};
use tradebot_domain::{PositionSide, SignalSide};
use tradebot_strategy_sdk::{
    FairValueGapOverlay, FairValueGapOverlayKind, StrategyOverlaySnapshot,
};

const PRICE_SCALE_WIDTH: u16 = 10;
const CHART_BACKGROUND: Color = Color::Rgb(244, 240, 228);
const BULL_CANDLE_COLOR: Color = Color::Green;
const BEAR_CANDLE_COLOR: Color = Color::Red;
const LABEL_COLOR: Color = Color::DarkGray;
const BUY_SIGNAL_COLOR: Color = Color::Blue;
const SELL_SIGNAL_COLOR: Color = Color::Rgb(168, 110, 0);
const COMPARE_BUY_SIGNAL_COLOR: Color = Color::Cyan;
const COMPARE_SELL_SIGNAL_COLOR: Color = Color::Magenta;
const ACTIVE_ENTRY_COLOR: Color = Color::Cyan;
const ACTIVE_STOP_COLOR: Color = Color::LightRed;
const ACTIVE_TARGET_COLOR: Color = Color::LightGreen;
const LONG_ENTRY_COLOR: Color = Color::Blue;
const SHORT_ENTRY_COLOR: Color = Color::Rgb(168, 110, 0);
const STOP_EXIT_COLOR: Color = Color::LightRed;
const TARGET_EXIT_COLOR: Color = Color::LightGreen;
const REVERSE_EXIT_COLOR: Color = Color::Magenta;
const OTHER_EXIT_COLOR: Color = Color::Gray;
const MIN_RENDER_WIDTH: u16 = 20;
const MIN_RENDER_HEIGHT: u16 = 7;
const REPLAY_SIGNAL_AXIS_HEIGHT: u16 = 1;
const COMPARE_SIGNAL_AXIS_HEIGHT: u16 = 2;
const TARGET_CANDLE_SLOT_WIDTH: u16 = 3;

pub(crate) struct CandlestickChart<'a> {
    bars: &'a [ChartBar],
    overlay: Option<&'a StrategyOverlaySnapshot>,
    interval_minutes: usize,
    compare_enabled: bool,
    active_trade: Option<ActiveTradeLevels>,
}

impl<'a> CandlestickChart<'a> {
    pub(crate) fn new(
        bars: &'a [ChartBar],
        overlay: Option<&'a StrategyOverlaySnapshot>,
        interval_minutes: usize,
        compare_enabled: bool,
        active_trade: Option<ActiveTradeLevels>,
    ) -> Self {
        Self { bars, overlay, interval_minutes, compare_enabled, active_trade }
    }
}

impl Widget for CandlestickChart<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let block = Block::default().borders(Borders::ALL).title(chart_title(self.bars));
        let inner = block.inner(area);
        block.render(area, buf);
        paint_chart_background(inner, buf);

        if self.bars.is_empty() {
            render_message(inner, buf, "Replay will start once the first candle is processed.");
            return;
        }

        if inner.width < MIN_RENDER_WIDTH || inner.height < MIN_RENDER_HEIGHT {
            render_message(inner, buf, "Resize for candle chart.");
            return;
        }

        let signal_axis_height = if self.compare_enabled {
            COMPARE_SIGNAL_AXIS_HEIGHT
        } else {
            REPLAY_SIGNAL_AXIS_HEIGHT
        };
        let plot_area = Rect {
            x: inner.x,
            y: inner.y,
            width: inner.width.saturating_sub(PRICE_SCALE_WIDTH),
            height: inner.height.saturating_sub(signal_axis_height),
        };
        if plot_area.width == 0 || plot_area.height == 0 {
            render_message(inner, buf, "Resize for candle chart.");
            return;
        }

        let base_signal_axis_y = plot_area.bottom();
        let candidate_signal_axis_y = plot_area.bottom().saturating_add(1);
        let slot_count = candle_slot_count(plot_area.width);
        let visible_bars = visible_bars(self.bars, slot_count);
        let [price_min, price_max] = price_bounds(visible_bars, self.active_trade);
        let first_slot = slot_count.saturating_sub(visible_bars.len());

        // Keep a stable candle density from the first replay bar onward. Early replay bars are
        // right-aligned into the same slot grid that a fuller chart uses, so candles do not start
        // oversized and then shrink as more history appears.
        for (offset, _) in visible_bars.iter().enumerate() {
            let columns = candle_columns(plot_area, first_slot + offset, slot_count);
            render_fvg_overlay(
                buf,
                plot_area,
                columns,
                self.overlay,
                self.interval_minutes,
                visible_bars,
                offset,
                price_min,
                price_max,
            );
        }

        for (offset, bar) in visible_bars.iter().enumerate() {
            let columns = candle_columns(plot_area, first_slot + offset, slot_count);
            render_candle(buf, plot_area, columns, bar, price_min, price_max);
            render_trade_entry_marker(buf, plot_area, columns, bar, price_min, price_max);
            render_trade_exit_marker(buf, plot_area, columns, bar, price_min, price_max);
            if self.compare_enabled {
                render_signal_marker(
                    buf,
                    columns.wick_x,
                    base_signal_axis_y,
                    compare_base_signal_marker(bar.compare_base_marker),
                );
                render_signal_marker(
                    buf,
                    columns.wick_x,
                    candidate_signal_axis_y,
                    compare_candidate_signal_marker(bar.compare_candidate_marker),
                );
            } else {
                render_signal_marker(
                    buf,
                    columns.wick_x,
                    base_signal_axis_y,
                    replay_signal_marker(bar.replay_signal_marker),
                );
            }
        }

        render_active_trade_levels(buf, plot_area, self.active_trade, price_min, price_max);

        render_price_labels(
            buf,
            Rect {
                x: plot_area.right(),
                y: inner.y,
                width: inner.width.saturating_sub(plot_area.width),
                height: inner.height,
            },
            price_min,
            price_max,
            visible_bars.last().map(|bar| bar.close).unwrap_or(price_min),
            plot_area.height,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn render_fvg_overlay(
    buf: &mut Buffer,
    plot_area: Rect,
    columns: CandleColumns,
    overlay: Option<&StrategyOverlaySnapshot>,
    interval_minutes: usize,
    visible_bars: &[ChartBar],
    visible_index: usize,
    price_min: f64,
    price_max: f64,
) {
    let Some(overlay) = overlay else {
        return;
    };
    let Some(chart_bar) = visible_bars.get(visible_index) else {
        return;
    };

    for zone in &overlay.fair_value_gaps {
        if chart_bar.timestamp < bucket_start(zone.detected_at, interval_minutes) {
            continue;
        }

        let top_row = price_to_row(zone.upper_bound, price_min, price_max, plot_area.height);
        let bottom_row = price_to_row(zone.lower_bound, price_min, price_max, plot_area.height);
        let style = fvg_overlay_style(zone);

        for row in top_row..=bottom_row {
            for x in columns.left..=columns.right {
                buf.get_mut(x, plot_area.y + row).set_bg(style.bg);
            }
        }

        if chart_bar.timestamp == bucket_start(zone.detected_at, interval_minutes) {
            let label_row = plot_area.y + top_row.min(plot_area.height.saturating_sub(1));
            let cell = buf.get_mut(columns.wick_x, label_row);
            if cell.symbol() == " " {
                cell.set_char(fvg_overlay_label(zone.kind))
                    .set_fg(style.fg)
                    .set_style(Style::default().add_modifier(Modifier::BOLD));
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct SignalMarker {
    label: char,
    color: Color,
}

#[derive(Clone, Copy, Debug)]
struct OverlayStyle {
    fg: Color,
    bg: Color,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct CandleColumns {
    left: u16,
    right: u16,
    wick_x: u16,
}

fn chart_title(bars: &[ChartBar]) -> String {
    let Some(first_bar) = bars.first() else {
        return "Candles".to_string();
    };
    let Some(last_bar) = bars.last() else {
        return "Candles".to_string();
    };

    format!(
        "Candles {} -> {}",
        first_bar.timestamp.format("%m-%d %H:%M"),
        last_bar.timestamp.format("%m-%d %H:%M")
    )
}

fn fvg_overlay_style(zone: &FairValueGapOverlay) -> OverlayStyle {
    match zone.kind {
        FairValueGapOverlayKind::Primary => OverlayStyle {
            fg: LABEL_COLOR,
            bg: if zone.side == SignalSide::Long {
                Color::Rgb(0, 45, 0)
            } else {
                Color::Rgb(55, 0, 0)
            },
        },
        FairValueGapOverlayKind::PrimaryRespected => OverlayStyle {
            fg: LABEL_COLOR,
            bg: if zone.side == SignalSide::Long {
                Color::Rgb(0, 65, 0)
            } else {
                Color::Rgb(75, 0, 0)
            },
        },
        FairValueGapOverlayKind::Inverse => {
            OverlayStyle { fg: Color::White, bg: Color::Rgb(35, 35, 95) }
        }
        FairValueGapOverlayKind::Secondary => {
            OverlayStyle { fg: LABEL_COLOR, bg: Color::Rgb(40, 40, 40) }
        }
        FairValueGapOverlayKind::SecondaryInverse => {
            OverlayStyle { fg: Color::White, bg: Color::Rgb(65, 55, 0) }
        }
    }
}

fn fvg_overlay_label(kind: FairValueGapOverlayKind) -> char {
    match kind {
        FairValueGapOverlayKind::Primary => 'F',
        FairValueGapOverlayKind::PrimaryRespected => 'R',
        FairValueGapOverlayKind::Inverse => 'I',
        FairValueGapOverlayKind::Secondary => 'f',
        FairValueGapOverlayKind::SecondaryInverse => 'i',
    }
}

fn render_message(area: Rect, buf: &mut Buffer, message: &str) {
    if area.width == 0 || area.height == 0 {
        return;
    }

    buf.set_stringn(
        area.x,
        area.y + area.height / 2,
        message,
        area.width as usize,
        Style::default().fg(LABEL_COLOR),
    );
}

fn paint_chart_background(area: Rect, buf: &mut Buffer) {
    for y in area.y..area.bottom() {
        for x in area.x..area.right() {
            buf.get_mut(x, y).set_bg(CHART_BACKGROUND);
        }
    }
}

fn render_candle(
    buf: &mut Buffer,
    plot_area: Rect,
    columns: CandleColumns,
    bar: &ChartBar,
    price_min: f64,
    price_max: f64,
) {
    let color = candle_color(bar);
    let wick_top = price_to_row(bar.high, price_min, price_max, plot_area.height);
    let wick_bottom = price_to_row(bar.low, price_min, price_max, plot_area.height);
    let body_top = price_to_row(bar.open.max(bar.close), price_min, price_max, plot_area.height);
    let body_bottom = price_to_row(bar.open.min(bar.close), price_min, price_max, plot_area.height);

    // Paint the wick first so the full-body cell can visually dominate the signal candle.
    for row in wick_top..=wick_bottom {
        buf.get_mut(columns.wick_x, plot_area.y + row).set_char('│').set_fg(color);
    }

    for row in body_top..=body_bottom {
        for x in columns.left..=columns.right {
            buf.get_mut(x, plot_area.y + row).set_char('█').set_fg(color);
        }
    }
}

fn render_signal_marker(buf: &mut Buffer, x: u16, y: u16, marker: Option<SignalMarker>) {
    let Some(marker) = marker else {
        return;
    };

    buf.get_mut(x, y)
        .set_char(marker.label)
        .set_fg(marker.color)
        .set_style(Style::default().add_modifier(Modifier::BOLD));
}

fn render_trade_entry_marker(
    buf: &mut Buffer,
    plot_area: Rect,
    columns: CandleColumns,
    bar: &ChartBar,
    price_min: f64,
    price_max: f64,
) {
    let Some(marker) = trade_entry_marker(bar.trade_entry_marker) else {
        return;
    };

    let anchor_row = match marker.label {
        'L' => price_to_row(bar.low, price_min, price_max, plot_area.height).saturating_add(1),
        _ => price_to_row(bar.high, price_min, price_max, plot_area.height).saturating_sub(1),
    };
    let row = anchor_row.min(plot_area.height.saturating_sub(1));

    buf.get_mut(columns.wick_x, plot_area.y + row)
        .set_char(marker.label)
        .set_fg(marker.color)
        .set_style(Style::default().add_modifier(Modifier::BOLD));
}

fn render_trade_exit_marker(
    buf: &mut Buffer,
    plot_area: Rect,
    columns: CandleColumns,
    bar: &ChartBar,
    price_min: f64,
    price_max: f64,
) {
    let Some(marker) = trade_exit_marker(bar.trade_exit_marker) else {
        return;
    };

    let anchor_row = match marker.anchor_side {
        PositionSide::Long => {
            price_to_row(bar.high, price_min, price_max, plot_area.height).saturating_sub(1)
        }
        PositionSide::Short => {
            price_to_row(bar.low, price_min, price_max, plot_area.height).saturating_add(1)
        }
    };
    let row = anchor_row.min(plot_area.height.saturating_sub(1));

    buf.get_mut(columns.wick_x, plot_area.y + row)
        .set_char(marker.label)
        .set_fg(marker.color)
        .set_style(Style::default().add_modifier(Modifier::BOLD));
}

fn render_active_trade_levels(
    buf: &mut Buffer,
    plot_area: Rect,
    active_trade: Option<ActiveTradeLevels>,
    price_min: f64,
    price_max: f64,
) {
    let Some(active_trade) = active_trade else {
        return;
    };

    render_horizontal_level(
        buf,
        plot_area,
        active_trade.entry_price,
        price_min,
        price_max,
        '·',
        ACTIVE_ENTRY_COLOR,
    );
    if let Some(stop_loss) = active_trade.stop_loss {
        render_horizontal_level(
            buf,
            plot_area,
            stop_loss,
            price_min,
            price_max,
            'x',
            ACTIVE_STOP_COLOR,
        );
    }
    if let Some(take_profit) = active_trade.take_profit {
        render_horizontal_level(
            buf,
            plot_area,
            take_profit,
            price_min,
            price_max,
            '+',
            ACTIVE_TARGET_COLOR,
        );
    }
}

fn render_horizontal_level(
    buf: &mut Buffer,
    plot_area: Rect,
    price: f64,
    price_min: f64,
    price_max: f64,
    marker: char,
    color: Color,
) {
    let row = price_to_row(price, price_min, price_max, plot_area.height);
    for x in plot_area.x..plot_area.right() {
        let cell = buf.get_mut(x, plot_area.y + row);
        if cell.symbol() == " " {
            cell.set_char(marker).set_fg(color);
        }
    }
}

fn render_price_labels(
    buf: &mut Buffer,
    area: Rect,
    price_min: f64,
    price_max: f64,
    latest_close: f64,
    plot_height: u16,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }

    let latest_y = area.y + price_to_row(latest_close, price_min, price_max, plot_height);
    let label_style = Style::default().fg(LABEL_COLOR);

    buf.set_stringn(
        area.x,
        area.y,
        format!("{:>8.2}", price_max),
        area.width as usize,
        label_style,
    );
    buf.set_stringn(
        area.x,
        area.y + area.height.saturating_sub(1),
        format!("{:>8.2}", price_min),
        area.width as usize,
        label_style,
    );
    buf.set_stringn(
        area.x,
        latest_y,
        format!("{:>8.2}", latest_close),
        area.width as usize,
        Style::default().fg(if latest_close >= (price_min + price_max) / 2.0 {
            BULL_CANDLE_COLOR
        } else {
            BEAR_CANDLE_COLOR
        }),
    );
}

fn visible_bars(bars: &[ChartBar], width: usize) -> &[ChartBar] {
    let start = bars.len().saturating_sub(width.max(1));
    &bars[start..]
}

fn candle_slot_count(plot_width: u16) -> usize {
    (plot_width.max(1) / TARGET_CANDLE_SLOT_WIDTH.max(1)).max(1) as usize
}

fn candle_columns(plot_area: Rect, index: usize, total: usize) -> CandleColumns {
    let total = total.max(1) as u16;
    let plot_width = plot_area.width.max(1);

    // Use a constant slot width and put any leftover columns into a single left gutter. That
    // keeps the candle pitch uniform instead of alternating between narrow and wide gaps when the
    // pane width is not evenly divisible by the candle count.
    let slot_width = (plot_width / total).max(1);
    let left_gutter = plot_width.saturating_sub(slot_width.saturating_mul(total));
    let slot_left = plot_area.x
        + left_gutter
        + (index as u16).min(total.saturating_sub(1)).saturating_mul(slot_width);
    let slot_right = slot_left
        .saturating_add(slot_width.saturating_sub(1))
        .min(plot_area.right().saturating_sub(1));
    let wick_x = slot_left + slot_right.saturating_sub(slot_left) / 2;

    // Keep a little breathing room between neighboring candles when the pane is wide enough.
    // Dense charts still collapse to one-column candles so we do not lose bars on narrow panes.
    let body_width = match slot_width {
        0 | 1 => 1,
        2..=4 => slot_width.saturating_sub(1),
        _ => slot_width.saturating_sub(2),
    }
    .max(1);
    let max_left = slot_right.saturating_sub(body_width.saturating_sub(1));
    let ideal_left = wick_x.saturating_sub(body_width / 2);
    let left = ideal_left.clamp(slot_left, max_left);
    let right = left.saturating_add(body_width.saturating_sub(1));

    CandleColumns { left, right, wick_x }
}

fn price_bounds(bars: &[ChartBar], active_trade: Option<ActiveTradeLevels>) -> [f64; 2] {
    let min = bars.iter().map(|bar| bar.low).fold(f64::INFINITY, f64::min);
    let max = bars.iter().map(|bar| bar.high).fold(f64::NEG_INFINITY, f64::max);
    let mut min = min;
    let mut max = max;

    if let Some(active_trade) = active_trade {
        min = min.min(active_trade.entry_price);
        max = max.max(active_trade.entry_price);
        if let Some(stop_loss) = active_trade.stop_loss {
            min = min.min(stop_loss);
            max = max.max(stop_loss);
        }
        if let Some(take_profit) = active_trade.take_profit {
            min = min.min(take_profit);
            max = max.max(take_profit);
        }
    }

    let padding = ((max - min) * 0.08).max(1.0);

    if min.is_finite() && max.is_finite() { [min - padding, max + padding] } else { [0.0, 1.0] }
}

fn price_to_row(price: f64, price_min: f64, price_max: f64, height: u16) -> u16 {
    if height <= 1 || (price_max - price_min).abs() < f64::EPSILON {
        return 0;
    }

    let normalized = ((price - price_min) / (price_max - price_min)).clamp(0.0, 1.0);
    let max_row = height.saturating_sub(1) as f64;

    (max_row - (normalized * max_row).round()) as u16
}

fn bucket_start(timestamp: DateTime<Utc>, interval_minutes: usize) -> DateTime<Utc> {
    let truncated_minute =
        (timestamp.minute() as usize / interval_minutes.max(1)) * interval_minutes.max(1);

    timestamp
        .with_second(0)
        .and_then(|value| value.with_nanosecond(0))
        .and_then(|value| value.with_minute(truncated_minute as u32))
        .unwrap_or(timestamp)
}

fn candle_color(bar: &ChartBar) -> Color {
    if bar.close >= bar.open { BULL_CANDLE_COLOR } else { BEAR_CANDLE_COLOR }
}

fn replay_signal_marker(side: Option<SignalSide>) -> Option<SignalMarker> {
    side.map(|signal_side| match signal_side {
        SignalSide::Long => SignalMarker { label: 'B', color: BUY_SIGNAL_COLOR },
        SignalSide::Short => SignalMarker { label: 'S', color: SELL_SIGNAL_COLOR },
    })
}

fn compare_base_signal_marker(side: Option<SignalSide>) -> Option<SignalMarker> {
    side.map(|signal_side| match signal_side {
        SignalSide::Long => SignalMarker { label: 'b', color: COMPARE_BUY_SIGNAL_COLOR },
        SignalSide::Short => SignalMarker { label: 's', color: COMPARE_SELL_SIGNAL_COLOR },
    })
}

fn compare_candidate_signal_marker(side: Option<SignalSide>) -> Option<SignalMarker> {
    replay_signal_marker(side)
}

fn trade_entry_marker(marker: Option<TradeEntryMarker>) -> Option<SignalMarker> {
    marker.map(|marker| match marker {
        TradeEntryMarker::Long => SignalMarker { label: 'L', color: LONG_ENTRY_COLOR },
        TradeEntryMarker::Short => SignalMarker { label: 'S', color: SHORT_ENTRY_COLOR },
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct TradeExitVisual {
    label: char,
    color: Color,
    anchor_side: PositionSide,
}

fn trade_exit_marker(marker: Option<TradeExitMarker>) -> Option<TradeExitVisual> {
    marker.map(|marker| {
        let (label, color) = match marker.reason {
            TradeExitReason::StopLoss => ('X', STOP_EXIT_COLOR),
            TradeExitReason::TakeProfit => ('P', TARGET_EXIT_COLOR),
            TradeExitReason::ReverseSignal => ('R', REVERSE_EXIT_COLOR),
            TradeExitReason::Other => ('E', OTHER_EXIT_COLOR),
        };

        TradeExitVisual { label, color, anchor_side: marker.side }
    })
}

#[cfg(test)]
mod tests {
    use super::{
        BUY_SIGNAL_COLOR, COMPARE_BUY_SIGNAL_COLOR, CandlestickChart, SELL_SIGNAL_COLOR,
        candle_color, candle_columns, candle_slot_count, price_bounds, price_to_row,
        replay_signal_marker, visible_bars,
    };
    use crate::bar_aggregation::ChartBar;
    use chrono::{TimeZone, Utc};
    use ratatui::{
        buffer::Buffer,
        layout::Rect,
        style::{Color, Modifier},
        widgets::Widget,
    };
    use tradebot_domain::SignalSide;
    use tradebot_strategy_sdk::{
        FairValueGapOverlay, FairValueGapOverlayKind, StrategyOverlaySnapshot,
    };

    #[test]
    fn visible_bars_tracks_the_latest_window() {
        let bars = test_bars();

        let window = visible_bars(&bars, 2);

        assert_eq!(window.len(), 2);
        assert_eq!(window[0].timestamp, bars[1].timestamp);
        assert_eq!(window[1].timestamp, bars[2].timestamp);
    }

    #[test]
    fn candle_slot_count_uses_a_stable_plot_density() {
        assert_eq!(candle_slot_count(1), 1);
        assert_eq!(candle_slot_count(9), 3);
        assert_eq!(candle_slot_count(20), 6);
    }

    #[test]
    fn candle_columns_distribute_candles_across_the_available_width() {
        let plot_area = Rect::new(4, 2, 20, 8);

        let first = candle_columns(plot_area, 0, 4);
        let last = candle_columns(plot_area, 3, 4);

        assert!(first.wick_x >= plot_area.x);
        assert!(last.wick_x <= plot_area.right().saturating_sub(1));
        assert!(last.wick_x > first.wick_x);
    }

    #[test]
    fn candle_slots_keep_a_uniform_pitch() {
        let plot_area = Rect::new(4, 2, 20, 8);

        let first = candle_columns(plot_area, 0, 6);
        let second = candle_columns(plot_area, 1, 6);
        let third = candle_columns(plot_area, 2, 6);

        let first_gap = second.wick_x.saturating_sub(first.wick_x);
        let second_gap = third.wick_x.saturating_sub(second.wick_x);

        assert_eq!(first_gap, second_gap);
    }

    #[test]
    fn candle_bodies_leave_padding_when_slots_are_wide() {
        let plot_area = Rect::new(4, 2, 20, 8);

        let first = candle_columns(plot_area, 0, 4);
        let second = candle_columns(plot_area, 1, 4);

        assert!(first.right < second.left.saturating_sub(1));
    }

    #[test]
    fn early_candles_use_the_same_slot_grid_and_start_near_the_right_edge() {
        let plot_area = Rect::new(4, 2, 18, 8);
        let slot_count = candle_slot_count(plot_area.width);

        let first_visible_early = candle_columns(plot_area, slot_count - 2, slot_count);
        let last_visible_early = candle_columns(plot_area, slot_count - 1, slot_count);

        assert!(first_visible_early.left > plot_area.x);
        assert!(last_visible_early.wick_x <= plot_area.right().saturating_sub(1));
    }

    #[test]
    fn price_to_row_places_higher_prices_above_lower_ones() {
        let top = price_to_row(110.0, 90.0, 110.0, 10);
        let bottom = price_to_row(90.0, 90.0, 110.0, 10);

        assert!(top < bottom);
        assert_eq!(top, 0);
        assert_eq!(bottom, 9);
    }

    #[test]
    fn candle_color_matches_bar_direction() {
        let bars = test_bars();

        assert_eq!(candle_color(&bars[0]), Color::Green);
        assert_eq!(candle_color(&bars[1]), Color::Red);
    }

    #[test]
    fn price_bounds_expand_flat_ranges() {
        let bar = ChartBar {
            timestamp: Utc.with_ymd_and_hms(2026, 3, 9, 14, 0, 0).unwrap(),
            open: 5000.0,
            high: 5000.0,
            low: 5000.0,
            close: 5000.0,
            volume: 10,
            replay_signal_marker: None,
            compare_base_marker: None,
            compare_candidate_marker: None,
            trade_entry_marker: None,
            trade_exit_marker: None,
        };

        assert_eq!(price_bounds(&[bar], None), [4999.0, 5001.0]);
    }

    #[test]
    fn widget_renders_green_and_red_candles() {
        let bars = test_bars();
        let mut buffer = Buffer::empty(Rect::new(0, 0, 40, 12));

        CandlestickChart::new(&bars, None, 1, false, None).render(buffer.area, &mut buffer);

        assert!(buffer.content.iter().any(|cell| cell.symbol() == "█" && cell.fg == Color::Green));
        assert!(buffer.content.iter().any(|cell| cell.symbol() == "█" && cell.fg == Color::Red));
    }

    #[test]
    fn widget_paints_an_off_white_chart_background() {
        let bars = test_bars();
        let mut buffer = Buffer::empty(Rect::new(0, 0, 40, 12));

        CandlestickChart::new(&bars, None, 1, false, None).render(buffer.area, &mut buffer);

        assert!(buffer.content.iter().any(|cell| cell.bg == super::CHART_BACKGROUND));
    }

    #[test]
    fn widget_renders_fvg_overlay_background() {
        let bars = test_bars();
        let overlay = StrategyOverlaySnapshot {
            fair_value_gaps: vec![FairValueGapOverlay {
                detected_at: bars[0].timestamp,
                lower_bound: 4999.0,
                upper_bound: 5002.0,
                side: SignalSide::Long,
                kind: FairValueGapOverlayKind::Primary,
            }],
        };
        let mut buffer = Buffer::empty(Rect::new(0, 0, 40, 12));

        CandlestickChart::new(&bars, Some(&overlay), 1, false, None)
            .render(buffer.area, &mut buffer);

        assert!(
            buffer
                .content
                .iter()
                .any(|cell| cell.bg == Color::Rgb(0, 45, 0) || cell.symbol() == "F")
        );
    }

    #[test]
    fn signal_marker_matches_buy_and_sell_signals() {
        assert_eq!(
            replay_signal_marker(Some(SignalSide::Long)),
            Some(super::SignalMarker { label: 'B', color: BUY_SIGNAL_COLOR })
        );
        assert_eq!(
            replay_signal_marker(Some(SignalSide::Short)),
            Some(super::SignalMarker { label: 'S', color: SELL_SIGNAL_COLOR })
        );
    }

    #[test]
    fn widget_renders_buy_and_sell_markers_on_signal_axis() {
        let mut bars = test_bars();
        bars[0].replay_signal_marker = Some(SignalSide::Long);
        bars[1].replay_signal_marker = Some(SignalSide::Short);
        let mut buffer = Buffer::empty(Rect::new(0, 0, 40, 12));

        CandlestickChart::new(&bars, None, 1, false, None).render(buffer.area, &mut buffer);

        assert!(buffer.content.iter().any(|cell| {
            cell.symbol() == "B"
                && cell.fg == BUY_SIGNAL_COLOR
                && cell.modifier.contains(Modifier::BOLD)
        }));
        assert!(buffer.content.iter().any(|cell| {
            cell.symbol() == "S"
                && cell.fg == SELL_SIGNAL_COLOR
                && cell.modifier.contains(Modifier::BOLD)
        }));
    }

    #[test]
    fn compare_markers_use_distinct_rows_and_colors() {
        let mut bars = test_bars();
        bars[0].compare_base_marker = Some(SignalSide::Long);
        bars[1].compare_candidate_marker = Some(SignalSide::Short);
        let mut buffer = Buffer::empty(Rect::new(0, 0, 40, 13));

        CandlestickChart::new(&bars, None, 1, true, None).render(buffer.area, &mut buffer);

        assert!(buffer.content.iter().any(|cell| {
            cell.symbol() == "b"
                && cell.fg == COMPARE_BUY_SIGNAL_COLOR
                && cell.modifier.contains(Modifier::BOLD)
        }));
        assert!(buffer.content.iter().any(|cell| {
            cell.symbol() == "S"
                && cell.fg == SELL_SIGNAL_COLOR
                && cell.modifier.contains(Modifier::BOLD)
        }));
    }

    fn test_bars() -> Vec<ChartBar> {
        vec![
            ChartBar {
                timestamp: Utc.with_ymd_and_hms(2026, 3, 9, 14, 0, 0).unwrap(),
                open: 5000.0,
                high: 5004.0,
                low: 4998.0,
                close: 5003.0,
                volume: 10,
                replay_signal_marker: None,
                compare_base_marker: None,
                compare_candidate_marker: None,
                trade_entry_marker: None,
                trade_exit_marker: None,
            },
            ChartBar {
                timestamp: Utc.with_ymd_and_hms(2026, 3, 9, 14, 1, 0).unwrap(),
                open: 5003.0,
                high: 5005.0,
                low: 4999.0,
                close: 5000.0,
                volume: 12,
                replay_signal_marker: None,
                compare_base_marker: None,
                compare_candidate_marker: None,
                trade_entry_marker: None,
                trade_exit_marker: None,
            },
            ChartBar {
                timestamp: Utc.with_ymd_and_hms(2026, 3, 9, 14, 2, 0).unwrap(),
                open: 5000.0,
                high: 5002.0,
                low: 4997.0,
                close: 5001.0,
                volume: 9,
                replay_signal_marker: None,
                compare_base_marker: None,
                compare_candidate_marker: None,
                trade_entry_marker: None,
                trade_exit_marker: None,
            },
        ]
    }
}
