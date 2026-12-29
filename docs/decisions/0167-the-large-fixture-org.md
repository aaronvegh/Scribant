# 0167: The large fixture org

- **Date:** 2026-12-05
- **Status:** Decided by Claude, as delegated: the large org's size and shape, and how the fixture tool builds it in hours rather than days. Aaron decided where it lives: a second install on the box. Phase 4's step 4.
- **Spec sections:** 9.4, 7.3
- **Builds on:** [0071](0071-fixture-org.md), [0116](0116-the-fixture-org-plays-the-phase-2-apps.md), [0089](0089-measuring-the-performance-budgets.md), [0157](0157-measuring-the-ios-app.md), [0166](0166-access-worked-out-where-it-changed.md)

## Question

Step 5 measures spec 9.4's budgets at the 95th percentile, on the Mac and the iPhone. The fixture org of 0071 is one team of about 15 people over three months: about 1,700 messages and 1,200 mail items. It is too small to make a long list scroll, a search work hard or a cold start have much to read. The plan asks for an org at the scale the budgets assume: hundreds of conversations and mailboxes, hundreds of thousands of messages and mail items, thousands of documents and files, and years of history, made through the same RPCs the apps use.

Played as the fixture plays now, one act at a time, an org of that size would take days. Profiling the team fixture after 0166 showed why: PostgreSQL was busy for 197 seconds of a 15-minute build. Most of the time went on waiting for each act's answer and each device to catch up, one after another.

So:
- what is in the large org;
- how it is built in hours;
- where it lives.

## Decision

### Many teams like the fixture's

`scribant fixtures --scale large` builds **16 teams** under one org, over **two years**. Each team is the fixture's team (0071, 0116), played from the same script:
- **its own people:** 13, with the script's titles and groups and names drawn from lists by the seed. With the Owner and Claude, the org has 210 people;
- **its own space,** named for its product, with the script's channels, folders, templates and issue list;
- **its own groups,** named for the team: "Engineering · Beacon";
- **its own role mailboxes,** `support-beacon@` and `billing-beacon@`, its own issue key and ticket key (`BEA`, `BEAHELP`), and its own customers writing in from their own domains.

Some things are the org's, made once: the mail domain, the Owner's folders, labels, rule, templates and time away, and the Owner's state at the end (0071).

**The Owner and Claude are in every team.** They are cast as the script casts them, in every team's channels and mail. So the Owner's own view is the large one that step 5 measures: hundreds of conversations, a mailbox with tens of thousands of items, and every team's issues and documents.

**How much:** each team's days are drawn as the team scale draws them, over two years rather than three months. Docs and Files play their documents and files once a quarter, each named for its quarter ("Roadmap, Q3 2026"), so a team's library grows as it would. That comes to about 220,000 messages, 160,000 mail items, 1,800 conversations, 260 mailboxes, 800 documents and 3,500 files, in about 550,000 changes. The team and small scales are unchanged.

### Teams played side by side

Each team's timeline is laid out on its own, from the seed and its number, so the same command builds the same org. The teams are then played at the same time, one task each.

- **One clock that only moves forward.** Before each act, the clock moves to its time if it is behind. Teams wait for each other at the end of each hour of history, and the server's jobs are settled there, as 0071 settles them before each act. So an act happens within the hour it was laid out in, and may be stamped a little later than laid out, never earlier than one before it.
- **Settling waits as long as the jobs move.** The fixture's server runs one job worker, so settling the jobs that 16 teams' setup and an hour of their history make due takes minutes, not the minute the team fixture needed. On the box the first build stopped there, with the jobs still running. Settling now fails only when the jobs stop moving: when none has finished and none been queued for 5 minutes, longer than the server lets one job run. The error names the kinds of job left.
- **Within a team, in order,** as now: each act waits for the server's answer, and refers only to earlier ones.
- **The Owner's and Claude's devices** act for every team. Each act is one RPC through their own client, which takes them one at a time.
- **A server sized for them.** With more than one team, the fixture's server runs a worker thread for each core and four job workers, as an instance does; with one team, two and one, as before. Its warnings go to standard error.
- **Shared accounts settle once.** Two teams may wait on the Owner's or Claude's device at once, and both find the same refused change. The first discards it; the second finds it gone and goes on. Each refusal is logged with its operation and object.
- **A lapsed download ticket is asked for again.** A download ticket lasts 5 minutes on the server's clock (spec 5.9), and the fixture's clock moves on while a device waits its turn to download. Such a device asks for a fresh ticket once before it gives up. A person's device, asleep between asking and downloading, does the same.
- **How many at once:** all 16. At the team fixture's measured cost, about a fifth of a core of PostgreSQL per team, the server stays within a few cores.

### Where it lives

Aaron chose a second install on the box, beside our instance and apart from it: its own folder, database, volumes, port and address. The Mac and the iPhone reach it anywhere, so `measure-mac.sh` and `measure-ios.sh` (0089, 0157) measure against it. The deploy guide says how to build it there, as 0071's steps build the fixture into an empty install, and how to remove it.

## Why

- **Teams, not a bigger team.** A real org of 200 is many teams, each mostly talking among itself, with a few people, like its founder, in everything. One team of 200 in eleven channels would make every conversation enormous and nothing else large. Repeating the script's team keeps every scene, scenario and kind of data the fixture already plays, so the large org exercises everything the small one does.
- **The Owner in everything** is what makes the measured view large. A member of one team would see a team-sized org.
- **Through the real protocol, as 0071 requires.** Parallel play changes only when acts happen, not how. Each is still a person's RPC through their own device, checked and stored as in use.
- **Hour barriers** keep the history in order and its times close to the plan, at little cost: there are about 4,000 working hours in two years.

## Consequences

- `scribant-cli`: `--scale large`, with `--teams` and `--years` to change its size, and `--days` for tests. What the org has once (the Owner and Claude, the mail domain, the Owner's Mail) is built apart from each team. Each other team's names come from a naming that also rewrites the script's texts, so that they name its product and its people, and its customers write in from domains of their own ("northwind-plumbing-beacon.example"). The Owner's mail rule, draft and scheduled mail are the script's own team's.
- The script gains the large org's product names, and first and last names to draw from. Its own team is the first, unchanged, so the team and small scales build what they built before.
- A test builds two teams over two weeks, and checks the second team's names, keys, tickets and channels, and the Owner in both.
- `deploy/README.md`: building the large org in an install of its own, under a Compose project name of its own, and removing it.
- Step 5 measures against it.
