# 0004: When a device key can be used

- **Date:** 2026-11-12
- **Status:** Decided
- **Spec sections:** 2.3, 2.8, 5.3, 5.10, 5.11, 10.2

## Question

Spec 5.3 said that using the device key needs a local unlock (biometrics or the device PIN), lasting as long as org policy says. Spec 5.10 has the iOS Notification Service Extension sign with the same key while the device is locked in someone's pocket, where no unlock can happen. Both cannot hold. Spike 1 showed the conflict on real hardware.

## Decision

Aaron chose:

- **The device key needs no biometric or PIN check of its own.** It can be used once the device has been unlocked after starting up. On Apple platforms that is `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly` with `kSecAccessControlPrivateKeyUsage` and no user-presence flag, as in Spike 1.
- **One key per device, not two.** A second key limited to fetching notifications was considered and not chosen.
- **No app lock.** Coldline does not ask for Face ID, Touch ID or a passcode to open. It relies on the device's own lock screen. The "Local unlock lasts" policy is removed.
- **The same rule on every platform,** Macs included, although only mobile needs it for push.

## Why

- Spike 1 (`spikes/1-tauri-ios`) showed that the extension can find the shared Secure Enclave key and sign with it in 9 to 11 ms while the device is locked, but only if the key has no user-presence requirement.
- With a user-presence requirement, notifications could only say "New activity in \<org>" unless Coldline had been unlocked in the last few minutes. That defeats spec 5.10's content-free push design.
- One key and one rule on every device is simpler to build, explain and test than two keys or a per-platform rule.

The options and their trade-offs:

| Option | Previews in notifications | Someone holding an unlocked device | Cost |
| --- | --- | --- | --- |
| One key, no check (chosen) | Yes | Can use Coldline as the owner | Simplest |
| Two keys: one checked, one for notifications only | Yes | Sees notification previews only | A second key, enrolment and server role |
| One key, checked | Only soon after an unlock | Nothing without the unlock | Generic notifications most of the time |

## Consequences

- **A weaker position for an unlocked device.** Anyone holding the device while it is unlocked can use Coldline as its owner until the device is revoked. Spec 2.8's threat table now says so. The device's lock screen, the key staying in secure hardware, remote revocation and the 30-day wipe still apply.
- **The key is safe while the device has not been unlocked since starting up.** A stolen phone that is switched off, or restarted, cannot use the key.
- **The local store follows the same rule.** The SQLCipher key (5.11) is readable once the device has been unlocked after starting up.
- **Spec changes in this change:** 2.3 and 5.3 state the rule; 2.8's lost-device row is updated; 5.11 no longer refers to an unlock; 10.2 loses the "Local unlock lasts" policy; section 12 gets a row.
- **Policy can return later.** If teams ask for an app lock, it can be added as an org policy without changing the key, because the key does not depend on it.
