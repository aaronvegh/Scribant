# 0026: The background job queue

- **Date:** 2026-11-14
- **Status:** Decided. Aaron left the technical choices to Claude.
- **Spec sections:** 4.10, 5.6, 5.7, 6.3, 6.4, 6.9, 10.1

## Question

Spec 6.4 asks for a job queue in PostgreSQL, claimed with `FOR UPDATE SKIP LOCKED`, at least once, with retries and parking after 10 failures. Phase 0 left three jobs waiting for it: dropping old event partitions, removing old mutation results, and removing lapsed grants. Three details were open:

- how a worker sees jobs from every org when every table forces row-level security per org;
- how a job is held while it runs;
- how recurring and timed jobs are queued.

## Decision

**The table.** `jobs` holds:

- the kind and a small payload of ids, never content;
- the time the job falls due;
- the number of claims so far;
- whether it is parked;
- a lease (an id and the time it runs out);
- the last error.

A job belongs to one org, or to the instance (no org) for work such as dropping event partitions. Each (org, kind, key) is queued at most once. The key is a grant's id for a lapse, and empty for recurring jobs.

**Who sees jobs.** `jobs` forces row-level security like every other table. Each org sees only its own jobs. One more policy lets a transaction see every org's jobs when it sets `coldline.jobs` to `worker`. Only the store sets that, inside its job functions. The policy covers `jobs` alone: a handler does its work in a transaction scoped to its job's org, like any other store operation, so org isolation everywhere else is unchanged.

**Claiming and leases.**

- A worker claims the oldest due job with `FOR UPDATE SKIP LOCKED`, and stamps it with a fresh lease id and a lease of 5 minutes. A claim counts as an attempt.
- Finishing or failing names the lease. A worker whose lease ran out, and whose job another worker took over, changes nothing.
- A job runs for at most 4 minutes, which is less than the lease, so it is stopped before anyone else can take it.
- A failure is tried again after 10 seconds, doubling each time, up to an hour. After the 10th claim the job is parked.
- A job whose workers keep stopping before they finish is parked at its 11th claim, with an error saying so.
- A job of a kind the server does not know (from a newer server, during a rolling upgrade) is failed at once, so a server that knows it can run it.

**Recurring and timed jobs.**

- A recurring job is queued again when it finishes:
  - the instance's partition drop, daily, queued by the migration that adds the queue;
  - each org's removal of old mutation results, hourly, queued when the org is created.
- A grant with an expiry queues its lapse, for that moment, in the transaction that makes the grant. This includes grants copied when inheritance stops.

**The jobs so far:**

- **Drop event partitions:** drops each day's partition older than 30 days.
- **Remove mutation results:** removes results older than 7 days, as `objects.mutate` no longer reads them.
- **Lapse a grant:** removes the grant, recomputes the boundary, and records a `grant_lapsed` event and audit row with no actor, marked as changing access below the object. A grant already revoked needs nothing. A lapse run before its time is refused and tried again.

**Parked jobs.**

- An org's Owners and Admins see its parked jobs and can run one again from its first attempt. This is the new org action `ManageJobs`, and running a job again is audited as `job_retried`.
- The instance's own parked jobs are listed for whoever runs the server, on its machine.
- `coldline admin` and, in Phase 3, the admin console's Health area show both. *Amended by [0042](0042-admin-cli.md): `coldline admin` shows the org's; `coldline instance-jobs` shows the instance's, on the server's machine.*

**Workers.** Each server node runs `job_workers` workers (default 2; 0 runs none, and `COLDLINE_JOB_WORKERS` overrides it).

- A worker with nothing to do waits until the next job falls due, a new job is queued (`NOTIFY coldline_jobs`), or 30 seconds pass, whichever comes first.
- Stopping the server lets jobs in progress finish.
- Spec 6.9's `roles` setting arrives with the Compose package (Phase 1 step 10) and decides whether a node runs the `jobs` role.

## Why

- **One extra policy on `jobs`** keeps the queue to one ordinary query. The alternatives were worse:
  - a separate role that may bypass row-level security, installed by a database administrator as the audit role is, would be more setup for every install;
  - polling each org in turn costs a query per org per poll on a hosted instance.

  Job rows carry only kinds and ids, so a worker seeing all of them reveals nothing an org's data does not already show to the server.
- **Leases rather than a transaction held open** keep a long job from holding a connection and a row lock. They also let a crashed node's jobs return on their own.
- **Counting claims rather than failures** parks a job that crashes its worker every time. Counting only failures would let such a job take down nodes forever.
- **Queuing a lapse for the moment it falls due** is exact and costs nothing between lapses. A periodic sweep would either run often or lapse grants late. Access already counts a lapsed grant as nothing from the moment it expires (decision 0008), so the job only tidies up and records the lapse.

## Consequences

- **Tests:**
  - `crates/coldline-store/tests/jobs.rs` (13 tests, real PostgreSQL) covers claims by concurrent workers, leases running out, backoff, parking, retrying, unknown kinds, org isolation, and each job run twice;
  - `crates/coldline-server/tests/jobs.rs` shows a running server lapsing a grant on its own, and a node with no workers leaving it for another;
  - `coldline-authz` gains an example test of every org action.
- **New jobs:** later work adds kinds to `JobKind` with their handlers, such as previews, text extraction, purging the trash, retention, push delivery and compacting documents. Each handler must be safe to run twice.
- **Data migrations:** a migration cannot see orgs' rows, because row-level security is forced. Each org's recurring jobs are therefore queued when the org is created, which covers every org, since none exists before this migration. A later migration that must change every org's rows needs a way to do so, decided when the first one arrives.
