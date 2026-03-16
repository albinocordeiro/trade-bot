# Trade Bot

Rust workspace for a futures research and operator workflow focused on:

- deterministic backtests on stored market data
- fair value gap signal generation
- paper-trading style replay with configurable risk settings
- a Ratatui console for reviewing signals, candles, and provisional parameter optimization
- optional Telegram and SMS delivery for signal replay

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
- `Strategy Optimization`: enter parameter ranges and an initial guess, then generate a provisional candidate
- `Settings`: edit replay simulation settings such as initial balance, order size, stop loss, and take profit
- `Signal Feed`: inspect the stored operator snapshot and recent signal cards

Replay behavior today:

- strategy logic always runs on `1m` bars
- the chart can be viewed as `1m`, `5m`, `10m`, `15m`, `30m`, or `60m` aggregated candles
- replay speed is shown in `bars/s` and can be changed with the arrow keys
- buy and sell signals are drawn on the candlestick chart
- paper orders are simulated from signals using the current settings-tab values
- position size, stop loss, and take profit affect the simulated account during replay
- fixed slippage and per-contract commissions can be applied in simulation
- initial balance is tracked in the replay account summary

The optimization tab is intentionally a placeholder for now. It generates a random parameter
selection inside the entered ranges and can push that result back into Strategy + Replay. It is
not yet a real optimizer.

Direct broker execution is still intentionally out of scope. The execution boundary exists, but
real order routing is not implemented.

## Configuration

Copy or adapt `tradebot.toml.example` into `tradebot.toml` to override defaults.

Copy `.env.example` to `.env` to organize runtime secrets and optional logging overrides. The app
loads `.env` automatically at startup.

For a full setup checklist, see [MANUAL_SETUP_CHECKLIST.md](MANUAL_SETUP_CHECKLIST.md).

The config file currently controls:

- storage path
- preferred market-data source
- Databento dataset and continuous symbols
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

- real optimization is not implemented yet
- simulation settings are not persisted yet
- strategy logic is single-strategy, single-timeframe (`1m`) today
- import currently supports Databento `ohlcv-1m`
- only basic fixed slippage and commission modeling is implemented so far
- no walk-forward analysis, parameter sweep engine, or comparison dashboard yet
