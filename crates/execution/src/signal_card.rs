use anyhow::{Result, bail};
use font8x8::{BASIC_FONTS, UnicodeFonts};
use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};
use std::io::Cursor;
use tradebot_domain::{Bar, SignalSide};

const CARD_WIDTH: u32 = 1200;
const CARD_HEIGHT: u32 = 630;
const PAGE_MARGIN: u32 = 40;
const HEADER_HEIGHT: u32 = 214;
const CHART_HEIGHT: u32 = 286;
const CHART_CONTEXT_LIMIT: usize = 24;

#[derive(Clone, Debug, PartialEq)]
pub struct SignalCardSpec<'a> {
    pub title: &'a str,
    pub eyebrow: &'a str,
    pub summary: &'a str,
    pub metric_line: &'a str,
    pub footer: &'a str,
    pub side: SignalSide,
    pub entry_reference: f64,
    pub stop_loss: Option<f64>,
    pub take_profit: Option<f64>,
    pub bars: &'a [Bar],
}

pub fn render_signal_card_png(spec: &SignalCardSpec<'_>) -> Result<Vec<u8>> {
    let bars = recent_bars(spec.bars);
    if bars.is_empty() {
        bail!("signal card requires at least one candle");
    }

    let mut image = RgbaImage::from_pixel(CARD_WIDTH, CARD_HEIGHT, palette().canvas);

    // Build the card in two visual beats: narrative first, then the candle context below it.
    draw_rect(&mut image, 0, 0, CARD_WIDTH, CARD_HEIGHT, palette().background);
    draw_rect(&mut image, 0, 0, CARD_WIDTH, 14, side_accent(spec.side));
    draw_rect(
        &mut image,
        PAGE_MARGIN,
        PAGE_MARGIN,
        CARD_WIDTH - PAGE_MARGIN * 2,
        CARD_HEIGHT - PAGE_MARGIN * 2,
        palette().panel,
    );
    draw_rect_outline(
        &mut image,
        PAGE_MARGIN,
        PAGE_MARGIN,
        CARD_WIDTH - PAGE_MARGIN * 2,
        CARD_HEIGHT - PAGE_MARGIN * 2,
        palette().border,
        2,
    );

    let content_left = PAGE_MARGIN + 28;
    let content_top = PAGE_MARGIN + 30;
    let content_width = CARD_WIDTH - (PAGE_MARGIN + 28) * 2;

    let mut text_y = content_top;
    text_y = draw_wrapped_text(
        &mut image,
        spec.eyebrow,
        content_left,
        text_y,
        content_width,
        2,
        palette().muted,
        14,
    );
    text_y += 18;
    text_y = draw_wrapped_text(
        &mut image,
        spec.title,
        content_left,
        text_y,
        content_width,
        4,
        palette().ink,
        18,
    );
    text_y += 18;
    text_y = draw_wrapped_text(
        &mut image,
        spec.summary,
        content_left,
        text_y,
        content_width,
        2,
        palette().ink_soft,
        12,
    );
    text_y += 18;
    text_y = draw_wrapped_text(
        &mut image,
        spec.metric_line,
        content_left,
        text_y,
        content_width,
        2,
        palette().ink,
        12,
    );
    draw_wrapped_text(
        &mut image,
        spec.footer,
        content_left,
        text_y + 10,
        content_width,
        2,
        palette().muted,
        12,
    );

    let chart_top = PAGE_MARGIN + HEADER_HEIGHT + 12;
    let chart_left = PAGE_MARGIN + 24;
    let chart_width = CARD_WIDTH - (PAGE_MARGIN + 24) * 2;

    draw_chart_panel(&mut image, chart_left, chart_top, chart_width, CHART_HEIGHT, spec, &bars);

    let mut encoded = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(image).write_to(&mut encoded, ImageFormat::Png)?;
    Ok(encoded.into_inner())
}

