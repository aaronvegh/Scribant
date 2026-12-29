# 0010: Protocol, sign-in and mutations (step 5)

- **Date:** 2026-11-13
- **Status:** Decided
- **Spec sections:** 4.2, 5.2, 5.3, 5.5, 5.6, 5.7, 6.2, 6.3, 6.12

## Question

Walking-skeleton step 5 (`coldline-proto` and `coldline-server`) raised questions that spec 5.2 to 5.7 does not settle:

1. Enrolment is step 6. How do devices exist at step 5?
2. How much of spec 5.7 does `objects.mutate` cover now?
3. Spec 5.3 binds the signature to the TLS exporter "when TLS ends at the Coldline server". Which TLS modes does step 5 build?
4. What does the `directory` scope hold before directory sync and visibility rules exist?
5. Is the generated Cap'n Proto code built at compile time or checked in?
6. How is the server configured?
7. When one mutation in a batch is refused, what do the others return, and what is kept?
8. Spec 5.7 says an update conflicts only if a field it changes has changed since its base. What about the other operations?
9. Spec 5.5 shows a fuller schema than step 5 builds. How are methods numbered?
10. Spec 5.7 has the client generate the ids of objects it creates, but spec 4.2 says the server sets the id. Which is right?

## Decision

Aaron chose:

1. **Add devices directly.** The store records an active device for a user; only an Owner or Admin may. Enrolment (step 6) will call the same function once a device has proved itself.
2. **All of spec 5.7 for the operations that exist.**
   - `mutate` covers create, update, move, trash, restore, transition, grant, revoke, inheritance switches and ownership transfer.
   - Each mutation has a client-chosen id. Its result is kept for 7 days.
   - A batch holds at most 100 mutations and applies all or nothing.
   - Conflicts are found per property (point 8).
   - `link` and `unlink` arrive with links; `invoke` arrives with the plugin SDK.
3. **Both TLS modes now, both tested.**
   - **Built-in:** the server ends TLS 1.3 itself (rustls), and the signature covers the TLS exporter.
   - **Proxy:** the server listens in plain HTTP behind a TLS proxy, and the signature has an empty exporter part.
4. **Simple rules now.**
   - Every active member sees every user and group of the org, their own group memberships (direct and nested) and their own org roles.
   - The navigation tree is every live container the member can view.
   - A disabled user sees an empty directory.
5. **Checked in, and checked by CI.** The generated Rust is committed in `coldline-proto/src/generated`. `scripts/gen-capnp.sh` regenerates it. The Cap'n Proto CI job runs it with `--check` and fails if the committed code is stale. Building needs neither `capnp` nor `capnpc-rust`.
6. **A TOML file, with environment overrides.**
   - The server runs as `coldline-server --config <file>`.
   - A `COLDLINE_*` variable overrides one setting, such as `COLDLINE_LISTEN` or `COLDLINE_TLS_MODE`.
   - Unknown keys and unknown `COLDLINE_*` variables are errors.
7. **"Not applied".**
   - The refused mutation's result is kept for 7 days, so a resend gets the same refusal.
   - The others return `notApplied(blockedBy)` and are not kept, so the client may fix the batch and send them again.
8. **The same rule for every operation, per property.** Each operation changes named properties:
   - update: the body fields it names (`body.<field>`);
   - move: `parent`;
   - trash and restore: `state`;
   - transition: `lifecycle_state`;
   - ownership transfer: `owner`;
   - inheritance switch: `inherits`.

   A mutation conflicts only if a property it changes was changed after its base version.
9. **The spec follows the schema.** Methods are numbered in the order they are built, and never renumbered. Spec 5.5 shows the real schema, and says which methods come later.
10. **The client chooses the id, unique within the org.**
    - The server requires a UUIDv7, and refuses one already used in the org.
    - Object keys become (org, id). A collision with another org's object therefore neither fails nor reveals that the object exists.
    - Spec 4.2 changes to match.

Decided in the implementation, within the spec and the answers above:

- **The sign-in message.** The device signs, with ECDSA P-256 (DER signature):
  - the context `coldline-sign-in-v1` and a zero byte;
  - the org id and the device id, 16 bytes each;
  - the nonce, then the exporter, each with a 4-byte big-endian length.

  The exporter is 32 bytes, with the label `EXPORTER-coldline-sign-in-v1` and no context. The challenge carries `tlsBinding`, which says whether the exporter is included. The server always checks with its own exporter value, never one the client sends. A signature made on another connection, or relayed, therefore fails.
