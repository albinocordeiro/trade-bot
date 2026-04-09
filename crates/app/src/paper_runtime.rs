use anyhow::{Result, bail};
use chrono::{DateTime, Utc};
use std::collections::{BTreeMap, VecDeque};
use std::{thread, time::Duration};
use tradebot_domain::{
    Bar, ContractId, ContractRoot, DeliveryChannel, OrderSide, PaperPosition, PositionSide,
    PropRuleSettings, RiskSnapshot, SimulationSettings, Timeframe,
};
use tradebot_engine::{
    LiveDataRequest, LiveDataSource, QuarterlyRollPolicy, SignalDecision, SignalPipeline,
    StaticPropRuleGuard,
};
use tradebot_execution::{PaperExecutionState, SimulatedExecutionSink, TradingAccountSnapshot};
use tradebot_strategy_sdk::{Strategy, StrategyContext, StrategyManifest, StrategyRegistry};

const SIGNAL_CONTEXT_BARS: usize = 24;
const DEFAULT_POLL_BAR_LIMIT: usize = 64;
const RECONCILIATION_ATTEMPTS: usize = 5;
const RECONCILIATION_WAIT_MS: u64 = 1_000;

#[derive(Clone, Debug, PartialEq)]
pub struct BrokerOrderReceipt {
    pub contract: ContractId,
    pub side: OrderSide,
    pub quantity: i32,
    pub provider_order_id: Option<String>,
    pub status: Option<String>,
    pub note: String,
}

pub trait LivePaperBroker: LiveDataSource {
    fn sync_account_snapshot(&mut self) -> Result<TradingAccountSnapshot>;
    fn submit_market_order(
        &mut self,
        contract: ContractId,
        side: OrderSide,
        quantity: i32,
    ) -> Result<BrokerOrderReceipt>;
}

#[derive(Clone, Debug, PartialEq)]
pub struct BootstrapSummary {
    pub warmed_bars: usize,
    pub last_processed_closed_bar: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PollSummary {
    pub processed_bars: usize,
    pub routed_orders: usize,
    pub notes: Vec<String>,
}

pub struct LivePaperRuntime {
    strategy: Box<dyn Strategy>,
    guard: StaticPropRuleGuard,
    pipeline: SignalPipeline,
    roll_policy: QuarterlyRollPolicy,
    paper_sink: SimulatedExecutionSink,
    recent_bars: VecDeque<Bar>,
    request: LiveDataRequest,
    simulation_settings: SimulationSettings,
    risk_rules: PropRuleSettings,
    channels: Vec<DeliveryChannel>,
    manual_ack_required: bool,
    last_processed_closed_bar: Option<DateTime<Utc>>,
}

impl LivePaperRuntime {
    #[allow(clippy::too_many_arguments)]
    pub fn from_manifest(
        manifest: &StrategyManifest,
        root: ContractRoot,
        timeframe: Timeframe,
        poll_bar_limit: usize,
        roll_days_before_expiry: u64,
        simulation_settings: SimulationSettings,
        risk_rules: PropRuleSettings,
        channels: Vec<DeliveryChannel>,
        manual_ack_required: bool,
    ) -> Result<Self> {
        let request = LiveDataRequest {
            root,
            timeframe,
            limit: poll_bar_limit.max(DEFAULT_POLL_BAR_LIMIT).max(2),
        };
        let strategy = StrategyRegistry::default().create(manifest)?;

        Ok(Self {
            strategy,
            guard: StaticPropRuleGuard::new(risk_rules),
            pipeline: SignalPipeline::new(QuarterlyRollPolicy::new(roll_days_before_expiry)),
            roll_policy: QuarterlyRollPolicy::new(roll_days_before_expiry),
            paper_sink: SimulatedExecutionSink::new(simulation_settings),
            recent_bars: VecDeque::with_capacity(SIGNAL_CONTEXT_BARS),
            request,
            simulation_settings,
            risk_rules,
            channels,
            manual_ack_required,
            last_processed_closed_bar: None,
        })
    }

