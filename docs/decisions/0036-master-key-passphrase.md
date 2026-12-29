# 0036: The master key is locked with a passphrase kept apart from it

- **Date:** 2026-11-14
- **Status:** Decided. Aaron left the technical choices to Claude.
- **Spec sections:** 6.5, 6.9

## Question

Decision 0011 kept the instance master key in a file with no passphrase, for Phase 0 only: "before any real deployment, a passphrase, KMS or Vault replaces it". Phase 1 step 10 makes the first real deployment, so the key must leave its bare file. The plan's starting point is Argon2id over a passphrase, unlocked at start, with the passphrase read from a file only the server can read, or typed in. The spec does not say:

- the file's format, or the cost of the key derivation;
- where the passphrase comes from when the server starts unattended, as a container does;
- how the passphrase is changed;
- what happens to key files without one.

## Decision

**The key file is text, locked with Argon2id and AES-256-GCM.** It has five lines: a format line (`coldline-master-key 2`), the cost, the salt, the nonce, and the sealed key.

- Argon2id over the passphrase and the file's random 16-byte salt gives a 32-byte key. That key seals the 32-byte master key with AES-256-GCM.
- The seal also covers the format, cost and salt lines. Lowering the cost, or changing the salt, makes the file fail to open.
- New files cost 64 MiB of memory, three passes and four lanes, RFC 9106's second recommended setting. A file asking for less than OWASP's minimum (19 MiB), or for more than 1 GiB, is refused, so a damaged file cannot demand gigabytes of memory.
- The file, like the passphrase file, must be readable by its owner only. The server refuses either one if others may read or write it.

**The passphrase comes from a file named in the configuration:** `master_key_passphrase_file`, which is required.

- In the Compose package it is a Docker secret, outside the data volumes. The key file itself lives in a volume and goes into backups.
- The whole file is the passphrase, less one final line ending.
- A new passphrase needs at least 16 characters. The Compose package's setup generates a random one.
- The server reads it at start, unlocks the key, and drops it from memory. Nothing is typed in: a container must restart unattended.

**Commands:**

- `coldline master-key create <file> --passphrase-file <file>` writes a new key.
- `coldline master-key change-passphrase <file> --passphrase-file <old> --new-passphrase-file <new>` locks the same key with a new passphrase. The new file is written beside the old one and renamed over it. The key does not change, so nothing sealed with it needs sealing again.

**Files without a passphrase are no longer read.** No real deployment holds one. The development script stops with a message to start again if it finds one.

## Why

- **Two things, kept apart.** A key file without a passphrase is as exposed as the volume or backup it sits in. Locked, the key file in a volume or backup reveals nothing without the passphrase. The passphrase is a Docker secret, which never goes into a volume, an image or a backup. An attacker then needs both.
- **A file, not a prompt.** Self-hosted servers restart after upgrades and reboots with nobody there. A prompt would leave the service down until someone typed the passphrase. A KMS or Vault, for those who have one, comes later (spec 6.5). The sealed format's version byte, and this file's format line, leave room for it.
- **Argon2id** is the memory-hard function RFC 9106 recommends. The cost is paid once at start, and on a server that is under a second.
- **The cost in the file**, covered by the seal, lets the default rise later without breaking old files, and keeps an attacker from lowering it.

## Consequences

- Losing either the key file or its passphrase loses every org's signing key, and with it the org files' keys. Setup tells the operator to keep copies of both, apart from each other.
- `coldline backup` includes the locked key file. `coldline restore` needs the passphrase, given the same way.
- Debug builds compile Argon2 optimised, so the many tests that start a server do not pay seconds each.
- Tests cover: writing and reading a key, the wrong passphrase, too short a passphrase, changing it, a passphrase file's line ending and permissions, a file others can read, and malformed or altered files. Altered files include a lowered cost, a changed salt or nonce, and damaged sealed bytes.
