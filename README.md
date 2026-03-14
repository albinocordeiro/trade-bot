# Trade Bot

Rust workspace for a futures signals-first trading platform targeting:

- deterministic backtests
- paper/forward testing
- Telegram/SMS signal delivery
- a local ratatui operator console

## Current scope

Phase 1 is implemented around `MES` and `MNQ` using `1m` bars.

- `demo` seeds local fixture bars into SQLite and runs the full backtest + signal replay flow
- `import-databento` pulls real `ohlcv-1m` bars from Databento Historical API into SQLite
- `backtest` and `signals` now read from stored SQLite market data instead of hardcoded fixture files

Direct live order execution is intentionally left out; the `TopstepExecutionSink` boundary exists
but returns a clear not-implemented error.

## Configuration

Copy or adapt [`tradebot.toml.example`](/Users/albinocordeiro/Code/trade-bot/tradebot.toml.example) into `tradebot.toml`
to override defaults.

Copy [`.env.example`](/Users/albinocordeiro/Code/trade-bot/.env.example) to `.env` to organize runtime secrets and optional logging overrides.
The app loads `.env` automatically at startup.

For a full phase-1 operator onboarding list, see [MANUAL_SETUP_CHECKLIST.md](/Users/albinocordeiro/Code/trade-bot/MANUAL_SETUP_CHECKLIST.md).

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

If you have [`just`](https://github.com/casey/just) installed, the repo now includes a [`justfile`](/Users/albinocordeiro/Code/trade_bot/justfile) so you can use short commands instead of memorizing the raw `cargo` invocations.

List available shortcuts:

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

Import real Databento bars into SQLite:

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

Open the operator console against the stored SQLite state:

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

## Workspace layout

- `crates/domain`: canonical futures, signal, risk, and notification types
- `crates/strategy_sdk`: strategy trait and sample moving-average crossover strategy
- `crates/engine`: roll policy, prop guards, and shared signal pipeline
- `crates/backtest`: deterministic backtest orchestration and reporting
- `crates/data`: Databento CSV fixture loader, Historical API importer, and replay live-data source
- `crates/execution`: paper execution, alert routing, and Topstep boundary
- `crates/storage`: SQLite persistence for runs, notifications, and normalized/raw market bars
- `crates/tui`: ratatui operator console
- `crates/app`: CLI entrypoint

## Notes

- The real Databento importer uses the official Historical API endpoint at `https://hist.databento.com/v0/timeseries.get_range`.
- Phase 1 import supports `ohlcv-1m` only. Five-minute bars can still be derived later inside the engine or an aggregation pass.
