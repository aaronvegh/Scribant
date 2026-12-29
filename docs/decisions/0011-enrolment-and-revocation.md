# 0011: Enrolment, the org signing key and revocation (step 6)

- **Date:** 2026-11-13
- **Status:** Accepted (2026-11-13), with the two conditions in points 2 and 4. Aaron left the technical and security choices to Claude, who reviewed each point before accepting it.
- **Spec sections:** 2.3, 5.2, 5.3, 5.5, 6.3, 6.5, 6.9, 10.1, 10.3

## Question

Walking-skeleton step 6 is enrolment, the setup CLI and revocation. The spec leaves these questions open:

1. What does the org signing key sign, so that a client can check "the pinned org key" on every connection (spec 5.2, 5.3)?
2. Where is the org signing key kept, before a KMS or Vault exists (spec 6.5)?
3. What does an enrolment code look like, and how is it stored?
4. What does the new device sign to enrol, and is attestation checked?
5. What do the setup CLI and `coldline admin` do at this step?
6. How does revoking a device end its live sessions "immediately" when it may be signed in to another server node?
7. What happens to devices and codes when a user is disabled?
8. What if the first Owner's code expires, or every Owner loses their devices?
9. How is the Secure Enclave key built and tested, given that only a signed app can store one?

## Decision

1. **The server signs every challenge with the org key.**
   - The client sends 32 random bytes with `challenge(clientNonce)`.
   - The server answers with the org's public key and its signature over: the context `coldline-server-proof-v1` and a zero byte; the org id; then the client nonce, the server nonce and the TLS exporter, each with a 4-byte length.
   - The client compares the key with the one it pinned, and checks the signature. If either fails it does not connect (`OrgKeyMismatch`) and should alert the user.
   - At enrolment, the key's SHA-256 fingerprint must equal the one the user confirmed from `/.well-known/coldline`, before the code is sent.
   - Behind a TLS proxy the exporter part is empty, so the proof is fresh but not bound to the connection. That is the same limit sign-in already has there (decision 0010).
2. **A master key file seals each org key.**
   - The instance master key is 32 random bytes, written as hex to a file that only its owner may read. The server refuses a file that others can read.
   - `coldline master-key create` writes it, and never replaces one.
   - Each org's P-256 signing key is sealed with AES-256-GCM under the master key. The seal also covers the org id, so a sealed key copied to another org's row does not open.
   - The sealed form starts with a version byte. A KMS, Vault or passphrase-protected key can replace the file later (spec 6.5).
   - There is one key per org; rotation (spec 5.2) arrives later.
   - **Phase 0 only.** Spec 6.5 lists a *passphrase-unlocked* key file for self-hosting. This file has no passphrase, so the server's user, and anyone with that user's access, can read it. Before any real deployment, a passphrase, KMS or Vault replaces it.
3. **Codes are 20 symbols of Crockford base 32.**
   - That is 100 random bits, shown as `XXXXX-XXXXX-XXXXX-XXXXX`.
   - Reading ignores case, hyphens and spaces, and treats `O` as `0` and `I` and `L` as `1`.
   - Only a SHA-256 hash, with a context string, is stored.
   - A code is single-use and valid 72 hours. Issuing a new code for a user withdraws their unused one.
4. **The device signs to prove it holds the key.**
   - The message is the context `coldline-enrol-v1` and a zero byte, the org id, then the challenge nonce and the TLS exporter.
   - `Gate.enrol` refuses with the same "refused" whatever is wrong, and each failure counts towards closing the connection after three.
   - The device then signs in as usual, with a new challenge.
   - **Attestation is not sent or checked yet.** The key kind (hardware or software) is what the client says. A key kind counts as verified only when an attestation is stored, and until then anything that shows it, such as a device list, says it is claimed. No admin is told "hardware" on the client's word. Checking App Attest and the other attestations arrives with the policy that needs it ("hardware keys only", spec 10.2). Until then, no policy asks for approval or limits devices, which matches every default in spec 10.2.
