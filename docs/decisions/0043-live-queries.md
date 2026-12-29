# 0043: Live queries: topics marked by the engine, one pass per burst, only changed results sent

- **Date:** 2026-11-15
- **Status:** Decided. Aaron left the technical choices to Claude.
- **Spec sections:** 9.2, 9.4

## Question

Phase 1 step 12 begins with live queries: "screens subscribe to live queries on the core … the core runs them against the local database and sends updated results through Tauri events whenever the data changes" (spec 9.2). Until now, the core raised a bare `Change` ("objects changed") and each screen read its data again. The spec does not say:

- which queries can be live, and which cannot;
- how the core knows which queries a change touches;
- how a burst of changes, such as a sync catching up, is kept from sending a result per change;
- how the UI hears a result without missing one sent while its watch is starting;
- how the step's done-criterion, "the app's own tests pass in CI on the Mac runner, including live queries updating under sync", is met when the Mac runner has no PostgreSQL.

## Decision

### What can be watched

`watch(account, query)` returns a watch id and the query's first result. `unwatch(account, id)` stops it. A query is one of:

- `account`: the connection, the cursor and the counts;
- `directory`;
- `children` of a container, with or without the trash;
- one `object`;
- the `annotations` on an object that the user can see;
- the `outbox`, the `uploads` and the `notifications`.

Each runs against the local store with the user's pending changes shown, exactly as the one-off reads of the same name do, so a screen sees the same thing either way.

**Queries that need the server are not live:** the grants on an object and search ask the server, which the core cannot rerun on each local change. The UI asks for them when it needs them. Presence keeps its own `watchPresence` (decision 0036), since it is a stream from the server, not a read of the store.

### How a change reaches a query

- The engine already raises a `Change` for everything it applies. Each `Change` now also marks a **topic**: account, directory, objects, outbox or uploads. A notification arriving marks objects.
- Each query names the topics it reads. For example, `children` reads objects and the outbox, because a pending change in the outbox alters what it shows; `account` reads the account and the outbox, for its pending count.
- The registry lives with the account, on the account's own thread (decision 0027), so it needs no locks. It is dropped with the account, and its watches with it.

### One pass per burst, and only changes are sent

- After a topic is marked, the core waits **8 ms**, then reruns every query on a marked topic once. A sync batch that applies a hundred events is one pass, not a hundred. The wait is well inside the 50 ms budget for a sent message to show (spec 9.4).
- A result is sent as `Change::Live { account, watch, result }` **only if it differs** from the last result sent for that watch. A change that does not affect a query, such as a notification level set on a space when a screen shows the root's children, sends nothing.
- An account holds at most **256** watches. A bad id is refused when the watch is made, not when it runs.

### The UI side

- `apps/client/src/live.ts` keeps one listener for every watch. It starts listening **before** it calls `watch`. A result that arrives before `watch` has returned its id is kept, and replaces the first result when the id is known, so no update is lost in that gap.
- Screens that watch the same query on the same account share one watch. The last to stop unwatches it, including a watch stopped before it returned.
- A watch that fails to start is reported to its subscribers, and the next subscriber tries again.
- `useLive(account, query)` is the React hook on top. It gives `loading`, `ready` with the value, or `failed` with the error. A `null` query watches nothing, for a query that waits on another (such as the root's children waiting on the directory). The account screen now reads its directory, spaces and outbox through it.

### How the done-criterion is met

The step's test has two halves, run where each can run:

- **Live queries updating under sync** are proved by the client core's test (`crates/coldline-client-core/tests/live.rs`). It runs the core as the app does, against a real server and a real PostgreSQL (CLAUDE.md, rule 4), in CI's Linux job. The test checks that the first result comes back with the watch, a local change shows as pending and then final, a change made elsewhere arrives by sync, a change that leaves the result alone sends nothing, unwatching stops delivery, and the limit and id checks hold.
- **The app's own tests** run in CI. `pnpm --filter @coldline/client test` checks the UI's manager against a stand-in bridge: the first result and each change, a change sent before its watch returned, shared watches, a watch stopped while starting, a watch that fails, and an account removed. The Mac runner's job builds the app with the generated bridge, so the commands the UI calls exist with the types it expects.

The Mac runner has no PostgreSQL and no Docker, so the under-sync half cannot run there without faking the server, which rule 4 forbids.

## Consequences

- Screens hold no copies of core data to refresh. They subscribe, and the core sends what changed. Step 12's shell and every app from step 13 on are built this way.
- Adding a query means adding a variant, its topics and its evaluation in `coldline-client-core/src/live.rs`. The bridge is regenerated from it.
- A topic is coarse. A change to any object reruns every objects query on that account. The 8 ms gathering and the result comparison keep this cheap at Phase 1 sizes. Finer topics, such as by container, can come later without changing the UI's side.
