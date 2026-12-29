# 0034: Fuzzing runs weekly, not on every change

- **Date:** 2026-11-14
- **Status:** Decided by Aaron: fuzzing on every change costs too much development time. Claude chose the schedule.
- **Spec sections:** 2.8, 10.5
- **Replaces:** [0023](0023-fuzzing-when-rust-changes.md)

## Question

Decision 0023 fuzzed every target for two minutes on every change to the Rust they are built from. With eleven targets, that is about half an hour of CI on almost every pull request. A pull request waits on it, and the run was also repeated by hand before each commit. How often should fuzzing run?

## Decision

- **Weekly:** `.github/workflows/fuzz.yml` fuzzes every target on `main` for ten minutes each, on Mondays at 03:00 UTC. A failed run keeps the crashing inputs as an artifact, and GitHub tells the repository's owner.
- **By hand:** the same workflow can be run at any time, with the number of seconds per target. It should be run after any `capnp` or `capnp-rpc` upgrade (decision 0003), and before a release.
- **Not on pull requests,** and not by hand before each commit.

What does not change:

- Every parser of network input still has a fuzz target, added with the parser (CLAUDE.md).
- Every new RPC method is added to the server's seed session, so the next run reaches it.
- `scripts/fuzz.sh` still runs every target locally.

## Why

- Fuzzing finds rare inputs by running for a long time. Two minutes on every change spent CI time and waiting time without much depth. Ten minutes a target once a week is five times deeper per run, for a fraction of the total.
- A crash is found within a week of the change that caused it, on `main`, with its input kept. That is soon enough for a project with one deployment, and fixing it is ordinary work.
- The other checks that guard every change (Clippy, tests against real PostgreSQL, property tests) still run on every pull request.

## Consequences

- `ci.yml` loses the Fuzzing job and the change filter that served it. `fuzz.yml` is new.
- `scripts/fuzz.sh` describes the weekly run.
- A broken fuzz target is no longer caught in the pull request that breaks it, but in the next weekly run.
