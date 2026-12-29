# 0018: The gate scenario in CI (step 8)

- **Date:** 2026-11-13
- **Status:** Decided
- **Spec sections:** 4.10, 5.5, 5.6, 5.11

## Question

The plan's step 8 reads: "Two Macs, two users and a restricted container: one user sees the object and the other does not; removing a grant makes it vanish live. Done when it runs in CI on every merge." CI has one Mac. How is "two Macs" run on every merge?

## Decision

**Aaron chose: two devices are two client instances on one machine, each run as the app runs it, with its own data folder and keystore, against one real server and PostgreSQL.** The test is `crates/coldline-client-core/tests/gate.rs`. It runs in the Linux job on every pull request and every push to `main`.

On two physical Macs, the same scenario is checked by hand with the signed app before a release, as Spike 3 was ([0013](0013-collaborative-editing.md)).

**The scenario:**

1. Ada, the Owner, invites Bob, and each enrols a device.
2. Ada creates a space she shares with Bob, and a restricted space, with inheritance off (spec 4.10).
3. Once Bob's device has caught up, it holds the shared space and not the restricted one.
4. Ada grants Bob Viewer on the restricted space, and it appears on his device.
5. Ada lists the space's grants, finds Bob's and removes it. The space vanishes from Bob's device and is deleted there (spec 5.11); the shared space stays.
6. Bob's device reaches the server through a proxy that counts connections. The count does not change after he is first live, so steps 4 and 5 arrived over his open connection, not by reconnecting and syncing again.

**What it needed.**

- **`objects.grants(id)`** (spec 5.5). It returns the grants made on an object itself, as `GrantRecord`s, and needs `view` on the object, as `Store::grants_on` does. Without it a client cannot remove a grant it did not make itself, because a grant's id is otherwise known only from the result of the mutation that made it. Any sharing UI needs it too. The server's connection fuzzer reaches it like every other `Objects` method.
- **Client core:**
  - `Account::grant`, `revoke` and `grants`;
  - a `restricted` flag on `create_space`;
  - `inherits` on `ObjectView`.
- **Engine:** `grants` is the first request that needs the server rather than the local store. The engine keeps the session's `objects` capability while signed in and runs such requests as tasks on the account's thread (`AccountHandle::call_async`). Offline, they fail with a network error.
- **App:** the commands `grant`, `revoke` and `grants` are added to the bridge. There is no UI for them in Phase 0.

## Why

- Automating the real app on two Macs in CI would need:
  - **A second runner:** a second self-hosted runner, and coordination between machines within one job.
  - **A user session for the keychain:** runners that run inside a logged-in user session. The CI runner's service session has no data protection keychain at all, so the signed app cannot store its keys there.
  - **UI automation:** driving the app through the accessibility APIs, because Tauri has no WebDriver support on macOS.

  That is several days of work, for a test likely to be flaky.
- What the scenario is about runs entirely in the server and the client core:
  - permission-filtered fan-out;
  - access changes delivered live;
  - lost objects deleted.

  The app layer above it was checked by hand on a Mac at step 7: signed, with a Secure Enclave key.
- The test fails when it should. With lost access ignored in the client, it times out waiting for the restricted space to vanish from Bob's device.

## Consequences

- Spec 5.5 lists `objects.grants`.
- The two-Mac manual check joins the release checklist when one exists (spec 11).
- If a second Mac runner is ever added, the scenario can run across machines with the same test, by pointing each client at the shared server.
