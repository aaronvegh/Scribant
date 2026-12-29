# 0184: Syncing what a device needs

- **Date:** 2026-12-17
- **Status:** Decided by Aaron on 2026-12-17: a device keeps every channel the user has joined and every issue list they can view, and something shown for the first time looks as described below. Proposed by Claude as the design note for the plan's stabilisation step 4, "syncing only what a device needs (spec 5.6), from a design note Aaron approves" ([0173](0173-stabilisation-and-a-lighter-process.md)).
- **Spec sections:** 5.6, 5.11, 9.4
- **Builds on:** [0054](0054-message-windows-and-queued-actions.md), [0166](0166-access-worked-out-where-it-changed.md), [0172](0172-a-snapshot-newest-first-with-its-size.md), [0183](0183-reconnecting-without-a-snapshot.md)

## Question

Spec 5.6 said a device subscribes to the directory, its mailboxes, its direct conversations, and the channels and folders that are pinned or open. Everything else is fetched when it is needed.

A device does not do that. It subscribes to one scope, the org's root, so it holds everything its user can view: every channel's newest 200 messages, the newest 1,000 mail items, and every issue, document and file. On the large org:

- Claude's device holds about 44,000 objects in 432 MB. The Owner's first sync took over a minute (0172).
- A team member's device holds about 150 MB (0171), most of it other teams' channels, issues and files. They are in open spaces, so the member can view them, but rarely opens them.
- A reconnect with nothing to send takes about 2.4 s, against 145 ms on the team fixture (0183). The server works out, on every reconnect, everything the user can view in the device's scopes. With the root as the only scope, that is the whole org.

What should a device hold, and how do the screens show what it does not hold?

## Proposal

### What a device keeps up to date

| Scope | What it holds | When |
| --- | --- | --- |
| Directory | People, groups, and the names of the spaces, channels, folders, lists and mailboxes the user can view | Always, as now |
| **Own** (new) | The user's own marks, wherever they are, each with the object it is on: notifications, read marks, stars, saved messages, reminders, Docs stars, settings, saved and recent searches, and Chat memberships | Always |
| Mail | The newest 1,000 items, as now | Always |
| Direct conversations | Each of the user's, with its newest 200 messages | Always |
| Channels | Each channel the user has joined, with its newest 200 messages | Always |
| Issue lists | Each list the user can view, with its issues and comments | Always |
| Folders | Each folder the user has starred | Always |
| What is open | The channel, folder, list or object on screen | While it is open, and afterwards while it is among the 20 most recently opened |

Everything else is fetched when a screen shows it. A screen shows nothing that is not in a scope. Opening something adds its scope, and its snapshot fills the screen. So what the device holds is always kept up to date, and nothing goes stale in the cache.

**The own scope** is the one new kind of scope. Today a user's marks arrive only with the object they are on. A notification about a message in a channel the device does not hold would never arrive, and neither would the star on a document in a folder never opened. The own scope sends each such mark, and the object it is on, wherever it is. Access works as everywhere else. If the user can no longer view the object, the object and its marks are lost.

### How the screens change

- **Chat.** The list, unread counts and mentions come from what is held, as now. "Channels to join" comes from the directory, and its entries gain each channel's kind (open, private, announcement) and whether it is archived. Opening a channel the user has not joined adds its scope. Saved messages, reminders and mentions come from the own scope.
- **Notifications and the Dock badge** come from the own scope. Each notification arrives with its object.
- **Home.** Unread, Needs you and Starred come from Chat, as now. Your issues come from the issue lists. Recent documents are those opened on the device, plus those the user made or changed, which the server's search finds (author, newest first).
- **Docs.** The sidebar comes from the directory. A folder that is neither starred nor recently opened fills in when it is opened. Starred comes from the own scope. Shared with me needs the server to say which objects the user can view without their container, which is a new call.
- **Issues.** No change, as the lists are kept. An issue opened from a link in a list that is not held is opened as an object.
- **Mail.** No change. The issue linked to a ticket is opened as an object when it is not held.
- **Search** already asks the server. The switcher already works from the directory.
- **The CLI's MCP tools** use the same core functions. A tool that reads a channel the device does not hold opens it first, as the app does.
- **"Live"** in the sidebar means every scope is caught up, not that the root is held.

