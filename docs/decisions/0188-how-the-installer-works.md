# 0188: How the installer works

- **Date:** 2026-12-23
- **Status:** Decided by Claude, within [0163](0163-phase-4-mockups-approved.md), which Aaron approved.
- **Spec sections:** 6.9
- **Builds on:** [0040](0040-compose-package.md), [0163](0163-phase-4-mockups-approved.md)

## Question

0163 settled what setting up a server looks like: one `docker run … install` command, five questions, and the first Owner's code as a QR code and a link. Phase 4's step 6 builds it. How does a command in one container write an install, start it and create its org?

## Decision

- **`scribant install` is in the server's image.** It asks the five questions, then writes the install into the directory mounted at `/install`: `compose.yaml`, which the image carries, everything `scribant init` writes, `.env` naming the images the install runs, and `config/first-org.toml`, the org's address and name and its Owner's name.
- **The image carries the `docker` command and its Compose plugin,** each pinned to a version and checked against its digest when the image is built. With Docker's socket the installer runs `docker compose up -d` and `docker compose run --rm scribant setup --first` itself. No container of the package is ever given the socket.
- **Compose runs where the directory has the machine's own name.** Compose hands Docker the paths of the install's files as it sees them, and Docker reads them on the machine. The installer asks Docker where `/install` and the socket are mounted from, and runs Compose in a second container of the image that has the directory mounted at that same path. A stand-in name inside the installer's own container does not do: Compose follows it back to `/install`.
- **The server makes its own master key, the first time it starts.** The installer cannot reach the data volume. Before the server, the image runs `scribant first-master-key`, which makes the key only when there is none, the install has a `first-org.toml`, and the database holds no org. Any other install without its key is refused, as before. The passphrase is the installer's: eight words of BIP-39's English list, 88 bits, shown once.
- **`scribant setup --first` finishes the install.** It creates the org `first-org.toml` names, waits for the server to answer as the apps will reach it, and shows the first Owner's code. With a certificate from Let's Encrypt that wait is the org's own answer over TLS, judged as an app judges it. With the team's own certificate the server only has to be listening.
- **Without the socket** the installer writes the files and names those two commands. They end on the same screen.
- **The address and the port are checked.** The name must be in DNS, or be typed twice to go on without. With the socket, a container of the image holds the port for a moment and says a token: the port is free if Docker can publish it, and the name reaches this machine if the token comes back through it. A name that does not reach is a warning, not a refusal: some networks do not let a machine reach itself by its public name.

## Why

- **The `docker` command in the image,** not a client of our own for Docker's API: Compose is a command, not an API, and the install must be one that `docker compose` runs afterwards with nothing special about it. The two binaries add about 70 MB to an image that only an installer and, in step 7, an upgrade use them from.
- **The key made at first start,** not by a third command: without the socket there would be three commands to type, and the middle one would exist only to reach a volume.
- **The screen is `setup --first`'s,** so that the way with the socket and the way without end the same, and are tested as one.

## Consequences

- `deploy/README.md` installs with the one command. `scribant init` and `scribant setup --host` stay, for an install by hand and for a restore.
- The installer does not yet point at the console's Getting started (0163): that is step 10's.
- CI's package test runs the installer both ways, and a device enrols as the first Owner from the link.
