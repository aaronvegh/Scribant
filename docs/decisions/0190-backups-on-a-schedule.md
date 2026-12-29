# 0190: Backups on a schedule, and a restore in one command

- **Date:** 2026-12-23
- **Status:** Decided by Claude, as the Phase 4 plan's table sets out for step 8.
- **Spec sections:** 6.9, 6.11, 10.1
- **Builds on:** [0039](0039-backups-and-upgrades.md), [0040](0040-compose-package.md), [0163](0163-phase-4-mockups-approved.md), [0188](0188-how-the-installer-works.md), [0189](0189-upgrades-from-a-signed-feed.md)

## Question

Step 8 of Phase 4: the server takes its own backups on a schedule set in the console, to a folder or S3, kept for as long as set, each checked after it is made. The console shows the last good backup and warns when there is none. A restore is one documented command onto a new machine. How?

## Decision

**A service of its own takes them.** `backups`, in `compose.yaml`, runs `scribant backups` from the server's image.
- A backup reads every org's rows as PostgreSQL's administrator. The server never holds that password (0040), and still does not: only this service does.
- It mounts the server's data read-only, and writes only to `backups/` or the bucket.
- The two meet in the database alone. The server keeps the settings there; the service reads them every half minute and records what it did.

**The settings are the instance's,** in one row, set over `Admin.setBackups`:
- **When:** a backup every 1, 2, 3, 4, 6, 8, 12 or 24 hours, counted from an hour of the day in a named time zone; or no schedule.
- **Where:** the install's `backups/` folder, or an S3 bucket: its name, region, service address and access key.
- **Kept:** for a number of days.
- **Off by default.** Getting started sends a new Owner to set them (0163), and an install that is upgraded does not start filling its disk unasked. Until then the console warns that there is no backup.
- Owners and Admins set them, as they see Health. Each change is audited.
- An instance that serves orgs that do not run it sets `[backups] console = false`, and the server refuses.

**The bucket's secret** is typed in the console, sealed by the server with the master key, kept sealed in the database, and never sent back. A kept secret is used again only for the service address and key id it was given for.

**Taking one.** When a schedule's time has come, or someone presses Back up now, the service writes a backup, then checks it as an upgrade does (0189): complete, opens with the passphrase, dump opens whole. Only then is it recorded as good.
- A failure is recorded with its reason, and tried again after an hour.
- A backup the service was stopped in the middle of leaves no record; its time is still due.
- The first backup is taken as soon as a schedule is set.

**Tidying.** After each backup, when the settings change, and every hour, the service removes from the place every backup older than the days kept, and counts what is left.
- **The newest complete backup is never removed,** however old.
- A backup never finished is removed after two days.
- Only folders named as backups are touched. A backup's seal is removed first, so one half removed never looks whole.
- This covers backups made by hand or by an upgrade in the same place.

**What the console is told** (`Admin.backups`): the settings, the newest backup and the newest good one, whether one is being taken, what the place holds, and when the service last looked. From these the client core names what needs someone: the service not running, no schedule, no good backup, the newest good one too old, the newest one failed, the place not listed. `scribant admin backups` shows, sets and takes them now; the console's Health area will, in step 10.

**A restore is `install --restore`.** On the new machine, in an empty directory with the backup's folder copied into `backups/`, the installer's own command with `--restore`:
1. finds the newest complete backup there;
2. asks the address, the certificate and where files are kept, as an install does, then the passphrase, which it checks against the backup's key before it writes anything;
3. writes the install, with no org to make and no key;
4. restores the backup, starts the server and waits for it to listen.

Devices enrolled before the backup connect as they were. The backups' settings come with the backup.

## Why

- **A second service, not the server:** the alternative gives the process that faces the network the one password that passes row-level security. A small process that listens on nothing is the better holder.
- **Settings in the database:** the console sets them with no file edited and no restart. The secret is no more exposed than an org's signing key, which is kept the same way.
- **Checked before it counts:** "the last good backup" is only worth showing if good means it would restore.
- **Tidying by age, with one always kept:** a schedule that stops for a month must not tidy away the last backup there is.
- **Restore through the installer:** it already asks the same questions and drives Docker. A restore is an install with a backup in place of a new org.

## Consequences

- Each backup is whole: file content is copied again every time. Days kept times backups a day times the instance's size is what the place must hold. The console shows the bytes kept.
- A backup in a bucket is restored by copying its folder down first, or by hand with `[backup_s3]` and `restore --from-s3`.
- The service connects to whatever address an Owner or Admin names as the bucket's. On a team's own instance that is theirs to name; it is one more reason an instance shared by orgs turns this off.
- An install made before this has no `backups` service until its `compose.yaml` is the release's, which `./upgrade` writes. Until then the console says the service is not running.
- `backup/`'s systemd timer is no longer needed to take backups. Its script that lets another machine pull them still is, for a folder.
- CI's package test sets a schedule, asks for a backup, and restores the newest onto a second install with the one command.
