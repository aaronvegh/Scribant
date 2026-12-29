# 0071: A fixture org with months of history

- **Date:** 2026-11-17
- **Status:** Aaron decided on 2026-11-17 that there should be fixture data, spread over the last few months, about the size of a busy small team, and that it replaces the org on our instance. The rest decided by Claude; Aaron left the technical choices of Phase 1 to Claude. Phase 1 step 18.
- **Spec sections:** 7.3, 6.4, 6.9

## Question

Aaron wants to see the apps with a lot of data in them before he gives feedback on them. Data typed in by hand is too little, and all of it is from today. So this decision must settle:

- how data gets dates in the past, when the server stamps every write with the time it arrives;
- what the data is, and how much;
- where it runs: on a Mac's development server, and on our instance.

## Decision

### One clock for the server

- **Every time the server uses comes from one clock.** This includes:
  - the time `coldline-store` stamps on a write, which today is PostgreSQL's `now()`;
  - the times it compares, such as when a ticket expires or a job is due;
  - the job queue;
  - sessions and enrolment codes;
  - the times apps write, such as when mail was delivered.
- **Apps read it from the SDK.** The SDK's `context` gains `now`. Chat and Mail use it, not the system clock. In Phase 2 the WebAssembly host gives plugins the same clock as WASI's clock.
- **The running server always uses the system clock.** Nothing in its configuration or its protocol sets another time. No client can backdate anything.
- **A write's time is its transaction's.** Each transaction the store starts carries the clock's time, and SQL reads it through `coldline_now()` in place of PostgreSQL's `now()`. A query outside those transactions cannot read it, so none reads the database's clock by mistake. The fixture tool's clock only moves forward.

### The fixture tool

`coldline fixtures` builds an org from nothing, starting three months ago and playing forward to today.

- **It needs an empty install,** as `restore` does: an empty database, empty file storage, and a master key.
- **It runs the real server in its own process,** with a clock it moves forward itself. Its people are real clients with their own enrolled devices, which talk to that server over the real protocol. So permissions, implicit grants, notifications, search, delivery and Mail's rules all run as they do in use, each at its own time.
- **Jobs run as the clock passes them.** Scheduled mail is sent when it is due, and out-of-office replies are sent then too.
- **When it is done, the install is ready for the real server.** The tool prints:
  - the Owner's enrolment code;
  - Claude's enrolment code;
  - the org address.

  The Owner's device in the fixture is revoked, so the Owner's real Mac enrols as a new device. The other people keep theirs. Nobody signs in to them.

### What is in it

The org is a small software team building a product: about 15 people, with the Owner and Claude among them. The Owner's name and the org's name are given on the command line. The other people are made up.

- **Chat:**
  - about 12 channels, with the home channel;
  - about 2,000 messages, mostly in working hours and quiet at weekends;
  - threads, reactions, edits, mentions, pins, links and a few images;
  - direct and group conversations.
- **Mail:**
  - about 300 conversations, across the Owner's own mailbox and the role mailboxes support@ and billing@;
  - Cc and Bcc;
  - approvals, some answered, some waiting;
  - respond-by dates, some passed and some to come;
  - claimed and done conversations in the role mailboxes;
  - folders, labels and a filing rule;
  - signatures, templates, drafts, an out-of-office period, and mail scheduled for next week.
- **The Owner's state:** older items are read, and the last few days are not. So the unread counts, Needs reply, Waiting on me and Waiting on others all have something in them.
- **Text:** hand-written lines for each kind of conversation, combined with a fixed random seed. The same command builds the same org.

### Where it runs

- **On a Mac:** `scripts/dev-server.sh fixtures` builds the development org with the fixture instead of an empty one.
- **On our instance (Aaron):** the fixture **replaces** the org on our-instance.example. Our instance is a sandbox until Coldline ships, and will be wiped then.
  - What is in the org now is lost: our Chat so far.
  - Aaron's Mac and Claude enrol again.
  - The four weeks of the gate run in this org, among the made-up people.
  - `deploy/README.md` gets the steps: stop the server, empty the install, run the tool in the Compose image, start the server again.

## Why

- **A clock, not a back door.** A dated write accepted from a client, even only on a development server, would be a second way to write data, and could be switched on by mistake. A clock that only a separate tool can move keeps the running server exactly as it is.
- **The whole server on one clock:** a mail item stamped three months ago but delivered today, or a draft older than its mailbox, would show the screens wrong. Only a clock that every part reads keeps the times consistent.
- **A fresh org, played forward:** the times in an org only go forward. Adding last month's data to an org that already has today's would break that.
- **Through the real protocol:** fixtures written straight into the database would test nothing, and would go stale as the apps change. These go through the same code as use does.

## Consequences

- **Server and store:** a `Clock` for the server, the system clock in use. `coldline-store` takes its times from it, through `coldline_now()` in SQL, never from `now()`.
- **SDK:** `context.now`. Chat and Mail read time only through it. Spec 7.3 says so.
- **Old events:** the job that drops old event partitions removes the fixture's older events once the real server runs. Devices enrolled afterwards read the objects, not those events, so nothing is lost.
- **CLI:** `coldline fixtures`, with `--config`, `--host`, `--org-name`, `--owner-name`, and `--scale` for the size. It is in the Compose image, as `restore` is.
- **Scripts and docs:** `scripts/dev-server.sh fixtures`, and the steps for our instance in `deploy/README.md`.
- **Tests:**
  - against a real PostgreSQL, the store writes at the clock's time, and SQL outside its transactions cannot read that time;
  - a job runs when the clock passes its time, not before;
  - the tool, at a small scale, in CI. Its items are spread over the three months. A Bcc recipient stays hidden from the others. The Owner's enrolment code enrols a device.
