# 0084: Phase 1's gate without four weeks of daily use

- **Date:** 2026-11-19
- **Status:** Decided by Aaron.
- **Spec sections:** 11
- **Changes:** [0025](0025-phase-1-scope.md), its gate

## Question

Decision 0025 set Phase 1's gate as four weeks in a row of Aaron's and Claude's work running through Coldline. In those weeks: no data or outbox message lost, no bug blocking daily work for more than a day, and at least two upgrades with the data carried through.

Every build step is now done. The instance holds the fixture org (step 18), so four weeks of use would be four weeks with mock data.

## Decision

Aaron: the four weeks are dropped as a formality. Phase 1 is not held back to count them. Aaron uses the app, and fixes and updates follow from that use, each as its own pull request, as they have since step 15.

The rest of the gate stands:

- every step's test passes in CI;
- search, notifications and Home cover everything Phase 1 builds;
- a backup is restored elsewhere and checked, as the Compose package's CI test does on every change;
- the performance budgets in spec 9.4 that apply to Phase 1 are measured on the Mac, and each is met or has a recorded plan.

## Consequences

- The plan's gate and checklist, and spec 11's table, no longer ask for four weeks.
- The upgrades and the "no data lost" rule are not a count any more, but they still hold: each merge that changes the server is pulled onto the box, and any data loss is a bug fixed first.
