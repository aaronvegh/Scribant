# 0164: Renaming the code, and moving our instance across

- **Date:** 2026-12-05
- **Status:** Decided by Claude, under Aaron's standing delegation of technical choices. Aaron renames the repository on GitHub. The code was renamed again, to Scribant, on 2026-12-27 ([0196](0196-one-name-everywhere.md)); this record gives today's names. What stays `coldline`, below, is unchanged, and `move-install` has taken the place of `move-from-coldline`.
- **Spec sections:** 6.1, 6.9, 6.12
- **Builds on:** [0039](0039-backups-and-upgrades.md), [0040](0040-compose-package.md), [0161](0161-an-earlier-name.md), [0162](0162-phase-4-plan-approved.md)

## Question

0161 renamed everything a person reads and left the code's own names for Phase 4's step 3. Those names are in about 6,800 places in 920 files. Some of them name things that already exist on our instance, the box: its Compose project and volumes, its configuration, its database and role, its backups and its users. Others are written into data and must never change. What changes, what stays, and how does the box move across without losing anything?

## Decision

### What changes to `scribant`

- **The code:** the crates (`coldline-*` to `scribant-*`, and `coldline_*` paths to `scribant_*`), the packages (`@coldline/*` to `@scribant/*`), the Cap'n Proto schema's file, the Xcode project's targets and schemes, and the scripts and CI jobs that name them.
- **The commands:** `coldline` to `scribant`, `coldline-server`, `coldline-push` and `coldline-converter` to `scribant-server`, `scribant-push` and `scribant-converter`. The MCP server that Claude uses becomes `scribant`.
- **The images:** `ghcr.io/aaronvegh/scribant-server` and `ghcr.io/aaronvegh/scribant-converter`.
- **A running server's names:**
  - the settings' variables, `COLDLINE_*` to `SCRIBANT_*`, including `SCRIBANT_IMAGE` in `.env`;
  - its paths, `/var/lib/scribant`, `/etc/scribant`, `/run/scribant-converter`, `/var/lib/scribant-push` and `/etc/scribant-push`;
  - its user, `scribant`, with the same uid and gid, 10001, so files already owned stay owned;
  - the Compose project, `scribant`, its service `scribant` and volume `scribant-data`;
  - its database and role in PostgreSQL, `scribant`;
  - its backups, `scribant-backup-<time>`;
  - the backup scripts and units (`scribant-backup`, `scribant-pull-backups`), the pull user (`scribant-pull`) and the launchd label (`app.scribant.pull-backups`).
- **The command-line client's folder:** `~/Library/Application Support/Scribant CLI`.
- **The repository:** `aaronvegh/Scribant`. GitHub redirects the old name, so clones, the CI runners and the box keep working while each is changed.

### What stays `coldline`

These are identifiers written into data, or into things outside our control, and no person reads them. They join 0161's list:

- **Context strings** in signing, key derivation and sealing (0161).
- **Stored names:** the built-in namespace `coldline` and every type name in it (`coldline.space`, `coldline.chat.message`, …), app ids (`coldline.mail`, …), roles (`coldline.editor`, …), annotation kinds (`coldline.notification`, `coldline.mail.read`, …), the rich-text link scheme `coldline:`, how stored mail names its images (`coldline-attachment:`, `coldline-remote:`), the search index's tokenizer, the DOCX style in files already exported, and the preferences the apps keep on a device (`coldline.currentAccount`, …).
- **The database's own names:** the functions and settings made by migrations (`coldline_current_org()`, `coldline_now()`, `coldline.org_id`, `coldline.jobs` and the rest), and the audit log's role `coldline_audit`, which owns that schema in every database already made. Migrations are never edited, not even their comments, since sqlx checks each file against what it applied (0039). None of these names is seen.
- **The backup format's first line**, `coldline-backup 1`, which every backup made so far carries.
- **Keychain item names** on devices (`coldline.database.<id>`, `coldline.device.<id>`), the bundle identifier, its app groups and keychain groups, and the push topic (0161).
- **Our instance's address**, `our-instance.example`, and the relay's, `push.coldline.anilineapplications.com`, which enrolled devices remember (0161), and the update feed's address, which installed Mac apps read.
- **Names on the wire** that older apps and servers send or ask for: the discovery path `/.well-known/coldline` and the push relay's headers.
- **The CI machine's VM**, its service and its toolchain lock, made by hand on our CI Mac (0097).

A check, `scripts/old-name.mjs`, run with the other local gates and in CI, lists every remaining `coldline` in the repository and fails on any not matched by its list of what stays. The old name cannot creep back, and what stays is written down in one place.

### What reads both, for now

