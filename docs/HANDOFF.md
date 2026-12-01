# Handoff

The current state for the next session, at 2026-12-01. Replace the content of this file at the end of each turn; do
not add a log. Git keeps the history. The work order is `TODO/PROGRESS.md`; each entry is in `TODO/INDEX.md`.

## In flight

- No branch and no unpushed work. `main` holds `v0.4.0-beta.21` and the work after it (`TODO/PROGRESS.md`, State).
- New asks of the owner, open and not started: T-633 and T-634 (GitHub #805), T-635 (#811), T-636 (#812) and T-637
  (#813). #806 keeps the `pod-ts` part only (T-123, T-124, blocked).
- Dependabot pull requests #807 to #810 are open (`CLAUDE.md`, Dependabot pull requests).

## Next step

1. The red scheduled runs: `deny` fails on RUSTSEC-2026-0620 (`SECURITY.md`, Dependencies: an advisory stops CI),
   and `live` fails at the step of the documented commands of the class `live`. Probe the right to dispatch before
   the first manual run (`docs/maintenance.md`, Run GitHub Actions).
2. Then the work order of `TODO/PROGRESS.md`: T-635, then T-633, T-634 and T-636, then T-637.

## Blockers

Each other entry is blocked on a tag of PodUtils/podcrates, the relay server or the owner. Its `## Blocker` names who
must act. The open COORD issues are the rows of `TODO/issues.md` with the entries `none`.
