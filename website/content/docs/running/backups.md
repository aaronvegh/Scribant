---
title: Backing up and restoring
lead: The server takes its own backups, checks each one and removes the old ones. You choose when and where. A backup is restored onto a new machine with one command.
---

## Choose when and where

A new server takes no backup until you tell it when. Admin shows a warning until you do.

1. Open **Admin**, then **Health**.
2. On the **Backups** card, click **Backup Settings…**.
3. Under **When**, choose how often the server backs up, the hour and the time zone.
4. Choose how long to keep backups: from 7 days to 1 year.
5. Under **Where**, choose **A folder on the server** or **An S3 bucket**.
6. Click **Save**.

The server takes the first backup at once.

For a bucket, give the bucket's name, its region, an access key ID and its secret. If the bucket is not at AWS, also give the service's address. The key must be able to list, read, write and delete in the bucket. The server keeps the secret sealed and never shows it again.

> [!WARNING]
> **Keep a copy of your backups off the server's machine.** A backup in the folder on the server is on the same disk as the server. If the disk fails, you lose both. Use a bucket, or copy the folder to a different machine.

## What a backup holds

Each backup is a folder named `scribant-backup-` and its time. It holds the database, the files and the master key.

Everything in a backup is sealed. A backup opens only with the master key's passphrase. This makes a backup safe to keep on a machine that you trust less.

The backup service runs beside the server. It takes each backup while the server continues to run. Then it makes sure that the backup is complete and opens.

## Make sure that backups are good

The **Backups** card on the **Health** page shows the last good backup. The card says **Look at this** when:

- no schedule is set;
- there is no good backup;
- the newest good backup is too old;
- the last backup failed;
- the backup service does not run;
- the server cannot read the place where backups go.

To take a backup now, click **Back Up Now**.

## Restore a backup onto a new machine

You need the backup's folder and the master key's passphrase. The new machine needs Docker. The server's DNS record must point at the new machine.

1. On the new machine, make an empty directory with a `backups` directory in it.
2. Copy the backup's folder into `backups`. If the backup is in a bucket, copy it down first with an S3 tool.
3. In the empty directory, run the installer with `--restore`.

```sh
docker run --rm -it -v "$PWD:/install" \
    -v /var/run/docker.sock:/var/run/docker.sock \
    {{image}}:latest install --restore
```

The installer asks four questions:

1. **The server's address.** Give the address that the server had. The devices look for the server there.
2. **Its certificate.**
3. **Where files are kept.**
4. **The master key's passphrase.** The installer continues only if the backup opens with it.

Then the installer writes the install, restores the backup, and starts the server.

> [!WARNING]
> **Turn mail with the outside world on again.** A backup does not hold what you set in `config/`. If the server sent and got mail outside your team, do step 1 of [Mail and its DNS](/docs/running/mail/) on the new machine. The mail domains and their keys come with the backup, so their DNS records stay the same, except a record that names the old machine's IP address.

Devices that joined before the backup connect as before. Nobody joins again. The backup settings come with the backup, so backups continue as you set them.

> [!NOTE]
> A restore goes only into an empty directory. The installer never writes over an install.

## Take a backup by hand

These commands write a backup into `backups/` now, then check the newest backup without a restore:

```sh
docker compose run --rm scribant backup --to /backups
docker compose run --rm scribant backup-check --from /backups
```

## If you lose the passphrase

Nobody can open your backups, and nobody can recover the passphrase. While the server still runs, its data is safe, but you cannot restore it onto a new machine.

Keep the passphrase in a password manager, and give a copy to a second person that you trust.
