# 0001: How we record decisions

- **Date:** 2026-11-12
- **Status:** Decided
- **Spec sections:** 12

## Question

Where do decisions live once development starts, and how do they stay in step with the spec?

## Decision

- `docs/spec.md` is the master specification. It was exported from the Claude doc on 2026-11-12; from now on it changes here, never in the Claude doc.
- Decisions made before 2026-11-12 are listed in spec section 12 and are not repeated here.
- Every new decision gets a numbered record in `docs/decisions/`, copied from `0000-template.md`. Each Phase 0 spike ends in one.
- A pull request that makes or changes a decision updates the spec and adds or updates the record in the same change. The spec's section 12 table gets a row pointing to the record. (Changed 2026-11-19: no longer; the records are the log, [0087](0087-no-decision-table-in-the-spec.md).)

## Why

Two master copies drift. Keeping the spec and the code in one repository means a reviewer sees the reason for a change next to the change.

## Consequences

The Claude doc and canvas are now snapshots. The design canvas stays useful for new mockups, but exported images in `docs/design/` are what the code is checked against.
