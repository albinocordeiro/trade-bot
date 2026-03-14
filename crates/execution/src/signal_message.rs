use chrono::{DateTime, Utc};
use tradebot_domain::{Bar, RiskSnapshot, SignalCardPayload, SignalSide, TradeRecommendation};

#[derive(Clone, Debug, PartialEq)]
pub struct SignalPresentation {
    pub title: String,
    pub eyebrow: String,
    pub summary: String,
    pub metric_line: String,
    pub footer: String,
}

impl SignalPresentation {
    pub fn body_text(&self) -> String {
        format!("{}\n{}\n{}", self.summary, self.metric_line, self.footer)
    }

    pub fn to_signal_card_payload(
        &self,
        recommendation: &TradeRecommendation,
        context_bars: &[Bar],
    ) -> SignalCardPayload {
        SignalCardPayload {
            title: self.title.clone(),
            eyebrow: self.eyebrow.clone(),
            summary: self.summary.clone(),
            metric_line: self.metric_line.clone(),
            footer: self.footer.clone(),
            side: recommendation.signal.side,
            entry_reference: recommendation.entry_reference,
            stop_loss: recommendation.stop_loss,
            take_profit: recommendation.take_profit,
            context_bars: context_bars.to_vec(),
        }
    }
}

pub fn build_signal_presentation(
    recommendation: &TradeRecommendation,
    trigger_bar: &Bar,
    risk_snapshot: &RiskSnapshot,
) -> SignalPresentation {
    let strategy_name = humanize_strategy_name(&recommendation.signal.strategy_name);
    let directional_bias = match recommendation.signal.side {
        SignalSide::Long => "Bullish",
        SignalSide::Short => "Bearish",
    };
    let title = format!(
        "{} {} {} Setup",
        recommendation.tradable_contract,
        recommendation.signal.timeframe.label(),
        directional_bias
    );
    let eyebrow = format!("{} | {}", recommendation.signal.root.description(), strategy_name);
    let summary = format!(
        "{} flipped {} on the {} chart. The front-month {} closed at {:.2}, with risk defined near {} and an initial target near {}. Confidence is {:.2} and the daily loss buffer stands at {:.2}.",
        strategy_name,
        directional_bias.to_ascii_lowercase(),
        recommendation.signal.timeframe.label(),
        recommendation.tradable_contract,
        trigger_bar.close,
        format_optional_price(recommendation.stop_loss),
        format_optional_price(recommendation.take_profit),
        recommendation.signal.confidence,
        risk_snapshot.remaining_loss_buffer,
    );
    let metric_line = format!(
        "Entry {:.2} | Stop {} | Target {} | Buffer {:.2}",
        recommendation.entry_reference,
        format_optional_price(recommendation.stop_loss),
        format_optional_price(recommendation.take_profit),
        risk_snapshot.remaining_loss_buffer,
    );
    let footer = format!(
        "{} | {} | {}",
        format_timestamp(recommendation.signal.generated_at),
        manual_ack_label(recommendation.manual_ack_required),
        format_volume(trigger_bar.volume),
    );

    SignalPresentation { title, eyebrow, summary, metric_line, footer }
}

fn humanize_strategy_name(name: &str) -> String {
    name.split('_')
        .filter(|segment| !segment.is_empty())
        .map(title_case_word)
        .collect::<Vec<_>>()
        .join(" ")
}

fn title_case_word(word: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        Some(first) => {
            let mut result = first.to_ascii_uppercase().to_string();
            result.push_str(&chars.as_str().to_ascii_lowercase());
            result
        }
        None => String::new(),
    }
}

fn format_optional_price(price: Option<f64>) -> String {
    price.map(|value| format!("{value:.2}")).unwrap_or_else(|| "n/a".to_string())
}

fn format_timestamp(timestamp: DateTime<Utc>) -> String {
    timestamp.format("%Y-%m-%d %H:%M UTC").to_string()
}

fn manual_ack_label(manual_ack_required: bool) -> &'static str {
    if manual_ack_required { "Manual ack required" } else { "Auto-ready" }
}

fn format_volume(volume: u64) -> String {
    format!("Volume {volume}")
}

#[cfg(test)]
mod tests {
    use super::build_signal_presentation;
    use chrono::{TimeZone, Utc};
    use tradebot_domain::{
        Bar, ContractId, ContractMonth, ContractRoot, InstrumentId, RiskSnapshot, Signal,
        SignalSide, Timeframe, TradeRecommendation,
    };

    #[test]
    fn presentation_reads_like_customer_copy() {
        let bar = Bar {
            instrument: InstrumentId::Continuous(ContractRoot::Mes),
            root: ContractRoot::Mes,
            timeframe: Timeframe::OneMinute,
            timestamp: Utc.with_ymd_and_hms(2026, 3, 9, 14, 5, 0).unwrap(),
            open: 5000.0,
            high: 5002.0,
            low: 4998.0,
            close: 5001.5,
            volume: 120,
        };
        let recommendation = TradeRecommendation {
            signal: Signal {
                strategy_name: "moving_average_crossover".into(),
                root: ContractRoot::Mes,
                timeframe: Timeframe::OneMinute,
                side: SignalSide::Long,
                confidence: 0.18,
                rationale: "test".into(),
                generated_at: bar.timestamp,
            },
            tradable_contract: ContractId {
                root: ContractRoot::Mes,
                month: ContractMonth { year: 2026, month: 3 },
            },
            entry_reference: 5001.5,
            stop_loss: Some(4994.0),
            take_profit: Some(5014.0),
            manual_ack_required: true,
            channels: Vec::new(),
        };

        let presentation =
            build_signal_presentation(&recommendation, &bar, &RiskSnapshot::flat(1, 500.0));

        assert!(presentation.title.contains("Bullish"));
        assert!(presentation.summary.contains("Moving Average Crossover"));
        assert!(presentation.summary.contains("5001.50"));
        assert!(presentation.metric_line.contains("Entry"));
    }
}
