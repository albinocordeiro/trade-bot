set shell := ["zsh", "-cu"]

default:
  @just --list

# Show the available shortcuts.
help:
  @just --list

# Format the entire workspace.
fmt:
  cargo fmt --all

# Run the full workspace test suite.
test:
  cargo test --all

# Compile-check the workspace without running tests.
check:
  cargo check --all

# Exercise the signal-card renderer test directly.
test-card:
  cargo test -p tradebot-execution signal_card::tests::renders_png_card_with_chart_context -- --nocapture

# Run the fixture-backed demo flow end to end.
demo database="/tmp/tradebot.sqlite":
  cargo run -p tradebot-app -- --database {{database}} demo

# Import historical Databento bars into SQLite.
import-databento start end root="mnq" timeframe="one-minute" config="tradebot.toml":
  cargo run -p tradebot-app -- --config {{config}} import-databento --root {{root}} --timeframe {{timeframe}} --start {{start}} --end {{end}}

# Run a backtest against stored market data.
backtest root="mnq" timeframe="one-minute" config="tradebot.toml":
  cargo run -p tradebot-app -- --config {{config}} backtest --root {{root}} --timeframe {{timeframe}}

# Replay customer-facing signals from stored market data.
signals root="mnq" timeframe="one-minute" config="tradebot.toml":
  cargo run -p tradebot-app -- --config {{config}} signals --root {{root}} --timeframe {{timeframe}}

# Open the local operator console.
tui database="tradebot.sqlite" config="tradebot.toml":
  cargo run -p tradebot-app -- --config {{config}} --database {{database}} tui

# Launch the backtest replay TUI with configurable playback speed and range.
replay root="mnq" timeframe="one-minute" playback_ms="1000" config="tradebot.toml" database="tradebot.sqlite" start="" end="":
  cargo run -p tradebot-app -- --config {{config}} --database {{database}} tui --root {{root}} --timeframe {{timeframe}} {{ if start != "" { "--start " + start } else { "" } }} {{ if end != "" { "--end " + end } else { "" } }} --playback-ms {{playback_ms}}
