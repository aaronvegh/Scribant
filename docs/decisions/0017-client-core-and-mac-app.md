# 0017: The client core and the Mac app (step 7)

- **Date:** 2026-11-13
- **Status:** Decided
- **Spec sections:** 5.4, 5.6, 5.7, 5.11, 5.13, 6.12, 9.1, 9.2

## Question

How the client core keeps its local store, outbox and sync, how the React UI reaches it, and how the Mac app is built and signed, so that the app works offline and catches up on reconnect (Phase 0, step 7).

## Decision

**Local store (spec 5.11).**

- One SQLCipher database per account, through `rusqlite` 0.42 with SQLCipher 4.20 built from source (SQLite 3.54.1). On Apple platforms SQLCipher uses CommonCrypto; on Linux, OpenSSL's `libcrypto`.
- Each account has a folder named by a random local id, which says nothing about the org. The database's random 32-byte key is in the data protection keychain, readable after first unlock, on this device only, never synchronised. The device key is in the Secure Enclave under a label made from the same id.
- The database is opened with the raw key, `cipher_memory_security` on, WAL and foreign keys. It holds the account record with the pinned org key, the cursor, the directory, the held scopes, the objects with their ancestors, and the outbox.
- `rusqlite` 0.42 is needed for RUSTSEC-2026-0459 (uninitialised memory returned with a crafted WAL file). Every SQLCipher before 4.20 is affected. sqlx 0.9 blocks the upgrade although Coldline never builds its SQLite driver: Cargo puts optional dependencies named by weak features into the lockfile and checks their `links` there. A stand-in for `sqlx-sqlite` in `third_party/sqlx-sqlite-stub`, applied with `[patch.crates-io]`, removes the conflict. It refuses to compile, so turning on sqlx's SQLite support fails loudly. Remove it when sqlx allows `libsqlite3-sys` 0.40 or later.
- SQLCipher's crate declares SQLite's public-domain dedication (`blessing`) and libtomcrypt's `WTFPL`. Aaron agreed to allow both for that crate only (`deny.toml`).

**Outbox (spec 5.7).**

- A change is written to the outbox and shown at once, marked pending. Batches hold at most 100 changes, and at most one per object.
- A later change to the same object waits for the earlier one. When the earlier one commits, the later one is rebased on the version it produced. Without this, the second edit of a field from the same base would conflict on the server.
- A committed change is final once the cursor reaches its sequence number.
- A refused change is never sent again, and it blocks the changes that build on it. The user discards it, or, for a conflict, sends it again on top of the current version ("keep mine").

**Sync engine (spec 5.4, 5.6, 5.13).**

- **Threading:** each account runs on its own thread, with a single-threaded Tokio runtime and a `LocalSet`, because Cap'n Proto objects are not `Send`. The UI reaches it through a handle that runs closures on that thread.
- **Sync:** the client syncs from its cursor with the scopes it already holds, and adds the org root's scope once the directory names it. Objects it gains access to are fetched. A move rewrites the paths of its descendants.
- **Reconnecting:** reconnects back off from 1 to 60 seconds with jitter between 50% and 100%. Back-off starts again from 1 second after a successful sign-in.
- **Revocation:** a revoked device's live session is told so. The engine deletes the account's database, the database key and the device key, and the account leaves the list. A device revoked while offline has its next sign-in refused, and shows that.

**Bridge (spec 9.1).**

- The UI calls the core only through `@coldline/bridge`, which is generated.
- The Tauri commands are declared once, in a `commands!` macro in `apps/client/src-tauri/src/commands.rs`. From each declaration the macro makes:
  - the Tauri command;
  - its registration;
  - a description, from which a generator writes `packages/bridge/src/generated.ts`. The file holds a typed function per command and the change event, plus every type they use, from `ts-rs`.
- The output is checked in. A test on the Mac CI runner fails when it is out of date; `scripts/gen-bridge.sh` writes it again.
- `tauri-specta` was not used: it has been a release candidate for more than two years.

**The Mac app.**

- **Crate:** `coldline-app` in `apps/client/src-tauri`, a thin shell over `coldline-client-core`. It is for Apple platforms only, so the Linux CI jobs leave it out.
- **Signing and sandbox:**
  - The app is sandboxed, with outgoing network access only. Sparkle's installer is reached through two Mach services allowed as temporary exceptions ([0050](0050-signing-and-updates.md)).
  - It carries the keychain entitlement, which needs a provisioning profile.
  - `scripts/mac-app.sh` finds the team's Mac profile for `com.innoveghtive.Coldline`, checks it covers this Mac, signs with a certificate in it, and checks the result. Neither the profile nor the identity is committed.
  - An unsigned build starts but cannot enrol.
- **Local network:** `NSLocalNetworkUsageDescription` is set, for servers on the office network ([0013](0013-collaborative-editing.md), finding 6).
- **Skeleton UI:** the Phase 0 UI is a skeleton: enrol with the fingerprint check, connection status, spaces (create, rename, trash, restore), and pending and refused changes. It reads every value from `@coldline/tokens`. The shell of spec 9.6 replaces it.
- **Logging:** the app logs with `tracing` to standard error. It exports traces with OpenTelemetry only when `COLDLINE_OTLP_ENDPOINT` names a collector. By default nothing about the user leaves the device.
- **Advisory:** RUSTSEC-2024-0370 (`proc-macro-error`, unmaintained, not vulnerable) is ignored. It is a build-time macro reached only through Tauri's GTK backend for Linux, which Coldline does not ship (spec 9.3).

**Trying it.** `scripts/dev-server.sh` runs a local server for trying the app. It sets up its own PostgreSQL in Docker, its own certificate authority, and an org with its Owner invited, all in `.dev/`, which is not committed. It is not a deployment (spec 6.9).

## Why

Step 7's test, from `crates/coldline-client-core/tests/sync.rs`, runs the client as the app does, against a real server and PostgreSQL. A TCP proxy between them is cut to take the client offline. The tests check:

- **Online:** changes flow both ways.
- **Offline:** creates and edits, including an edit to an object created offline, are shown at once as pending and queued.
- **Reconnect:** the client catches up on what changed meanwhile, including a trash, and sends its queue; both sides end the same.
- **Restart:** started again with no network, it has everything, and resumes from its cursor.
- **Conflict:** a conflict waits for the user, and "keep mine" wins.
- **Revocation and removal:** revocation and removing an account delete the data and keys.

The suite passed five runs in a row. The unit tests cover the outbox's rebasing and blocking, the store's idempotence and moves, and the keystore.

## Consequences

- Spec 5.7, 5.11 and 9.1 record the decisions above.
- Org policy for offline caching and the wipe after a time without connecting (spec 5.11) arrive with the admin policies; cached files arrive with files (5.9).
- Accounts on iOS (Phase 3) use the same core. The Notification Service Extension needs the device key in a shared access group (spec 5.10). `EnclaveVault` and `KeychainSecrets` already take one.
- Step 8 (the two-Mac gate scenario) builds on the same app, `scripts/mac-app.sh` and `scripts/dev-server.sh`.
