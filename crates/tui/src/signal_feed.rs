use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Style},
    text::{Line, Span, Text},
    widgets::{Block, Borders, Paragraph, Wrap},
};
use tradebot_domain::SignalSide;
use tradebot_storage::{OperatorSnapshot, StoredSignalCard};

const CARD_HEIGHT: u16 = 15;
const CHART_HEIGHT: usize = 6;
const MAX_CONTEXT_BARS: usize = 18;

pub fn max_visible_cards(area: Rect) -> usize {
    if area.height < CARD_HEIGHT { 0 } else { (area.height / CARD_HEIGHT) as usize }
}

pub fn draw_signal_feed(
    frame: &mut ratatui::Frame<'_>,
    area: Rect,
    snapshot: &OperatorSnapshot,
    scroll_offset: usize,
) {
    if snapshot.signal_cards.is_empty() {
        let empty = Paragraph::new("No signal cards recorded yet.")
            .block(Block::default().borders(Borders::ALL).title("Signal Feed"));
        frame.render_widget(empty, area);
        return;
    }

    let visible_cards = max_visible_cards(area).max(1);
    let start = scroll_offset.min(snapshot.signal_cards.len().saturating_sub(1));
    let end = (start + visible_cards).min(snapshot.signal_cards.len());
    let cards = &snapshot.signal_cards[start..end];

    let constraints = cards.iter().map(|_| Constraint::Length(CARD_HEIGHT)).collect::<Vec<_>>();
    let card_areas =
        Layout::default().direction(Direction::Vertical).constraints(constraints).split(area);

    for (card, card_area) in cards.iter().zip(card_areas.iter()) {
        draw_signal_card(frame, *card_area, card);
    }
}

fn draw_signal_card(frame: &mut ratatui::Frame<'_>, area: Rect, card: &StoredSignalCard) {
    let accent = side_color(card.card.side);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(accent))
        .title(card.card.title.as_str())
        .title_alignment(ratatui::layout::Alignment::Left);
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let content = build_card_text(card, inner.width.saturating_sub(2) as usize);
    let paragraph = Paragraph::new(content).wrap(Wrap { trim: false });
    frame.render_widget(paragraph, inner);
}

fn build_card_text(card: &StoredSignalCard, width: usize) -> Text<'static> {
    let mut lines = Vec::new();

    lines.push(Line::from(vec![
        Span::styled(card.card.eyebrow.clone(), Style::default().fg(Color::Cyan)),
        Span::raw("  "),
        Span::styled(
            format!("{} [{}]", card.channel, card.status),
            Style::default().fg(Color::DarkGray),
        ),
    ]));

    for line in wrap_text(&card.card.summary, width) {
        lines.push(Line::from(line));
    }

    lines.push(Line::from(Span::styled(
        card.card.metric_line.clone(),
        Style::default().fg(side_color(card.card.side)),
    )));
    lines.push(Line::from(Span::styled(
        format!("{} | recorded {}", card.card.footer, card.recorded_at),
        Style::default().fg(Color::Gray),
    )));
    lines.push(Line::from(Span::styled(
        "Context",
        Style::default().fg(Color::Yellow).add_modifier(ratatui::style::Modifier::BOLD),
    )));

    for plot_line in build_candle_plot(card, width) {
        lines.push(Line::from(Span::styled(plot_line, Style::default().fg(Color::White))));
    }

    Text::from(lines)
}

