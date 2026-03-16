use anyhow::Result;
use chrono::{DateTime, Utc};
use tradebot_domain::{
    Bar, ContractSpec, OrderIntent, OrderSide, OrderType, PaperPosition, PositionSide, SignalSide,
    SimulationSettings, TradeRecommendation,
};
use tradebot_engine::{ExecutionContext, ExecutionReport, ExecutionSink};
use uuid::Uuid;

#[derive(Clone, Debug, PartialEq)]
pub struct SimulatedTrade {
    pub entry_time: DateTime<Utc>,
    pub exit_time: DateTime<Utc>,
    pub contract: String,
    pub side: PositionSide,
    pub quantity: i32,
    pub entry_price: f64,
    pub exit_price: f64,
    pub gross_realized_pnl: f64,
    pub commissions_paid: f64,
    pub realized_pnl: f64,
    pub exit_reason: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PaperExecutionState {
    pub position: Option<PaperPosition>,
    pub position_opened_at: Option<DateTime<Utc>>,
    pub active_stop_loss: Option<f64>,
    pub active_take_profit: Option<f64>,
    pub gross_realized_pnl: f64,
    pub realized_pnl: f64,
    pub unrealized_pnl: f64,
    pub commissions_paid: f64,
    pub trades_executed: usize,
    pub initial_balance: f64,
}

impl PaperExecutionState {
    pub fn account_balance(&self) -> f64 {
        self.initial_balance + self.realized_pnl + self.unrealized_pnl
    }
}

pub struct SimulatedExecutionSink {
    settings: SimulationSettings,
    position: Option<PaperPosition>,
    position_opened_at: Option<DateTime<Utc>>,
    active_stop_loss: Option<f64>,
    active_take_profit: Option<f64>,
    gross_realized_pnl: f64,
    realized_pnl: f64,
    unrealized_pnl: f64,
    commissions_paid: f64,
    trades: Vec<SimulatedTrade>,
}

impl SimulatedExecutionSink {
    pub fn new(settings: SimulationSettings) -> Self {
        Self {
            settings,
            position: None,
            position_opened_at: None,
            active_stop_loss: None,
            active_take_profit: None,
            gross_realized_pnl: 0.0,
            realized_pnl: 0.0,
            unrealized_pnl: 0.0,
            commissions_paid: 0.0,
            trades: Vec::new(),
        }
    }

    pub fn snapshot(&self) -> PaperExecutionState {
        PaperExecutionState {
            position: self.position.clone(),
            position_opened_at: self.position_opened_at,
            active_stop_loss: self.active_stop_loss,
            active_take_profit: self.active_take_profit,
            gross_realized_pnl: self.gross_realized_pnl,
            realized_pnl: self.realized_pnl,
            unrealized_pnl: self.unrealized_pnl,
            commissions_paid: self.commissions_paid,
            trades_executed: self.trades.len(),
            initial_balance: self.settings.initial_balance,
        }
    }

    pub fn trades(&self) -> &[SimulatedTrade] {
        &self.trades
    }

    pub fn mark_to_market(&mut self, bar: &Bar) -> Vec<String> {
        let mut notes = Vec::new();

        // Resolve attached risk exits before calculating mark-to-market so the replay account
        // behaves like a standing stop/target bracket rather than a signal-only toggle.
        if let Some((exit_price, reason)) = self.triggered_exit(bar) {
            if let Some(trade) = self.close_existing_position(exit_price, bar.timestamp, reason) {
                notes.push(format!(
                    "{reason} hit at {:.2}, filled at {:.2}",
                    exit_price, trade.exit_price
                ));
                self.trades.push(trade);
            }
        }

        self.unrealized_pnl = self
            .position
            .as_ref()
            .map(|position| {
                let spec = ContractSpec::for_root(position.contract.root);
                let direction = match position.side {
                    PositionSide::Long => 1.0,
                    PositionSide::Short => -1.0,
                };
                (bar.close - position.average_price)
                    * direction
                    * spec.multiplier
                    * position.quantity as f64
            })
            .unwrap_or(0.0);

        notes
    }

    fn build_order(&self, recommendation: &TradeRecommendation) -> OrderIntent {
        OrderIntent {
            id: Uuid::new_v4(),
            contract: recommendation.tradable_contract,
            side: match recommendation.signal.side {
                SignalSide::Long => OrderSide::Buy,
                SignalSide::Short => OrderSide::Sell,
            },
            quantity: self.settings.order_size.max(1),
            order_type: OrderType::Market,
            generated_at: Utc::now(),
            reference_price: recommendation.entry_reference,
            reason: recommendation.signal.rationale.clone(),
        }
    }

