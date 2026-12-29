# 0144: Push in the app

- **Date:** 2026-12-01
- **Status:** Decided by Claude, as delegated. Aaron agreed to `unsafe` in one module of the extension's bridge, as for the Mac's notifications ([0048](0048-os-notifications.md)).
- **Spec sections:** 5.10, 8.6, 10.2
- **Plan:** phase-3-plan.md, step 8
- **Builds on:** [0006](0006-ios-app-shell.md), [0032](0032-presence.md), [0033](0033-notifications.md), [0120](0120-phase-3-scope.md), [0143](0143-the-push-relay.md)

## Question

The relay runs (0143), but nothing sends to it. Step 8 makes a phone show a notification when the server makes one for its owner, with no content passing through Apple or the relay. The plan left these to settle:

1. How a server comes to use the relay, and how an org turns mobile push off.
2. How a phone's token reaches the server, and when it is forgotten.
3. When the server sends a push, and to which phones.
4. How the extension signs in and finds the words, with no app running.

## Decision

### The server and the relay

- **The relay key.** Each instance has one Ed25519 key for the relay (0143), made the first time it needs one and kept in a table of its own, `push_identity`, sealed with the master key under a purpose of its own. It is the instance's, not an org's, so the table has no row-level security; only the server's job runner reads it. The server registers the key with the relay before its first push, and again whenever the relay answers that it does not know it.
- **Where the relay is.** `[push] relay` in `server.toml`, by default our relay, `https://push.coldline.anilineapplications.com:8443`. `[push] enabled = false` turns push off for the whole instance. `relay` may be `http://` only for a relay on the install's own network, as on our instance, where the server reaches its relay at `http://push:8080`. `only_ca` trusts one authority instead of the system's, as the server's other calls out do.
- **The org's switch** (spec 10.2) is `orgs.mobile_push`, on by default. An Owner or Admin turns it off or on with `coldline admin policy mobile-push off|on`, through `Admin.setMobilePush`, which records a `policy_changed` event. When it is off, no push is sent for anyone in the org. Notifications still sync and alert in the apps.

### A phone's token

- **The app asks iOS for a token** after the account's first sync, when iOS asks the person to allow notifications. On each later launch it asks again, and the token reaches the server whenever it is new. The token's environment, `production` or `development`, is read from the provisioning profile a build from Xcode embeds. A build from TestFlight or the App Store embeds none, because Apple removes it, and is `production`; the simulator is `development`.
- **`Devices.registerPush(token, environment)`** keeps one token for the device that calls it, in `push_tokens`, which has the org's row-level security. A device can only register its own token. Registering again replaces it.
- **A token is forgotten** when its device is revoked or its owner disabled, when the relay answers that Apple says it is gone, and when the app registers an empty token because the person turned notifications off.

### When a push is sent

- **When a notification alerts.** The store already decides who is notified, at which level, and whether it alerts, in the change's own transaction (0033). A notification that alerts now also queues a `push` job in the same transaction. A quiet-hours notification queues none.
- **Only if the person is away.** Spec 8.6 sends to mobile only once the desktop has been idle for 2 minutes. The job asks presence whether any of the person's sessions is active. If one is, they have seen it where they are, and no push is sent. The apps now tell presence when the person stops using them: after 2 minutes with no key, pointer or touch, or as soon as the app goes into the background, and again on the next use. Until now, a connected app counted as in use for as long as it ran.
- **To which phones.** Each of the person's devices that is active, has a token, and is not in their `muted_devices` (spec 8.6), while the org's switch is on. The push names the device's id as the account, which is how the phone finds which of its accounts the notification is for, and the notification's id.
- **What the relay answers.** Sent: done. Gone: the token is forgotten. Not registered: the server registers and sends again. Limited: the job is tried again after the time the relay gives. Any other failure: the job's usual retries.

### The extension