    pub fn bootstrap<B>(&mut self, broker: &mut B) -> Result<BootstrapSummary>
    where
        B: LivePaperBroker + ?Sized,
    {
        let bars = normalize_bars(broker.latest_bars(&self.request)?);
        if bars.len() < 2 {
            bail!(
                "need at least two recent {} bars to bootstrap a live paper session",
                self.request.timeframe.label()
            );
        }

        let warm_bars = &bars[..bars.len() - 1];
        for bar in warm_bars.iter().cloned() {
            self.warm_strategy(bar);
        }
        self.last_processed_closed_bar = warm_bars.last().map(|bar| bar.timestamp);

        Ok(BootstrapSummary {
            warmed_bars: warm_bars.len(),
            last_processed_closed_bar: self.last_processed_closed_bar,
        })
    }

    pub fn poll_once<B>(&mut self, broker: &mut B) -> Result<PollSummary>
    where
        B: LivePaperBroker + ?Sized,
    {
        let mut notes = Vec::new();
        self.reconcile_broker_position(broker, "pre-poll", &mut notes)?;

        let bars = normalize_bars(broker.latest_bars(&self.request)?);
        if bars.len() < 2 {
            return Ok(PollSummary {
                processed_bars: 0,
                routed_orders: 0,
                notes: {
                    notes.push(format!(
                        "provider returned fewer than two {} bars; waiting for a closed bar",
                        self.request.timeframe.label()
                    ));
                    notes
                },
            });
        }

        let latest_timestamp = bars.last().map(|bar| bar.timestamp).expect("checked above");
        let mut new_closed_bars = bars
            .into_iter()
            .filter(|bar| {
                self.last_processed_closed_bar.is_none_or(|last| bar.timestamp > last)
                    && bar.timestamp < latest_timestamp
            })
            .collect::<Vec<_>>();
        new_closed_bars.sort_by_key(|bar| bar.timestamp);

        let mut routed_orders = 0;
        for bar in new_closed_bars.iter().cloned() {
            routed_orders += self.process_closed_bar(broker, bar, &mut notes)?;
        }
        if let Some(last_bar) = new_closed_bars.last() {
            self.last_processed_closed_bar = Some(last_bar.timestamp);
        }

        Ok(PollSummary { processed_bars: new_closed_bars.len(), routed_orders, notes })
    }

    fn warm_strategy(&mut self, bar: Bar) {
        let contract_chain = self.roll_policy.contract_chain_for(bar.root, bar.timestamp);
        let context = StrategyContext {
            front_month: contract_chain.front_month,
            current_position: 0,
            risk_snapshot: RiskSnapshot::flat(
                self.risk_rules.max_contracts,
                self.risk_rules.daily_loss_limit,
            ),
        };
        let _ = self.strategy.on_bar(&context, &bar);
        self.push_recent_bar(bar);
    }

    fn push_recent_bar(&mut self, bar: Bar) {
        self.recent_bars.push_back(bar);
        if self.recent_bars.len() > SIGNAL_CONTEXT_BARS {
            self.recent_bars.pop_front();
        }
    }

