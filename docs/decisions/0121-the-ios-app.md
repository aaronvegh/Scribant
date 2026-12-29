# 0121: The iOS app: its project, coming back from the background, and how it is tested

- **Date:** 2026-11-24
- **Status:** Decided by Claude, as delegated. One part is open and needs Aaron: where CI runs the simulator test.
- **Spec sections:** 5.3, 5.10, 5.11, 5.13, 9.2, 9.3
- **Plan:** phase-3-plan.md, step 3
- **Builds on:** [0006](0006-ios-app-shell.md)

## Question

Step 3 makes `apps/client` build for iOS and iPadOS. The plan left two decisions to it: whether the generated Xcode project is kept in the repository, and how iOS is tested in CI. The work raised a third: how the app learns that it is back from the background.

## Decision

### One app crate, a library on iOS

`coldline-app` is a library, and the Mac's `main` calls it. On iOS Xcode's own binary does, through Tauri's entry point. It is a static library there, never a `cdylib` (0006).

What is the Mac's alone is built on the Mac alone: the menu bar, the Settings window, Sparkle, files dragged in from the Finder, and a window's place in the Dock. **The UI stays one**, so the commands and their types exist on iOS too. There the menu's description is checked and comes to nothing, and what cannot be done is refused.

### The project's description is kept; the Xcode project is not

`apps/client/src-tauri/gen/apple/` holds `project.yml`, the sources, the entitlements, `Info.plist` and the assets, and these are reviewed in a diff. The `.xcodeproj` is written from them by xcodegen and is ignored, as is what a build leaves. The plan's alternative, generating everything at each build from a template, would hide the entitlements from review.

### Keys and files

- **The device key is in the keychain group the Notification Service Extension will share,** and nothing else is. The app's own group is named first in the entitlements, so it is where an item goes when no group is named: the database's key stays there (spec 5.3, 5.10; 0004).
- **On iOS the system judges the server's certificate.** iOS gives an app no list of trusted authorities to read, so the list the Mac app builds came back empty there, and every server with a public certificate looked untrusted. The first build on Aaron's iPhone found it, on 2026-11-25; the simulator test had not, because its server has an authority of its own, which the test hands to the app. On iOS the app now asks the system (`rustls-platform-verifier`), with an org's own authority as an anchor beside the system's. The pinned org key is still checked after it, as on the Mac (spec 5.2, 5.3).
- The app reads the shared group's name, with the team's prefix, from `Info.plist`, where the build writes it. A build that is not signed has no prefix, and then uses the app's own group.
- **Files are protected until the first unlock,** by entitlement, as the keys are, so that what arrives while the phone is locked can be fetched (spec 5.11).
- The project names the App Group now. The extension itself is step 8.

### Coming back from the background

iOS closes a suspended app's sockets without telling it (0006, findings 4 and 8). A connection can look open and be dead.

- **When the app comes to the front, every account asks the server something at once.** With no answer in five seconds the engine gives the connection up and makes another. If it was waiting to try again, the wait is cut short.
- **The event is tao's `Resumed`,** which is UIKit's "will enter foreground". 0006 said the core must watch UIKit's pairs itself, because tao's suspend and resume are not a pair. That is not needed: the core does nothing when the app goes away, only when it comes back, and tao reports that faithfully. A glance at Control Centre sends no event, and would cost one question if it did. So the app needs no `unsafe` of its own for this.
- **Every failure to connect is a reason to try again,** as it already was: only the server refusing the device stops the engine. `EBADF` and `EHOSTUNREACH` need no case of their own.

### How it is tested

- **In the client core,** against the real server and PostgreSQL, with a proxy that kills connections silently, as iOS does: a dead connection is found on return and replaced within eight seconds; a working one is kept; a long wait is cut short.
- **In the simulator,** `scripts/ios-test.sh`: a server of its own, the CLI enrolled as the Owner, Sam invited, and the app driven as Sam by a UI test. It enrols through the org's own certificate authority, checks the key's fingerprint, and sees Home greet Sam. It goes to the background; the Owner posts in #home; on return Home must show #home unread, and must not have before.
- **The UI test is a project of its own** (`apps/client/ios-tests`). The app's project builds only through the Tauri CLI (0006, finding 9), so the test finds the app where it is installed, by its identifier.
- **CI lints the app for iOS** on every change to Rust, in the Mac job, once the runner has Xcode's iOS platform. Until then that step warns and passes.
- Push is not tested in the simulator, which never runs a service extension (0006).

## Open: where CI runs the simulator test

The plan says step 3 is done when CI builds the app and runs it in the simulator against a real server. The simulator needs the Mac runner, and the server needs PostgreSQL, which the Mac runner does not have (0043). The script passes on Aaron's Mac, which has Docker.

The Mac runner also has no iOS SDK: its Xcode has no iOS platform, or it has the command line tools alone. So it cannot yet lint or build the app for iOS either.

**For Aaron:** Xcode with the iOS platform and a simulator on the Mac runner, and PostgreSQL there, by Docker or installed, would let CI lint the app for iOS and run `scripts/ios-test.sh` as it is. Until then both are run by hand, on Aaron's Mac, before a build goes to a device.

## Still to come

- **Opening a link or a file outside the app** is refused on iOS for now. Tauri's opener plugin would do links, but it brings two unmaintained crates into the lockfile, which the advisory check refuses. It goes in the Swift plugin of our own that push and the pickers need (steps 8 to 11).
- **Leaving the app's data out of device backups.** The database's key never leaves the device, so a backup holds a database nothing can open; it should not hold it at all.
- **A build on Aaron's iPhone and iPad,** which is his to sign.

## Consequences

- Spec 5.13 and 9.2 say this.
- The Mac app is unchanged in what it does. Its crate is now a library and a two-line `main`.
