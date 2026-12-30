---
title: Upgrading
lead: The server tells you when a new version is ready. One command takes a backup, installs the version and starts it.
---

## How you learn of a new version

The server reads our list of releases a few times each day. The list is signed with the key that signs the images. The server sends nothing about itself when it reads the list.

When a new version is ready, Owners and Admins see it in **Admin**, on the **Health** page. The **Server Version** card shows the version, what changed, and a link to the release's notes. See also [Releases](/releases/).

## Install the new version

1. Connect to the server's machine.
2. Go into the server's directory.
3. Run the upgrade.

```sh
./upgrade
```

The upgrade says what is new and asks if you want to continue. Then it does these steps:

1. It takes a backup into `backups/`, and makes sure that the backup is complete and opens.
2. It gets the images of the release, by the digests that the signed list names.
3. It writes the new images into `.env`, and the release's `compose.yaml` over yours. It keeps the old files as `.env.before-<version>` and `compose.yaml.before-<version>`.
4. It starts the new version, and waits for the server to answer.

The server stops for a moment while the new version starts. The apps connect again by themselves.

To upgrade without the question, run `./upgrade --yes`.

## Upgrade from Admin

An Owner can also install a new version from the app, on a Mac, an iPhone or an iPad:

1. Open **Admin**, then **Health**.
2. On the **Server Version** card, choose **Upgrade…**.
3. Read what happens, and choose **Upgrade**.

The card shows each step. While the new version starts, the apps show that they are offline for a minute or so. Then they connect again. The upgrade is recorded in the audit log.

This is off until you turn it on. The installer asks about it. To turn it on for a server that you already have, run these commands in the server's directory:

```sh
docker compose run --rm setup init-upgrades
docker compose up -d
```

> [!NOTE]
> This starts a small helper beside the server. The helper can control Docker, and thus the machine. The server cannot: it can only give the helper the number of a version. The helper reads our signed list itself, and installs only a newer version that is on it.

To turn it off again:

```sh
docker compose run --rm setup init-upgrades --off
docker compose --profile upgrades rm --stop --force upgrades
```

## If the new version does not start

The upgrade goes back to the version before by itself. Your data stays as it is. In the server's directory, the file `upgrade.log` shows what the new version said.

If the version before does not start again either, the upgrade tells you what to do, and names the backup that it took. To restore that backup, see [Backing up and restoring](/docs/running/backups/#restore-a-backup-onto-a-new-machine).

> [!NOTE]
> Versions up to 0.6.1 do not go back by themselves. They print the commands that do.

## The apps and the server

A release is one version for the server and the apps. The release's notes say which app versions work with the server.

The Mac app updates itself, and TestFlight updates the iPhone and iPad app. Upgrade the server first if the notes do not say differently.

## A machine that cannot reach our site

1. On a machine that can, download `https://{{domain}}/releases.json` and `https://{{domain}}/releases.json.sig`.
2. Copy the two files into the server's directory.
3. Run the upgrade with the file.

```sh
./upgrade --feed releases.json
```

## Turn the check for releases off

The server then does not read the list, and Admin does not show new versions.

1. Add these lines at the end of `config/server.toml`.
2. Restart the server: `docker compose restart scribant`.

```toml
[releases]
enabled = false
```
