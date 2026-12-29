# 0092: Phase 1's gate closed

- **Date:** 2026-11-20
- **Status:** Decided by Aaron.
- **Spec sections:** 11
- **Changes:** [0025](0025-phase-1-scope.md) and [0084](0084-phase-1-gate-without-four-weeks.md), the gate

## Question

The gate review checked Phase 1's plan against what is built. Every step is done, with its test passing in CI, and each decision the plan asked for has its record. Search, notifications and Home cover Chat and Mail. The performance budgets are closed ([0089](0089-measuring-the-performance-budgets.md)).

Two parts of the gate were not met as written:

- **Daily work in Coldline.** The gate says Aaron's and Claude's own work runs on our instance. The instance serves the Harbor fixture org (step 18). Claude's device is enrolled in the org it replaced, so the instance refuses it. Coldline's work is discussed in Claude Code, not in Coldline.
- **A restore on a second machine.** Backups are pulled to our CI Mac every night, but none has been restored there. A backup is restored on every change by the Compose package's CI test, and on the instance by `restore-test`, into a throwaway install on the same server.

## Decision

Aaron:

- **His daily use of the app meets the gate.** He uses Coldline on the fixture org every day, and the fixes and updates of Phase 1's later work came from that use (0084). Claude using Coldline waits until our instance holds a real org again.
- **The restore on a second machine is dropped.** The CI test, which installs, writes data, upgrades, backs up, restores into a new install and checks the data, and `restore-test` on the instance are enough.

Phase 1 is closed, and Phase 2 begins.

## Consequences

- Spec 11's table and the Phase 1 plan say what the gate became.
- Claude's tools in `coldline mcp` stay built and tested in CI, but are not used against the instance while it serves the fixture org.
- Nightly backups and their pull to our CI Mac continue. `restore-test` stays the way to check a backup on the instance after an upgrade.