5. **The CLI sets up; `coldline admin` waits for the admin work.**
   - `coldline` runs on the server's machine with the server's configuration file. It has `install-audit`, `master-key create`, `setup` and `owner-code`. `install-audit` installs or upgrades the audit schema as a database administrator (decision 0009). The administrator's URL comes from `COLDLINE_ADMIN_DATABASE_URL`, so its password is never on a command line.
   - `setup` creates the org, its signing key and its first Owner. It prints the Owner's code, its expiry and the key's fingerprint.
   - Invitations, device lists and revocation are over RPC: `Session.devices` (`list`, `revoke`) and `Session.admin` (`invite`, `issueCode`), each checked by the store.
   - `coldline admin` (spec 10.1) needs an enrolled device for the CLI itself. It is left for the admin work rather than built half-way.
6. **Each server follows its orgs' events.**
   - A signed-in session registers its device and the org's sequence number at its sign-in.
   - For each org with sessions on a server, one task wakes on the org's events through the hub, which listens to PostgreSQL. A revocation on any node therefore reaches every node.
   - When an event since the last check is `device_revoked` or `user_disabled`, the task asks the store which of its devices may no longer sign in.
   - Those sessions refuse further calls, and every sync listener gets `deviceRevoked`. The connection then closes, within 5 seconds.
   - Because sign-in reads the sequence number after locking the device row, a revocation committed during sign-in is not missed.
   - `Store::revoked_among` is the fourth call without a permission context, after the three of decision 0010. It is the server checking its own sessions, and reads only whether devices may still sign in.
7. **Disabling a user revokes all their devices and withdraws their codes** (spec 10.3: "every device revoked"). Re-enabling them does not bring either back: their devices enrol again.
8. **`coldline owner-code`** issues a new code for an active Owner, from the server's machine. The audit log records it with no actor and `on_host`, as it does the code from `setup`. Anyone with the server's machine and database could do more than this already. For anything less than every Owner being locked out, account recovery stays with Owners and Admins in the org (spec 2.3).
9. **`coldline-client-core` gets the key module of decision 0005.**
   - The key is in the Secure Enclave, usable after first unlock, with no user-presence check (decision 0004).
   - A permanent key is kept in the data protection keychain under a label, and an optional access group.
   - An unsigned program cannot store one: the system answers `errSecMissingEntitlement`. This was checked on this Mac. Tests therefore use a key that is not stored, and still sign with the real Secure Enclave.
   - The Mac CI runner runs those tests. Storing the key is tested in the signed app at step 7.
   - A `SoftwareKey` stands in on other platforms, and the server records it as a software key.

Also decided in the implementation:

- **`/.well-known/coldline`** returns the org id, name, protocol versions, the WebSocket URL and the signing key's fingerprint. The file service URL arrives with files.
- **Client trust.** The client trusts the system's certificate authorities, plus any the user adds for a self-hosted server with its own authority. It speaks TLS 1.3 only.
- **Keys are unique.** A public key enrols once per org. The same key again, for any user, is refused, so a revoked device's key never returns.
- **Schema numbering** follows decision 0010:
  - `Gate.enrol @2`;
  - `Session.devices @2` and `Session.admin @3`;
  - `SyncListener.deviceRevoked @6`;
  - `challenge` gains a parameter and two results.

## Why

- **The challenge proof.** The pinned org key protects against a server with a valid certificate that is not the org's: a mis-issued certificate, or a TLS-intercepting proxy. A key the client never sees used would protect nothing. Signing each challenge, with the client's nonce, is the smallest way to use it on every connection.
- **The master key file.** It needs no service that Phase 0 does not have. It is weaker than the passphrase-unlocked file spec 6.5 lists, hence the Phase 0 limit in point 2. Binding the seal to the org id keeps a database-only attacker from moving keys between orgs.
- **Watching events.** It reuses the fan-out that already crosses nodes, rather than adding a second channel. It costs one small query per org per burst of events on each node.
- **The enclave tests.** They use the real Secure Enclave rather than a stand-in, so the server's check of an enclave signature is proven on real hardware.

## Consequences

- **Before any real deployment:** the master key moves to a passphrase, KMS or Vault (point 2).
- **The admin work:** builds `coldline admin` (point 5), and its device list shows unattested key kinds as claimed (point 4).
- **Step 7:**
  - stores the key in the signed Mac app;
  - deletes it, with the local data, on `deviceRevoked`.
- **Spec changes** in the same change as this record: 5.2, 5.3, 5.5, 6.3, 6.5, 6.9, 10.1 and section 12.
