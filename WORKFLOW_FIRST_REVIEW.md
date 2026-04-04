# Workflow-First Review Notes

Snapshot reviewed on 2026-04-04 for commit `c832e2a` (`Make optimizer candidates easier to review and replay from the TUI`).

## Scope

This review captures the current workflow-first optimizer baseline and the safest integration
boundaries for the parallel roadmap lanes around shortlist/reject actions, compare flow wiring,
archive filters, and future research-journal persistence.

## Current Shipped Baseline

### `crates/tui/src/strategy_optimization.rs`

- owns archive focus, selection, sort order, and the applied replay-window state
- treats the archive as the working shortlist the operator reviews after each optimization run
- returns `OptimizationAction::ApplyOptimizedCandidate` when the archive selection is replayed into
  Strategy + Replay

### `crates/tui/src/render_optimization.rs`

- renders the validation-first archive, selected-candidate scorecard, and the current action rail
- already frames the operator decision as replay, rejection, or paper-trading follow-up
- keeps archive sort and decision copy visible enough that UX wording changes will be noticeable in
  this file first

### `crates/tui/src/replay.rs`

- applies the selected optimizer candidate back into Replay
- seeds compare state from `previous -> optimized` so Replay can build the side-by-side overlay on
  demand
- keeps replay-window switching (`test -> validation -> training`) coupled to the applied optimizer
  candidate

### Persistence boundary

- `crates/app/src/commands/optimization/persistence.rs` and
  `crates/storage/src/repository.rs` remain the durable boundary for saved optimized results
- paper-session creation still depends on persisted leaderboard entries, not transient archive
  rows

## Integration Hot Spots

1. `crates/tui/src/replay.rs`
   - compare wiring, replay reconstruction, and post-optimization handoff all converge here
   - shortlist/reject or journal work should avoid turning this into a second persistence layer
2. `crates/tui/src/strategy_optimization.rs`
   - archive selection, sort order, and focus movement all live in one state object
   - archive filters must clamp selection and keep the detail pane aligned with the visible list
3. `crates/tui/src/render_optimization.rs`
   - action-rail copy and candidate-status copy must stay aligned with any new shortlist/reject UI
   - visible filter/sort labels should be updated here at the same time as any new state enum
4. `crates/app/src/commands/optimization/persistence.rs`
   - safe place for future durable research-journal or shortlist metadata if the data must survive
     TUI restarts
   - unsafe place for UI-only convenience state that would drift from the archive/replay workflow

## Current Risks

- The archive is reviewable and replayable, but there is still no explicit shortlist/reject state;
  the operator infers disposition from the scorecard copy and replay results.
- Compare is wired through Replay after a candidate is applied, so a new direct compare action
  should reuse the same request/overlay path instead of forking a second comparison flow.
- Archive sort is available, but there are no status buckets yet; filter work must avoid making the
  selected-candidate pane describe a hidden row.
- There is still no persisted research journal tying archive decisions, replay notes, and
  leaderboard promotion together.

## Recommended Safe Follow-On Slices

1. Add shortlist/reject state at the optimization-session/archive layer before expanding render
   copy.
2. Treat compare as a replay request generated from the selected archive candidate so
   `ReplayCompareState` stays the single compare mechanism.
3. Layer archive filters on top of the sorted candidate view rather than mutating the underlying
   archive ordering.
4. If research-journal data must persist, anchor it to saved optimizer results or strategy
   signatures instead of transient TUI selection indexes.
