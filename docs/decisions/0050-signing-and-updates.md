# 0050: The signed, notarized Mac app, updated by Sparkle on three channels

- **Date:** 2026-11-15
- **Status:** Decided. Aaron chose Sparkle over the Tauri updater, to keep the sandbox, and agreed to `unsafe` in one more module for it. He chose to have all three channels now, and to leave the org's delay for later. He left the other technical choices to Claude.
- **Spec sections:** 9.5, 9.2, 6.12

## Question

Phase 1 step 12 ends with "the signed, notarized build with the updater". Decision 0025 (answer 5) says the app is signed with Aaron's Developer ID, notarized, and updated automatically from Phase 1, and that Aaron holds the certificate and the release key, never Claude. Spec 9.5 named the Tauri updater, listed three release channels, and let org policy delay updates by up to 30 days. It did not say:

- how the updater works inside the App Sandbox that decision 0017 put the app in;
- what cuts a release on each channel, and how a device chooses one;
- where releases are published, and how;
- whether the org's delay comes now.

## Decision

### Sparkle, not the Tauri updater, so the sandbox stays (Aaron)

**The Tauri updater cannot install inside the sandbox.** Its macOS install swaps the new `Coldline.app` into place with a rename at the app's own path, such as `/Applications/Coldline.app`. When that is refused, it falls back to an AppleScript `do shell script … with administrator privileges`. The sandbox refuses writes outside the app's container, so the rename fails. The shell the fallback starts is the app's child, and inherits the sandbox too. Updates would download, but never install.

**Sparkle 2 can.** It is the standard Mac updater, and supports sandboxed apps: its installer runs outside the sandbox, started through an XPC service in its framework. The app reaches that service through two Mach names, `com.innoveghtive.Coldline-spks` and `-spki`, which the entitlements allow as temporary exceptions.

**The alternative was to drop the sandbox** and keep the Tauri updater. That is simpler, but a compromised web view could then reach the person's files, where today it is held to the app's container. Spec 2's threat model counts hostile message content, which the web view renders.

**Proven on a Mac before CI was written.** A signed, sandboxed build 0.0.1 found 0.0.2 in a signed appcast, downloaded and verified it in the background, and reported it ready within two seconds of starting. When it quit, Sparkle installed 0.0.2 in two seconds, and the installed app passed `codesign --verify --deep --strict`.

### How Sparkle is used

**Licences.** Sparkle is MIT. Its framework includes bsdiff (BSD-2-Clause) and sais-lite (MIT). All are compatible with AGPL-3.0-or-later.

**Version and checksum.** `scripts/sparkle.sh` fetches Sparkle 2.10.1 from its GitHub release and checks the archive's SHA-256 before unpacking. A new version is a change to that script, reviewed like a dependency.

**Loaded when the app starts, not linked.**

- The release build carries `Sparkle.framework` in `Contents/Frameworks`. It also carries Sparkle's settings, from `Updates.plist`, merged into its `Info.plist`.
- At start, `apps/client/src-tauri/src/sparkle.rs` loads the framework when both are present. If either is missing, there is no updater.
- So `cargo test`, Clippy and `tauri dev` need no Sparkle.
- A build made on a developer's Mac never updates itself to a published one. Its Settings say so.

**`unsafe` in one more module (Aaron).** `sparkle.rs` is the second module of the app allowed `unsafe`, on decision 0005's and 0048's terms:

- a scoped `allow` naming this decision;
- a `SAFETY:` comment on each block;
- `unsafe_code = "deny"` everywhere else.

It needs `unsafe` for four things:

- loading the framework;
- defining the two Objective-C classes Sparkle calls;
- creating Sparkle's objects;
- sending Sparkle's messages, which have no Rust bindings.

The classes declare Sparkle's protocols, so `objc2` checks each method's types against Sparkle's own in debug builds.

