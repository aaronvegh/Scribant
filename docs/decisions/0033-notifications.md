# 0033: Notifications: private annotations decided by the store, alerted by the client

- **Date:** 2026-11-14
- **Status:** Decided. Aaron left the technical choices to Claude.
- **Spec sections:** 4.4, 5.10, 6.3, 7.3, 8.1, 8.6

## Question

Phase 1 step 8 adds notifications. The server decides what notifies whom, from each user's preferences: per channel, quiet hours, per device (8.6). It records each notification, so that `notifications.fetch` works when mobile push arrives in Phase 3 (5.10). Desktop clients raise them locally. The SDK's `notify` interface arrives here, with its scope (7.3). The test: each trigger in 8.6 that exists in Phase 1 has a test, including preferences and access lost before delivery. The plan suggested notification rows with a short lifetime, and preferences as private annotations. The spec does not say:

- where a notification is kept, or how it reaches the client;
- which triggers exist before Chat and Mail;
- how levels, quiet hours and devices combine, and what each silences;
- what happens to a notification whose object the person can no longer view;
- how long a notification is kept;
- what an app may send, and to whom.

## Decision

**A notification is a private annotation.** It is of the built-in kind `coldline.notification`, held by the person notified, on the object it is about, keyed by its own id. Its value holds the trigger (`mention`, `share` or `app`), who caused it, an app's namespace, title and text, whether it alerts, and whether it has been read.

- It needs nothing new to reach the client. It arrives by sync as any private annotation does (decision 0028), only to its holder, and only while they can view its object.
- It goes when the object goes from the device: a person who loses access before their device connects never receives it.
- `notifications.fetch(id)` gives it, with its object, only to its holder while they can view the object. The same rule decides who may see it everywhere.
- Only the platform creates one. Its holder may change `read` and nothing else, or clear it.
- Event details hold ids and the trigger, never an app's title or text (decision 0009).

**The store decides who is notified**, in the same transaction as the change that causes it. The triggers that exist in Phase 1 before Chat and Mail are:

| Trigger | Who is notified |
| --- | --- |
| A mention in rich text (8.2) | The people named, and the members of the groups named. Only mentions that are new: on create, and those an update adds |
| A grant of a role on an object (4.10) | The person, or the group's members |
| An app's notification (7.3) | The people named and the members of the groups named, at most 100 names |

- `@here` and `@channel` mentions come with Chat (step 13), which knows a channel's members. So do direct messages, replies and every new message in a channel at level `everything`. New mail comes with Mail (step 16).
- Nobody is notified of their own doing, or about an object they cannot view.
- Disabled users are not notified.

**Preferences are private annotations too**, which the user sets like any other.

- **Levels:** `coldline.notification_level` on a container: `everything`, `mentions` or `nothing`. The nearest container above the object that has one decides; with none, the level is `mentions`.
  - `nothing` silences mentions and apps' notifications.
  - It never silences a share, since nothing else would tell the person.
- **Settings:** `coldline.notification_settings` on the org root.
  - **Quiet hours:** from and to as `HH:MM`, in the user's time zone (an IANA name, UTC if none). They may cross midnight. During quiet hours a notification is still kept and listed, but made not to alert.
  - **Muted devices:** a list of device ids. A muted device lists notifications but never alerts.
- Org defaults, and mandatory urgent posts in announcement channels, come with Chat and the admin console. Until then the default is `mentions` everywhere.

**The client alerts.** It raises `Change::Notified` for notifications that arrive and are its user's, unread, made to alert, with this device not muted.

- It works out what is new by comparing the notifications it holds before and after each delivery: events, snapshots and objects gained.
- Everything that arrives together is one change, with a count and the newest. A burst after a reconnection is one alert.
- An account's first sync never alerts: what it brings is old.
- The client lists notifications, newest first; marks them read or unread; clears them; and gets and sets levels and settings. The bridge gains the same commands.
- Raising them as OS notifications is the shell's work, with the other client foundations in step 12.

**Apps notify through `sdk.notifications().send`**, with `notify = true` in their manifest.

- An app sends only about an object it may read, and its user can view.
- It names at most 100 people or groups, with a title of 1 to 200 characters and text of at most 1,000.
- Whom it reaches follows the same rules, so an app cannot tell who was skipped.

**Notifications are kept 30 days.** A daily job per org removes older ones, 500 at a time, each with its event, so devices remove them too.

**Time zones** come from `jiff`, with its time zone database built in (MIT or Unlicense). Quiet hours then work the same on every server, whatever the host has installed.

## What waits, and for what

- **Mobile push**, and "mobile only after the desktop has been idle for 2 minutes", come with the push relay and the iOS app in Phase 3. The idle state is already in presence (decision 0032).
- **Org defaults, mandatory notifications and the remaining triggers** come with Chat (step 13) and Mail (step 16).
- **OS notifications on the Mac** come with the client foundations (step 12). The preferences UI comes in step 17.
- **Notifications outside the sync scopes:** in Phase 1 the client syncs the whole tree the user can view, so every notification reaches it. When sync windows arrive, notifications will be delivered whatever the window.

## Why

- **Private annotations, not a table of their own:**
  - They already have what notifications need: a holder, a value checked against a kind, events delivered only to the holder, deletion with the object, and sync to every device.
  - "Only while the holder can view the object" is then the rule that already holds for annotations, not a second rule to keep in step with it.
  - The plan's short-lived rows become a purge job over the same rows.
- **Decided in the store, in the change's transaction:** a notification exists if and only if its cause does, and permissions are checked by `coldline-authz` at that moment, as the person notified.
- **Shares cannot be silenced**, because a person who silenced a space would otherwise never learn of something shared with them in it.
- **Quiet hours mark a notification rather than hold it back:** the person still finds it when they look. The server knows the time zone, so every device agrees.
- **Muting on the client:** the server has nothing to send to a desktop, which raises its own alerts. Push, when it comes, reads the same list.
- **The client works out what is new**, rather than the server marking it: the same notification may arrive by an event, a snapshot or a gained object. Comparing what is held catches each once.

## Consequences

- `coldline-model` gains the built-in kinds `coldline.notification`, `coldline.notification_level` and `coldline.notification_settings`, the mentions found in a validated body, and the `notify` scope.
- `coldline-store` gains `notifications`:
  - the triggers, called from create, update and grant;
  - `Store::notify_for_app`, `Store::notification` and `Store::purge_notifications`;
  - the `purge_notifications` job;
  - a partial index on notifications by org and time.
- `coldline-sdk` gains `Notifications::send`; `coldline-plugin-host` checks the scope.
- The protocol gains `Session.notifications @6` and `Notifications.fetch`. Its fuzz seeds include a fetch.
- The client core gains `notifications`, `mark_notification`, `clear_notification`, `notification_level`, `set_notification_level`, `notification_settings`, `set_notification_settings` and `Change::Notified`. The bridge gains the same commands.
- Tests:
  - in the store: each trigger, levels, quiet hours, holders and purging;
  - in the SDK: with and without the scope, and to people who cannot view the object;
  - over the server: fetching;
  - in the client: alerts, a muted device, read and clear, and access lost before delivery.
