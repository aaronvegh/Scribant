# 0170: The large org is built in stages, on the Mac

- **Date:** 2026-12-08
- **Status:** Decided by Aaron: one year of history rather than two, built on the Mac and moved to our instance. Decided by Claude, as delegated: how a build that stopped goes on. Phase 4's step 4.
- **Spec sections:** 9.4, 6.11
- **Builds on:** [0071](0071-fixture-org.md), [0167](0167-the-large-fixture-org.md), [0168](0168-each-change-wakes-only-those-it-concerns.md), [0169](0169-database-connections-follow-the-cores.md)

## Question

Decision 0167 builds the large org on our instance, in an install of its own: 16 teams over two years, played through each person's own client. After 0168, the Mac built 30 days of it in 78 minutes, at a steady pace. Two years at that pace take about a day and a half.

The build on our instance stopped after many hours, when a call waited 30 seconds for a database connection (0169). Every stop so far has meant clearing the install and beginning again, and a build that runs for a day and a half will meet something that stops it.

We considered writing the history without clients, by calling the server's own handlers from the fixture. That turned out not to be possible without a second client. A person's change is built by their client from its own copy of the org: the version it edits, the thread it replies to, the ticket it updates. A fixture that wrote changes itself would carry its own copy of Chat's, Mail's, Issues', Docs' and Files' logic, and could make data the apps never would. That is the reason 0071 plays the fixture through real clients.

How should the large org be built?

## Decision

**One year of history.** `--scale large` builds 16 teams over one year by default: about 110,000 messages and 80,000 mail items, in the same channels and mailboxes as two years. `--years 2` still builds two.

**A build kept in a folder of its own goes on where it stopped.** With `--state <folder>`, the fixture keeps everything it knows that the server does not:
- each person's device, with its keys in files there, as the CLI keeps its own (0042);
- the certificate and port its server listens on, which the devices were enrolled with;
- which device is whose, and the ids the set-up made;
- each team's progress: what each act made, and what later acts need of it.

It saves them once the teams are set up, at the start of each day of history, after each team's last state is set, and when the build stops, by an error or by Ctrl-C. Ctrl-C stops the build between acts rather than at once.

Run again with the same command, the build opens the devices again, serves the same DNS records, and goes on from the saved day and act. It refuses to go on as another build than the one begun there, or in an install that does not hold that org. When it finishes, the folder is removed.

**An act that failed counts as played, having made nothing.** Its change may have reached the server, so the build that goes on does not make it again, and the acts that build on it are left out, as for a change the server refused (0071). A build killed outright, rather than stopped, goes on from the start of the day saved last, so the acts it played that day are made again.

**Built on the Mac, moved to our instance by backup and restore.** The Mac builds it in an install of its own under Docker, with our instance's address as the org's. A backup of that install is copied to our instance and restored into the large org's install there (6.11). Nobody has to watch our instance while it builds, and the restore is tried on a real backup of size.

## Why

- **A year is enough.** The budgets are about lists that scroll, searches that work hard and cold starts that have much to read. A year of 16 teams makes every list and index far larger than a real team's, in half the time.
- **Going on beats starting again.** Each stop so far cost hours. With progress saved each day, a stop costs at most a day of history, and often nothing.
- **Never twice rather than never missed.** A change made twice would leave a second copy of a message or a mail in the org, and would be found by measuring as data no one made. A change left out is like one the server refused, which the fixture already allows.
- **The same clients, unchanged.** Going on opens each device as the app opens it after a restart: its outbox sends what it had not, and it catches up on what it missed.
- **The Mac is close at hand.** Its build can be watched, measured and stopped from here, and our instance carries on serving our real org undisturbed.

## Consequences

- `scribant-cli`: `scribant fixtures --state`, and `--years` is 1 by default. A test stops a large build with Ctrl-C partway, refuses to go on with another build's options, goes on, and checks that the org is the same as one built without stopping.
- `deploy/README.md`: building the large org on a Mac, keeping its progress, and moving it to the instance by backup and restore.
- Spec 9.4 and the Phase 4 plan say so.
- The server is unchanged.