    fn process_closed_bar<B>(
        &mut self,
        broker: &mut B,
        bar: Bar,
        notes: &mut Vec<String>,
    ) -> Result<usize>
    where
        B: LivePaperBroker + ?Sized,
    {
        self.push_recent_bar(bar.clone());

        // Keep the local paper-execution state in sync with the incoming closed bar first so
        // stop/target exits are mirrored before any fresh entry signal on the same bar.
        let position_before_mtm = self.paper_sink.snapshot().position;
        let exit_notes = self.paper_sink.mark_to_market(&bar);
        let state_after_mtm = self.paper_sink.snapshot();
        let mut routed_orders = self.route_position_transition(
            broker,
            position_before_mtm.as_ref(),
            state_after_mtm.position.as_ref(),
            "risk transition",
            notes,
        )?;
        self.reconcile_broker_position(broker, "risk transition", notes)?;
        if !exit_notes.is_empty() {
            notes.push(format!(
                "{} risk notes: {}",
                bar.timestamp.to_rfc3339(),
                exit_notes.join(" | ")
            ));
        }

        // Evaluate the production signal pipeline on the same bar so live polling reuses the
        // exact decision logic already exercised by replay and backtest.
        let current_position =
            state_after_mtm.position.as_ref().map(position_quantity).unwrap_or_default();
        let context_bars = self.recent_bars.iter().cloned().collect::<Vec<_>>();
        let decision = self.pipeline.process_bar(
            &mut self.strategy,
            &self.guard,
            &mut self.paper_sink,
            tradebot_engine::SignalPipelineInput {
                bar: &bar,
                context_bars: &context_bars,
                current_position,
                risk_snapshot: build_risk_snapshot(&state_after_mtm, &self.risk_rules),
                simulation_settings: &self.simulation_settings,
                channels: self.channels.clone(),
                manual_ack_required: self.manual_ack_required,
            },
        )?;
        let state_after_signal = self.paper_sink.snapshot();
        routed_orders += self.route_position_transition(
            broker,
            state_after_mtm.position.as_ref(),
            state_after_signal.position.as_ref(),
            "signal transition",
            notes,
        )?;
        self.reconcile_broker_position(broker, "signal transition", notes)?;
        if let Some(decision) = decision.as_ref() {
            notes.push(format_signal_decision(decision));
        }

        Ok(routed_orders)
    }

    fn route_position_transition<B>(
        &self,
        broker: &mut B,
        before: Option<&PaperPosition>,
        after: Option<&PaperPosition>,
        reason: &str,
        notes: &mut Vec<String>,
    ) -> Result<usize>
    where
        B: LivePaperBroker + ?Sized,
    {
        let actions = broker_actions_for_transition(before, after);
        let mut routed_orders = 0;
        for action in actions {
            let receipt =
                broker.submit_market_order(action.contract, action.side, action.quantity)?;
            notes.push(format!(
                "{}: {} {} x{} status={} order_id={}",
                reason,
                display_order_side(receipt.side),
                receipt.contract,
                receipt.quantity,
                receipt.status.as_deref().unwrap_or("unknown"),
                receipt.provider_order_id.as_deref().unwrap_or("n/a"),
            ));
            if !receipt.note.is_empty() {
                notes.push(format!("{} broker note: {}", reason, receipt.note));
            }
            routed_orders += 1;
        }

        Ok(routed_orders)
    }

