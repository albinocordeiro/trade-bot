# Scalping Strategy Design

This design adds a practical bar-based scalping strategy to the current repo without pretending
that strategy logic and trade management are fully independent.

This document now assumes the generic trade-management refactor described in
[STRATEGY_OWNED_TRADE_MANAGEMENT_DESIGN.md](/Users/albinocordeiro/Code/trade_bot/STRATEGY_OWNED_TRADE_MANAGEMENT_DESIGN.md)
lands first.

Primary goal:

- make entry logic and per-trade management tunable together for a scalping strategy

This design explicitly separates two different kinds of risk:

- strategy-owned trade management
- engine-owned account guardrails

That split matters because a scalping strategy should co-optimize its own stop, target, hold, and
cooldown behavior, but it should not be allowed to tune away the account survival rules.

## Core Judgment

The generic trade-management boundary should be widened for all strategies first, and the scalping
strategy should be the first strategy to use that widened boundary heavily.

## Non-Goal

This is not a tick-level or order-book scalper.

The repo currently works with `1m` and `5m` OHLCV data, so the first version should be a
bar-based intraday scalping strategy that trades short holding periods and small targets inside
the existing market-data model.

## Scalping Strategy Shape

The first implementation should be a `1m` morning-session micro-breakout or pullback strategy with
optional `5m` context.

Candidate inputs:

- opening range state
- short-term momentum
- recent range compression
- relative volume
- local swing high or low proximity
- session time filter

Candidate entry patterns:

- opening-range breakout reclaim
- micro pullback continuation in the direction of immediate momentum
- failed breakdown or breakout fade only if the repo later adds explicit mean-reversion support

The first pass should avoid trying to support multiple unrelated scalping styles in one strategy.

## Risk Boundary

### Strategy-Owned Trade Management

These parameters belong in the strategy manifest and should be optimized with the entry logic:

- stop model
- stop distance or multiplier
- target model
- target distance or multiplier
- break-even trigger
- trailing activation and trail step
- max hold bars
- cooldown bars after exit
- no-reentry window after stop-out
- max entries per session or per setup
- session entry window
- optional one-open-trade-at-a-time rule for that strategy

Why these belong with the strategy:

- they define the trade thesis
- they materially change expectancy
- they interact directly with the entry edge
- scalping performance is hypersensitive to exit behavior

### Engine-Owned Universal Guardrails

These should remain outside the strategy and should stay fixed across optimization candidates:

- max contracts
- daily loss limit
- flatten deadline
- delivery or manual-ack requirements
- slippage
- commissions
- contract-roll mapping

Why these stay engine-level:

- they protect the account, not the setup
- they should apply consistently across strategies
- allowing the optimizer to tune them would corrupt cross-strategy comparisons

## Output Model Assumption

This plan assumes the shared `StrategyDecision` boundary from
[STRATEGY_OWNED_TRADE_MANAGEMENT_DESIGN.md](/Users/albinocordeiro/Code/trade_bot/STRATEGY_OWNED_TRADE_MANAGEMENT_DESIGN.md).

Scalping should not invent its own output type.

Instead, it should be the first strategy to make real use of:

- explicit stop loss
- explicit take profit
- later, `max_hold_bars`
- later, cooldown and re-entry behavior

## Proposed Config

Create a dedicated scalping config in `crates/strategy_sdk`.

Suggested initial shape:

```rust
pub enum ScalpingEntryModel {
    OpeningRangeBreakoutReclaim,
    MomentumPullbackContinuation,
}

pub enum ExitDistanceModel {
    FixedPoints(f64),
    RecentRangeFraction(f64),
}

pub struct ScalpingConfig {
    pub entry_model: ScalpingEntryModel,
    pub opening_range_minutes: usize,
    pub momentum_lookback_bars: usize,
    pub compression_lookback_bars: usize,
    pub min_relative_volume: f64,
    pub session_start_et: NaiveTime,
    pub session_end_et: NaiveTime,
    pub stop_model: ExitDistanceModel,
    pub target_model: ExitDistanceModel,
    pub max_hold_bars: usize,
    pub cooldown_bars: usize,
    pub allow_reentry_after_stop: bool,
}
```

This is intentionally compact.

The first version should not add:

- multiple simultaneous stop models
- partial exits
- pyramiding
- portfolio-aware sizing
- adaptive learning

## File-Level Change Plan

### 1. Domain Types

Files:

- [crates/domain/src/signals.rs](/Users/albinocordeiro/Code/trade_bot/crates/domain/src/signals.rs)
- [crates/domain/src/lib.rs](/Users/albinocordeiro/Code/trade_bot/crates/domain/src/lib.rs)

Add:

- no scalping-specific domain type in the first pass
- depend on the shared `StrategyDecision` design

Why here:

- the engine and execution layers both need to understand the strategy output

### 2. Strategy SDK

Files:

- [crates/strategy_sdk/src/strategy.rs](/Users/albinocordeiro/Code/trade_bot/crates/strategy_sdk/src/strategy.rs)
- [crates/strategy_sdk/src/lib.rs](/Users/albinocordeiro/Code/trade_bot/crates/strategy_sdk/src/lib.rs)
- `crates/strategy_sdk/src/scalping.rs`
- [crates/strategy_sdk/src/manifest.rs](/Users/albinocordeiro/Code/trade_bot/crates/strategy_sdk/src/manifest.rs)
- [crates/strategy_sdk/src/registry.rs](/Users/albinocordeiro/Code/trade_bot/crates/strategy_sdk/src/registry.rs)

