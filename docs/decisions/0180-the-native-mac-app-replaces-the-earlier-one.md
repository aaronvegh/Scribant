# 0180: The native Mac app replaces the earlier one in place

- **Date:** 2026-12-14
- **Status:** Decided by Aaron: "I want it to replace the Tauri app." He left how to Claude.
- **Spec sections:** 9.2, 9.5
- **Builds on:** [0174](0174-the-mac-app-goes-native.md), [0050](0050-signing-and-updates.md), [0017](0017-client-core-and-mac-app.md)

## Question

The native Mac app (0174) has Home, Chat, Mail, Docs and Issues, and could only be run from source. The app on people's Macs was still the earlier one. Does the signed native app ship beside it, as a second app, or in its place?

## Decision

**In its place.** The release workflow publishes the native app, and no longer the earlier one. It reaches a Mac as that app's next update, and opens the accounts already there.

For that, the published native app is the earlier app in everything macOS and Sparkle go by:

- **The same identifier,** `com.innoveghtive.Coldline`, one of the names kept at the rename (0161). A build made on a developer's Mac keeps an identifier of its own, so it never opens the published app's accounts.
- **The same entitlements:** the App Sandbox, and the keychain group that holds each account's database key and the device key's Secure Enclave item. They are in `apps/mac/Release/Entitlements.plist`.
- **The same data folder.** The app's folder holds its accounts themselves, as the earlier app kept them. `scribant-bridge` had looked in a `client` folder inside it, which is how the `scribant` CLI lays out a folder with its keys in files; it now does that only for such a folder. The channel a Mac takes its releases from is kept there too, so it carries over.
- **The same feed and release key,** in `apps/mac/Release/Updates.plist`, and build numbers that go on from the earlier app's.
- **The same link schemes** for an invitation.

**The updater is Sparkle, driven from Swift.** The app is built against the framework `scripts/sparkle.sh` pins, in a target of its own (`Updater`), so the rest of the app and its tests need none. As before (0050), Sparkle shows nothing: the driver tells `UpdatesModel`, which Settings' new Updates tab shows, and the core keeps the channel. Aaron approved the tab as mocked. A build made on a developer's Mac carries the framework and none of its settings, so it never updates itself.

**Checked before signing.** `scripts/release/check-mac-app.sh` refuses a bundle that is not that app: its identifier, its version, the feed, the release key, Sparkle's parts, and that it loads nothing from the Mac that built it. A bundle that failed one of these would install and then strand the Mac it is on.

**Proven on a Mac, as 0050 was.** `apps/mac/update-test.sh` builds the app twice as it is published, sandboxed, under an identifier and a release key of its own. Build 100 found build 101 in a signed appcast, downloaded and verified it in the background, and said it was ready within a second of starting; when it quit, Sparkle installed 101 in two seconds, and the installed app passed `codesign --verify --deep --strict` and started its updater in turn. The same sandboxed build showed Home, Chat, Mail, Docs and a document's page on the fixture org. What a Mac without the team's profile cannot show is the keychain and the Secure Enclave: the first run on a real account is the signed build's.

## Why

One app is what a person expects to have. A second app beside the first would have left each Mac to join again and to move by hand.

## Consequences

- What the earlier app had and the native one has not yet is lost on the Mac until it is built: notifications and the Dock's count, Settings' Devices, Notifications and Appearance, search across every app and Go To, the rest of Chat (making a channel, pins, saved messages, reminders, sending later), and a second org. `apps/mac/README.md` keeps the list.
- The earlier app's Mac build stays in the repository, unpublished, while iOS and iPadOS use the same code. Going back is a revert of this change: the next release is then the earlier app again, with a higher build number.
- A pull request that touches the release's files or the updater still builds, signs and notarizes the app without publishing it.
- The update test is run by hand. Running it in the release workflow is still to do.
