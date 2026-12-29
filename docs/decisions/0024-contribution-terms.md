# 0024: Contribution terms: no outside contributions for now

- **Date:** 2026-11-14
- **Status:** Decided by Aaron. To be revisited when outside contributions are wanted.
- **Spec sections:** 1.3, 10.5

## Question

What terms does code from outside contributors come in under? The Phase 0 plan listed a Developer Certificate of Origin (DCO), or a contributor licence agreement (CLA) if dual licensing is ever wanted. Decision 0002 keeps the repository private until this is decided.

## Decision

**Coldline accepts no outside contributions for now.**

- Once the repository is public, anyone may read, build and fork the code under the AGPL. Pull requests from outside are not merged.
- Issues stay open for bug reports and ideas.
- **No outside code comes in by another route.** Code from an issue, a fork, a pull request or a patch is never copied into the repository. A reported bug is fixed in our own code.
- Code from dependencies is unaffected. It comes in under its own licence, checked by `cargo deny` and the licence check in CI, as now.

**The planned next step** is a DCO, inbound under the AGPL, when outside contributions are wanted. That change needs, in the same pull request:

- a `CONTRIBUTING.md` that explains the sign-off, and a CI check that every commit in a pull request has one;
- an additional permission under the AGPL's section 7 that allows distribution through Apple's App Store, added to the licence before the first outside contribution is merged, with its wording checked by a lawyer;
- a new decision record that replaces this one.

## Why

- **It keeps every option open.** While all the code is Aaron's, he can choose any contribution terms later, including a CLA, and can add licence permissions without asking anyone. Once outside code is in under a DCO, relicensing it means asking every contributor. Starting closed is the cheapest place to start.
- **The App Store.** The iOS and iPadOS apps ship through the App Store (spec 9.3). Apple's terms add restrictions that the AGPL does not allow on code from other copyright holders. While all the code is Aaron's, the licence does not bind him and the question does not arise. It must be settled before the first outside contribution.
- **The revenue model does not need a CLA.** Revenue comes from the hosted service and paid support (spec 1.3, 10.5), and running the hosted service needs no right to relicense. A DCO is therefore the likely next step, but deciding it can wait until contributions are wanted.
- **The team is two.** Reviewing outside contributions has a cost that the project does not need to pay yet.

Options considered: a DCO, a CLA, copyright assignment, and no outside contributions. The comparison is in the pull request that added this record.

## Consequences

- `CONTRIBUTING.md` states the policy.
- **Before the repository goes public**, in the same change that makes it public:
  - pull requests from outside are turned off, or closed automatically with a note pointing to `CONTRIBUTING.md`. Use GitHub's setting if one exists, or a workflow otherwise;
  - GitHub's private vulnerability reporting is turned on, as `CONTRIBUTING.md` asks reporters to use it;
  - the self-hosted macOS runner is limited as decision 0002 requires.
- Spec 1.3 and 10.5, the plan's decision table, and decision 0002 point here.
