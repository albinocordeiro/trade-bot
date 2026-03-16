# Backtesting And Optimization Work Plan

This plan focuses on increasing decision quality, research speed, and confidence in results rather
than adding generic UI surface area.

## Goals

1. Make replay and backtest results trustworthy enough to compare strategy changes.
2. Make parameter exploration deterministic, explainable, and repeatable.
3. Turn the TUI from a visual replay tool into a practical research workstation.

## Phase 1: Strengthen Backtest Result Quality

Priority: highest

Why this matters:

- optimization is useless if the simulator is too naive
- current results do not model trading frictions well enough for ranking strategies

Scope:

- add commissions and per-contract fees
- add slippage models for market orders and stop exits
- enforce session-close flattening in the simulator
- capture trade lifecycle data: entry, exit, hold time, MAE, MFE, reason for exit
- add richer account metrics: equity curve, win rate, expectancy, profit factor, Sharpe-like basic stats

Deliverables:

- backtest report includes realistic net PnL, not just gross
- replay event log distinguishes signal exits from stop/target/session exits
- tests cover long, short, stop, target, reverse, and flatten-at-deadline cases

## Phase 2: Persist And Compare Research Runs

Priority: high

Why this matters:

- strategy work improves when runs are saved, searchable, and comparable

Scope:

- persist strategy parameters and simulation settings with each run
- persist summary metrics and per-trade statistics
- add run tags such as root, timeframe, date range, strategy version, and source
- add CLI and storage support for comparing two or more runs

Deliverables:

- reproducible run records
- side-by-side run comparison by parameter set and date range
- ability to reopen a historical run in the TUI

## Phase 3: Replace Placeholder Optimization With A Real Engine

Priority: high

Why this matters:

- the current optimization tab only samples random values inside a range

Scope:

- implement deterministic grid search for small ranges
- implement random search with seeded reproducibility for larger spaces
- score parameter sets by configurable objective metrics
- retain top-N candidates instead of only one result
- show why a candidate won: trades, net PnL, drawdown, win rate, profit factor

Deliverables:

- optimization jobs produce ranked candidates
- each candidate stores the exact parameters and score components
- the TUI can load any top candidate into Strategy + Replay

## Phase 4: Add Walk-Forward And Robustness Testing

Priority: high

Why this matters:

- a parameter set that only works in-sample is not useful

Scope:

- split data into train/validation/test windows
- support walk-forward optimization and out-of-sample replay
- add robustness checks around nearby parameter values
- track parameter stability over adjacent date windows

Deliverables:

- optimizer reports in-sample and out-of-sample metrics separately
- app can reject fragile candidates that collapse outside the tuned window
- workspaces can store walk-forward result bundles

## Phase 5: Expand Strategy Research Inputs

Priority: medium

Why this matters:

- the current FVG strategy is usable, but too narrow for serious research

Scope:

- allow additional entry filters: session, trend, volatility, displacement quality
- support configurable invalidation rules for gaps
- support multiple exit styles: fixed target, trailing stop, time stop, structure target
- support multi-timeframe confirmation while still consuming `1m` source data

Deliverables:

- FVG strategy becomes configurable enough for meaningful experiments
- strategy config and optimizer ranges stay aligned
- IFVG strategy has a dedicated implementation plan in
  [INVERSE_FAIR_VALUE_GAP_PLAN.md](/Users/albinocordeiro/Code/trade_bot/INVERSE_FAIR_VALUE_GAP_PLAN.md)

## Phase 6: Improve Research UX In The TUI

Priority: medium

Why this matters:

- once the engine is credible, the bottleneck becomes review speed

Scope:

- add an equity curve panel and per-trade list
- show open trade state on-chart, including stop and target levels
- let users jump to next/previous signal, trade, or stop/target event
- add optimization result tables with sortable metrics
- add run-comparison views inside the TUI

Deliverables:

- faster visual inspection of why a run performed well or poorly
- less need to leave the TUI for routine strategy review

## Phase 7: Add Export And Automation Surfaces

Priority: medium

Why this matters:

- strategy work usually ends in reports, not just terminal sessions

Scope:

- export trades, metrics, and optimization results as CSV/JSON
- emit markdown summaries for chosen runs
- add batch CLI workflows for repeated backtests across symbols and windows
- prepare automation hooks for nightly strategy evaluation

Deliverables:

- backtesting and optimization can run in repeatable non-interactive workflows
- outputs are easy to archive, diff, and share

## Recommended Execution Order

1. Phase 1
2. Phase 2
3. Phase 3
4. Phase 4
5. Phase 6
6. Phase 5
7. Phase 7

## Suggested Immediate Next Slice

The highest-leverage next increment is:

1. add commissions + slippage
2. persist simulation settings and full run metadata
3. replace random optimization with seeded random search plus top-N ranking

That slice would move the app from “useful visual prototype” to “credible early research tool.”