    fn close_existing_position(
        &mut self,
        exit_price: f64,
        exit_time: DateTime<Utc>,
        exit_reason: &str,
    ) -> Option<SimulatedTrade> {
        let position = self.position.take()?;
        let entry_time = self.position_opened_at.take()?;
        self.active_stop_loss = None;
        self.active_take_profit = None;
        let spec = ContractSpec::for_root(position.contract.root);
        let direction = match position.side {
            PositionSide::Long => 1.0,
            PositionSide::Short => -1.0,
        };
        let fill_price =
            apply_exit_slippage(exit_price, position.side, self.settings.slippage_points);
        let gross_realized = (fill_price - position.average_price)
            * direction
            * spec.multiplier
            * position.quantity as f64;
        let commissions = self.commission_cost(position.quantity);
        let realized = gross_realized - commissions;
        self.gross_realized_pnl += gross_realized;
        self.commissions_paid += commissions;
        self.realized_pnl += realized;

        Some(SimulatedTrade {
            entry_time,
            exit_time,
            contract: position.contract.to_string(),
            side: position.side,
            quantity: position.quantity,
            entry_price: position.average_price,
            exit_price: fill_price,
            gross_realized_pnl: gross_realized,
            commissions_paid: commissions,
            realized_pnl: realized,
            exit_reason: exit_reason.to_string(),
        })
    }

    fn open_position(&mut self, recommendation: &TradeRecommendation, opened_at: DateTime<Utc>) {
        let quantity = self.settings.order_size.max(1);
        let fill_price = apply_entry_slippage(
            recommendation.entry_reference,
            recommendation.signal.side,
            self.settings.slippage_points,
        );
        let commissions = self.commission_cost(quantity);
        self.position = Some(PaperPosition {
            contract: recommendation.tradable_contract,
            side: match recommendation.signal.side {
                SignalSide::Long => PositionSide::Long,
                SignalSide::Short => PositionSide::Short,
            },
            quantity,
            average_price: fill_price,
            realized_pnl: self.realized_pnl,
            unrealized_pnl: self.unrealized_pnl,
        });
        self.position_opened_at = Some(opened_at);
        self.commissions_paid += commissions;
        self.realized_pnl -= commissions;
        self.active_stop_loss = recommendation.stop_loss;
        self.active_take_profit = recommendation.take_profit;
    }

    fn commission_cost(&self, quantity: i32) -> f64 {
        self.settings.commission_per_contract.max(0.0) * quantity.max(1) as f64
    }

    fn triggered_exit(&self, bar: &Bar) -> Option<(f64, &'static str)> {
        let position = self.position.as_ref()?;

        match position.side {
            PositionSide::Long => {
                if let Some(stop_loss) = self.active_stop_loss {
                    if bar.low <= stop_loss {
                        return Some((stop_loss, "stop loss"));
                    }
                }
                if let Some(take_profit) = self.active_take_profit {
                    if bar.high >= take_profit {
                        return Some((take_profit, "take profit"));
                    }
                }
            }
            PositionSide::Short => {
                if let Some(stop_loss) = self.active_stop_loss {
                    if bar.high >= stop_loss {
                        return Some((stop_loss, "stop loss"));
                    }
                }
                if let Some(take_profit) = self.active_take_profit {
                    if bar.low <= take_profit {
                        return Some((take_profit, "take profit"));
                    }
                }
            }
        }

        None
    }
}

impl Default for SimulatedExecutionSink {
    fn default() -> Self {
        Self::new(SimulationSettings::default())
    }
}

impl ExecutionSink for SimulatedExecutionSink {
    fn execute(
        &mut self,
        recommendation: &TradeRecommendation,
        context: ExecutionContext<'_>,
    ) -> Result<ExecutionReport> {
        let trigger_bar = context.trigger_bar;
        let order = self.build_order(recommendation);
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

            if let Some(trade) = self.close_existing_position(
                trigger_bar.close,
                trigger_bar.timestamp,
                "reverse signal",
            ) {
                notes.push(format!("closed paper trade at {:.2}", trade.exit_price));
                self.trades.push(trade);
            }
        }

