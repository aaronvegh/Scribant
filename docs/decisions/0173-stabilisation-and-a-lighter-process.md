# 0173: Stabilisation before the rest of Phase 4, and a lighter process

- **Date:** 2026-12-12
- **Status:** Decided by Aaron, after a review of the project at 30 days.
- **Spec sections:** 1.2, 5.6, 9.4, 11
- **Changes:** [0001](0001-how-we-record-decisions.md) (when a record is written), [0095](0095-ci-runs-what-a-change-affects.md) (what blocks a merge), [0162](0162-phase-4-plan-approved.md) (Phase 4's order)

## Question

After 30 days the project had five apps on three platforms, 242 merged pull requests and 173 decision records. Aaron's concerns: the Mac and iOS apps are below his threshold for quality; the server's robustness is unproven, and devices hold the whole org; the process is slow. A review found:

- Nothing measured how the app feels. The polish list was empty. The first measurement at scale, on day 28, missed its budgets.
- The server first ran with more than about 15 people on day 23, and needed three fixes to its sync path before the large fixture org could be built.
- A device subscribes to the whole org, where spec 5.6 says the directory, its mailboxes and what is open or pinned.
- A pull request waited 20 minutes for CI at the median, main was green on 36 of 82 runs, and the decision records ran to 187,000 words.

What changes?

## Decision

**Stabilisation comes first.** Phase 4's steps 6 to 11 (installing, upgrading, backups, releases, the admin console, the website) wait until the Mac app meets Aaron's threshold. Until then the work is, in order:

1. **Aaron's threshold, written down.** Aaron uses the Mac app on the large org and says what is wrong; Claude files it in the polish list. The apps are then taken to his bar one at a time, Chat on the Mac first, in short rounds.
2. **The client's data layer.** A screen is no longer built by reading every object of a type, and a change wakes only the live queries it can affect.
3. **Reconnecting.** A device that reconnects after a change of access is not sent everything again.
4. **Syncing what a device needs,** as spec 5.6 describes. Claude writes a design note for Aaron's approval before any code.

Chat on the Mac is also the test of the web view: if it cannot be taken to Aaron's bar there, a native UI on the same Rust core is considered, and that would be Aaron's decision.

**The server's size.** It is built to be solid at 50 people and is tested to 200. A load test in CI holds it there.

**The process.**

- **CI.** Checks that take under ten minutes block a merge. The slow suites run on main, and Claude is told when they go red; a red main is still fixed first.
- **Decision records** are written for what Aaron decides and for changes to the architecture, and kept short. Anything else is a short commit message. The spec is still updated when what it says changes.
- **Merging.** Claude merges a green pull request that holds no choice of design or taste. Aaron merges the rest.
- **Themes.** Fjord, light and dark, is the theme that is built and checked. The other four stay in the tokens, unchecked, until quality is reached.

## Why

Each gate so far closed on a demonstration. What a demonstration cannot show, how the app feels in daily use and how the server holds up with many people, was left unmeasured, and that is where the product fell short. Building more on top would widen it further without deepening it. The records and the merge queue cost time on every change and were not being read.

## Consequences

- Phase 4's gate is unchanged, and its remaining steps come later.
- `CLAUDE.md` and the Phase 4 plan say the same. The CI and theme changes follow in their own pull request.