- **The Gate.**
  - A nonce is used at most once, whatever the outcome.
  - Every failure answers only "refused". After three failures the connection is closed.
  - One connection signs in once.
  - The org comes from the host name of the WebSocket request; an unknown host gets HTTP 404 before any RPC.
- **Sign-in before a permission context.** Three store calls take no permission context, because they run before anyone is signed in:
  - `org_for_host` reads `org_hosts`, which is readable without an org, because host names are public;
  - `device_for_sign_in` returns the key of an active device whose user is active;
  - `signed_in` runs after the signature is checked. It checks again that the device and user are active, records `last_seen`, and writes an audit row `sign_in`.

  Sign-in makes no event, because nothing anyone sees has changed. So audit rows and events no longer always share a sequence number. Every event still has exactly one audit row.
- **Host names** move to an `org_hosts` table, so that an org can have more than one. They are stored in lower case and checked as DNS names.
- **Mutation results.**
  - Spec 5.7's four results gain `notFound`: the object does not exist or the user cannot see it. This keeps "denied" for objects the user can see (decision 0008).
  - `committed` carries the object's new version and the event's sequence number (0 if nothing changed), and the new grant's id for a grant.
  - A conflict's `current` object is read after the batch is undone, as the user may see it. It is left out if they cannot view the object.
  - A mutation id used by another user is refused as invalid, and nothing else is said.
- **Conflict records.** Each event that makes a new version records the properties it changed (`events.properties`). A change based on a version whose events are no longer in the log (30 days) conflicts, since nothing shows what changed.
- **Sync deliveries.**
  - The directory is part of every sync, not a scope the client names. It is sent first, and again whenever an event may have changed it and it has changed. Such events are a person, group or org-role change, a change of access, or a change to a container.
  - Snapshots and event batches are split to stay under the frame limit. A part that is not the last brings `upTo` only to its own last event.
  - A body over 64 KiB is sent as omitted ("changed to version n", spec 5.6). `get` sends bodies up to 512 KiB inline. `readBody` returns larger ones in 512 KiB parts, at a stated version.
  - `objects.list` returns 200 children a page, oldest first, with `after` for the next page.
- **Limits.**
  - A session may have 64 calls in flight (configurable). More are refused as overloaded (spec 6.2).
  - Pings go every 30 seconds by default (5 to 60 allowed); two missed pings end the connection.
  - The TLS handshake must finish within 10 seconds.
- **Fuzzing.**
  - `coldline-proto` fuzzes frame decoding and reading an object.
  - `coldline-server` fuzzes a whole connection, both from the Gate and from a signed-in session. It runs against a real PostgreSQL, not a mock. Seeds are recorded from a scripted real session.
  - CI runs every target for two minutes on every change to the Rust they fuzz (`scripts/fuzz.sh`, [0023](0023-fuzzing-when-rust-changes.md)).
- **`p256` 0.14.** `p256` 0.13 depends on `crypto-bigint` 0.5, which has advisory RUSTSEC-2026-0387. The server only verifies signatures over public data, so the advisory does not reach it. Even so, the workspace uses 0.14 rather than an exception in `deny.toml`.
- **Telemetry.** Logs go to standard error through `tracing`. If `otlp_endpoint` is set, traces are exported with OpenTelemetry over OTLP/gRPC (spec 6.12).

## Why

- Each answer keeps the step's test meaningful: a client signs in with a real device key over a real WebSocket, in both TLS modes, and syncs from PostgreSQL. Nothing is stubbed.
- Client-chosen ids are what spec 5.7's offline outbox needs. Keying objects by (org, id) keeps that from becoming a way to probe other orgs.
- Per-property conflicts follow spec 5.7's rule for updates. Applying it to every operation means, for example, that a rename and a move made at the same time from the same base both succeed.
- Binding to the exporter value the server computes itself, not one the client reports, is what makes the signature worthless on any other connection.

## Consequences

- Step 6 adds `Gate.enrol @2`, enrolment codes, the org signing key, `/.well-known/coldline` and revocation, which ends live sessions. Until then a device's access ends when its user is disabled, which every store call checks.
- A body near the 1 MiB body limit (spec 4.4) cannot be sent in a `create` or `update`, because the frame limit is also 1 MiB. Reading such a body works, in parts. **Open question for Aaron:** lower the body limit, or add a way to upload large bodies.
- Spec 4.2, 5.2, 5.3, 5.5, 5.6, 5.7, 6.3, the audit rule and section 12 change in the same change as this record.
