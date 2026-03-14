use anyhow::Result;
use chrono::Utc;
use tradebot_domain::{
    Bar, ContractSpec, OrderIntent, OrderSide, OrderType, PaperPosition, PositionSide, SignalSide,
    TradeRecommendation,
};
use tradebot_engine::{ExecutionContext, ExecutionReport, ExecutionSink};
use uuid::Uuid;

#[derive(Clone, Debug, PartialEq)]
pub struct SimulatedTrade {
    pub contract: String,
    pub entry_price: f64,
    pub exit_price: f64,
    pub realized_pnl: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PaperExecutionState {
    pub position: Option<PaperPosition>,
    pub realized_pnl: f64,
    pub unrealized_pnl: f64,
    pub trades_executed: usize,
}

pub struct SimulatedExecutionSink {
    position: Option<PaperPosition>,
    realized_pnl: f64,
    unrealized_pnl: f64,
    trades: Vec<SimulatedTrade>,
}

impl SimulatedExecutionSink {
    pub fn new() -> Self {
        Self { position: None, realized_pnl: 0.0, unrealized_pnl: 0.0, trades: Vec::new() }
    }

    pub fn snapshot(&self) -> PaperExecutionState {
        PaperExecutionState {
            position: self.position.clone(),
            realized_pnl: self.realized_pnl,
            unrealized_pnl: self.unrealized_pnl,
            trades_executed: self.trades.len(),
        }
    }

    pub fn mark_to_market(&mut self, bar: &Bar) {
        self.unrealized_pnl = self
            .position
            .as_ref()
            .map(|position| {
                let spec = ContractSpec::for_root(position.contract.root);
                let direction = match position.side {
                    PositionSide::Long => 1.0,
                    PositionSide::Short => -1.0,
                };
                (bar.close - position.average_price) * direction * spec.multiplier
            })
            .unwrap_or(0.0);
    }

    fn build_order(recommendation: &TradeRecommendation) -> OrderIntent {
        OrderIntent {
            id: Uuid::new_v4(),
            contract: recommendation.tradable_contract,
            side: match recommendation.signal.side {
                SignalSide::Long => OrderSide::Buy,
                SignalSide::Short => OrderSide::Sell,
            },
            quantity: 1,
            order_type: OrderType::Market,
            generated_at: Utc::now(),
            reference_price: recommendation.entry_reference,
            reason: recommendation.signal.rationale.clone(),
        }
    }

    fn close_existing_position(&mut self, bar: &Bar) -> Option<SimulatedTrade> {
        let position = self.position.take()?;
        let spec = ContractSpec::for_root(position.contract.root);
        let direction = match position.side {
            PositionSide::Long => 1.0,
            PositionSide::Short => -1.0,
        };
        let realized = (bar.close - position.average_price) * direction * spec.multiplier;
        self.realized_pnl += realized;

        Some(SimulatedTrade {
            contract: position.contract.to_string(),
            entry_price: position.average_price,
            exit_price: bar.close,
            realized_pnl: realized,
        })
    }

    fn open_position(&mut self, recommendation: &TradeRecommendation) {
        self.position = Some(PaperPosition {
            contract: recommendation.tradable_contract,
            side: match recommendation.signal.side {
                SignalSide::Long => PositionSide::Long,
                SignalSide::Short => PositionSide::Short,
            },
            quantity: 1,
            average_price: recommendation.entry_reference,
            realized_pnl: self.realized_pnl,
            unrealized_pnl: self.unrealized_pnl,
        });
    }
}

impl Default for SimulatedExecutionSink {
    fn default() -> Self {
        Self::new()
    }
}

impl ExecutionSink for SimulatedExecutionSink {
    fn execute(
        &mut self,
        recommendation: &TradeRecommendation,
        context: ExecutionContext<'_>,
    ) -> Result<ExecutionReport> {
        let trigger_bar = context.trigger_bar;
        let order = Self::build_order(recommendation);
        let mut notes = Vec::new();

        // Close any opposite position before opening the next phase-1 paper trade.
        if let Some(position) = &self.position {
            let same_side = matches!(
                (position.side, recommendation.signal.side),
                (PositionSide::Long, SignalSide::Long) | (PositionSide::Short, SignalSide::Short)
            );
            if same_side {
                self.mark_to_market(trigger_bar);
                return Ok(ExecutionReport::idle("signal matched existing paper position"));
            }

            if let Some(trade) = self.close_existing_position(trigger_bar) {
                notes.push(format!("closed paper trade at {:.2}", trade.exit_price));
                self.trades.push(trade);
            }
        }

        self.open_position(recommendation);
        self.mark_to_market(trigger_bar);
        notes.push(format!(
            "opened {} at {:.2}",
            recommendation.tradable_contract, recommendation.entry_reference
        ));

        Ok(ExecutionReport {
            order_intents: vec![order],
            notification_messages: Vec::new(),
            notifications: Vec::new(),
            notes,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::SimulatedExecutionSink;
    use chrono::{TimeZone, Utc};
    use tradebot_domain::{
        Bar, ContractId, ContractMonth, ContractRoot, InstrumentId, RiskSnapshot, Signal,
        SignalSide, Timeframe, TradeRecommendation,
    };
    use tradebot_engine::{ExecutionContext, ExecutionSink};

    #[test]
    fn reverses_position_and_realizes_pnl() {
        let mut sink = SimulatedExecutionSink::new();
        let entry_bar = Bar {
            instrument: InstrumentId::Continuous(ContractRoot::Mes),
            root: ContractRoot::Mes,
            timeframe: Timeframe::OneMinute,
            timestamp: Utc.with_ymd_and_hms(2026, 3, 9, 14, 0, 0).unwrap(),
            open: 5000.0,
            high: 5001.0,
            low: 4999.0,
            close: 5000.0,
            volume: 100,
        };

        let long = TradeRecommendation {
            signal: Signal {
                strategy_name: "ma".into(),
                root: ContractRoot::Mes,
                timeframe: Timeframe::OneMinute,
                side: SignalSide::Long,
                confidence: 0.8,
                rationale: "test".into(),
                generated_at: entry_bar.timestamp,
            },
            tradable_contract: ContractId {
                root: ContractRoot::Mes,
                month: ContractMonth { year: 2026, month: 3 },
            },
            entry_reference: 5000.0,
            stop_loss: None,
            take_profit: None,
            manual_ack_required: true,
            channels: Vec::new(),
        };
        sink.execute(
            &long,
            ExecutionContext {
                trigger_bar: &entry_bar,
                context_bars: std::slice::from_ref(&entry_bar),
                risk_snapshot: &RiskSnapshot::flat(2, 500.0),
            },
        )
        .unwrap();

        let exit_bar = Bar {
            close: 5002.0,
            timestamp: Utc.with_ymd_and_hms(2026, 3, 9, 14, 1, 0).unwrap(),
            ..entry_bar
        };
        let short = TradeRecommendation {
            signal: Signal {
                side: SignalSide::Short,
                generated_at: exit_bar.timestamp,
                ..long.signal.clone()
            },
            entry_reference: 5002.0,
            ..long.clone()
        };
        sink.execute(
            &short,
            ExecutionContext {
                trigger_bar: &exit_bar,
                context_bars: std::slice::from_ref(&exit_bar),
                risk_snapshot: &RiskSnapshot::flat(2, 500.0),
            },
        )
        .unwrap();

        assert_eq!(sink.snapshot().trades_executed, 1);
        assert_eq!(sink.snapshot().realized_pnl, 10.0);
    }
}