- **It signs in as the device,** with the same Secure Enclave key, through the Rust core linked into it as a static library: the TLS-bound sign-in (0010) and Cap'n Proto have no Swift implementation, and two would drift. It fetches the notification with `notifications.fetch`, which also answers with the name of who caused it, as the directory shows them, and the count of the person's unread notifications for the badge, so the extension needs no sync. Then it ends the connection.
- **What it needs to sign in** is kept by the app in the keychain group it shares with the extension, one item per account: the org's address and the address it connects to, extra trusted roots, the org's pinned key, the device's id, the person's id and the org's name. Nothing of the database is shared. The item goes when the account is removed.
- **The bridge from Swift to Rust** is a C interface of a few functions that pass text in and out, in one module, the only one with `unsafe` in the extension's crate. Aaron agreed to it. Each function's safety comment says what the caller promises.
- **The words** come from the app's Fluent strings, the same messages the Mac's alerts use, read by the Rust core with `fluent-bundle`. The app's `PUSH_NEW_ACTIVITY` string, which iOS shows if the extension does not run at all, is in the app's `en.lproj/Localizable.strings`, written from the Fluent message of the same meaning by the extension's crate; a test fails if the file and the message differ. If the extension runs out of time it shows "New activity in" and the org's name, worded before it starts to fetch.
- **The badge** is the count of unread notifications in every account on the phone (0120), set by the extension from what it fetched, and by the app as it reads. Both keep each account's count in the App Group the app and the extension share, under the account's device id, and show the sum, so a push to one account does not undo the others' counts. The extension never sets the badge to 0: iOS takes 0 to mean nothing is unread and clears every notification of the app, the one it is showing among them, so a sum of 0, which can only be a count gone wrong, leaves the badge as it was. (Added 2026-12-01: the first real pushes were delivered and cleared at once, as the server on our instance predated the unread count and the extension read none as 0.)
- **Touching a notification** opens the app on what it is about, as clicking an alert does on the Mac (0048). The extension puts the account, the notification and what it is about in the notification it shows, and the app reads them as it reads its own alerts'. A notification shown without the extension, if it could not run, opens the app as it was.
- **Signing.** The extension is a second target with its own App Store profile, `IOS_NSE_PROVISIONING_PROFILE`, which Aaron made on 2026-12-01. The app's entitlements gain `aps-environment`, and the app's App Store profile must allow push and the App Group. Tauri signs only the app's own target, and its export options name only the app's profile, so the Release workflow no longer gives Tauri the certificate and profile ([0138](0138-testflight-from-ci.md)). Instead it:
  - imports the Apple Distribution identity into a keychain of the run's own, as the Mac job does (0050);
  - runs `scripts/release/sign-ios-project.sh`, which checks each profile is the team's and for its target's identifier, installs both, and writes `release-signing.yml`, a description that includes `project.yml` and signs each target's release configuration by hand with its profile, from which xcodegen generates the project. It also adds both profiles to the export options Tauri merges into its own;
  - removes the keychain and both profiles at the end.

  `scripts/release/check-ios-app.sh` now checks the extension as it checks the app, that the app's push environment is `production`, and that both share the keychain group and the App Group.
- **The app asks iOS** through the shell plugin's `register_push` (0126), once an account has caught up. iOS asks the person, registers with Apple, and the plugin answers with the token and the environment, `denied`, or `failed`. Each account then gives its server the token, or an empty one after `denied`; after `failed` nothing is sent, and the next launch asks again. On iOS the app no longer asks for leave to notify when it starts, as the Mac does: the push registration asks.

## Why

- **The server decides who is told, once.** Push reads the alert the store already decided, so quiet hours, levels and access are worked out in one place, and a push can never reach someone the notification would not.
- **A job, not a call in the change's transaction,** keeps a slow relay from holding a write, and gives retries for free. The job reads everything again when it runs, so a notification read or deleted meanwhile, or a device revoked, sends nothing.
- **Presence, not a timer per notification,** follows the spec: a person at their desk is not buzzed in their pocket. It costs one question to presence per push.
- **The device's id as the account** needs nothing new on the phone, which already keeps each account's device id, and tells Apple nothing about the person.
- **One sign-in, in Rust,** keeps the extension as safe as the app: it checks the org's key and binds the signature to the TLS session, as the app does.
- **The keychain, not the App Group's files,** for the sign-in details: the extension needs them while the phone is locked, as the Secure Enclave key is, and the keychain item uses the same protection, available after the first unlock.

## Consequences

- The server side, with the relay key, the switch, tokens, the job and the presence rule, ships first, in a pull request of its own, because it changes the server. The app, the extension and the release's second profile follow.
- The end-to-end test runs two clients against a real server and a stand-in relay. A mention from one makes a push request for the other's phone, and none when the other has muted that phone or is active.
- The first TestFlight build never asked for push: the iOS shell's capability did not grant `register_push`, so Tauri refused it before iOS heard of it, and the page only logged it. The capability now grants it, and a test checks that it grants every shell command and nothing else (2026-12-01).
- The first build that registered sent its token as `development`, because it took a missing profile for a development build. The relay sent the push to Apple's development service, which refused the token, and the server forgot it, as it should for a token Apple says is gone. A device build with no profile is now `production`, and a test covers each case (2026-12-01).
- A real push to a locked iPhone and iPad is checked by hand on each release, since the simulator never runs the extension ([0006](0006-ios-app-shell.md)).
- Presence is held in memory on each server. With more than one node, a push may go to someone active on another node. One node is all any install runs today.
