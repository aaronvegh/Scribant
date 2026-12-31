# 0199: Our addresses are under scribant.app

- **Date:** 2026-12-30
- **Status:** Decided by Aaron: the names, and that a server can be moved to a new address. How each moves is Claude's, under Aaron's standing delegation.
- **Spec sections:** 5.2, 5.10, 6.8, 9.5
- **Builds on:** [0050](0050-signing-and-updates.md), [0143](0143-the-push-relay.md), [0162](0162-phase-4-plan-approved.md), [0164](0164-renaming-the-code.md)

## Question

The product's site is scribant.app, but the Mac app's updates, the push relay, and our instance and its mail were still under `anilineapplications.com`. What are their new names, and what happens to what remembers the old ones?

## Decision

| What | Its address | The old one |
| --- | --- | --- |
| The Mac app's updates | `https://updates.scribant.app/` | Serves the same folder, for copies not yet updated |
| The push relay | `https://push.scribant.app` | Gone since 2026-12-30: a server up to 0.6.1 must be upgraded |
| Our instance | `hq.scribant.app:8443` | Gone since 2026-12-30, when every device had moved |
| Our instance's mail | `@scribant.app` | Gone since 2026-12-30: mail to it is refused |

- **Our instance is the Scribant project's own**, no longer Aniline Applications'.
- **The relay's TLS is the machine's web server's**, on port 443. The relay's requests are signed inside, so nothing depends on which TLS carries them, and the address has no port. When the relay moves to its own host (0162), only DNS changes.
- **An org can move to a new address**, and enrolled devices follow it by themselves. This is for every server, not only ours:
  - `scribant address move`, on the server's machine, makes a name the org's main address. The name it had still answers.
  - Every device is told the main address with its directory. A device that uses another signs in there, where the server proves that it holds the org key the device pinned when it enrolled. Only then does the device keep the new address, for the app and for the extension that words its pushes. While that does not work, it stays where it is, and tries again every ten minutes and at each connection.
  - The server keeps the name each device last signed in at. `address list` shows how many use each, and `address remove` is refused while any uses the one to remove.
  - The port stays as it is: the server does not know the port that people reach it on.
  - A certificate that lacks a name just added is still served at the names it has, while another is ordered. A mistake with the new name does not take the old one down.

## Why

- The device decides, on the proof it already asks for at every sign-in, so a wrong address or a mistake in DNS cannot lose it.
- The relay's address is a default in every server, so it changes before other teams install one.
- An address people's devices remember should be able to change. Without that, a team that changes its domain would have to enrol every device again.
