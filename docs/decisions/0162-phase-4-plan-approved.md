# 0162: The Phase 4 plan is approved

- **Date:** 2026-12-04
- **Status:** Decided by Aaron: the newcomer, going public, the iPhone app's way to other teams and the push relay's host. He accepted Claude's recommendations on the other three questions by going ahead without changing them.
- **Spec sections:** 1.3, 5.10, 9.3, 11
- **Builds on:** [0024](0024-contribution-terms.md), [0159](0159-polish-and-self-hosting-before-outside-teams.md), [0161](0161-an-earlier-name.md)

## Question

The Phase 4 plan (`docs/phase-4-plan.md`) was drafted with seven questions for Aaron. 0161 answered one part of the sixth: the site is scribant.app.

## Decision

1. **The gate's newcomer** is a friend of Aaron's who runs servers: someone who has run a Docker service before but has never seen Scribant. Aaron chooses the person before the gate trial.
2. **The repository goes public in Phase 4, under the AGPL.** The images are public too. First, 0024's conditions are met, in the change that makes it public:
   - the macOS CI runner takes only pushes and the repository's own branches, never a fork's pull request;
   - the whole history is checked for secrets, and any found are revoked, not only removed;
   - pull requests from outside are turned off or closed with a note, and private vulnerability reporting is on, as 0024 lists.

   The code is renamed (0161, step 3) before it goes public.
3. **Other teams get the iPhone app through a public TestFlight link**, not the App Store, for Phase 4. This is spec 9.3's "TestFlight for pilots", with the teams of the gate trial and Phase 5 as the pilots. Its consequences:
   - **Apple reviews the first build for outside testers** (Beta App Review), and the link names a support page and privacy policy, which the website gives.
   - **Each build expires after 90 days.** CI uploads a build on every merge to `main` (0138). The release build of each version is added to the public group, so a team's app is never older than its version. The console's Health area says when the newest public build is near its expiry.
   - **The App Store comes later**, by Phase 5's end, with the privacy label it needs.
4. **The push relay moves to its own small host**, apart from the box and our real org. It keeps the limits per server it already has (0143). The default relay address every server has is a name, `push.coldline.anilineapplications.com`, so it moves by DNS and servers' configuration does not change. When the code is renamed (step 3), the default becomes a name under scribant.app, and the old name keeps answering for servers not yet upgraded. The move was to happen before any other team's server uses the relay. **Changed by Aaron, 2026-12-30:** it stays on the box for the gate trial, and moves once a few outside teams use it.
5. **The polish list lives in our own Issues app**: a list, "Scribant polish" with the key POL in the Aniline Applications space, that Aaron files into from any device, and that Claude reads and closes through the MCP tools.
6. **Help questions arrive at a new `help@` role mailbox** with support on, in our org, apart from Aniline Applications' own support. Its domain is chosen when the website is built (step 11).
7. **The order** is the plan's, with the polish list running throughout. The large fixture org comes early, so that every screen built in the phase is tried at scale.

## Why

- **A newcomer who runs servers** is who Scribant's self-hosting is for, and knows nothing of how we built it, so the documentation gets a fair test.
- **Going public** is what spec 1 intends. A team can install only what it can get, and an AGPL product whose code cannot be read asks to be trusted blind.
- **A public TestFlight link** is Aaron's choice. It reaches teams sooner, without the App Store's full review. The cost is a build that expires, which CI already uploads often enough to absorb.
- **The relay on its own host** keeps other teams' traffic off the machine that holds our real org. Our perimeter stays closed (spec 2.4).

## Consequences

- The Phase 4 plan's status becomes approved, and its questions become these answers.
- Spec 1.3, 5.10 and 9.3 note the answers.
