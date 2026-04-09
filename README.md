# Trade Bot

Rust workspace for a futures research and operator workflow focused on:

- deterministic backtests on stored market data
- fair value gap signal generation
- paper-trading style replay with configurable risk settings
- a Ratatui console for reviewing signals, candles, and provisional parameter optimization
- optional Telegram and SMS delivery for signal replay

For the current IBKR paper-trading path, see [IBKR_SETUP.md](IBKR_SETUP.md).
For a developer-oriented summary of the current provider-runtime and TUI cleanup split, see [CLEANUP_REVIEW.md](CLEANUP_REVIEW.md).
For the current workflow-first optimizer/replay review, see
[WORKFLOW_FIRST_REVIEW.md](WORKFLOW_FIRST_REVIEW.md).
For the current paper-trading dashboard monitoring review, see
[PAPER_TRADING_REVIEW.md](PAPER_TRADING_REVIEW.md).

## Current Product Functionality

The app currently centers on `MES` and `MNQ` and assumes `1m` source data for strategy logic.

Implemented today:

- `demo` seeds fixture data into SQLite and runs the backtest + signal replay flow
- `import-databento` imports `ohlcv-1m` bars from Databento Historical API into SQLite
- `backtest` runs the current fair value gap strategy over stored bars
- stored backtest runs now persist request metadata, simulation settings, strategy settings, recommendations, and executed trades in SQLite
- `signals` replays stored bars through the production signal pipeline and delivery layer
- `tui` opens an interactive replay console backed by the same backtest pipeline

The default live strategy is `fair_value_gap`, with configurable parameters for:

- minimum gap size
- minimum displacement
- maximum gap age
- entry level ratio inside the gap

The interactive TUI currently provides these views:

- `Replay`: candlestick chart, recent candles, strategy/account summary, and signal log
- `Strategy`: edit FVG parameters and the chart aggregation timeframe
- `Strategy Optimization`: define parameter ranges, run the current optimizer workflow,
  review a sortable validation-first archive, and push a selected candidate back into
  Strategy + Replay
- `Settings`: edit replay simulation settings such as initial balance, order size, stop loss, and take profit
- `Signal Feed`: inspect the stored operator snapshot and recent signal cards
- `Paper Trading`: inspect stored paper sessions, recent paper telemetry, and launch or stop the current paper runtime loop

Replay behavior today:

- strategy logic always runs on `1m` bars
- the chart can be viewed as `1m`, `5m`, `10m`, `15m`, `30m`, or `60m` aggregated candles
- replay speed is shown in `bars/s` and can be changed with the arrow keys
- buy and sell signals are drawn on the candlestick chart
- paper orders are simulated from signals using the current settings-tab values
- position size, stop loss, and take profit affect the simulated account during replay
- fixed slippage and per-contract commissions can be applied in simulation
- initial balance is tracked in the replay account summary

The optimization tab now drives the current in-app optimizer workflow. It can screen candidates
inside entered ranges, run the current validation/test flow, persist optimizer state, and push a
selected candidate back into Strategy + Replay. It is still an operator-facing workflow rather than
a separate batch optimization service.

Paper-trading operator workflow today:

- create a paper session from `Leaderboard` with `p`
- switch to `Paper Trading`, press `s` to start the selected session, and use `r` to refresh the
  latest account snapshot, recent bars, runtime events, and compact operator telemetry
- confirm the detail pane shows the account connection state, feed freshness, latest
  signal/orders summary, and runtime note before leaving the session unattended
- press `a` to launch the same CLI-backed `paper run` polling loop from the TUI, or run
  `tradebot paper run --session-id <id>` manually in another terminal
- press `x` to stop the selected session

The autonomous polling implementation still lives in the CLI `paper run` path; the TUI only
surfaces and launches that existing runtime.

Quick dashboard read: if the account connection stays healthy, the feed freshness label is not
stale, and the runtime note or recent events keep changing after refreshes, the operator is still
looking at the live CLI-backed session rather than stale persisted context. If those indicators stop
moving, fall back to `paper status` and `paper bars` before trusting the runtime.

Current workflow-first optimizer review behavior:

- the optimization tab keeps a validation-first archive so ranked candidates stay visible
  after each generation
- the selected archive row drives the candidate detail pane, which explains whether
  replay, rejection, or paper-trading follow-up is the next step
- pressing `Enter` on an archive candidate applies that exact configuration back into
  Strategy + Replay on the held-out test window
- once a candidate is applied, Replay can build a compare overlay between the previous
  and optimized configurations and toggle across the train/validation/test windows
- paper-trading follow-up still begins from persisted leaderboard results rather than
  directly from a transient archive row

Direct broker execution is still intentionally out of scope. The execution boundary exists, but
real broker execution is still partial and currently focused on IBKR paper-trading workflows.

## Configuration

Copy or adapt `tradebot.toml.example` into `tradebot.toml` to override defaults.

