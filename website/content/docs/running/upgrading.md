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

## If the new version does not start

The upgrade tells you, and prints the commands that go back to the version before. It also names the backup that it took.

A release can add to the database. If the earlier version then refuses the database, restore that backup into a new install. See [Backing up and restoring](/docs/running/backups/#restore-a-backup-onto-a-new-machine).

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
