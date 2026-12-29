# 0159: Polish and self-hosting come before outside teams, and calls get their own phase

- **Date:** 2026-12-04
- **Status:** Decided by Aaron: the new phase, its place, what its help for teams is, the git plugin as a client, calls in their own phase, and the admin console in the new phase. Claude proposed the gates of Phases 4 and 7, for Aaron to change if he wants.
- **Spec sections:** 4.5, 6.1, 8.7, 8.11, 10.1, 10.5, 11
- **Changes:** spec 11's roadmap, which [0091](0091-phase-2-documents-and-support.md) last set
- **Builds on:** [0022](0022-calls-in-the-web-view.md), [0157](0157-measuring-the-ios-app.md)

## Question

As Phase 3 ended, spec 11's roadmap had seven phases. Next came Phase 4, Outside teams: the SDK preview, a first-party "git hosting" plugin, webhooks, slash commands and bots, and the assistant, with three outside software teams using Coldline for 30 days as its gate. Then hosted service and app building, then calls and 1.0 together.

Aaron, on 2026-12-04:
- "The git hosting plugin isn't sounding like what I had in mind. I was thinking a git client, not a hosting service. So it could interact with hosted git services like GitHub (and others)."
- "Let's defer calling for a future phase."
- "We're not in a position to test with three outside teams. Let's polish this some more first, and inject a new goal: to create a terrific self-hosting story, have documentation and web-based support for teams."
- Then: "I'm wondering if we should move the admin control panel into this phase first. It feels like something that would really help rather than having important admin elements be CLI only."

## Decision

The roadmap has nine phases:

| Phase | Delivers | Gate |
| --- | --- | --- |
| 4. Polish and self-hosting (new) | Polish from daily use on the Mac, iPhone and iPad. The performance budgets measured with fixture data large enough to exercise them (0157 deferred them). Installing, upgrading, backing up and restoring a self-hosted Coldline made simple. The admin console, but for plugins and billing. A public website with the documentation and help for teams | Proposed: someone new to Coldline installs it on a fresh machine from the public documentation alone, upgrades it and restores a backup, and runs the org from the admin console with no terminal after setup. A question asked through the site reaches our support mailbox as a ticket and is answered. Aaron's polish list is done |
| 5. Outside teams | As Phase 4 was, with a git hosts plugin in place of "git hosting" | As Phase 4's was: three outside software teams use it for 30 days |
| 6. Hosted and app building | As Phase 5 was, with the console's billing but not the rest of it | As before |
| 7. Calls (new) | Calls and meetings, starting with Spike 2's deferred test (0022); recording; CallKit on the iPhone | Proposed: our own team holds its calls and meetings in Coldline for 30 days |
| 8. 1.0 | What Phase 6 kept: retention, legal hold and export, polish against the performance budgets | As before: an external penetration test passed, and 1.0 released |

- **Help for teams** is a public website: the documentation (installing, upgrading, backing up and running Coldline, and using each app), and a way for a team to ask us for help. Their questions arrive as tickets in our own Coldline's Mail, answered with the support Phase 2 built (8.3). This is the Community offering's documentation and help (10.5). Supported self-hosting with response times stays a paid offering for later.
- **The git plugin is a client of git hosts, not a host.** It connects to GitHub, GitLab, Gitea and Forgejo over their APIs: pull or merge requests, reviews, issues, pushes and releases followed in channels, and links that unfold into cards. This is what spec 8.7 already described under the name "Git hosting". Coldline keeps no repositories. Its name is now "Git hosts".
- **The admin console comes in Phase 4** (spec 10.1): people, devices, spaces, the policies of features that exist, mail domains, audit, emergency access and health. Its Plugins area waits for plugins in Phase 5, and Billing for the hosted service in Phase 6. `coldline admin` stays, for scripting.
- **Calls are a phase of their own,** between the hosted service and 1.0. Recording goes with them.

## Why

- **A team that hosts itself needs to manage alone.** Early adopters are developers who like to self-host (spec 1.2). Before outside teams try Coldline, it must be easy to install, keep up to date and restore, with documentation to follow and somewhere to ask. Answering their questions with our own support tickets puts Phase 2's work to real use.
- **No terminal for running an org.** A team that hosts itself should add a mail domain, give out an address, approve a device or change a policy in the app, as spec 10 meant the console to be: a section of the normal client. Documentation that sends people to a terminal for daily admin would fail Phase 4's gate.
- **Polish before strangers.** Aaron and his colleagues use it every day, and what they find should be fixed before people who owe us nothing see it.
- **Calls are a large piece of work** and do not decide whether a software team can work in Coldline. Given their own phase, they no longer hold up 1.0's compliance work, nor it them.
- **Proposed gates.** Each phase ends in something tested by real use (spec 11). For Phase 4, the test is a stranger succeeding with the documentation alone, and a question that really reaches us. For Phase 7, it is our own calls.

## Consequences

- Spec 11's table, text and roadmap image show nine phases (the image is `docs/images/roadmap.svg`, rendered to PNG with `rsvg-convert`). The open question of the three outside teams is now for Phase 5.
- Spec 8.7 names the plugin "Git hosts", and says it is a client. 6.1's WebAssembly runtime, 4.5's link types defined by plugins and 8.11's git hosts' issues move to Phase 5, and Projects (8.10) to Phase 6.
- Spec 10.1 says when the console comes.
- 0022's full call test waits for Phase 7.
- The earlier phase plans keep the phase numbers of their time.
- The Phase 4 plan is written once Phase 3's gate closes, for Aaron's approval, as each phase's has been.
