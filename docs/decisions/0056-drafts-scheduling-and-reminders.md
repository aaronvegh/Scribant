# 0056: Drafts, scheduled sending and reminders

- **Date:** 2026-11-16
- **Status:** Decided by Claude; Aaron left the technical choices of Phase 1 to Claude. Phase 1 step 13, piece 5.
- **Spec sections:** 4.4, 7.3, 8.2, 8.6

## Question

Spec 8.2 asks for drafts that follow you across your devices, scheduled sending, and reminders on messages. Decision 0052 declared the kinds, `coldline.chat.draft` (with `send_at`) and `coldline.chat.reminder` (with `at`), and left the rest to this piece. It must settle:

- how a draft is saved without an outbox entry for every keystroke;
- what sends a scheduled message when none of the person's devices is online, and as whom;
- what happens to a scheduled message that can no longer be posted when its time comes;
- how a reminder reaches the person who set it, since nobody is notified of their own doing (0033);
- whether this is Chat's alone, or something the platform offers every app.

## Decision

### Annotations that fall due: a platform feature

- **A kind may name a due field.** A kind that belongs to an app (0052) and is held by each person may name one of its datetime fields as `due`:

  ```toml
  [annotation."coldline.chat.reminder"]
  app = "coldline.chat"
  shared = false
  due = "at"
  ```

  A kind with no app, a kind held per object, or a field that is not a datetime is refused when the manifest is checked.
- **Setting one queues a call.** The store queues an `annotation_due` job for the annotation's id and version, in the transaction that sets it, to run at the due time (or at once, if that time has passed). A later version queues its own job.
- **The job calls the app only if nothing has changed.** When the job runs, the store reads the annotation as the platform. If it is gone or at another version, the job does nothing. Otherwise the server calls the owning app's new export, `on-due(annotation)`, acting for the holder through the plugin host. A holder who is no longer an active member is not acted for.
- **Failures and refusals:**
  - `Failed`, or a failure of the server, fails the job, which the queue retries with backoff and parks after too many tries (0026);
  - any other error, such as a refusal, ends the job. The app has already told the person what it could not do.
- **`on-due` is optional**, like every export. The SDK gives a default that does nothing.

### Telling people what they asked to hear

- **`Notifications::remind(object, why)`** tells the person the app acts for about an object. `why` is `Reminder` or `NotSent`.
- **The notification's trigger is `reminder` or `not_sent`.** The device words it in the person's language, like `reply` or `mention`, rather than showing an app's text.
- **It reaches them whatever their level,** because they asked for it. Quiet hours still keep it from alerting.
- **Nothing is said about what they can no longer view,** or what is gone.
- **It needs the `notify` scope,** which Chat's manifest now declares.

### Chat

- **Actions:**
  - `draft.save {on, body, send_at?, send_id?}` keeps the person's draft on a conversation, or on a message at the top of a thread for a reply.
  - `draft.clear {on}` drops it.
  - `reminder.set {message, at}` and `reminder.clear {message}`.
- **Scheduling.** A draft with `send_at` is scheduled. It carries `send_id`, the id the device chose for the message (a `UUIDv7`, as for any post), so the device shows it at once and posting it twice posts it once.
- **Checks when scheduling.** Chat checks then what posting will check, so the person learns at once rather than at the time:
  - the channel is not archived;
  - any `@channel` or `@here` is theirs to use;
  - they may post there, or reply in the thread.

  A time more than a year ahead is refused. A time already past is kept and falls due at once: a device that was offline at the time has still asked for it.
- **When a scheduled draft falls due,** Chat posts it through `messaging.post` as the holder, notifying as any post does (0053), and then clears the draft.
- **When it can no longer be posted** (the channel archived, access lost, the thread gone):
  - Chat sets the draft again without its time, so nothing written is lost;
  - and tells the person `not_sent`.

  If even the draft cannot be kept, because the place is gone or out of their sight, nothing is said.
- **When a reminder falls due,** Chat tells the holder `reminder` about the message and clears it.

### The client

- **Saving replaces.** The outbox gains `enqueue_replacing`. A new draft save or clear first drops earlier unanswered saves and clears of the same draft that no other change waits on, in the same transaction.
  - A save already on its way may still reach the server.
  - The sender sends one batch at a time, so the new save follows it, and the server ends with the newest.
  - Typing offline for an hour leaves one entry, not hundreds.
- **Views:**
  - the conversation and thread views gain the person's `draft`: its body, `sendAt` and `sendId`, and whether it is pending;
  - a message gains the person's `reminder`.

  Each is built from the synced private annotation, with the person's changes in the outbox shown on top, so a draft from another device shows as it was left.
- **Calls:** `save_draft`, `schedule_message` (which returns the message's id), `clear_draft` and `remind`, each with its Tauri command and in `@coldline/bridge`.
- **Notifications:** the app words `reminder` and `not_sent` notifications through Fluent.

## Why

- **The server sends a scheduled message.** That is the only way it goes at its time with the laptop shut. Scheduling on the device would make "send later" mean "send when I next open the app".
- **A general `due` field rather than a Chat-only job.** Mail's scheduled sending, Projects' due dates and check-in reminders need the same: an app acting for a person at a time. The rule stays in one place:
  - the store queues and checks;
  - the job queue retries;
  - the app decides what to do;
  - the person's permissions are checked as for anything they do.
- **Keying the job by annotation and version** makes a stale call harmless, without cancelling jobs: the same idea as `LapseGrant` re-reading the grant.
- **The device choosing the message's id** makes the send idempotent across retries, and lets the device show the message it will become.
- **Keeping an unsent message as a draft** loses nothing the person wrote. Telling them avoids the worst outcome of scheduling: believing something was sent when it was not.
- **Structured triggers rather than an app's text** keep every word a person reads in Fluent, as with Chat's other notifications.

## Consequences

- **Model:** `RawAnnotationKind.due` and `AnnotationKind::due_at`. The draft kind names `send_at` and gains `send_id`; the reminder kind names `at`. The notification kind's triggers gain `reminder` and `not_sent`.
- **Store:**
  - the `annotation_due` job kind (`JobKind::Due`, `is_for_apps`), queued by `annotate`;
  - `Store::due_annotation`, `Store::remind` and `Remind`.
- **SDK:** `App::on_due`, `Due`, `Notifications::remind` and `Remind`; the host's `remind`.
- **Plugin host:** `PluginHost::due`.
- **Server:**
  - the job workers run apps' jobs through the plugin host, which the server now builds before the workers and shares with the RPC sessions;
  - test servers run it too.
- **Chat:**
  - a `later` module with the four actions and `on_due`;
  - `messages::thread_place` and `messages::may_post`, which `post` now shares;
  - `time` and `tracing` as dependencies, both outside the workspace, as decision 0029 allows.
- **Client:** `enqueue_replacing`, the draft and reminder views, the four calls and their commands; the bridge regenerated; the alert words and their strings.
- **Tests:**
  - the kind's checks;
  - on PostgreSQL: due jobs for each version, stale and cleared ones, and reminders past a silenced channel;
  - on a real server: a message sent at its time, a reminder, a schedule turned back into a draft when its channel is archived, and refusals;
  - in the client: replacing saves, and the views;
  - against a real server: a draft followed across two devices, a message scheduled offline sent with both devices away, and a reminder.