        self.open_position(recommendation, trigger_bar.timestamp);
        self.mark_to_market(trigger_bar);
        notes.push(format!(
            "opened {} at {:.2}",
            recommendation.tradable_contract,
            self.position
                .as_ref()
                .map(|position| position.average_price)
                .unwrap_or(recommendation.entry_reference)
        ));
        if self.settings.commission_per_contract > 0.0 {
            notes.push(format!(
                "entry commission {:.2}",
                self.commission_cost(self.settings.order_size.max(1))
            ));
        }

        Ok(ExecutionReport {
            order_intents: vec![order],
            notification_messages: Vec::new(),
            notifications: Vec::new(),
            notes,
        })
    }
}

fn apply_entry_slippage(entry_reference: f64, side: SignalSide, slippage_points: f64) -> f64 {
    match side {
        SignalSide::Long => entry_reference + slippage_points.max(0.0),
        SignalSide::Short => entry_reference - slippage_points.max(0.0),
    }
}

fn apply_exit_slippage(exit_reference: f64, side: PositionSide, slippage_points: f64) -> f64 {
    match side {
        PositionSide::Long => exit_reference - slippage_points.max(0.0),
        PositionSide::Short => exit_reference + slippage_points.max(0.0),
    }
}

#[cfg(test)]
mod tests {
    use super::SimulatedExecutionSink;
    use chrono::{TimeZone, Utc};
    use tradebot_domain::{
        Bar, ContractId, ContractMonth, ContractRoot, InstrumentId, RiskSnapshot, Signal,
        SignalSide, SimulationSettings, Timeframe, TradeRecommendation,
    };
    use tradebot_engine::{ExecutionContext, ExecutionSink};

    #[test]
    fn reverses_position_and_realizes_pnl() {
        let mut sink = SimulatedExecutionSink::new(SimulationSettings::default());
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

    #[test]
    fn stop_loss_closes_the_position_before_the_next_signal() {
        let mut sink = SimulatedExecutionSink::new(SimulationSettings {
            initial_balance: 10_000.0,
            order_size: 2,
            stop_loss_points: 8.0,
            take_profit_points: 12.0,
            slippage_points: 0.0,
            commission_per_contract: 0.0,
            ..SimulationSettings::default()
        });
        let entry_bar = Bar {
            instrument: InstrumentId::Continuous(ContractRoot::Mes),
            root: ContractRoot::Mes,
            timeframe: Timeframe::OneMinute,
            timestamp: Utc.with_ymd_and_hms(2026, 3, 9, 14, 0, 0).unwrap(),
            open: 5000.0,
            high: 5002.0,
            low: 4999.0,
            close: 5000.0,
            volume: 100,
        };
        let long = TradeRecommendation {
            signal: Signal {
                strategy_name: "fvg".into(),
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
            stop_loss: Some(4992.0),
            take_profit: Some(5012.0),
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

        let stop_bar = Bar {
            high: 5001.0,
            low: 4991.0,
            close: 4993.0,
            timestamp: Utc.with_ymd_and_hms(2026, 3, 9, 14, 1, 0).unwrap(),
            ..entry_bar
        };
        let notes = sink.mark_to_market(&stop_bar);

        assert_eq!(sink.snapshot().position, None);
        assert_eq!(sink.snapshot().trades_executed, 1);
        assert!(notes.iter().any(|note| note.contains("stop loss")));
        assert_eq!(sink.snapshot().realized_pnl, -80.0);
    }

    #[test]
    fn slippage_and_commissions_reduce_net_pnl() {
        let mut sink = SimulatedExecutionSink::new(SimulationSettings {
            initial_balance: 10_000.0,
            order_size: 1,
            stop_loss_points: 8.0,
            take_profit_points: 12.0,
            slippage_points: 1.0,
            commission_per_contract: 1.5,
            ..SimulationSettings::default()
        });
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
                strategy_name: "fvg".into(),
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
            close: 5004.0,
            timestamp: Utc.with_ymd_and_hms(2026, 3, 9, 14, 1, 0).unwrap(),
            ..entry_bar
        };
        let short = TradeRecommendation {
            signal: Signal {
                side: SignalSide::Short,
                generated_at: exit_bar.timestamp,
                ..long.signal.clone()
            },
            entry_reference: 5004.0,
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

        let snapshot = sink.snapshot();
        assert_eq!(snapshot.gross_realized_pnl, 10.0);
        assert_eq!(snapshot.commissions_paid, 4.5);
        assert_eq!(snapshot.realized_pnl, 5.5);
    }
}
