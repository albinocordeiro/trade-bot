# Paper Trading Dashboard Review

Snapshot reviewed on 2026-04-04 for commit `6851b4d`.

## Scope

This review captures the current paper-trading operator dashboard boundary after the recent
telemetry/rendering work and highlights the safest follow-on slices for docs, copy, and tests.

## Current Shipped Baseline

### `crates/tui/src/render_paper.rs`

- owns the paper-session list, session-detail summary, recent broker bars panel, and recent event
  trail rendering
- surfaces compact operator telemetry from persisted/runtime data instead of adding a second
  provider-specific monitoring path
- keeps the key operator checkpoints visible together: account connection, feed freshness, latest
  signal/order summary, runtime note, lifecycle timestamps, and recent broker bars

### `crates/tui/src/paper_trading_tab.rs`

- owns paper-tab selection, refresh state, session-context loading, and spawned runtime PID state
- refreshes events, recent bars, and account snapshot as one selected-session context bundle
- keeps partial refresh failures scoped to a visible status message rather than panicking the tab

### `crates/app/src/commands/paper/mod.rs` and `crates/app/src/commands/paper/runtime.rs`

- keep the CLI `paper run` command as the single autonomous polling implementation
- let the TUI launch that same CLI loop instead of forking a second background runtime model
- persist runtime events/status updates so the TUI remains a monitoring surface over stored session
  state rather than a second orchestration path

### Operator docs

- `README.md`, `IBKR_SETUP.md`, and `MANUAL_SETUP_CHECKLIST.md` now carry the same quick-read
  guidance for deciding when the dashboard is showing fresh broker/runtime context versus stale
  persisted state
- the doc surfaces explicitly point operators back to `paper status` and `paper bars` when the
  detail pane stops moving, which preserves the CLI runtime as the diagnostic source of truth

## Current Risks

- operator guidance now spans README, IBKR setup docs, the manual checklist, and TUI copy; those
  surfaces can drift if controls or telemetry labels change
- `render_paper.rs` derives its compact signal/order/runtime summaries from stable event markers
  such as `routed_orders=`, `signal`, `status=`, and `notes=`; runtime event-format changes should
  update the parser tests in the same pass
- there is still no full interactive smoke test that exercises the `s`/`a`/`r`/`x` paper-session
  workflow end to end

## Recommended Safe Follow-On Slices

1. Keep future paper-dashboard wording tweaks scoped to operator guidance and avoid adding a second
   polling/runtime implementation in the TUI.
2. If runtime telemetry fields change, update `crates/app/src/commands/paper/runtime.rs` and the
   `crates/tui/src/render_paper.rs` summary tests together.
3. Add a small control-copy regression test before broadening the paper-dashboard UX wording.
4. Keep future provider support behind CLI/runtime capability boundaries instead of branching inside
   the dashboard renderer.

## Review Verdict

The current direction is solid: the dashboard stays operator-focused, the runtime loop still has one
source of truth in the CLI `paper run` path, and the TUI mostly reads persisted session state plus
explicit refresh results. The safest next work remains narrow docs/copy/tests that help operators
interpret telemetry without expanding persistence or provider-specific UI branches.
