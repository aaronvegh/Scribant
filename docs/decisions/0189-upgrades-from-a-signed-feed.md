# 0189: Upgrades from a signed feed

- **Date:** 2026-12-23
- **Status:** Decided by Claude, as the Phase 4 plan's table sets out for step 7.
- **Spec sections:** 6.9, 10.1
- **Builds on:** [0039](0039-backups-and-upgrades.md), [0040](0040-compose-package.md), [0188](0188-how-the-installer-works.md)

## Question

Step 7 of Phase 4: a server learns of each new release, its console says when one is waiting and what changed, and one command takes a backup, checks it, pulls the signed image and restarts. A failed upgrade says how to go back. How?

## Decision

**The feed.** Releases are listed in one JSON file, `releases.json`, with its signature beside it as `releases.json.sig`.
- **Signed with the key that signs the images** (`deploy/cosign.pub`), as `cosign sign-blob` signs. The server and the upgrade carry the public key and check the signature before they read a byte of the feed.
- **Each release names:** its version, the day it was published, a line on what it is, the changes, an address for its notes, and its two images **by digest**.
- **Read strictly.** A feed is at most 256 KB. Lines a person reads hold no control characters. An image must be a name with a `sha256` digest and nothing a shell would read. Fields added later are passed over, and a later `format` is refused whole.
- **Versions are three numbers,** compared as numbers.

**The server.**
- It fetches the feed a while after it starts and every six hours, with two plain `GET`s. **Nothing about the instance is sent.**
- `[releases]` in its settings turns this off (`enabled = false`), names another feed, or another key for a build of one's own.
- What it read is kept in memory. `Admin.serverVersion` gives Owners and Admins the version that runs and the newest release after it. `scribant admin version` shows it now; the console's Health area will, in step 10.
- A feed that cannot be fetched or is not ours is logged and changes nothing.

**The upgrade.** `./upgrade`, a script the installer leaves beside `compose.yaml`, runs `scribant upgrade` from the install's own image with the directory and Docker's socket. It:
1. reads the feed, from its address or from a file for a machine that cannot reach it, and stops if nothing is newer than what runs;
2. says what is new, and asks;
3. takes a backup, and checks it with `scribant backup-check`: it is complete, opens with the passphrase, and its database dump opens whole;
4. pulls the release's two images by the digests the feed names;
5. writes them into `.env`, and the release's own `compose.yaml`, which its image carries, keeping what each replaces beside it as `<file>.before-<version>`;
6. starts the new version and waits for the server to listen.

If the server does not listen, it says so, and prints the commands that go back: the kept `.env` and `compose.yaml` copied over, and `docker compose up -d`. It names the backup it took, for a release that added to the database.

**It is never run from an app.** That would give the server Docker's socket.

## Why

- **Digests in a signed feed** make "pulls the signed image" exact without `cosign` in the image: the feed's signature covers the digest, and Docker checks what it pulls against it.
- **One key** for images and feed means one thing to guard and one to publish.
- **A check that does not restore** is what an upgrade can afford: it runs in seconds on the server's own machine. A restore into a throwaway install, `backup/restore-test`, stays the fuller test, run now and then.
- **Saying how to go back, not doing it:** a release that will not start may have added to the database first. Whether the old version then runs is for the person to see; the commands and the backup are in front of them.

## Consequences

- **Publishing the feed is step 9's.** Until our releases have versions and a feed at `scribant.app`, a server's fetch fails quietly and `scribant admin version` says it has not read one.
- An install made before the installer has no `upgrade` script. The README gives the `docker run` command, and the first upgrade writes the script.
- The feed's reader is fuzzed (`releases_feed`).
- CI's package test upgrades an install through a registry of its own, with a feed it signs.