**Sparkle shows nothing of its own.** Every string the person reads comes from Fluent (decision 0045), so Sparkle's windows are not used.

- **The user driver.** This is the object Sparkle tells what to show. Ours passes what is happening to the Settings window's Updates section, and answers Sparkle as spec 9.5 asks: check automatically, download in the background, install on quit.
- **The delegate.** It gives Sparkle the channels this device takes. It also hears when a release downloaded in the background is ready, and keeps the block that installs it at once.

**Sparkle's settings** (`Updates.plist`):

- checks every six hours, with automatic downloads;
- no system profile is sent;
- the installer runs through its launcher service;
- `SURequireSignedFeed` and `SUVerifyUpdateBeforeExtraction` are on, so the appcast and every archive must be signed with the release key before anything is unpacked.

### Three channels in one appcast (Aaron)

**What publishes where.** The release workflow (`.github/workflows/release.yml`) runs on the self-hosted Mac. `scripts/release/version.mjs` decides what each run makes:

| Trigger | Channel | Version |
| --- | --- | --- |
| Push to `main` | Nightly | `<workspace version>-nightly.<run>` |
| Tag `v1.2.3` | Stable | `1.2.3` |
| Tag `v1.2.3-beta.4` | Beta | `1.2.3-beta.4` |
| A pull request that touches the release's files | none | Built, signed and notarized, not published |

- A tag must match the workspace's version in `Cargo.toml`, so a release is cut by raising that first.
- **The build number** is the workflow's run number, which only grows. Sparkle compares build numbers, so every release is newer than the ones before it, whatever its channel.

**One appcast for every channel.**

- Stable's items name no channel. Beta's and Nightly's name theirs.
- The delegate allows Beta's channel on Beta, and both on Nightly. So each channel also takes the releases of the steadier ones.
- A device moved from Nightly to Stable keeps the build it has until a Stable release is newer. Sparkle never installs an older build.

**The setting.**

- Each device chooses its channel in Settings ▸ Updates. Stable is the default.
- The choice is kept on the device in `updates.json`, as the appearance is (decision 0046), and belongs to no org.
- Changing it starts a check soon.

**Coldline ▸ Check for Updates…** opens Settings on Updates and checks now. The Settings window can now be opened on a named section.

### Publishing to the updates host

**Where.** Releases are static files at `https://updates.anilineapplications.com/coldline/`, served by the data-centre box's web server (decision 0041). The repository is private, so GitHub Releases cannot serve them.

**What goes up.**

- `Coldline-<version>.zip` is what Sparkle installs.
- `Coldline-<version>.dmg` is for a first install.
- `Coldline.dmg`, `Coldline-Beta.dmg` and `Coldline-Nightly.dmg` are always each channel's newest.

**The appcast.**

- It is written from `releases.json`, the list kept beside it, by `scripts/release/appcast.mjs`. Nothing parses XML.
- The newest three releases of each channel are kept; the files of the rest are removed.
- The appcast is signed with `sign_update`, which embeds the signature, and verified before upload.
- Before anything is published, the archive's signature is checked against `SUPublicEDKey` in `Updates.plist` (`scripts/release/verify-signature.mjs`). If the secret and the key in the repository were not a pair, every installed app would quietly refuse every update.

**The upload.** `scripts/release/publish.sh` uploads over SFTP, with a key for one account that logs in to that folder.

- Archives go first.
- The list and the appcast then replace the old ones by rename, so the appcast never names a file that is not there.
- Removed files go last.
- Only one release runs at a time.

**Signing in CI.**

