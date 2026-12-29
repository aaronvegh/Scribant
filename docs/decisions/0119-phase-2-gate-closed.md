# 0119: Phase 2's gate closed

- **Date:** 2026-11-24
- **Status:** Decided by Aaron.
- **Spec sections:** 11
- **Changes:** [0091](0091-phase-2-documents-and-support.md), the gate

## Question

The gate review checked Phase 2's plan against what is built. Every step is done, with its test passing in CI, and each decision the plan asked for has its record. Aaron has shown the system to his partner Ben on our instance, who now uses it there, and the fixes from that first use are in.

The review found two things in the way:

- **`main` was red.** A story test for Chat's pane failed by a race between a scroll event and a resize. It is fixed, and `main` is green.
- **The weekly fuzz run was red on documents.** It had stopped at the first failure, so sixteen targets were not run that week. Three of the four findings are fixed ([0117](0117-what-fuzzing-documents-found.md)). The fourth was open: `yrs` reads memory it has freed when it applies some updates.

## Decision

Aaron: **Phase 2 is closed, and Phase 3 begins.** The fault in `yrs` is carried into Phase 3 as its first step, where it is dealt with by a patched copy of `yrs` ([0118](0118-a-patched-copy-of-yrs.md)).

## Why

The fault needs an enrolled member's device, and our instance has three: our own team's. A phone that opens a document merges the same updates, so settling it is the right first step of the phase that builds the phone's app, and nothing in Phase 3 is built on documents before it.

## Consequences

- Spec 11's table and the Phase 2 plan say the gate is closed.
- Phase 3's plan has the fault as step 1, done when the document fuzz target passes the weekly run and a run of an hour by hand.
- The fuzz workflow is run by hand on `main` once 0118's change is merged, so that every target is fuzzed.