- **Backups:** a restore, the backup timer's pruning and the pull script's count all take `coldline-backup-*` folders as well as `scribant-backup-*`, ordered by when each was made. An old backup keeps its name, which its manifest is sealed under. Its database dump names the old role, `coldline`, as its tables' owner. A restore into a new install makes that role for the restore, then gives what it owns to the server's role and removes it. Our backups from before the move stay restorable.
- **Settings:** a `COLDLINE_*` variable is an error that names its `SCRIBANT_*` replacement. It is never silently ignored.
- **The command-line client** moves its folder from `Coldline CLI` (`coldline-cli` on Linux) to its new name the first time it runs. Its old variables, `COLDLINE_CLI_DIR` and `COLDLINE_ACCOUNT`, are refused with their new names, as the server's are.
- **The enrolment link:** `coldline://enrol` (0161).

### Moving the box

A script, `deploy/move-from-coldline`, moves a Coldline install to a new Scribant one beside it. It is run once, as root, in an empty directory holding the new release's `compose.yaml`. It is given the old directory, for example `sudo ./move-from-coldline /home/aaron/coldline`, and it never changes or deletes the old install. Its steps are:

1. **Check** that the new image is present, the new directory is empty but for the release's files, and no `scribant` volumes exist yet.
2. **Back up** with the old server (`coldline backup`), and check the backup.
3. **Stop** the old install (`docker compose down`, keeping its volumes).
4. **Copy** the install's files into the new directory, renaming as it goes:
   - `.env`, with `COLDLINE_*` renamed and `COMPOSE_FILE` kept;
   - `secrets/`, keeping owners and modes;
   - `config/`, with the paths in `server.toml` and `relay.toml` and the database URL's role and database renamed;
   - the overrides that `init`, `init-mail` and `init-mailgun` wrote, with their service renamed.
5. **Copy each volume** into a new one (`coldline_coldline-data` to `scribant_scribant-data`, `coldline_postgres-data` to `scribant_postgres-data`, and the push relay's and ClamAV's), keeping owners. The converter's two volumes hold nothing between runs and are made fresh. On the box today the volumes hold about 280 MB.
6. **Rename the database and its role** in the copy: `ALTER DATABASE coldline RENAME TO scribant` and `ALTER ROLE coldline RENAME TO scribant`. Then it sets the role's password again from the database URL, since PostgreSQL clears a password stored as MD5 when its role is renamed.
7. **Start** the new install, wait for it to be healthy, and print its revision and how to go back.

Going back is `docker compose down` in the new directory and `docker compose up -d` in the old one. The old install is exactly as it was, and its database still has its old name. Once the new install has run for a week with good backups, the old directory and its volumes can be removed.

Outside the install, the box's backup units and pull user, and the pull script and launchd job on our CI Mac, are replaced by their renamed versions. The deploy guide gives each command, with the old units disabled only after the new ones run.

**It is tested before it is merged.** A test like the package test (0040) runs in the Image workflow. It installs the last `coldline-server` image published from main with the old `compose.yaml` and its overrides, makes an org, enrols a device and writes data. It takes a backup with the old server, then runs `move-from-coldline`. Finally the same device reconnects to the new install and finds its data, and the old backup restores into a second install.

### The order

1. One pull request renames the code and adds the script, the test, the check and the guide.
2. Once it merges and its Image run is green, the box moves, following the guide. Then the backups move, and the pull on our CI Mac.
3. Aaron renames the repository to `Scribant` on GitHub.
4. The MCP server's entry in Claude's settings changes to `scribant mcp`.
5. The brand's part of step 3 follows: the icon and wordmark finished, the app bar's mark and the brand's colours in the app.

## Why

- **Rename completely, once, before anyone outside reads the code.** A newcomer installing Scribant should see `scribant` in every command, path and image. Afterwards every rename would also mean moving other people's servers.
- **Leave stored identifiers alone.** They are part of the data, not the brand. Changing one breaks what is sealed, signed or stored, and nobody reads them. A single check holds them, so they are a list, not a guess.
- **Copy, don't move, the box's data.** Docker cannot rename a volume, and a copy leaves the old install untouched. Going back is then one command, with nothing to undo. The data is small, so the copy takes seconds.
- **Rename the database too.** A fresh install makes a `scribant` database and role. If ours kept `coldline`, our instance would differ from every install we document, and it is the one we test the documentation against.
- **Test the move as the package test tests an upgrade.** The move touches our real org, so it runs against a real old install in CI before it runs on the box.

## Consequences

- Every open branch made before the rename needs rebasing over it, and most conflicts are in names. The open worktrees from Phases 1 to 3 are merged work and are not carried forward.
- The old `coldline-server` and `coldline-converter` packages stay on GHCR, unchanged, until they are deleted. The move test pulls the last of them, so it can run only while they stay.
- The checkout's folder on the Mac, `~/Developer/Coldline`, keeps its name. Claude's memory for the project is filed under that path.
- Devices need nothing: their names for the server, their keychain items and their data all stay.
