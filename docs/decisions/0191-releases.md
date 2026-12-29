# 0191: Releases: one version, its notes, its images and the feed

- **Date:** 2026-12-23
- **Status:** Decided by Claude, as the Phase 4 plan's table sets out for step 9. The first version's number is Aaron's, when the first release is cut.
- **Spec sections:** 6.9, 6.10, 9.5
- **Builds on:** [0040](0040-compose-package.md), [0050](0050-signing-and-updates.md), [0138](0138-testflight-from-ci.md), [0189](0189-upgrades-from-a-signed-feed.md)

## Question

Step 9 of Phase 4: a self-hosting team runs versions, not `main`: tagged releases of the server, the Mac app and the iPhone app that work together, with release notes. Each version says which app versions it needs. How is a release made, and what does it publish?

## Decision

**One version** for the server and the apps, the workspace's in `Cargo.toml`, as three numbers. The protocol's own version is checked as before.

**A release is cut in two steps.**
1. A pull request raises the workspace's version and adds the release's notes, `docs/releases/<version>.md`.
2. Once it is merged, the tag `v<version>` is pushed on that commit.

**The notes** are Markdown that a script reads: a title ending with the version, one line saying what the release is, and a list of what changed. `apps: 1.2.3` at the top names the oldest Mac and iPhone apps that work with the server; left out, any app the protocol accepts will do. Whatever follows the list is for the website's page alone.

**The tag publishes everything.**
- **The apps**, as before (0050, 0138): the Mac app to Stable through Sparkle, and the iPhone and iPad app to TestFlight.
- **The server's images**, built and signed as `main`'s are, and named `<version>` and `latest` as well as by commit.
- **The feed.** `scripts/release/feed.mjs` adds the release to `releases.json`: its version, the day, the summary, the changes, the address of its notes on the site, the apps it needs, and the two images by digest. It holds itself to the reader's rules, so a feed a server would refuse is never written. A release published again replaces itself.
- **The signature.** The feed is signed with the key that signs the images, as `cosign sign-blob` signs, in the older form of one signature in base64, which is what a server reads. The signature is checked against `deploy/cosign.pub` before anything is put in place.
- **The site.** The feed and its signature go to `scribant.app` over SFTP, by an account that reaches only the folder the site serves, as the Mac app's updates go to their host (0050). The feed already there is fetched first, and built on only if its signature is ours.

A beta's tag, `v1.2.3-beta.4`, is the apps' alone. Servers have no beta channel.

**What the apps need is said, not enforced.** The server tells Owners and Admins what a waiting release needs, and `./upgrade` says it before it asks. The protocol's version check is still what refuses an app that cannot work.

The secrets added are:

| Secret | Holds |
| --- | --- |
| `SITE_SSH_KEY`, `SITE_SSH_KNOWN_HOSTS`, `SITE_SSH_TARGET` | The SFTP account for the site's folder: its key, the host's key, and `user@host` |

## Why

- **One version** is one thing for a team to check: "we are on 0.4.0". The apps and the server are built from one commit already.
- **Notes in the repository** are reviewed with the change that raises the version, and the feed, the site and the tag all read the same words.
- **A tag as the trigger** is what the apps' releases use. A release is then one act, and it is a person's.
- **The feed built in CI from digests** means nobody types a digest. What a server pulls is what that run signed.
- **The older signature form** keeps the server's reader small: one ECDSA signature, checked with a key it carries. cosign's bundle would bring its own formats into every server for no gain while the key is ours and not in a transparency log.

## Consequences

- Until the first release is cut, nothing is at `https://scribant.app/releases.json`, and servers go on saying they have not read a feed.
- The install command and `compose.yaml` still name `main`. They change to `latest` in the pull request that cuts the first release, when that name first exists.
- The feed and its signature are two files and cannot change in one step. For a moment a reader may find a new feed with the old signature. It refuses the feed and reads again later.
- Every pull request that touches the image proves the signing: the package job makes a feed, signs it with the project's key, and has that commit's server read it with `scribant feed-check`.
- The `Site check` workflow, run by hand, proves the site's account from a runner: it puts a file in the folder, reads it back from the site, and removes it.
- The site's own pages for each release's notes come with step 11.