Copy `.env.example` to `.env` to organize runtime secrets and optional logging overrides. The app
loads `.env` automatically at startup.

For a full setup checklist, see [MANUAL_SETUP_CHECKLIST.md](MANUAL_SETUP_CHECKLIST.md).
For the current IBKR account setup path, see [IBKR_SETUP.md](IBKR_SETUP.md).

The config file currently controls:

- storage path
- preferred market-data source
- Databento dataset and continuous symbols
- IBKR Client Portal Gateway settings for paper workflows
- fair value gap strategy parameters
- prop-style risk guard settings

The replay simulation settings shown in the TUI `Settings` tab are currently session-level UI
state. They are not yet persisted in `tradebot.toml`.

Required for real Databento imports:

```bash
cp .env.example .env
```

Then set at least:

```bash
# .env
DATABENTO_API_KEY=your_api_key
```

## Commands

If you have [`just`](https://github.com/casey/just) installed, use the repo [`justfile`](justfile)
for common workflows.

List shortcuts:

```bash
just
```

Run the workspace tests:

```bash
just test
```

Exercise the signal-card renderer test:

```bash
just test-card
```

Run the end-to-end demo:

```bash
just demo
```

Equivalent raw command:

```bash
cargo run -p tradebot-app -- --database /tmp/tradebot.sqlite demo
```

Import Databento bars into SQLite:

```bash
just import-databento 2026-03-09T14:00:00Z 2026-03-09T15:00:00Z
```

Equivalent raw command:

```bash
cargo run -p tradebot-app -- \
  --config tradebot.toml \
  import-databento \
  --root mes \
  --timeframe one-minute \
  --start 2026-03-09T14:00:00Z \
  --end 2026-03-09T15:00:00Z
```

Run a backtest from stored SQLite market data:

```bash
just backtest
```

Equivalent raw command:

```bash
cargo run -p tradebot-app -- --config tradebot.toml backtest --root mes
```

Run signal replay from stored SQLite market data:

```bash
just signals
```

Equivalent raw command:

```bash
cargo run -p tradebot-app -- --config tradebot.toml signals --root mes
```

Open the TUI replay console:

```bash
just tui
```

Equivalent raw command:

```bash
cargo run -p tradebot-app -- --database /tmp/tradebot.sqlite tui
```

IBKR paper-trading workflow:

```bash
cargo run -p tradebot-app -- --config tradebot.toml ibkr status
cargo run -p tradebot-app -- --config tradebot.toml ibkr start
cargo run -p tradebot-app -- --config tradebot.toml ibkr login
cargo run -p tradebot-app -- --config tradebot.toml ibkr login --open
cargo run -p tradebot-app -- --config tradebot.toml paper list
cargo run -p tradebot-app -- --config tradebot.toml paper status --session-id <id>
cargo run -p tradebot-app -- --config tradebot.toml paper bars --session-id <id> --timeframe one-minute --limit 20
cargo run -p tradebot-app -- --config tradebot.toml paper order --session-id <id> --side buy --quantity 1
cargo run -p tradebot-app -- --config tradebot.toml paper run --session-id <id> --poll-seconds 5
cargo run -p tradebot-app -- --config tradebot.toml paper stop --session-id <id>
```

You can run the same start/monitor flow from the TUI: create the session from `Leaderboard`, switch
to `Paper Trading`, press `g` to best-effort start the configured IBKR gateway, `o` to open the
local login page, `s` to load the session context, `r` to refresh the latest telemetry, and `a` to
launch the same CLI `paper run` loop without introducing a second polling implementation. Use the
detail pane as the operator checkpoint: confirm account connection, feed freshness, latest
signal/order status, IBKR gateway readiness hints, and recent session events before you let the
runtime keep polling.

Run the workspace tests without `just`:

```bash
cargo test --all
```

## Workspace Layout

- `crates/domain`: canonical futures, signal, simulation, and risk types
- `crates/strategy_sdk`: strategy trait, FVG strategy, and sample crossover strategy
- `crates/engine`: roll policy, prop guards, and the shared signal pipeline
- `crates/backtest`: deterministic backtest orchestration, replay, and reports
- `crates/data`: Databento fixture loading and historical import
- `crates/execution`: paper execution, alert routing, and broker boundary
- `crates/storage`: SQLite persistence for market bars, runs, notifications, and operator state
- `crates/tui`: Ratatui replay console
- `crates/app`: CLI entrypoint and app wiring

## Known Limits

- optimization is TUI-driven and synchronous; there is no headless batch/distributed optimizer yet
- optimizer archive review is interactive, but shortlist/reject tagging,
  archive-status filters, and research-journal notes are not implemented yet
- simulation settings are not persisted yet
- strategy logic is single-strategy, single-timeframe (`1m`) today
- import currently supports Databento `ohlcv-1m`
- only basic fixed slippage and commission modeling is implemented so far
- comparison and leaderboard tooling are still operator-facing views, not a full research dashboard