fn build_candle_plot(card: &StoredSignalCard, width: usize) -> Vec<String> {
    let bars = if card.card.context_bars.len() > MAX_CONTEXT_BARS {
        &card.card.context_bars[card.card.context_bars.len() - MAX_CONTEXT_BARS..]
    } else {
        &card.card.context_bars
    };

    if bars.is_empty() || width < 6 {
        return vec!["(no candle context)".to_string()];
    }

    let plot_width = bars.len().min(width.saturating_sub(2));
    let bars = &bars[bars.len() - plot_width..];
    let mut grid = vec![vec![' '; plot_width]; CHART_HEIGHT];

    let mut min_price = bars.iter().map(|bar| bar.low).fold(f64::INFINITY, f64::min);
    let mut max_price = bars.iter().map(|bar| bar.high).fold(f64::NEG_INFINITY, f64::max);

    for level in [Some(card.card.entry_reference), card.card.stop_loss, card.card.take_profit]
        .into_iter()
        .flatten()
    {
        min_price = min_price.min(level);
        max_price = max_price.max(level);
    }

    let padding = ((max_price - min_price).max(1.0)) * 0.12;
    min_price -= padding;
    max_price += padding;

    for (column, bar) in bars.iter().enumerate() {
        let high = price_to_row(bar.high, min_price, max_price);
        let low = price_to_row(bar.low, min_price, max_price);
        let open = price_to_row(bar.open, min_price, max_price);
        let close = price_to_row(bar.close, min_price, max_price);
        let body_top = open.min(close);
        let body_bottom = open.max(close);
        let wick_char = if column == bars.len() - 1 { '┃' } else { '│' };
        let body_char = if column == bars.len() - 1 {
            match card.card.side {
                SignalSide::Long => '▮',
                SignalSide::Short => '▮',
            }
        } else if bar.close >= bar.open {
            '█'
        } else {
            '▓'
        };

        for row in grid.iter_mut().take(high.max(low) + 1).skip(high.min(low)) {
            row[column] = wick_char;
        }
        for row in grid.iter_mut().take(body_bottom + 1).skip(body_top) {
            row[column] = body_char;
        }
    }

    let entry_row = price_to_row(card.card.entry_reference, min_price, max_price);
    overlay_level(&mut grid, entry_row, '·');
    if let Some(stop_loss) = card.card.stop_loss {
        overlay_level(&mut grid, price_to_row(stop_loss, min_price, max_price), 'x');
    }
    if let Some(take_profit) = card.card.take_profit {
        overlay_level(&mut grid, price_to_row(take_profit, min_price, max_price), '+');
    }

    let mut lines = grid
        .into_iter()
        .enumerate()
        .map(|(row, cells)| {
            let price = row_price(row, min_price, max_price);
            format!("{price:>8.2} {}", cells.into_iter().collect::<String>())
        })
        .collect::<Vec<_>>();
    lines.push(format!("         {}", "-".repeat(plot_width)));
    lines
}

fn overlay_level(grid: &mut [Vec<char>], row: usize, marker: char) {
    for cell in &mut grid[row] {
        if *cell == ' ' {
            *cell = marker;
        }
    }
}

fn price_to_row(price: f64, min_price: f64, max_price: f64) -> usize {
    if (max_price - min_price).abs() < f64::EPSILON {
        return CHART_HEIGHT / 2;
    }

    let normalized = ((price - min_price) / (max_price - min_price)).clamp(0.0, 1.0);
    let inverted = (1.0 - normalized) * (CHART_HEIGHT.saturating_sub(1) as f64);
    inverted.round() as usize
}

fn row_price(row: usize, min_price: f64, max_price: f64) -> f64 {
    let fraction = row as f64 / CHART_HEIGHT.saturating_sub(1) as f64;
    max_price - ((max_price - min_price) * fraction)
}

fn side_color(side: SignalSide) -> Color {
    match side {
        SignalSide::Long => Color::Green,
        SignalSide::Short => Color::Red,
    }
}

fn wrap_text(text: &str, width: usize) -> Vec<String> {
    let max_width = width.max(20);
    let mut lines = Vec::new();
    let mut current = String::new();

    for word in text.split_whitespace() {
        let next_length =
            if current.is_empty() { word.len() } else { current.len() + 1 + word.len() };

        if next_length > max_width && !current.is_empty() {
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

#[cfg(test)]
mod tests {
    use super::{CHART_HEIGHT, build_candle_plot, max_visible_cards};
    use chrono::{TimeZone, Utc};
    use ratatui::layout::Rect;
    use tradebot_domain::{
        Bar, ContractRoot, InstrumentId, SignalCardPayload, SignalSide, Timeframe,
    };
    use tradebot_storage::StoredSignalCard;

    #[test]
    fn chart_contains_terminal_rows() {
        let bars = (0..10)
            .map(|offset| Bar {
                instrument: InstrumentId::Continuous(ContractRoot::Mes),
                root: ContractRoot::Mes,
                timeframe: Timeframe::OneMinute,
                timestamp: Utc.with_ymd_and_hms(2026, 3, 9, 14, offset, 0).unwrap(),
                open: 5000.0 + offset as f64,
                high: 5001.0 + offset as f64,
                low: 4999.0 + offset as f64,
                close: 5000.5 + offset as f64,
                volume: 100,
            })
            .collect::<Vec<_>>();
        let card = StoredSignalCard {
            recorded_at: "2026-03-09T14:09:00Z".into(),
            channel: "Telegram".into(),
            status: "delivered".into(),
            card: SignalCardPayload {
                title: "MESH26 1m Bullish Setup".into(),
                eyebrow: "MES".into(),
                summary: "Summary".into(),
                metric_line: "Entry 5000".into(),
                footer: "Footer".into(),
                side: SignalSide::Long,
                entry_reference: 5000.0,
                stop_loss: Some(4995.0),
                take_profit: Some(5005.0),
                context_bars: bars,
            },
        };

        let lines = build_candle_plot(&card, 32);

        assert!(lines.len() >= CHART_HEIGHT);
        assert!(lines.iter().any(|line| line.contains('│') || line.contains('┃')));
    }

    #[test]
    fn visible_card_count_matches_area_height() {
        assert_eq!(max_visible_cards(Rect::new(0, 0, 120, 45)), 3);
    }
}
