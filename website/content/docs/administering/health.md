---
title: Health
lead: Health shows what your server says about itself, one card for each part. The cards that need someone come first.
---

## Read the page

Open **Admin**, then **Health**. A card that is in order says **Good**. A card that needs someone says **Look at this**.

The number beside **Health** in the sidebar counts the cards that need a look.

![Health, in Admin on the iPad. The Backups card comes first and says Look at this. The other cards say Good.](ipad-admin-health.png "Health, in Admin on the iPad. The Backups card needs someone")

## Server Version

The card shows the version that runs, and when the server last looked for a new one.

When a new version is ready, the card says **Look at this**. It shows the version, what changed, and the command to run on the server's machine. Click **Read the Release Notes** for the full notes.

See [Upgrading](/docs/running/upgrading/).

## Jobs

The server does some work later, as jobs: it sends mail, makes previews, and more. The card shows how many jobs wait, and how many stopped.

A job stops after it fails many times. The card then says **Look at this**, and shows the job's kind, how many times the server tried, and the error.

1. Read the error, and correct its cause.
2. Click **Run Again**.

## Backups

The card shows the last good backup, with when backups are taken, where they go and how many are kept.

- **Back Up Now** takes a backup at once.
- **Backup Settings…** changes when and where.

The card says **Look at this** when backups need you. See [Backing up and restoring](/docs/running/backups/#make-sure-that-backups-are-good).

## Audit Log

The card shows the last check of the audit log's chain. **Check Now** walks the chain again.

If the card says that the chain is broken, see [Audit](/docs/administering/audit/#make-sure-that-the-log-is-whole).

## Search Index

The card says "Up to date", or how many changes the index is behind. A number that does not decrease shows a problem: look at the **Jobs** card and the server's log.

## Storage

The card shows the size of the files that the server keeps. Each file is kept one time, even if it is in many places.

It also shows the size of the whole database. On a server with more than one organisation, this number is for all of them together.

## The same from the server's machine

Admin shows what the server knows. If the apps cannot connect at all, look at the server itself. See [When something goes wrong](/docs/running/troubleshooting/).