fn draw_chart_panel(
    image: &mut RgbaImage,
    left: u32,
    top: u32,
    width: u32,
    height: u32,
    spec: &SignalCardSpec<'_>,
    bars: &[Bar],
) {
    draw_rect(image, left, top, width, height, palette().chart_background);
    draw_rect_outline(image, left, top, width, height, palette().border, 2);

    let plot_left = left + 26;
    let plot_top = top + 34;
    let plot_width = width - 52;
    let plot_height = height - 72;
    let signal_index = bars.len().saturating_sub(1);

    draw_wrapped_text(
        image,
        "Context Around The Signal Candle",
        left + 18,
        top + 10,
        width - 36,
        2,
        palette().ink,
        8,
    );

    let mut price_min = bars.iter().map(|bar| bar.low).fold(f64::INFINITY, f64::min);
    let mut price_max = bars.iter().map(|bar| bar.high).fold(f64::NEG_INFINITY, f64::max);

    for level in
        [Some(spec.entry_reference), spec.stop_loss, spec.take_profit].into_iter().flatten()
    {
        price_min = price_min.min(level);
        price_max = price_max.max(level);
    }

    let padding = ((price_max - price_min).max(1.0)) * 0.12;
    price_min -= padding;
    price_max += padding;

    for grid_line in 0..=4 {
        let y = plot_top + ((plot_height * grid_line) / 4);
        draw_rect(image, plot_left, y, plot_width, 1, palette().grid);
        let price = price_max - ((price_max - price_min) * (grid_line as f64 / 4.0));
        draw_text(
            image,
            &format!("{price:.2}"),
            plot_left + plot_width - 92,
            y.saturating_sub(10),
            1,
            palette().muted,
        );
    }

    let candle_gap = 8_u32;
    let candle_slot = (plot_width / bars.len() as u32).max(12);
    let candle_width = candle_slot.saturating_sub(candle_gap).max(6);

    let signal_x = plot_left + signal_index as u32 * candle_slot + candle_slot / 2;
    draw_rect(
        image,
        signal_x.saturating_sub(candle_slot / 2),
        plot_top,
        candle_slot,
        plot_height,
        palette().highlight_band,
    );

    for (index, bar) in bars.iter().enumerate() {
        let candle_center = plot_left + index as u32 * candle_slot + candle_slot / 2;
        let wick_top = price_to_y(bar.high, price_min, price_max, plot_top, plot_height);
        let wick_bottom = price_to_y(bar.low, price_min, price_max, plot_top, plot_height);
        let open_y = price_to_y(bar.open, price_min, price_max, plot_top, plot_height);
        let close_y = price_to_y(bar.close, price_min, price_max, plot_top, plot_height);
        let candle_color =
            if bar.close >= bar.open { palette().bull_candle } else { palette().bear_candle };

        draw_rect(
            image,
            candle_center,
            wick_top,
            2,
            wick_bottom.saturating_sub(wick_top).max(1),
            candle_color,
        );

        let body_top = open_y.min(close_y);
        let body_height = open_y.max(close_y).saturating_sub(body_top).max(4);
        let body_left = candle_center.saturating_sub(candle_width / 2);
        draw_rect(image, body_left, body_top, candle_width, body_height, candle_color);

        if index == signal_index {
            draw_rect_outline(
                image,
                body_left.saturating_sub(3),
                body_top.saturating_sub(3),
                candle_width + 6,
                body_height + 6,
                side_accent(spec.side),
                2,
            );
        }
    }

    draw_price_level(
        image,
        plot_left,
        plot_top,
        plot_width,
        plot_height,
        price_min,
        price_max,
        spec.entry_reference,
        "ENTRY",
        palette().entry_line,
    );
    if let Some(stop_loss) = spec.stop_loss {
        draw_price_level(
            image,
            plot_left,
            plot_top,
            plot_width,
            plot_height,
            price_min,
            price_max,
            stop_loss,
            "STOP",
            palette().stop_line,
        );
    }
    if let Some(take_profit) = spec.take_profit {
        draw_price_level(
            image,
            plot_left,
            plot_top,
            plot_width,
            plot_height,
            price_min,
            price_max,
            take_profit,
            "TARGET",
            palette().target_line,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_price_level(
    image: &mut RgbaImage,
    left: u32,
    top: u32,
    width: u32,
    height: u32,
    price_min: f64,
    price_max: f64,
    price: f64,
    label: &str,
    color: Rgba<u8>,
) {
    let y = price_to_y(price, price_min, price_max, top, height);
    draw_rect(image, left, y, width, 2, color);
    draw_rect(image, left + width - 160, y.saturating_sub(16), 148, 20, palette().panel);
    draw_rect_outline(image, left + width - 160, y.saturating_sub(16), 148, 20, color, 1);
    draw_text(
        image,
        &format!("{label} {price:.2}"),
        left + width - 154,
        y.saturating_sub(13),
        1,
        color,
    );
}

fn price_to_y(price: f64, min_price: f64, max_price: f64, top: u32, height: u32) -> u32 {
    let normalized = if (max_price - min_price).abs() < f64::EPSILON {
        0.5
    } else {
        ((price - min_price) / (max_price - min_price)).clamp(0.0, 1.0)
    };
    top + ((height as f64) * (1.0 - normalized)) as u32
}

fn recent_bars(bars: &[Bar]) -> Vec<Bar> {
    let start = bars.len().saturating_sub(CHART_CONTEXT_LIMIT);
    bars[start..].to_vec()
}

#[allow(clippy::too_many_arguments)]
fn draw_wrapped_text(
    image: &mut RgbaImage,
    text: &str,
    x: u32,
    y: u32,
    max_width: u32,
    scale: u32,
    color: Rgba<u8>,
    line_gap: u32,
) -> u32 {
    let lines = wrap_text(text, max_width, scale);
    let line_height = 8 * scale + line_gap;

    for (index, line) in lines.iter().enumerate() {
        draw_text(image, line, x, y + index as u32 * line_height, scale, color);
    }

    y + lines.len() as u32 * line_height
}

fn wrap_text(text: &str, max_width: u32, scale: u32) -> Vec<String> {
    let max_chars = (max_width / (8 * scale).max(1)).max(1) as usize;
    let mut lines = Vec::new();
    let mut current = String::new();

    for word in text.split_whitespace() {
        let next_len = if current.is_empty() { word.len() } else { current.len() + 1 + word.len() };

        if next_len > max_chars && !current.is_empty() {
            lines.push(current);
            current = word.to_string();
        } else {
            if !current.is_empty() {
                current.push(' ');
            }
            current.push_str(word);
        }
    }

    if !current.is_empty() {
        lines.push(current);
    }

    lines
}

fn draw_text(image: &mut RgbaImage, text: &str, mut x: u32, y: u32, scale: u32, color: Rgba<u8>) {
    for ch in text.chars() {
        draw_char(image, ch, x, y, scale, color);
        x += 8 * scale;
    }
}

fn draw_char(image: &mut RgbaImage, ch: char, x: u32, y: u32, scale: u32, color: Rgba<u8>) {
    let glyph = BASIC_FONTS.get(ch).or_else(|| BASIC_FONTS.get('?')).unwrap_or([0; 8]);

    for (row, bits) in glyph.iter().enumerate() {
        for column in 0..8 {
            if bits & (1 << column) == 0 {
                continue;
            }

            let pixel_x = x + (7 - column) as u32 * scale;
            let pixel_y = y + row as u32 * scale;
            draw_rect(image, pixel_x, pixel_y, scale, scale, color);
        }
    }
}

fn draw_rect(image: &mut RgbaImage, left: u32, top: u32, width: u32, height: u32, color: Rgba<u8>) {
    for y in top..top.saturating_add(height).min(image.height()) {
        for x in left..left.saturating_add(width).min(image.width()) {
            image.put_pixel(x, y, color);
        }
    }
}

fn draw_rect_outline(
    image: &mut RgbaImage,
    left: u32,
    top: u32,
    width: u32,
    height: u32,
    color: Rgba<u8>,
    thickness: u32,
) {
    draw_rect(image, left, top, width, thickness, color);
    draw_rect(
        image,
        left,
        top.saturating_add(height).saturating_sub(thickness),
        width,
        thickness,
        color,
    );
    draw_rect(image, left, top, thickness, height, color);
    draw_rect(
        image,
        left.saturating_add(width).saturating_sub(thickness),
        top,
        thickness,
        height,
        color,
    );
}

fn side_accent(side: SignalSide) -> Rgba<u8> {
    match side {
        SignalSide::Long => Rgba([35, 129, 94, 255]),
        SignalSide::Short => Rgba([183, 67, 54, 255]),
    }
}

struct Palette {
    canvas: Rgba<u8>,
    background: Rgba<u8>,
    panel: Rgba<u8>,
    chart_background: Rgba<u8>,
    border: Rgba<u8>,
    ink: Rgba<u8>,
    ink_soft: Rgba<u8>,
    muted: Rgba<u8>,
    grid: Rgba<u8>,
    highlight_band: Rgba<u8>,
    bull_candle: Rgba<u8>,
    bear_candle: Rgba<u8>,
    entry_line: Rgba<u8>,
    stop_line: Rgba<u8>,
    target_line: Rgba<u8>,
}

fn palette() -> Palette {
    Palette {
        canvas: Rgba([246, 241, 232, 255]),
        background: Rgba([242, 236, 226, 255]),
        panel: Rgba([255, 251, 245, 255]),
        chart_background: Rgba([247, 243, 236, 255]),
        border: Rgba([46, 55, 72, 255]),
        ink: Rgba([32, 42, 52, 255]),
        ink_soft: Rgba([63, 74, 86, 255]),
        muted: Rgba([113, 118, 129, 255]),
        grid: Rgba([221, 215, 204, 255]),
        highlight_band: Rgba([219, 235, 227, 255]),
        bull_candle: Rgba([35, 129, 94, 255]),
        bear_candle: Rgba([183, 67, 54, 255]),
        entry_line: Rgba([39, 86, 164, 255]),
        stop_line: Rgba([193, 116, 52, 255]),
        target_line: Rgba([78, 146, 70, 255]),
    }
}

#[cfg(test)]
mod tests {
    use super::{SignalCardSpec, render_signal_card_png};
    use chrono::{TimeZone, Utc};
    use tradebot_domain::{Bar, ContractRoot, InstrumentId, SignalSide, Timeframe};

    #[test]
    fn renders_png_card_with_chart_context() {
        let bars = (0..12)
            .map(|offset| Bar {
                instrument: InstrumentId::Continuous(ContractRoot::Mes),
                root: ContractRoot::Mes,
                timeframe: Timeframe::OneMinute,
                timestamp: Utc.with_ymd_and_hms(2026, 3, 9, 14, offset, 0).unwrap(),
                open: 5000.0 + offset as f64,
                high: 5001.0 + offset as f64,
                low: 4999.0 + offset as f64,
                close: 5000.5 + offset as f64,
                volume: 100 + offset as u64,
            })
            .collect::<Vec<_>>();
        let spec = SignalCardSpec {
            title: "MESH26 1m Bullish Setup",
            eyebrow: "Micro E-mini S&P 500 | Moving Average Crossover",
            summary: "Moving Average Crossover flipped bullish on the 1m chart.",
            metric_line: "Entry 5001.50 | Stop 4994.00 | Target 5014.00 | Buffer 500.00",
            footer: "2026-03-09 14:11 UTC | Manual ack required | Volume 111",
            side: SignalSide::Long,
            entry_reference: 5001.5,
            stop_loss: Some(4994.0),
            take_profit: Some(5014.0),
            bars: &bars,
        };

        let png = render_signal_card_png(&spec).unwrap();

        assert!(png.starts_with(&[137, 80, 78, 71, 13, 10, 26, 10]));
        assert!(png.len() > 20_000);
    }
}
