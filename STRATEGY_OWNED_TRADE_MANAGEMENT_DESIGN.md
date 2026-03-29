# Strategy-Owned Trade Management Design

This design introduces a strategy-agnostic way for all strategies in the repo to own per-trade
management decisions such as stop loss, take profit, and later hold-time or trailing behavior.

Primary goal:

- move trade-management intent out of global defaults and into the strategy boundary

This is a prerequisite for any strategy whose entry edge and exit logic must be tuned together.

It is also intentionally narrower than a full strategy-runtime redesign.

## Why This Change Is Needed

Today the current strategy contract in
[crates/strategy_sdk/src/strategy.rs](/Users/albinocordeiro/Code/trade_bot/crates/strategy_sdk/src/strategy.rs)
only returns `Option<Signal>`.

The engine then injects stop loss and take profit from global `SimulationSettings` in
[crates/engine/src/signal_pipeline.rs](/Users/albinocordeiro/Code/trade_bot/crates/engine/src/signal_pipeline.rs).

That means:

- strategies can choose direction
- strategies cannot choose the trade-management shape attached to that signal
- optimization can only tune entry logic cleanly if exits are global defaults

That boundary is too narrow for:

- scalping
- trend-following strategies with asymmetric exits
- dynamic volatility-based exits
- session-aware time stops
- setup-specific stop and target placement

## Core Decision

All strategies should be able to own their per-trade management intent.

That includes:

- explicit stop loss levels
- explicit take profit levels
- later, optional time-based exits
- later, optional break-even and trailing rules

This should apply to every strategy, not only a new scalping strategy.

## Boundary Split

The repo should keep a two-layer model.

### Strategy-Owned Trade Management

These belong to the strategy:

- stop loss
- take profit
- time stop
- break-even trigger
- trailing stop behavior
- re-entry cooldown
- one-open-trade-at-a-time logic

Why:

- they are part of the trade thesis
- they interact with the signal edge
- they should be optimized with the strategy itself

### Engine-Owned Universal Guardrails

These remain outside the strategy:

- max contracts
- daily loss limit
- flatten deadline
- delivery and manual-ack requirements
- slippage
- commissions
- contract-roll mapping

Why:

- they protect the account, not the setup
- they must remain comparable across strategies
- they should not become optimization targets

## Recommended First Boundary Change

Do not start with a general rule engine.

Start with a small strategy-owned decision type that can carry explicit stop and target values.

Suggested first version:

```rust
pub struct StrategyDecision {
    pub signal: Signal,
    pub stop_loss: Option<f64>,
    pub take_profit: Option<f64>,
}
```

This is deliberately minimal.

It lands value quickly because the execution layer already understands concrete stop and target
prices through `TradeRecommendation` in
[crates/domain/src/signals.rs](/Users/albinocordeiro/Code/trade_bot/crates/domain/src/signals.rs).

## Why Not Start With A Rich DSL

A richer model is probably useful later, but not as the first step.

A full `TradeManagementRule` system would raise questions about:

- rule precedence
- runtime state tracking
- replay visibility
- serialization shape
- optimization shape
- cross-strategy compatibility

That is too much change for the first move.

Explicit stop and target prices get most of the value with far less risk.

## Proposed Evolution Path

### Phase 1: Explicit Exit Levels

Add a new `StrategyDecision` carrying:

- `signal`
- `stop_loss`
- `take_profit`

Then update the engine to honor strategy-supplied exits first and use global `SimulationSettings`
only as a fallback.

### Phase 2: Time-Based Trade Management

Extend the decision shape to include:

- `max_hold_bars`
- `cooldown_bars`

This phase will require replay or execution state to track hold duration and cooldown state.

### Phase 3: Dynamic Exit Rules

Only after at least one strategy needs them, add optional:

- break-even rules
- trailing stop rules

Those should still be strategy-owned, but they should not be designed until there is a concrete
consumer.

## Proposed Type Changes

### Domain Layer

Files:

- [crates/domain/src/signals.rs](/Users/albinocordeiro/Code/trade_bot/crates/domain/src/signals.rs)
- [crates/domain/src/lib.rs](/Users/albinocordeiro/Code/trade_bot/crates/domain/src/lib.rs)

Add:

```rust
pub struct StrategyDecision {
    pub signal: Signal,
    pub stop_loss: Option<f64>,
    pub take_profit: Option<f64>,
}
```

Why here:

- it is shared by the strategy and engine layers

### Strategy Layer

Files:

- [crates/strategy_sdk/src/strategy.rs](/Users/albinocordeiro/Code/trade_bot/crates/strategy_sdk/src/strategy.rs)
- [crates/strategy_sdk/src/lib.rs](/Users/albinocordeiro/Code/trade_bot/crates/strategy_sdk/src/lib.rs)

Change:

- `Strategy::on_bar()` should return `Option<StrategyDecision>` instead of `Option<Signal>`

Compatibility guidance:

- existing strategies should be migrated first by wrapping their current signal output in
  `StrategyDecision { signal, stop_loss: None, take_profit: None }`

That keeps the trade-management change strategy-agnostic and backward-friendly.

### Engine Layer

Files:

