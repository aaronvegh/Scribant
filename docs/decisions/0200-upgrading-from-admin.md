# 0200: Upgrading the server from Admin

- **Date:** 2026-12-30
- **Status:** Decided by Aaron: the helper, its screens as drawn (`spikes/6-native-mac/evidence/*upgrade*`), Owners only, off unless turned on, and going back by itself. The rest is Claude's, under Aaron's standing delegation.
- **Spec sections:** 6.9, 10.1
- **Builds on:** [0189](0189-upgrades-from-a-signed-feed.md), [0190](0190-backups-on-a-schedule-and-a-restore.md)

## Question

Admin says when a release waits, but installing it takes a terminal on the server's machine. 0189 ruled out upgrading from an app, because the server would need Docker's socket, which is control of the whole machine. How can an Owner upgrade from Admin without giving the server that?

## Decision

**A helper does it, and the server only asks.** `upgrades`, a service in `compose.yaml`, runs from the server's image and holds Docker's socket. The server never does.

- **Off unless it is turned on,** at the machine: the installer asks, and an install that already runs turns it on with one command. Without it, Admin gives the `./upgrade` command, as today.
- **An Owner asks,** not an Admin. It is confirmed first, and audited: who asked, the version, and how it ended.
- **The two meet in the database alone,** as the server and the backups service do. The helper listens on nothing.

**What the helper takes from the server is one version number,** and nothing it could run. The helper treats the server as if someone else had taken it over:

- It reads the signed feed itself, with the key and the address in `config/`, which the server cannot write. It installs only a release the feed lists, by the digests the feed names.
- It only goes forward: the version must be newer than the one that runs.
- It runs the same upgrade as `./upgrade`, and nothing else. The words it writes back are shown in Admin as text.
- It runs one at a time. After one that failed, it waits for an Owner to ask again.

So the most that a stolen Owner's device, or a server taken over, can do with it is install a genuine, newer release.

**The upgrade runs in a container of its own,** as `./upgrade` does, because starting the new version replaces the helper too. It writes how far it is to a file in the install's directory. Whichever helper is running reads the file and records it for Admin.

**A version that does not start is undone.** Nobody is at the machine to do it. The helper puts back `.env` and `compose.yaml` as they were and starts the version before. A release only adds to the database (6.10), so the version before can use it. But until now it refused one with additions it did not know. Now the database names the oldest release that can use it. A migration that takes something away raises that, and only a version older than it is refused. If the version before does not answer either, the helper stops, and `upgrade.log` in the install's directory says how to restore the backup. `./upgrade` at a terminal does the same.

**Admin shows** each step as it happens, then who upgraded, when and from what; or what went wrong, and what runs now. While the new version starts, the apps are offline as in any restart, and what people write is kept and sent afterwards.

## Why

- **A separate helper:** the process that faces the network must not control the machine. The helper has that control, so it is small, listens on nothing, and takes no instruction but a version.
- **Off by default:** holding Docker's socket is a real cost, which the person who runs the machine should choose.
- **Owners only:** it affects everyone in the org, and everything else on this scale is an Owner's.

## Consequences

- 0189's "it is never run from an app" is replaced by this. Its reason stands: the server does not get Docker's socket.
- Someone who takes over the helper itself controls the machine. What it reads from outside is the signed feed, whose reader is fuzzed, and one version number.
- An instance shared by orgs that do not run it leaves the helper off.
- CI's package test asks for an upgrade as Admin does, and upgrades a real install to a release that starts and to one that does not.