Change:

- add `ScalpingConfig`
- add `ScalpingStrategy`
- add a `scalping` manifest kind
- register the factory

Implementation notes:

- keep internal state explicit
- own a rolling `1m` buffer
- optionally aggregate a `5m` view internally
- encode rationale clearly for replay inspection

### 3. Engine

Files:

- [crates/engine/src/signal_pipeline.rs](/Users/albinocordeiro/Code/trade_bot/crates/engine/src/signal_pipeline.rs)

Change:

- none beyond the generic trade-management refactor
- scalping should consume that new boundary, not redefine it

### 4. Execution

Files:

- [crates/execution/src/paper_sink.rs](/Users/albinocordeiro/Code/trade_bot/crates/execution/src/paper_sink.rs)

Change:

- minimal in the first phase

Reason:

- the sink already consumes explicit `TradeRecommendation.stop_loss` and `take_profit`
- hold-time exit logic can be added later if `max_hold_bars` is introduced into replay state

### 5. Backtest And Replay

Files:

- [crates/backtest/src/service.rs](/Users/albinocordeiro/Code/trade_bot/crates/backtest/src/service.rs)
- [crates/backtest/src/replay.rs](/Users/albinocordeiro/Code/trade_bot/crates/backtest/src/replay.rs)

Change:

- mostly inherited from the engine refactor
- later, add replay event visibility for time-stop or break-even exits

### 6. App Config And Wiring

Files:

- [crates/app/src/config.rs](/Users/albinocordeiro/Code/trade_bot/crates/app/src/config.rs)
- [crates/app/src/commands.rs](/Users/albinocordeiro/Code/trade_bot/crates/app/src/commands.rs)
- [tradebot.toml.example](/Users/albinocordeiro/Code/trade_bot/tradebot.toml.example)

Change:

- support a `scalping` manifest
- allow CLI flows to instantiate it through the existing registry
- persist the entire manifest exactly as chosen

### 7. Optimization

Files:

- [crates/app/src/commands.rs](/Users/albinocordeiro/Code/trade_bot/crates/app/src/commands.rs)
- [crates/tui/src/strategy_optimization.rs](/Users/albinocordeiro/Code/trade_bot/crates/tui/src/strategy_optimization.rs)

Change:

- move from FVG-only candidate generation to manifest-backed candidate generation
- optimize scalping entry and trade-management params together
- keep engine guardrails fixed across candidates

Important scoring rule:

- rank on net results after commissions and slippage

That is mandatory for scalping because friction dominates small-gain systems.

## Optimization Model

The optimization candidate should be the whole strategy manifest, not only the entry subset.

For scalping:

- vary signal parameters and trade-management parameters together
- hold account guardrails constant
- hold slippage and commission assumptions constant
- score out-of-sample net behavior, not gross signal count

The current optimizer should not be generalized blindly.

The better boundary is:

- strategy-specific manifest sampler in `strategy_sdk`
- engine-level evaluator in app and backtest

Suggested future trait:

```rust
pub trait StrategySearchSpace {
    type Candidate;

    fn initial_candidate(&self) -> Self::Candidate;
    fn sample_candidates(&self, sample_count: usize, seed: u64) -> Vec<Self::Candidate>;
    fn to_manifest(&self, candidate: &Self::Candidate) -> StrategyManifest;
}
```

This should be added later, after the first scalping strategy exists.

## Phase Plan

### Phase 1: Generic Trade-Management Foundation

Deliver:

- land the strategy-agnostic trade-management refactor first
- `ScalpingConfig`
- `ScalpingStrategy`
- registry and manifest support

Do not include yet:

- scalping-specific optimization work
- break-even
- trailing stop
- TUI strategy editor changes

### Phase 2: Time-Based And Cooldown Management

Deliver:

- `max_hold_bars`
- cooldown tracking
- replay and report visibility for time-based exits

### Phase 3: Optimization Support

Deliver:

- manifest-backed scalping candidate generation
- joint optimization of entry and trade-management params
- friction-aware ranking

### Phase 4: TUI Strategy Surface

Deliver:

- strategy selection for scalping
- strategy-specific field views
- optimization input controls for scalping params

## Main Risks

### 1. Confusing Trade Management With Account Risk

This is the biggest design risk.

If the strategy owns:

- daily loss limit
- max contracts
- flatten deadline

then optimization results will stop being comparable across strategies.

That should not happen.

### 2. Over-Generalizing Exit Logic Too Early

A perfect trade-management DSL is not needed for the first version.

Explicit stop and target levels get most of the value with far less churn.

### 3. Weak Friction Modeling

Scalping results are extremely sensitive to:

- commissions
- slippage
- fill assumptions

If those remain unrealistic, scalping optimization will be misleading.

### 4. Data Granularity Limit

This repo uses bar data, not tick data.

That means the first scalping strategy must be designed around that limitation and should not be
marketed internally as true high-frequency scalping.

## Recommended Immediate Next Slice

The highest-leverage next implementation slice is:

1. land the generic `StrategyDecision` boundary
2. update `SignalPipeline` to use strategy exits when present
3. add `ScalpingConfig` and `ScalpingStrategy`
4. register the new manifest kind
5. run it through backtest and replay with fixed engine guardrails

That is the smallest change set that makes the strategy and its trade management genuinely
co-optimizable in this repo.
