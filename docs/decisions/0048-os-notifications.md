# 0048: OS notifications on the Mac, through the notification centre

- **Date:** 2026-11-15
- **Status:** Decided. Aaron agreed to `unsafe` in one module for this. He left the other technical choices to Claude.
- **Spec sections:** 8.6, 9.2

## Question

Phase 1 step 12 asks for "OS notifications". Decision 0033 settled what alerts, and left raising the alerts to the shell. Its rules: the client raises `Change::Notified` for notifications that arrive unread, outside quiet hours, with this device not muted, and a burst is one change. The spec does not say:

- which system interface posts the alerts, and what that costs;
- how an alert is worded, and in which language;
- what clicking one does;
- whether the Dock shows a count.

## Decision

### Apple's notification centre, with `unsafe` in one module (Aaron)

Alerts go through `UNUserNotificationCenter`, Apple's current interface, using `objc2-user-notifications`. That crate, `objc2`, `objc2-foundation` and `block2` are MIT or Apache-2.0, and are already in the lock file through Tauri.

**Why `unsafe` is needed.** Most of the calls are safe in `objc2`. Two things are not:

- Defining the notification centre's delegate, the Objective-C class that hears when an alert is clicked or is about to show, needs `define_class!` with `unsafe impl` and an `unsafe` call to `init`.
- Reading the `NSError` that a completion handler is given means dereferencing a raw pointer.

**The terms, as decision 0005 set for the platform key module:**

- `apps/client/src-tauri/src/notify.rs` is the only module of the app that opts out of `unsafe_code = "deny"`, with a scoped `allow` that names this decision.
- Each `unsafe` block or impl carries a `SAFETY:` comment saying why it is sound.
- Any other `unsafe` still needs its own decision.

**The alternatives:**

- **Tauri's notification plugin.** It needs no `unsafe` in our code. But it posts through Apple's deprecated `NSUserNotification`, cannot say that an alert was clicked, and shows development builds' alerts as Terminal's.
- **An Objective-C file, as Spike 1 used for push.** It moves the code out of Rust, but calling it from Rust is still `unsafe`.

### The UI words each alert; the shell posts it

The core's `notified` change goes to the main window.

**How the alert is worded.** The UI words it in the person's language (decision 0045):

- **A mention:** "Ada mentioned you", over "in Roadmap".
- **A share:** "Ada shared something with you", over the object's name.
- **An app's notification:** its own title and text, as the app wrote them.
- **An actor not in the directory the person can see:** the alert says "You were mentioned" without naming them.
- **A burst:** one alert, "3 new notifications", with the newest one's title under it.

**What every alert carries:**

- The subtitle is the org's name.
- Each org's alerts are grouped together in Notification Centre.

**Posting.** The UI passes the words to `notify`, and the shell posts them with the default sound.

- The request's identifier is the account and the notification, so a click says both. Both are checked to be plain ids.
- The text must be plain and at most 2,000 bytes.

**While Coldline is in front, the alert still shows.** Until the notifications list arrives in step 17, there is nowhere else in the app to see it. Step 17 decides again.

### A click brings Coldline forward on the alert's org

Clicking an alert:

- brings the main window forward;
- switches to the org the notification came to;
- marks the notification read.

The delegate raises `notificationOpened` with the account and notification, and the UI does the rest. Opening the object itself comes with the apps that show objects: Chat in step 13 opens its message.

### The Dock badge counts what is unread

The Dock badge shows the count of unread notifications across every org on the device, and none at zero.

- The UI keeps the count from a live query of each account's notifications (decision 0043).
- It sends the count with `setBadge`.

### Permission is asked once, at launch

At launch the shell asks to alert, sound and badge. macOS asks the person the first time, and later launches use the choice in System Settings.

If they refuse, nothing is posted and nothing else changes. Coldline does not ask again.

### Development builds

The notification centre needs an app bundle with an identifier. A development build run from the command line has none, and asking for the centre there ends the process. So the shell checks for a bundle first, and without one it logs that notifications are off and posts nothing.

An unsigned bundle is refused permission by macOS: `UNErrorDomain` error 1, "notifications not allowed". That refusal is logged. Alerts are seen in signed builds, which come with the signed build later in step 12.

## Tests

- **Rust:**
  - a request's identifier is read back as the account and notification it was posted with, and anything else is refused;
  - text that is not plain is refused.
- **App:**
  - the words of each kind of alert, with and without the actor;
  - a burst;
  - the unread count.
- **By hand.** A debug bundle started without error. It set its delegate, and asking for permission came back with the refusal an unsigned app gets, logged.

## Consequences

- iOS uses the same notification centre in Phase 3, where the same module can serve. Push arrives through the extension (decision 0006).
- Step 17's notifications list may stop showing alerts while Coldline is in front, for what is on screen.
- Reviews treat changes to `notify.rs` as security-sensitive, as for the key module.