    fn reconcile_broker_position<B>(
        &self,
        broker: &mut B,
        reason: &str,
        notes: &mut Vec<String>,
    ) -> Result<()>
    where
        B: LivePaperBroker + ?Sized,
    {
        let expected = self.paper_sink.snapshot().position;
        let expected_label = describe_position(expected.as_ref());
        let mut last_seen = None;

        // Poll the broker a few times because paper fills may settle one request later than the
        // local state transition, especially when a close and open happen on the same cycle.
        for attempt in 1..=RECONCILIATION_ATTEMPTS {
            let snapshot = broker.sync_account_snapshot()?;
            let actual = broker_position_for_root(self.request.root, &snapshot)?;
            if positions_match(expected.as_ref(), actual.as_ref()) {
                if attempt > 1 {
                    notes.push(format!(
                        "{} reconciled to {} after {} broker snapshots",
                        reason, expected_label, attempt
                    ));
                }
                return Ok(());
            }

            last_seen = Some(describe_position(actual.as_ref()));
            if attempt < RECONCILIATION_ATTEMPTS {
                thread::sleep(Duration::from_millis(RECONCILIATION_WAIT_MS));
            }
        }

        bail!(
            "{} broker position mismatch for {}: expected {}, got {}",
            reason,
            self.request.root,
            expected_label,
            last_seen.unwrap_or_else(|| "unknown".to_string())
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct BrokerMarketOrder {
    contract: ContractId,
    side: OrderSide,
    quantity: i32,
}

fn broker_actions_for_transition(
    before: Option<&PaperPosition>,
    after: Option<&PaperPosition>,
) -> Vec<BrokerMarketOrder> {
    match (before, after) {
        (None, None) => Vec::new(),
        (Some(before), None) => {
            vec![BrokerMarketOrder {
                contract: before.contract,
                side: closing_order_side(before.side),
                quantity: before.quantity.max(1),
            }]
        }
        (None, Some(after)) => {
            vec![BrokerMarketOrder {
                contract: after.contract,
                side: opening_order_side(after.side),
                quantity: after.quantity.max(1),
            }]
        }
        (Some(before), Some(after)) if before.contract == after.contract => {
            let delta = signed_position(after) - signed_position(before);
            if delta == 0 {
                Vec::new()
            } else {
                vec![BrokerMarketOrder {
                    contract: after.contract,
                    side: if delta.is_positive() { OrderSide::Buy } else { OrderSide::Sell },
                    quantity: delta.unsigned_abs() as i32,
                }]
            }
        }
        (Some(before), Some(after)) => vec![
            BrokerMarketOrder {
                contract: before.contract,
                side: closing_order_side(before.side),
                quantity: before.quantity.max(1),
            },
            BrokerMarketOrder {
                contract: after.contract,
                side: opening_order_side(after.side),
                quantity: after.quantity.max(1),
            },
        ],
    }
}

fn normalize_bars(bars: Vec<Bar>) -> Vec<Bar> {
    let mut deduped = BTreeMap::new();
    for bar in bars {
        deduped.insert(bar.timestamp, bar);
    }
    deduped.into_values().collect()
}

fn broker_position_for_root(
    root: ContractRoot,
    snapshot: &TradingAccountSnapshot,
) -> Result<Option<PaperPosition>> {
    let matching_positions = snapshot
        .positions
        .iter()
        .filter(|position| position.contract.root == root && position.quantity > 0)
        .cloned()
        .collect::<Vec<_>>();
    if matching_positions.len() > 1 {
        bail!(
            "broker reconciliation for {} expected at most one open position, found {}",
            root,
            matching_positions
                .iter()
                .map(|position| format!(
                    "{} {:?} x{}",
                    position.contract, position.side, position.quantity
                ))
                .collect::<Vec<_>>()
                .join(", ")
        );
    }

    Ok(matching_positions.into_iter().next())
}

fn closing_order_side(side: PositionSide) -> OrderSide {
    match side {
        PositionSide::Long => OrderSide::Sell,
        PositionSide::Short => OrderSide::Buy,
    }
}

fn opening_order_side(side: PositionSide) -> OrderSide {
    match side {
        PositionSide::Long => OrderSide::Buy,
        PositionSide::Short => OrderSide::Sell,
    }
}

fn signed_position(position: &PaperPosition) -> i32 {
    match position.side {
        PositionSide::Long => position.quantity,
        PositionSide::Short => -position.quantity,
    }
}

fn position_quantity(position: &PaperPosition) -> i32 {
    signed_position(position)
}

fn positions_match(expected: Option<&PaperPosition>, actual: Option<&PaperPosition>) -> bool {
    match (expected, actual) {
        (None, None) => true,
        (Some(expected), Some(actual)) => {
            expected.contract == actual.contract
                && expected.side == actual.side
                && expected.quantity == actual.quantity
        }
        _ => false,
    }
}

fn describe_position(position: Option<&PaperPosition>) -> String {
    match position {
        Some(position) => {
            format!("{} {:?} x{}", position.contract, position.side, position.quantity)
        }
        None => "flat".to_string(),
    }
}

fn build_risk_snapshot(state: &PaperExecutionState, settings: &PropRuleSettings) -> RiskSnapshot {
    let total_pnl = state.realized_pnl + state.unrealized_pnl;
    let remaining_loss_buffer = settings.daily_loss_limit + total_pnl;
    let open_contracts = state.position.as_ref().map(|position| position.quantity).unwrap_or(0);

    RiskSnapshot {
        daily_realized_pnl: state.realized_pnl,
        daily_unrealized_pnl: state.unrealized_pnl,
        open_contracts,
        max_contracts: settings.max_contracts,
        remaining_loss_buffer,
        trading_enabled: remaining_loss_buffer > 0.0,
    }
}

fn format_signal_decision(decision: &SignalDecision) -> String {
    format!(
        "{} signal {} allowed={} notes={}",
        decision.recommendation.signal.generated_at.to_rfc3339(),
        match decision.recommendation.signal.side {
            tradebot_domain::SignalSide::Long => "LONG",
            tradebot_domain::SignalSide::Short => "SHORT",
        },
        decision.guard_decision.allowed,
        if decision.execution_report.notes.is_empty() {
            "none".to_string()
        } else {
            decision.execution_report.notes.join(" | ")
        }
    )
}

fn display_order_side(side: OrderSide) -> &'static str {
    match side {
        OrderSide::Buy => "BUY",
        OrderSide::Sell => "SELL",
    }
}

#[cfg(test)]
mod tests {
    use super::{BootstrapSummary, BrokerOrderReceipt, LivePaperBroker, LivePaperRuntime};
    use anyhow::Result;
    use chrono::{TimeZone, Utc};
    use std::{cell::RefCell, collections::VecDeque};
    use tradebot_domain::{
        Bar, ContractId, ContractMonth, ContractRoot, DeliveryChannel, InstrumentId, OrderSide,
        PaperPosition, PositionSide, PropRuleSettings, Signal, SignalSide, StrategyDecision,
        Timeframe, TradingEnvironment, TradingProvider,
    };
    use tradebot_engine::LiveDataSource;
    use tradebot_execution::TradingAccountSnapshot;
    use tradebot_strategy_sdk::{Strategy, StrategyManifest};

    struct RecordingBroker {
        polls: RefCell<VecDeque<Vec<Bar>>>,
        snapshots: RefCell<VecDeque<TradingAccountSnapshot>>,
        routed_orders: Vec<(ContractId, OrderSide, i32)>,
    }

    impl RecordingBroker {
        fn with_script(polls: Vec<Vec<Bar>>, snapshots: Vec<TradingAccountSnapshot>) -> Self {
            Self {
                polls: RefCell::new(polls.into()),
                snapshots: RefCell::new(snapshots.into()),
                routed_orders: Vec::new(),
            }
        }
    }

    impl LiveDataSource for RecordingBroker {
        fn latest_bars(&self, _request: &tradebot_engine::LiveDataRequest) -> Result<Vec<Bar>> {
            Ok(self.polls.borrow_mut().pop_front().unwrap_or_default())
        }
    }

    impl LivePaperBroker for RecordingBroker {
        fn sync_account_snapshot(&mut self) -> Result<TradingAccountSnapshot> {
            Ok(self.snapshots.borrow_mut().pop_front().unwrap_or_else(flat_snapshot))
        }

        fn submit_market_order(
            &mut self,
            contract: ContractId,
            side: OrderSide,
            quantity: i32,
        ) -> Result<BrokerOrderReceipt> {
            self.routed_orders.push((contract, side, quantity));
            Ok(BrokerOrderReceipt {
                contract,
                side,
                quantity,
                provider_order_id: Some(format!("order-{}", self.routed_orders.len())),
                status: Some("Submitted".to_string()),
                note: String::new(),
            })
        }
    }

    fn bar(minute: u32, close: f64, low: f64) -> Bar {
        Bar {
            instrument: InstrumentId::Continuous(ContractRoot::Mes),
            root: ContractRoot::Mes,
            timeframe: Timeframe::OneMinute,
            timestamp: Utc.with_ymd_and_hms(2026, 4, 3, 13, minute, 0).unwrap(),
            open: close,
            high: close + 0.5,
            low,
            close,
            volume: 10,
        }
    }

    fn flat_snapshot() -> TradingAccountSnapshot {
        TradingAccountSnapshot {
            provider: TradingProvider::Ibkr,
            environment: TradingEnvironment::Paper,
            captured_at: Utc::now(),
            account_id: Some("DU123".to_string()),
            connected: true,
            cash_balance: Some(10_000.0),
            net_liquidation_value: Some(10_000.0),
            realized_pnl: Some(0.0),
            unrealized_pnl: Some(0.0),
            positions: Vec::new(),
        }
    }

    fn snapshot_with_position(position: PaperPosition) -> TradingAccountSnapshot {
        let mut snapshot = flat_snapshot();
        snapshot.positions.push(position);
        snapshot
    }

    #[test]
    fn bootstrap_warms_history_without_routing_orders() {
        let mut broker = RecordingBroker::with_script(
            vec![vec![bar(0, 100.0, 99.5), bar(1, 101.0, 100.5)]],
            Vec::new(),
        );
        let manifest = StrategyManifest::moving_average_crossover(
            tradebot_strategy_sdk::MovingAverageCrossoverConfig::default(),
        )
        .unwrap();
        let mut runtime = LivePaperRuntime::from_manifest(
            &manifest,
            ContractRoot::Mes,
            Timeframe::OneMinute,
            8,
            8,
            tradebot_domain::SimulationSettings::default(),
            PropRuleSettings {
                max_contracts: 1,
                daily_loss_limit: 500.0,
                flatten_deadline_utc: chrono::NaiveTime::from_hms_opt(20, 0, 0).unwrap(),
                manual_ack_required: false,
                enforce_account_guards: false,
                enforce_flatten_deadline: false,
                require_delivery_channel: false,
            },
            vec![DeliveryChannel::Telegram],
            false,
        )
        .unwrap();

        let summary = runtime.bootstrap(&mut broker).unwrap();

        assert_eq!(
            summary,
            BootstrapSummary {
                warmed_bars: 1,
                last_processed_closed_bar: Some(bar(0, 100.0, 99.5).timestamp),
            }
        );
        assert!(broker.routed_orders.is_empty());
    }

    struct OneShotLongStrategy {
        fired: bool,
    }

    impl Strategy for OneShotLongStrategy {
        fn name(&self) -> &'static str {
            "one_shot_long"
        }

        fn on_bar(
            &mut self,
            _context: &tradebot_strategy_sdk::StrategyContext,
            bar: &Bar,
        ) -> Option<StrategyDecision> {
            if !self.fired && bar.close >= 101.0 {
                self.fired = true;
                let mut decision = StrategyDecision::from_signal(Signal {
                    strategy_name: self.name().to_string(),
                    root: bar.root,
                    timeframe: bar.timeframe,
                    side: SignalSide::Long,
                    confidence: 1.0,
                    rationale: "test".to_string(),
                    generated_at: bar.timestamp,
                });
                decision.stop_loss = Some(bar.close - 1.0);
                Some(decision)
            } else {
                None
            }
        }
    }

    #[test]
    fn poll_once_routes_entry_and_following_stop_exit() {
        let contract =
            ContractId { root: ContractRoot::Mes, month: ContractMonth { year: 2026, month: 6 } };
        let mut broker = RecordingBroker::with_script(
            vec![
                vec![bar(0, 100.0, 99.5), bar(1, 101.0, 100.5)],
                vec![bar(0, 100.0, 99.5), bar(1, 101.0, 100.5), bar(2, 102.0, 101.5)],
                vec![bar(1, 101.0, 100.5), bar(2, 102.0, 99.0), bar(3, 103.0, 102.5)],
            ],
            vec![
                flat_snapshot(),
                flat_snapshot(),
                snapshot_with_position(PaperPosition {
                    contract,
                    side: PositionSide::Long,
                    quantity: 1,
                    average_price: 102.0,
                    realized_pnl: 0.0,
                    unrealized_pnl: 0.0,
                }),
                snapshot_with_position(PaperPosition {
                    contract,
                    side: PositionSide::Long,
                    quantity: 1,
                    average_price: 102.0,
                    realized_pnl: 0.0,
                    unrealized_pnl: 0.0,
                }),
                flat_snapshot(),
                flat_snapshot(),
            ],
        );
        let mut runtime = LivePaperRuntime {
            strategy: Box::new(OneShotLongStrategy { fired: false }),
            guard: tradebot_engine::StaticPropRuleGuard::new(PropRuleSettings {
                max_contracts: 1,
                daily_loss_limit: 500.0,
                flatten_deadline_utc: chrono::NaiveTime::from_hms_opt(20, 0, 0).unwrap(),
                manual_ack_required: false,
                enforce_account_guards: false,
                enforce_flatten_deadline: false,
                require_delivery_channel: false,
            }),
            pipeline: tradebot_engine::SignalPipeline::new(
                tradebot_engine::QuarterlyRollPolicy::new(8),
            ),
            roll_policy: tradebot_engine::QuarterlyRollPolicy::new(8),
            paper_sink: tradebot_execution::SimulatedExecutionSink::new(
                tradebot_domain::SimulationSettings::default(),
            ),
            recent_bars: VecDeque::with_capacity(24),
            request: tradebot_engine::LiveDataRequest {
                root: ContractRoot::Mes,
                timeframe: Timeframe::OneMinute,
                limit: 8,
            },
            simulation_settings: tradebot_domain::SimulationSettings::default(),
            risk_rules: PropRuleSettings {
                max_contracts: 1,
                daily_loss_limit: 500.0,
                flatten_deadline_utc: chrono::NaiveTime::from_hms_opt(20, 0, 0).unwrap(),
                manual_ack_required: false,
                enforce_account_guards: false,
                enforce_flatten_deadline: false,
                require_delivery_channel: false,
            },
            channels: Vec::new(),
            manual_ack_required: false,
            last_processed_closed_bar: None,
        };

        runtime.bootstrap(&mut broker).unwrap();
        let first_poll = runtime.poll_once(&mut broker).unwrap();
        let second_poll = runtime.poll_once(&mut broker).unwrap();

        assert_eq!(first_poll.processed_bars, 1);
        assert_eq!(second_poll.processed_bars, 1);
        assert_eq!(broker.routed_orders.len(), 2);
        assert_eq!(broker.routed_orders[0].1, OrderSide::Buy);
        assert_eq!(broker.routed_orders[1].1, OrderSide::Sell);
    }

    #[test]
    fn poll_once_fails_when_broker_position_does_not_match_local_state() {
        let mut broker = RecordingBroker::with_script(
            vec![
                vec![bar(0, 100.0, 99.5), bar(1, 101.0, 100.5)],
                vec![bar(0, 100.0, 99.5), bar(1, 101.0, 100.5), bar(2, 102.0, 101.5)],
            ],
            vec![
                snapshot_with_position(PaperPosition {
                    contract: ContractId {
                        root: ContractRoot::Mes,
                        month: ContractMonth { year: 2026, month: 6 },
                    },
                    side: PositionSide::Long,
                    quantity: 1,
                    average_price: 101.0,
                    realized_pnl: 0.0,
                    unrealized_pnl: 0.0,
                });
                super::RECONCILIATION_ATTEMPTS
            ],
        );
        let manifest = StrategyManifest::moving_average_crossover(
            tradebot_strategy_sdk::MovingAverageCrossoverConfig::default(),
        )
        .unwrap();
        let mut runtime = LivePaperRuntime::from_manifest(
            &manifest,
            ContractRoot::Mes,
            Timeframe::OneMinute,
            8,
            8,
            tradebot_domain::SimulationSettings::default(),
            PropRuleSettings {
                max_contracts: 1,
                daily_loss_limit: 500.0,
                flatten_deadline_utc: chrono::NaiveTime::from_hms_opt(20, 0, 0).unwrap(),
                manual_ack_required: false,
                enforce_account_guards: false,
                enforce_flatten_deadline: false,
                require_delivery_channel: false,
            },
            vec![DeliveryChannel::Telegram],
            false,
        )
        .unwrap();
        runtime.bootstrap(&mut broker).unwrap();

        let error = runtime.poll_once(&mut broker).expect_err("mismatch should fail");

        assert!(error.to_string().contains("broker position mismatch"));
    }

    #[test]
    fn broker_receipt_preserves_shape() {
        let receipt = BrokerOrderReceipt {
            contract: ContractId {
                root: ContractRoot::Mes,
                month: ContractMonth { year: 2026, month: 6 },
            },
            side: OrderSide::Buy,
            quantity: 1,
            provider_order_id: Some("abc".to_string()),
            status: Some("Submitted".to_string()),
            note: "ok".to_string(),
        };

        assert_eq!(receipt.contract.to_string(), "MESM26");
        assert_eq!(receipt.side, OrderSide::Buy);
    }
}
