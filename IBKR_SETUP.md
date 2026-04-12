# IBKR Setup

This guide covers the IBKR path that the current codebase actually supports today.

As of April 3, 2026, the app uses the local IBKR Client Portal Gateway session. It does not use
IBKR OAuth or any IBKR API-key flow.

## Short answer

- You do not need an API key for the current app integration.
- You do need:
  - an IBKR account with paper trading enabled
  - the IBKR Client Portal Gateway running locally on the same machine as the app
  - market-data entitlements for the contracts you want to trade or inspect
  - your paper-trading username when you sign into the gateway for paper mode

## What the app expects

The current app talks to the local Client Portal Gateway over HTTPS on `https://localhost:5152`.

That means the supported auth flow today is:

1. Start the IBKR Client Portal Gateway locally.
2. Open the gateway in your browser.
3. Sign in with your IBKR paper-trading credentials.
4. Keep that gateway session alive while running `tradebot`.

The app then uses that logged-in gateway session for:

- account snapshot sync
- recent bar polling
- manual paper-order routing
- the autonomous IBKR paper runtime

The app can now also help you verify the gateway state and print the correct login URL:

```bash
cargo run -p tradebot-app -- --config tradebot.toml ibkr status
cargo run -p tradebot-app -- --config tradebot.toml ibkr start
cargo run -p tradebot-app -- --config tradebot.toml ibkr login
cargo run -p tradebot-app -- --config tradebot.toml ibkr login --open
```

`ibkr login` is guidance only. It prints the exact gateway login URL derived from
`[ibkr].gateway_base_url`; it does not automate IBKR authentication.
`ibkr start` is best-effort only: it can launch a configured local gateway process, but it does
not claim durable ownership of that process after the CLI command exits.
Passing `--open` or setting `open_login_browser = true` only attempts to open the browser after
printing the URL; manual login is still required.

## What is not used today

The app does not currently use:

- IBKR OAuth setup
- an IBKR consumer key / API key
- a hosted external web-api callback flow

So if your question is "where do I get the API key for this app?", the answer is: nowhere,
because the current integration does not need one.

## IBKR account prerequisites

Before you try to run the app against IBKR paper trading, make sure:

- your IBKR account has paper trading enabled
- you know your paper username
- your gateway session is in paper mode, not live mode
- you have market-data subscriptions or entitlements that cover the instruments you want to use
- you can see `MES` or `MNQ` in the paper account from the IBKR side

## Local config

Copy `tradebot.toml.example` to `tradebot.toml` and set the IBKR section.

Example:

```toml
[ibkr]
gateway_base_url = "https://localhost:5152/v1/api"
operator_id = "tradebot"
accept_invalid_tls = true
request_timeout_seconds = 10
compete_brokerage_session = false
# Optional launcher support for `tradebot ibkr start`
# gateway_command = "/Applications/IBKR Gateway/bin/run.sh"
# gateway_args = ["root/conf.yaml"]
# gateway_working_directory = "/Applications/IBKR Gateway"
# gateway_start_timeout_seconds = 15
# open_login_browser = false
# account_id = "DU1234567"

[paper_trading]
default_provider = "ibkr"
default_environment = "paper"
```

Notes:

- `gateway_base_url` should point at your local Client Portal Gateway.
- `operator_id` is required because IBKR futures order payloads need `extOperator`.
- `accept_invalid_tls = true` is usually correct for the local gateway certificate.
- `account_id` is optional if the gateway exposes only the intended paper account.
- trade-bot derives the login URL from the gateway origin, so
  `https://localhost:5152/v1/api` becomes `https://localhost:5152`.
- `gateway_command` and related launcher settings are optional. If unset, `ibkr start` will tell
  you to launch the gateway yourself.
- `open_login_browser` only controls a best-effort browser launch after printing the URL. Failed
  browser opening does not change the manual-login requirement.

## Authentication constraints you should plan around

IBKR's Client Portal API still requires manual login for individual-client accounts.

- the gateway should run locally on the same machine as `trade-bot`
- you must log in manually through the local browser session
- reauthentication is required after midnight
- only one brokerage session per username can be active across IBKR services at a time

