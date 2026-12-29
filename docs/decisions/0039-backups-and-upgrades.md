# 0039: Backups that reveal nothing without the passphrase, restores that check first, and migrations that only expand

- **Date:** 2026-11-14
- **Status:** Decided. Aaron left the technical choices to Claude.
- **Spec sections:** 6.9, 6.10, 6.11

## Question

Phase 1 step 10 asks for `coldline backup` and `coldline restore`, and for migrations that run on start and follow expand-and-contract. Its test backs an install up and restores it elsewhere with the data intact. Spec 6.9 says a backup is "a consistent PostgreSQL dump plus blobs to a volume or S3 bucket", and 6.10 names expand-and-contract. Neither says:

- how the dump and the blobs are kept consistent with each other;
- what a backup holds, and who can read it;
- what a restore checks, and what it goes into;
- how a migration that contracts the schema is kept out of the release that stops using it.

## Decision

### A backup

`coldline backup --config <server config> (--to <dir> | --to-s3)` connects to PostgreSQL as an administrator, from `COLDLINE_ADMIN_DATABASE_URL`, like `install-audit`. The tables force row-level security, so only a superuser, or a role with `BYPASSRLS`, sees every org's rows and the audit log. `--to-s3` uses the configuration's `[backup_s3]` table, which takes the same settings as `[files_s3]` (decision 0038).

**One snapshot.** The command opens a repeatable-read snapshot and keeps it open. It exports the snapshot to `pg_dump --snapshot`, and reads the list of blobs to copy from the same snapshot: every row of `blobs`, and every upload in progress. The dump and the content therefore agree exactly, however busy the server is. Blobs are copied after the dump. Stored content must still be whole when it is copied. If any part is missing, the backup stops with an error rather than leaving that content out.

**What it holds.** A backup is a folder named `coldline-backup-<UTC time to the millisecond>`:

- `database/`: the dump, sealed in 8 MiB parts, as file content is (decision 0031). The parts use a fresh data key, which the master key seals, bound to the backup's name.
- `files/`: each blob's parts, copied as stored. They are sealed already.
- `master.key`: the master key file, locked with its passphrase (decision 0036).
- `manifest.json`: the database's facts (the owning role, the newest migration, the audit version, the number of orgs), the dump's key, and each blob part's size and SHA-256.
- `manifest.seal`: the manifest's SHA-256, sealed with the master key. It is written last; a backup without it is incomplete.

**Nothing in a backup reads without the passphrase.** The passphrase is never in a backup. Without it the master key does not open. Without the master key, neither the dump nor any file content opens. A local backup directory is readable only by its owner. The plain dump exists only briefly, in a private work directory on the machine that runs the command.

### A restore

`coldline restore --config <server config> (--from <dir> | --from-s3) [--name <backup>]` takes the named backup, or the newest complete one. Before it writes anything, it checks:

1. the backup's master key opens with the configuration's passphrase file;
2. the manifest is the one that key sealed, and the key file is the one it records;
3. the backup is from this build or an older one (by its newest migration);
4. the database is empty, and the backup's owning role exists, as an ordinary role;
5. the file storage is empty;
6. the configuration's `master_key_file` does not exist yet, or holds the same key;
7. the whole dump opens.

It then copies the blobs back, each part checked against the manifest, and writes the key file. It restores the database with `pg_restore` in one transaction. It brings the audit schema and the migrations up to this build. Last, it opens every org's signing key. If a step after the checks fails, the message says to empty the database and file storage, and remove the key file, before trying again.

A restore goes into an empty install only. It never overwrites one. A restore into a newer build is also an upgrade.

### Upgrades

- **Migrations run on start**, as they have since Phase 0. sqlx holds an advisory lock, so nodes starting together apply each migration once. sqlx also refuses to start if a migration that was already applied has changed.
- **Migrations only expand.** A migration may add tables, nullable columns or columns with defaults, indexes and functions. A statement that takes away something the previous release may still use belongs to a later release, once nothing uses it. Such statements are drops, renames, type changes, a new `NOT NULL`, and `TRUNCATE`. Each one carries a `-- contract:` comment on the line before it, naming the release that stopped using it.
- **A test enforces this.** It checks every migration after `20261123000001`, the last one before the first deployment. Each must be named in order, and contracting statements must carry their note.
- **The audit schema** has its own versions, applied by `coldline install-audit` (decision 0009). The Compose package runs that before the server at every start.

## Why

- **One snapshot is the only way the two agree.** Copying blobs before the dump misses content added in between. Copying them after the dump picks up content that nothing in the dump refers to. Only a snapshot can say exactly which blobs the dump refers to.
- **Backups leave the machine.** They go to other disks, other buckets and other people's hands. A backup that holds every org's documents in the clear would undo the work that keeps them sealed on the server. Sealing the dump the way file content is sealed reuses code that is already tested. It also makes the passphrase the single thing to keep apart.
- **The manifest is sealed** so that a changed manifest cannot point a restore at other content, another role, or another key.
- **Checks first, an empty target only.** A restore usually happens on a bad day. A restore that stops halfway through, or quietly replaces a live install, makes that day worse. Every check that needs nothing written runs first.
- **Expand-and-contract** lets an upgrade run while the previous release's nodes still serve (spec 6.10). A rule that only lives in people's heads gets broken, so a test checks it.

## Consequences

- The backup needs `pg_dump` and `pg_restore` of PostgreSQL 18 or newer. The image ships them, and the CLI takes `--pg-bin` when they are elsewhere. CI installs them from the PostgreSQL project's apt repository.
- A future job that deletes committed content, such as emptying the trash, makes a backup that is running at the same time fail, never quietly lose content. When that job arrives, it should hold off while a backup runs.
- Tests cover these cases:
  - a backup of a running server, to a directory and to S3 (SeaweedFS);
  - no file name, content or host name appears in the backup's bytes;
  - a restore elsewhere brings back the file's content and an upload in progress, and a server starts on it;
  - each refusal: the wrong passphrase (nothing is written), a changed manifest, a target that is not empty, and stored content missing at backup time;
  - unit tests for names, the backup key's binding, and the password's leaving `pg_dump`'s command line.
- The CI package test exercises the same commands through the image: install, write data, upgrade, back up, restore elsewhere.
