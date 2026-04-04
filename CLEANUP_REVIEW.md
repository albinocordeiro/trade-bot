# Cleanup Review Notes

Snapshot reviewed on 2026-04-04 for commit `43e520d` (`Shrink provider/runtime coupling and carve out TUI tab renderers for safer iteration`).

## Scope

This cleanup pass kept behavior unchanged while reducing two concentrated maintenance hot spots:

1. `crates/app/src/provider_runtime.rs`
2. `crates/tui/src/render.rs` and the new tab-focused render modules

## Changed Files

### Provider runtime

- `crates/app/src/provider_runtime.rs`
  - centralizes provider/session connection flow in `connect_provider_session`
  - routes operation-specific validation through `ProviderOperation`
  - keeps unsupported-provider and invalid-environment errors close to the shared entry point
  - leaves account-snapshot support explicit instead of mixing it into each caller

### TUI renderer split

- `crates/tui/src/lib.rs`
  - registers the new render submodules
- `crates/tui/src/render.rs`
  - now acts more like a top-level router for tabs plus the still-shared replay, strategy, optimization, and trade panels
- `crates/tui/src/render_support.rs`
  - owns the shared tab bar, status panel, and replay compare summary helpers
- `crates/tui/src/render_runs.rs`
  - owns saved-run list/detail rendering and signed delta formatting helpers
- `crates/tui/src/render_leaderboard.rs`
  - owns leaderboard list/detail rendering
- `crates/tui/src/render_paper.rs`
  - owns paper-session list/detail rendering
- `crates/tui/src/render_settings.rs`
  - owns replay/settings-tab form rendering
- `crates/tui/src/render_signal_feed.rs`
  - owns the signal-feed header + feed composition

## Simplifications Achieved

- Provider runtime callers no longer repeat separate IBKR gating logic for each operation.
- Unsupported-provider, paper-only, and session-status checks are split into small helpers instead of being reimplemented inline.
- `render.rs` no longer owns every tab body and every support widget.
- Shared TUI controls (`tab_bar`, `status_panel`) now live in one place instead of being buried in the main renderer.
- The runs/leaderboard/paper/settings/signal-feed tabs now have clearer file ownership, which lowers merge pressure for future narrow cleanup passes.

## Remaining Risks

- `crates/tui/src/render.rs` is still large (`1957` lines in this snapshot), and the replay/strategy/optimization/trades bodies remain tightly packed there.
- `connect_provider_session` still returns `IbkrTradingSession`, so adding a second real provider will require another boundary cleanup rather than a simple match-arm extension.
- `provider_supports_account_snapshot` is intentionally explicit and currently IBKR-only; future provider support should update it alongside `unsupported_provider_error` so capability checks do not drift.
- Automated checks cover compile/test safety, but there is still no full interactive TUI smoke test that exercises every tab manually after render refactors.

## Review Verdict

The cleanup is directionally good: provider validation is more centralized, the new TUI module boundaries are narrow, and the extracted files line up with visible tab ownership instead of introducing generic abstraction layers.

The safest next cleanup slices are still the ones called out in the commit itself:

- keep further render splits tab-scoped or panel-scoped
- avoid broad replay-panel rewrites in one pass
- keep provider-runtime work focused on capability boundaries before introducing more providers
