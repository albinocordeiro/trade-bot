# Manual Setup Checklist

Use this checklist for the current phase-1 scope of the trading bot: backtesting, paper/forward testing, and live signal delivery. Live order execution is intentionally out of scope for now.

## Databento

- [ ] Create a [Databento account](https://databento.com/) and confirm your account has Historical API access for `GLBX.MDP3`.
- [ ] Generate a Databento API key and store it securely for local development.
- [ ] Confirm you want to start with the v1 instruments:
  - [ ] `MES`
  - [ ] `MNQ`

## Local Config

- [ ] Copy [`.env.example`](/Users/albinocordeiro/Code/trade-bot/.env.example) to `.env`.

```bash
cp .env.example .env
```

- [ ] Set `DATABENTO_API_KEY` in `.env`.
- [ ] Copy [`tradebot.toml.example`](/Users/albinocordeiro/Code/trade-bot/tradebot.toml.example) to `tradebot.toml`.

```bash
cp tradebot.toml.example tradebot.toml
```

- [ ] Review `tradebot.toml` and confirm these values match your machine and intended research setup:
  - [ ] `database_path`
  - [ ] `preferred_source`
  - [ ] Databento dataset selection
  - [ ] Continuous symbols for `MES` and `MNQ`
  - [ ] Strategy parameters and windows
  - [ ] Risk limits
  - [ ] Flatten cutoff / session deadline

## Local Validation

- [ ] Run the test suite once to confirm the local Rust toolchain and dependencies are healthy.

```bash
cargo test --all
```

- [ ] Run the demo once to confirm the application boots and the SQLite-backed flow works end to end.

```bash
cargo run -p tradebot-app -- --database /tmp/tradebot.sqlite demo
```

- [ ] Import real bars from Databento into SQLite using `import-databento`.
- [ ] Run `backtest` against the imported data.
- [ ] Run `signals` against the imported data.
- [ ] Open the TUI and confirm the stored runs, notifications, and market event counts look correct.

## Telegram Alerts

- [ ] Create a Telegram account if you do not already have one.
- [ ] Create a bot through [BotFather](https://telegram.me/botfather).
- [ ] Add `TELEGRAM_BOT_TOKEN` to `.env`.
- [ ] Add `TELEGRAM_CHAT_ID` to `.env`.
- [ ] Send a manual Telegram test message before relying on signal delivery.

## SMS Alerts

- [ ] Decide whether SMS is needed in phase 1 or whether Telegram-only is sufficient.
- [ ] If SMS is needed, create a [Twilio account](https://www.twilio.com/docs/messaging/quickstart).
- [ ] Acquire an SMS-capable Twilio number.
- [ ] Add these values to `.env`:
  - [ ] `TWILIO_ACCOUNT_SID`
  - [ ] `TWILIO_AUTH_TOKEN`
  - [ ] `TWILIO_FROM_NUMBER`
  - [ ] `TWILIO_TO_NUMBER`
- [ ] Send a manual Twilio test SMS before enabling SMS-based alerts.

## Prop Platform Preparation

- [ ] Create a Topstep / TopstepX account if that is the intended future execution venue.
- [ ] Read the current [TopstepX API / ProjectX access guide](https://help.topstep.com/en/articles/11187768-topstepx-api-access) before planning any later automation work.
- [ ] Confirm you can meet Topstep's current operating constraints from your own device setup if API-based execution is added later.
- [ ] Create an Alpha Futures account only if you want the signal/manual-consumption path.
- [ ] Review Alpha's current [prohibited trading practices](https://help.alpha-futures.com/en/articles/9508585-prohibited-trading-practices).
- [ ] Treat Alpha as signal/manual-only unless their policy changes.
- [ ] Keep TopstepX and Alpha credentials separate from research, alerting, and local development config.

## Operating Assumptions

- [ ] Treat this checklist as the setup for the current codebase, not the future live-order execution phase.
- [ ] Use Telegram as the primary alert path unless there is a clear need for SMS redundancy.
- [ ] Keep phase 1 focused on `MES` and `MNQ`.
- [ ] Keep phase 1 focused on normalized bar-based signals, not tick, DOM, or automated execution.
