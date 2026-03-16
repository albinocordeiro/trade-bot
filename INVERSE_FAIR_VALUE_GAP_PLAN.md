# Inverse Fair Value Gap Strategy Plan

This plan introduces an `inverse_fair_value_gap` strategy on top of the current
`fair_value_gap` workflow.

Primary goal:

- use inverse fair value gaps for better entries than the current plain FVG retest flow

Working assumption for this plan:

- an `IFVG` is a previously detected FVG that gets invalidated by price trading through it, then
  becomes an opposite-side entry zone on a later retest

If that definition changes, the state machine below should be updated before implementation starts.

## Why Add IFVG

The current strategy in
[crates/strategy_sdk/src/fair_value_gap.rs](/Users/albinocordeiro/Code/trade_bot/crates/strategy_sdk/src/fair_value_gap.rs)
does one thing well: detect a 3-candle imbalance and emit a signal when price retests the chosen
entry level inside that gap.

That is useful, but it has a limitation:

- it treats the original gap as the trade idea

Inverse FVG is a better-entry variant because it waits for the market to prove the original gap
failed, then uses that failed zone as an opposite-side entry area. That generally means:

- fewer trades
- later entries
- stronger confirmation
- more need for clear state transitions and chart explanation

## Target User Workflow

1. In `Strategy`, choose `Fair Value Gap` or `Inverse Fair Value Gap`.
2. Adjust the strategy-specific parameters.
3. Replay the strategy visually on the chart.
4. Optimize it with the same train/validation flow already used for FVG.
5. Compare FVG and IFVG side by side in Replay and in saved runs.

## Strategy Rule Spec

The first implementation should be strict and explicit.

### Base FVG Detection

Reuse the current 3-candle FVG detection rules:

- bullish FVG when `third.low - first.high >= min_gap_points`
- bearish FVG when `first.low - third.high >= min_gap_points`
- middle candle must satisfy `min_displacement_points`

### Inversion Trigger

Promote an FVG into an IFVG only after the original gap is invalidated.

Initial rule:

- bullish FVG inverts to bearish IFVG when a later bar closes below the gap lower bound
- bearish FVG inverts to bullish IFVG when a later bar closes above the gap upper bound

This should be configurable later, but the first version should prefer `close through` over
`wick through` because it is easier to reason about and easier to explain in Replay.

### IFVG Entry

After inversion:

- store the inverted zone using the same gap bounds
- wait for a later retest into the inverted zone
- trigger the opposite-side signal when price reaches the configured IFVG entry level

Initial rule:

- use the same `entry_level_ratio` concept as FVG
- one inverted gap can emit at most one signal

### Expiry

The first version should keep expiry simple:

- original FVG expires after `max_gap_age_bars` if it never inverts
- inverted IFVG expires after `max_inverse_gap_age_bars`

### First Version Non-Goals

Do not mix these into the first pass:

- trend filters
- session filters
- multi-timeframe confirmation
- partial fills
- multiple entries per inverted gap
- simultaneous FVG and IFVG signals from the same zone

## Proposed Config

Create a separate config instead of overloading the existing FVG config.

Suggested initial shape:

```rust
pub struct InverseFairValueGapConfig {
    pub min_gap_points: f64,
    pub min_displacement_points: f64,
    pub max_gap_age_bars: usize,
    pub max_inverse_gap_age_bars: usize,
    pub entry_level_ratio: f64,
    pub inversion_requires_close_through: bool,
}
```

Possible second-pass additions:

- `inversion_level_ratio`
- `min_inversion_displacement_points`
- `require_rejection_candle`
- `allow_same_bar_inversion_and_entry`

## State Machine

This should be implemented as an explicit lifecycle, not ad hoc branching.

Recommended states:

1. `PendingFvg`
   Detected FVG waiting for either retest or invalidation.

2. `InvertedGap`
   Original FVG was invalidated and is now waiting for an opposite-side retest.

3. `Consumed`
   A signal has already been emitted.

4. `Expired`
   Too old to remain valid.

Behavior:

- new bars can create `PendingFvg`
- `PendingFvg` can become `Consumed`, `Expired`, or `InvertedGap`
- `InvertedGap` can become `Consumed` or `Expired`

That lifecycle should live in one dedicated file so reviewers can audit it quickly.

## File-Level Implementation Checklist

### 1. Strategy SDK

Add a dedicated IFVG strategy implementation.

Files:

- [crates/strategy_sdk/src/inverse_fair_value_gap.rs](/Users/albinocordeiro/Code/trade_bot/crates/strategy_sdk/src/inverse_fair_value_gap.rs)
- [crates/strategy_sdk/src/lib.rs](/Users/albinocordeiro/Code/trade_bot/crates/strategy_sdk/src/lib.rs)

Tasks:

- add `InverseFairValueGapConfig`
- add `InverseFairValueGapStrategy`
- implement the explicit state machine
- normalize config values exactly like current FVG does
- emit clear rationale strings such as:
  - original gap type
  - inversion event
  - retest level
  - gap age

### 2. App Config

Allow the app to choose strategy type and strategy-specific params.

Files:

- [crates/app/src/config.rs](/Users/albinocordeiro/Code/trade_bot/crates/app/src/config.rs)
- [tradebot.toml.example](/Users/albinocordeiro/Code/trade_bot/tradebot.toml.example)
- [tradebot.toml](/Users/albinocordeiro/Code/trade_bot/tradebot.toml)

Tasks:

- add a `strategy.kind` enum-like field:
  - `fair_value_gap`
  - `inverse_fair_value_gap`
- add IFVG config parsing
- keep default strategy as current FVG until IFVG is proven

### 3. App Wiring

Wire the new strategy into backtest, replay, and optimization entrypoints.

Files:

- [crates/app/src/commands.rs](/Users/albinocordeiro/Code/trade_bot/crates/app/src/commands.rs)

Tasks:

- add strategy selection in replay/backtest builders
- support IFVG serialization for saved runs
- support IFVG optimization candidate generation
- ensure saved run metadata stores the exact strategy name

### 4. TUI Strategy Form

Expose strategy selection and strategy-specific params without making the UI harder to use.

Files:

- [crates/tui/src/strategy_form.rs](/Users/albinocordeiro/Code/trade_bot/crates/tui/src/strategy_form.rs)
- [crates/tui/src/render.rs](/Users/albinocordeiro/Code/trade_bot/crates/tui/src/render.rs)

Tasks:

- add a top-level strategy selector
- show only relevant parameter fields for the selected strategy
- keep chart timeframe controls where they are
- update help text so IFVG is understandable in plain language

UX rule:

- the user should not have to understand internal state names like `PendingFvg` to use the form

### 5. Replay Explanation And Chart Context

Make IFVG understandable in Replay, not just executable.

Files:

- [crates/tui/src/render.rs](/Users/albinocordeiro/Code/trade_bot/crates/tui/src/render.rs)
- [crates/tui/src/candlestick_chart.rs](/Users/albinocordeiro/Code/trade_bot/crates/tui/src/candlestick_chart.rs)

Tasks:

- extend signal explanation copy for IFVG
- explain:
  - which original gap failed
  - what caused inversion
  - what retest level triggered the entry
- optionally introduce distinct IFVG markers later, but the first pass can reuse `B/S`

### 6. Optimization

Support IFVG with the same operator workflow already built for FVG.

Files:

- [crates/tui/src/strategy_optimization.rs](/Users/albinocordeiro/Code/trade_bot/crates/tui/src/strategy_optimization.rs)
- [crates/app/src/commands.rs](/Users/albinocordeiro/Code/trade_bot/crates/app/src/commands.rs)
- [crates/tui/src/render.rs](/Users/albinocordeiro/Code/trade_bot/crates/tui/src/render.rs)

Tasks:

- make optimization aware of strategy kind
- expose IFVG parameter ranges
- keep validation-first ranking
- keep validation slice stability and minimum trade floor
- make candidate detail text clearly say `FVG` vs `IFVG`

### 7. Runs And Comparisons

Make it easy to compare FVG and IFVG after runs are saved.

Files:

- [crates/tui/src/run_comparison.rs](/Users/albinocordeiro/Code/trade_bot/crates/tui/src/run_comparison.rs)
- [crates/tui/src/render.rs](/Users/albinocordeiro/Code/trade_bot/crates/tui/src/render.rs)
- [crates/storage/src/repository.rs](/Users/albinocordeiro/Code/trade_bot/crates/storage/src/repository.rs)

Tasks:

- ensure strategy kind is obvious in saved runs
- make FVG vs IFVG comparisons readable in the `Runs` tab
- keep trade-quality metrics visible for both

## Testing Plan

### Strategy Unit Tests

Add direct tests in the new IFVG strategy file for:

- bullish FVG inverts bearish and later emits a short signal
- bearish FVG inverts bullish and later emits a long signal
- wick through does not invert when `close through` is required
- inverted gap expires before retest
- no duplicate signals from one inverted gap
- inversion and retest cannot happen on the same bar if that rule is disabled

### Integration Tests

Add app-side and TUI-side tests for:

- strategy selector changes the instantiated strategy
- IFVG config survives optimization/apply/replay flow
- saved runs show the correct strategy kind
- replay explanation copy reflects IFVG-specific rationale

## Staged Delivery

### Stage 1: Strategy Engine Only

Deliver:

- IFVG strategy file
- config type
- unit tests

Acceptance:

- IFVG compiles and passes isolated strategy tests

### Stage 2: Replay Support

Deliver:

- strategy selector in TUI
- replay build path for IFVG
- IFVG explanation strings

Acceptance:

- user can switch from FVG to IFVG and immediately replay it

### Stage 3: Optimization Support

Deliver:

- IFVG optimization ranges
- IFVG candidate scoring and replay handoff

Acceptance:

- IFVG can be optimized and replayed using the same walk-forward flow as FVG

### Stage 4: Comparison Support

Deliver:

- runs comparison by strategy kind
- replay compare overlay between FVG and IFVG candidates

Acceptance:

- user can compare whether IFVG actually improves entry quality on the same window

## Success Criteria

The feature is done when:

1. `Strategy` lets the user choose `Fair Value Gap` or `Inverse Fair Value Gap`.
2. Replay can explain why an IFVG signal happened.
3. Optimization can rank IFVG on validation data.
4. Runs clearly show whether a saved result used FVG or IFVG.
5. We can compare FVG vs IFVG on:
   - validation net PnL
   - expectancy
   - profit factor
   - success rate
   - trade count
   - stability across validation slices

## Recommended Immediate Next Slice

Build only Stage 1 first:

1. create `inverse_fair_value_gap.rs`
2. implement the state machine
3. add unit tests for inversion and retest behavior
4. export the new strategy from `strategy_sdk`

That keeps the first increment small, testable, and reviewer-friendly.
