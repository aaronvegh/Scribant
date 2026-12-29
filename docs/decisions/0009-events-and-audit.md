# 0009: Events, fan-out and the audit log

- **Date:** 2026-11-12
- **Status:** Decided
- **Spec sections:** 4.16, 5.6, 6.2, 6.3, 6.4, 6.12

## Question

Walking-skeleton step 4 (`coldline-events` and the audit log) raised questions that spec 4.16, 5.6, 6.2 to 6.4 and 6.12 do not settle:

1. Spec 6.3 says the audit schema's "database role can only insert". Which role owns the schema, and who installs it?
2. What does an event row hold? Spec 5.6 says an event carries the envelope and sometimes the body.
3. Spec 4.16 says the audit log "also records sensitive reads and every permission decision that types mark for auditing". Types cannot mark anything until the plugin SDK exists. What does step 4 audit?
4. Spec 6.3 partitions events by day. Who creates the partitions, and when?

## Decision

Aaron chose:

1. **A separate owner role.**
   - The `audit` schema belongs to `coldline_audit`, a role that cannot log in.
   - An administrator's connection installs and upgrades the schema with `coldline_store::install_audit`. The setup CLI (step 6) will run it.
   - The server's own role may only call `audit.append`, a function that adds one row and extends the org's chain. It cannot read, change, delete or own audit rows, and cannot grant itself the right to.
   - The store refuses to start if the schema is missing, older than it needs, or open to its role in any other way.
2. **Minimal event rows.**
   - Each row holds the sequence number, time, kind, actor, object id, type, version, `acl_root`, the object's path, the principal changed (for directory events), and whether the change may alter access.
   - The envelope and body are read when the event is delivered. Filtering therefore always uses current access, and the log never holds content.
3. **Writes now, reads later.** Every committed write is audited from step 4. Sensitive reads, and the permission decisions that types mark for auditing, arrive with the plugin SDK, which is where types gain that mark.
4. **Daily partitions, created on demand.** The store makes sure that yesterday's, today's and tomorrow's partitions exist before a write, and remembers the days it has checked. A background job will drop partitions older than 30 days. It arrives with the job queue.

Decided in the implementation, within the spec and the answers above:

- **One audit row for each event.**
  - Both are written in the write's own transaction, with the same sequence number.
  - The audit action is the event kind.
  - Audit details hold ids, roles, field names and policy values, never content. An update records which fields changed, not what they say. A grant's reason is recorded, because spec 4.10 makes it part of the grant.
- **A commit that changes several objects adds one event per object**, for example when a trash or restore takes a whole subtree. Each event has its own sequence number, and clients apply events by (object id, version) (5.6).
- **Notifications.** `NOTIFY` carries the org id and the new sequence number (6.4). A subscriber also looks for new events every 30 seconds, and after the listening connection is reopened, so a lost notification only delays delivery.
- **What may change access.** Events are marked as reaching a subtree or the whole org when they may change who can see what:
  - **A subtree:** grants, revocations, inheritance switches, ownership transfers and moves.
  - **The whole org:** group membership, disabling or enabling a user, an org role's verbs, and plugin roles.
- **Scopes.**
  - A container scope is the container and everything below it, live or in the trash.
  - An object scope is the one object.
  - Windows ("the last 500 messages") arrive with the apps that define them.
  - The directory scope arrives with the protocol in step 5. Until then, directory events are not delivered, but they still trigger the access checks below.
  - A scope whose object the user cannot see is refused as "not found" (decision 0008).
- **Access changes.**
  - When an event may have changed access to anything in a subscriber's scopes, the subscriber works out again what the user can view there. It tells the client what was gained and what was lost, as object ids (spec 5.5's `accessChanged`).
  - An object that moves out of every scope but is still viewable is not "lost". The client receives the move event and sees where the object went.
  - A grant that lapses (decision 0008) has no event, so each subscriber also sets a timer for the user's next lapsing grant.
- **Catch-up.**
  - A client that reconnects gets a fresh snapshot of every scope in two cases:
    - its cursor is 0, unknown, or older than the log;
    - access may have changed since the cursor, through an access-changing event or a lapsed grant.
  - Otherwise the events after its cursor are replayed. Either way, a caught-up marker follows.
  - Every batch of events carries the sequence number it runs up to, even when every event in it was filtered out. The client's cursor therefore reaches its own writes (5.6, "Consistency").
- **Disabled users.** A disabled user's open subscription is told that everything is lost. New subscriptions are refused. Ending the connection itself is device revocation, step 6.
- **Verifying the chain.** `audit.verify(org)` returns the first row that does not match its contents or its predecessor. It is for the Auditor and for tests, and is not granted to the server. A database superuser could still remove the newest rows and rewrite the chain head. The daily export of the latest hash to the Auditor (6.12) catches that. It arrives with the Auditor's tools.

## Why

- A role that cannot log in, and owns everything in the schema, is the simplest arrangement in which no server bug can alter the log. The append function makes "insert only" exact: a row can only be added as the next link of the chain.
- Events without content keep the log small. They also mean that nothing a user has lost access to can be read back from it.
- Working out visibility again whenever an event may have changed it, rather than tracking each grant's effect, is what makes the step 4 test hold across grant changes, group changes and moves alike.
- A snapshot on reconnect after any access change is conservative but always correct. The server cannot know what a disconnected client still holds.

## Consequences

- Spec 4.16, 5.6, 6.2, 6.3, 6.4 and 6.12 are updated in the same change, and section 12 gets a row.
- The step 4 test (`crates/coldline-events/tests/subscribers.rs`) runs random histories with four subscribers. After every operation it checks three things against `can()`:
  - each event delivered was for an object the user could view;
  - each gained object can be fetched;
  - each client holds exactly what it may see, at the current version.
- Visibility is worked out in PostgreSQL for each batch of events. Spec 6.4's per-session cache of readable boundaries is an optimisation for later, measured against this.
- Later work: the job queue drops old partitions and audits lapsed grants; the plugin SDK adds audited reads; step 5 adds the directory scope; the Auditor's tools add the daily hash export.
- Test databases now need the audit schema installed as a superuser, as production will.