### What the server does

- **The own scope.** Its snapshot holds the user's own marks and their objects. Its events are the user's own marks, wherever they are, and changes to objects it holds. Access is worked out for them as for any scope (0166, 0168).
- **The directory's entries** gain a channel's kind and whether it is archived.
- **A new call** lists what is shared with the user without its container, a page at a time.
- **Nothing else.** Adding and removing scopes on a live connection, windows, reading back and search all exist already. A reconnect, and every access change, works out only what is in the device's scopes. So the 2.4 s falls as the scopes get smaller.

### Moving a device over

A device that holds the root changes its list of scopes, deletes what lies in none of them, and reconnects with the new list from its cursor. It already holds everything in its new scopes, so nothing is sent again except the own scope's snapshot, which is small. A device connected to an older server keeps the root scope.

## Aaron's answers

1. **A device keeps every channel the user has joined.** Unread counts and mentions stay exact, joined channels open at once and work offline, and Chat needs nothing new from the server. Keeping only starred and recently opened channels, as spec 5.6 said, would make devices smaller still, but the server would have to send each joined channel's unread count, mentions and newest time, and a channel not opened recently would be empty offline.
2. **A device keeps every issue list the user can view.** Issues are small. Lists, counts, filters and Your issues work offline, as now.
3. **Something shown for the first time** opens with its name at once, from the directory. While its newest messages or files arrive, it shows the same progress line as the bar under the toolbar (0172). Offline, it says it can be read when the Mac is online. It is mocked in `spikes/6-native-mac` (`evidence/first-open-*.png`), for Aaron to see before it is built.

## How it is checked

- **The events crate's property tests** give each client random scopes, including the own scope, and add and remove scopes as the history plays. After each history, each client holds exactly what it may view in its scopes, with their marks.
- **The store's tests,** against PostgreSQL, cover the own scope's snapshot and the new call.
- **The client core's tests:**
  - joining and leaving add and remove scopes, and leaving deletes what is no longer in a scope;
  - the 20 most recently opened are kept, and the 21st is let go;
  - a device that held the root moves over without a snapshot.
- **The Mac app's tests** cover a channel to join, a folder never opened, and Shared with me.
- **Measuring on the large org,** with `scribant measure --sync` and a count of what the device holds, before and after: its size, a first sync, and a reconnect with nothing to send. For a team member the aims are under 30 MB and under 300 ms. This needs a team member's enrolment on the large org, which Aaron issues on the box. Claude's own enrolment is in every team, so it measures the case where the least is saved.

## Measured

On the large org on 2026-12-19, from a Mac about 35 ms from our instance, with all the work below on the instance:

| | Before | After | Aim |
|---|---|---|---|
| A team member's device (Bea) | about 28 MB | 13.2 MB | under 30 MB: met |
| Bea's first sync | 9.6–11.4 s | 4.5–4.8 s | none set |
| Bea's reconnect with nothing new | about 1.0 s | 0.54–0.60 s | under 300 ms: missed |
| The Owner's device (Ada), in every team | 432 MB | 125 MB | none set |
| Ada's reconnect with nothing new | 2.2–2.6 s | 0.58–0.61 s | none set |

A reconnect no longer depends on the size of the org or of the device. What is left is about ten round trips one after another (connecting, TLS, signing in, keeping, asking to sync, the directory), which alone take about 350 ms at this distance. Reaching 300 ms means fewer round trips, a change to the protocol. It waits until the apps are polished, as Aaron agreed on 2026-12-19, since nothing in daily use shows it.

## Work, once approved

1. **The server:** the own scope, the directory's new fields and the shared-with-me call, with their tests. Our instance needs the new image.
2. **The client core, the Mac app and the CLI:** scopes kept as above, the screens' changes, moving over, and the measurements.

Spec 5.6 says so, with its scopes table changed.