If `paper start` or `paper run` reports an IBKR prerequisite problem, the app now leaves the
session in `configured` instead of marking it failed so you can fix the gateway/login state and
retry cleanly.

## First validation steps

Start with the lowest-risk checks first.

1. Create a paper session from a stored optimized strategy:

```bash
cargo run -p tradebot-app -- \
  --config tradebot.toml \
  paper create \
  --strategy-signature <signature> \
  --provider ibkr \
  --environment paper
```

2. Verify the gateway session and account snapshot:

```bash
cargo run -p tradebot-app -- --config tradebot.toml paper start --session-id <id>
cargo run -p tradebot-app -- --config tradebot.toml paper status --session-id <id>
```

If you already have the TUI open, switch to the `Paper Trading` tab after `paper start`, select the
same session, and press `r` to confirm the account snapshot, feed freshness, latest
signal/order summary, runtime note, IBKR gateway badge/detail, and event trail load there too.
If you want to stay in the TUI, use `g` to best-effort start the configured gateway and `o` to open
the local login page before retrying `s`/`a`.

3. Verify market data:

```bash
cargo run -p tradebot-app -- \
  --config tradebot.toml \
  paper bars \
  --session-id <id> \
  --timeframe one-minute \
  --limit 20
```

4. Only after that, try a manual paper order:

```bash
cargo run -p tradebot-app -- \
  --config tradebot.toml \
  paper order \
  --session-id <id> \
  --side buy \
  --quantity 1
```

5. Then try the autonomous paper runtime:

```bash
cargo run -p tradebot-app -- \
  --config tradebot.toml \
  paper run \
  --session-id <id> \
  --poll-seconds 5
```

The `Paper Trading` tab can also launch the same runtime loop with `a` after the session is
started. That key still shells out to the existing CLI `paper run` path, so there is only one
polling implementation to reason about. Treat the detail pane as the operator dashboard: after each
refresh, confirm the account connection badge, feed freshness label, latest signal/order status,
runtime note, and recent event trail still look healthy before leaving the loop running.

### Dashboard quick-read

- `ACCOUNT CONNECTED` plus a non-stale feed label means the tab is still seeing live broker context.
- the latest signal/order line and runtime note should move when the runtime makes decisions or when
  you submit a manual paper order.
- if those indicators stop moving, compare the tab against `paper status` and `paper bars` before
  restarting or trusting the session.

## Runtime limits you should know before using it

The current IBKR runtime is usable, but it is not yet the final production-grade shape.

Today it:

- polls recent bars from IBKR
- runs the strategy locally
- routes market-order deltas to the IBKR paper account
- reconciles the broker position against the local paper state

Today it does not:

- place native broker stop-loss or target orders
- consume websocket order/fill streams
- reconcile full order lifecycle events and partial fills
- support live IBKR trading mode end to end

## Troubleshooting

If `paper start` or `paper bars` fails:

- confirm the Client Portal Gateway is running
- confirm you are signed in on the same machine
- confirm you used the paper account username for paper mode
- confirm the account is paper, not live
- confirm your market-data entitlements cover the requested instrument

If `paper run` refuses to start:

- the app likely detected an existing open broker position for that root
- flatten the IBKR paper account first, then restart the runtime

If the `Paper Trading` tab is not showing fresh telemetry:

- press `r` to refresh after `paper start` succeeds
- check whether the feed freshness label stays `slow` or `stale`, or the runtime note stops changing
- confirm `paper status --session-id <id>` still reports the expected session state
- confirm `paper bars --session-id <id> --timeframe one-minute --limit 20` returns recent bars

## Sources

- [IBKR Client Portal API](https://www.interactivebrokers.com/campus/ibkr-api-page/cpapi-v1/)
- [IBKR Paper Trading Account](https://www.interactivebrokers.com/campus/glossary-terms/paper-trading-account/)
- [IBKR Requesting Market Data](https://www.interactivebrokers.com/campus/trading-lessons/requesting-market-data/)
