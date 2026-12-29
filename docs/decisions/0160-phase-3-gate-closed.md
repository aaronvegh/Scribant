# 0160: Phase 3's gate closed

- **Date:** 2026-12-04
- **Status:** Decided by Aaron.
- **Spec sections:** 9.4, 11
- **Changes:** [0120](0120-phase-3-scope.md), the gate

## Question

The gate review checked Phase 3's plan against what is built. Every step but one is done, with its test passing in CI, and each decision the plan asked for has its record. Aaron uses the app every day on his iPhone and iPad, with push, on our instance, as the gate asks.

The step not done is step 15, the mobile performance budgets measured on Aaron's iPhone ([0157](0157-measuring-the-ios-app.md)). The script works, and Aaron's runs met each budget except for two slow conversation opens, which 0157 explains. He deferred the rest of the measuring on 2026-12-04: our org holds too little data to exercise the budgets.

The review also found the same refused changes logged at every start of the app. Notifications about mail from outside could never be marked read. That is fixed on the server ([0158](0158-a-notification-may-name-a-contact.md)).

## Decision

Aaron: **Phase 3 is closed, and Phase 4 begins.** Step 15's measuring is carried into Phase 4, where fixture data large enough to exercise the budgets is built first ([0159](0159-polish-and-self-hosting-before-outside-teams.md)).

## Why

Phase 4 is polish, with the performance budgets among it. Measuring them there, on a large org, tests them properly. Measuring again now, on a small org, would show little.

## Consequences

- Spec 11's table and the Phase 3 plan say the gate is closed.
- Phase 4's plan has the large fixture org and the measuring, on the Mac and on the iPhone, as steps of its own.