- [crates/engine/src/signal_pipeline.rs](/Users/albinocordeiro/Code/trade_bot/crates/engine/src/signal_pipeline.rs)

Change:

- accept `StrategyDecision`
- compute stop and target as:
  - strategy-owned level if present
  - otherwise fallback to `SimulationSettings`

Suggested mapping rule:

```rust
let stop_loss = decision
    .stop_loss
    .or_else(|| simulated_stop_loss(bar.close, decision.signal.side, simulation_settings));

let take_profit = decision
    .take_profit
    .or_else(|| simulated_take_profit(bar.close, decision.signal.side, simulation_settings));
```

Important rule:

- `SimulationSettings` stop and target become defaults, not mandatory overrides

### Execution Layer

Files:

- [crates/execution/src/paper_sink.rs](/Users/albinocordeiro/Code/trade_bot/crates/execution/src/paper_sink.rs)

Change:

- none required for phase 1

Why:

- the sink already executes against `TradeRecommendation.stop_loss` and `take_profit`

## Backward Compatibility Plan

The first migration should not require every strategy to implement dynamic exits immediately.

Migration rule:

- if a strategy has no exit opinion, it returns `StrategyDecision` with `None` for stop and target
- the engine then applies the existing global defaults

That preserves current behavior while widening the strategy boundary.

## Strategy Examples Under The New Model

### Current FVG Strategy

In the first migration pass:

- still compute entries the same way
- return `stop_loss: None`
- return `take_profit: None`

Behavior remains unchanged because the engine falls back to `SimulationSettings`.

Later:

- FVG can optionally own structure-based stop placement or gap-based targets

### Moving Average Crossover

In the first migration pass:

- wrap the signal in a `StrategyDecision`
- keep `stop_loss: None`
- keep `take_profit: None`

Later:

- it could own ATR-like exits or momentum-failure exits if the repo adds those inputs

### Future Scalping Strategy

This strategy becomes the first real user of strategy-owned exits.

It should:

- compute explicit stop and target from its own config
- rely on engine guardrails only for account safety and execution friction

## Optimization Consequence

Once strategies own exits, optimization should treat the strategy manifest as the candidate.

That means:

- optimize signal parameters and strategy-owned exits together
- keep engine guardrails fixed
- keep slippage and commission assumptions fixed
- score on net behavior after friction

This change should be staged.

Do not block the initial trade-management refactor on optimizer generalization.

## File-Level Implementation Plan

### Phase 1

Files:

- [crates/domain/src/signals.rs](/Users/albinocordeiro/Code/trade_bot/crates/domain/src/signals.rs)
- [crates/domain/src/lib.rs](/Users/albinocordeiro/Code/trade_bot/crates/domain/src/lib.rs)
- [crates/strategy_sdk/src/strategy.rs](/Users/albinocordeiro/Code/trade_bot/crates/strategy_sdk/src/strategy.rs)
- [crates/strategy_sdk/src/lib.rs](/Users/albinocordeiro/Code/trade_bot/crates/strategy_sdk/src/lib.rs)
- current strategy implementations in `crates/strategy_sdk/src/*`
- [crates/engine/src/signal_pipeline.rs](/Users/albinocordeiro/Code/trade_bot/crates/engine/src/signal_pipeline.rs)

Deliver:

- `StrategyDecision`
- strategy trait migration
- engine fallback behavior
- no change to account guardrails

### Phase 2

Files:

- [crates/backtest/src/replay.rs](/Users/albinocordeiro/Code/trade_bot/crates/backtest/src/replay.rs)
- [crates/execution/src/paper_sink.rs](/Users/albinocordeiro/Code/trade_bot/crates/execution/src/paper_sink.rs)
- [crates/backtest/src/service.rs](/Users/albinocordeiro/Code/trade_bot/crates/backtest/src/service.rs)

Deliver:

- support for `max_hold_bars`
- hold-time tracking
- exit reason visibility in replay and reports

### Phase 3

Files:

- strategy-specific configs and optimization surfaces
- [crates/app/src/commands.rs](/Users/albinocordeiro/Code/trade_bot/crates/app/src/commands.rs)
- [crates/tui/src/strategy_optimization.rs](/Users/albinocordeiro/Code/trade_bot/crates/tui/src/strategy_optimization.rs)

Deliver:

- co-optimization of entry and trade-management params for each strategy

## Main Risks

### 1. Mixing Trade Management With Account Survival

This would be a design error.

The strategy should not own:

- daily loss caps
- max contracts
- flatten deadline

Those are not setup logic.

### 2. Over-Generalizing Too Early

A rule engine for every possible exit is not needed now.

Concrete stop and target levels are enough to widen the boundary meaningfully.

### 3. Replay State Growth

Time stops, cooldowns, and trailing exits will require new state in replay and execution.

That should be added after the first explicit stop and target change lands.

## Recommended Immediate Next Slice

The highest-leverage next change is:

1. add `StrategyDecision`
2. migrate existing strategies to return it with `None` exits
3. update `SignalPipeline` to prefer strategy exits and fallback to `SimulationSettings`

That makes trade management strategy-owned in principle for all strategies, while preserving the
current behavior for strategies that do not use the new capability yet.