- The certificate goes into a keychain made for the run.
- Before the build, `scripts/release/check-signing.sh` signs a small file the same way. If codesign refuses, the run stops in seconds, not after the build.
- **Apple's Developer ID G2 intermediate is installed once in the runner's System keychain.** codesign must find the certificate's issuer, and never fetches it. `security verify-cert` can fetch it, so it passes where codesign fails. codesign then reports only `errSecInternalComponent`. trustd, which finds the issuer, does not reliably look in a keychain made for a run, even one on the search list. On a developer's Mac, Xcode puts the intermediate where trustd always looks. The intermediate is public. The workflow checks it is there by its SHA-256, and says how to install it if not.
- Each part is signed inside out, as Sparkle's documentation gives for a sandboxed app signed outside Xcode. The app is signed last, with its entitlements and the hardened runtime.
- The app and the disk image are each notarized with the App Store Connect key, and stapled.
- The keychain and every secret file are removed when the job ends, whether it passed or not.

The secrets are:

| Secret | Holds |
| --- | --- |
| `MACOS_CERTIFICATE_P12`, `MACOS_CERTIFICATE_PASSWORD` | The Developer ID Application certificate, base64, and its export password |
| `MACOS_PROVISIONING_PROFILE` | The Developer ID provisioning profile for `com.innoveghtive.Coldline`, base64 (the keychain entitlement needs one) |
| `APPLE_API_KEY_P8`, `APPLE_API_KEY_ID`, `APPLE_API_ISSUER` | The App Store Connect API key, for notarizing |
| `SPARKLE_PRIVATE_KEY` | The release key: Sparkle's EdDSA private key |
| `UPDATES_SSH_KEY`, `UPDATES_SSH_KNOWN_HOSTS`, `UPDATES_SSH_TARGET` | The SFTP account on the updates host: its key, the host's key, and `user@host` |

The release key's public half is in `Updates.plist`, in the repository.

### Proc macros are not stripped in release builds

The `strip` in macOS 27.2's command line tools writes Rust proc-macro dylibs with a broken LINKEDIT string pool. rustc then cannot load them, and reports "can't find crate". `[profile.release.build-override] strip = false` leaves proc macros and build scripts unstripped. They never ship. The app's own binary is still stripped of debug information.

### The org's delay waits for org policy (Aaron)

Spec 9.5 lets an org delay updates by up to 30 days. That needs an org setting on the server, which the admin sets and the client reads before it installs. It comes with org policies (spec 10.2), not here.

Until then, every device installs what its channel offers. Our org is the only one, and the gate wants every update at once (decision 0025).

## Why

- Keeping the sandbox keeps the web view, which renders untrusted content, away from the person's files. Sparkle is the established way to update a sandboxed Mac app.
- Sparkle's own windows would show strings outside Fluent. Driving it from Rust keeps every word in the person's language, and shows the updater where the person already looks: Settings.
- Loading Sparkle at start means builds made on a developer's Mac never update themselves to a published one, and need nothing extra to build.
- One appcast with channels is Sparkle's own model. It needs one file, one signature and one feed address, whichever channel a device takes.
- Writing the appcast from a JSON list means the workflow never parses XML, and the list can be checked strictly.

## Consequences

- **Spec changes:**
  - 9.5 names Sparkle in place of the Tauri updater, and says how the channels and the setting work, and that the org's delay comes with org policies.
  - The decision log gains this decision.
- **Plan.** Step 12's last item is done when the release workflow has signed, notarized and published a Nightly from `main`.
- **Reviews.** Changes to `sparkle.rs`, `Entitlements.plist`, `Updates.plist` or the release scripts are treated as security-sensitive, as for the key module.
- **Before the first release, Aaron:**
  - makes the release key with Sparkle's `generate_keys` and puts its public half in `Updates.plist`;
  - adds the SFTP account, the DNS record for `updates.anilineapplications.com`, and its Caddy site;
  - sets the secrets above;
  - sets up the runner: the `ci` account stays logged in, the runner is its LaunchAgent with Cargo on its path, and Apple's Developer ID G2 intermediate is in its System keychain.

  The Tauri updater's key, made before this decision, is not used. Its secrets are removed.
- **iOS** updates through the App Store (spec 9.5), so none of this applies there.
