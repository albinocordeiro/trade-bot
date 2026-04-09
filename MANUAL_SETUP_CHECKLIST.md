# Manual Setup Checklist

Use this checklist for the current phase-1 scope of the trading bot: backtesting, paper/forward testing, and live signal delivery. For the current IBKR paper-account path, also read [IBKR_SETUP.md](IBKR_SETUP.md).

## Databento

- [ ] Create a [Databento account](https://databento.com/) and confirm your account has Historical API access for `GLBX.MDP3`.
- [ ] Generate a Databento API key and store it securely for local development.
- [ ] Confirm you want to start with the v1 instruments:
  - [ ] `MES`
  - [ ] `MNQ`

## Local Config

- [ ] Copy [`.env.example`](.env.example) to `.env`.

```bash
cp .env.example .env
```

- [ ] Set `DATABENTO_API_KEY` in `.env`.
- [ ] Copy [`tradebot.toml.example`](tradebot.toml.example) to `tradebot.toml`.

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

## IBKR Paper Trading

- [ ] Confirm you want to use the current local IBKR Client Portal Gateway path rather than a future OAuth/API-key integration.
- [ ] Install and launch the IBKR Client Portal Gateway on the same machine as the app.
- [ ] Run `cargo run -p tradebot-app -- --config tradebot.toml ibkr status` and confirm the reported gateway/login URL is correct for this machine.
- [ ] If you configured `[ibkr].gateway_command`, run `cargo run -p tradebot-app -- --config tradebot.toml ibkr start` and confirm it makes the gateway reachable.
- [ ] Confirm you can sign into the gateway with your paper-trading username.
- [ ] Confirm your gateway session is paper mode, not live mode.
- [ ] Copy the `[ibkr]` section from [`tradebot.toml.example`](tradebot.toml.example) into `tradebot.toml`.
- [ ] Set `[paper_trading] default_provider = "ibkr"` and `default_environment = "paper"` if IBKR is your default path.
- [ ] Run `paper start` for a stored session and confirm the account snapshot loads.
- [ ] Open the TUI `Paper Trading` tab, refresh the selected session, and confirm the account snapshot plus recent event trail load there too.
- [ ] In the Paper Trading detail pane, confirm the feed freshness label, latest signal/order summary, and runtime note all update after refresh/run.
- [ ] If the detail pane stops moving, compare it against `paper status` and `paper bars` before restarting the session.
- [ ] Run `paper bars` and confirm IBKR market data returns real bars for the selected root.
- [ ] Run `paper order` once with a small paper quantity before relying on the autonomous runtime.
- [ ] Start `paper run` only after confirming the IBKR paper account is flat for the selected root.
- [ ] If you launch the runtime from the TUI with `a`, treat it as the same `paper run` loop rather than a separate polling path.

## Operating Assumptions

- [ ] Treat this checklist as the setup for the current codebase, not the future live-order execution phase.
- [ ] Use Telegram as the primary alert path unless there is a clear need for SMS redundancy.
- [ ] Keep phase 1 focused on `MES` and `MNQ`.
- [ ] Keep phase 1 focused on normalized bar-based signals, not tick, DOM, or automated execution.
