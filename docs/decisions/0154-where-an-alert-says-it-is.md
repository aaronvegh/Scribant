# 0154: Where an alert says it is

- **Date:** 2026-12-03
- **Status:** Decided. Claude chose the fix, which Aaron delegates. It mends a bug against 0048.
- **Spec sections:** 8.6, 5.10
- **Plan:** phase-3-plan.md, step 13
- **Builds on:** [0048](0048-os-notifications.md), [0144](0144-push-in-the-app.md)

## Question

Decision 0048 words a mention's alert as "Ada mentioned you", over "in Roadmap". The alert named the notification's object. For a mention, a message or a reply, that object is the message, which has no name. So every such alert, on the Mac and pushed to a phone, said "in Untitled". The simulator test showed it on 2026-12-03, for a mention in #home. What should the alert name?

## Decision

**The alert names the nearest of the object and its containers that has a name.** For a message, that is its channel: "in home". For a comment, it is the issue it is on. It looks through at most three containers.

- **A direct conversation has no name to give.** Its alert has no line under the title: "Ada sent you a message" says enough. A draft not sent in one says "It's still a draft".
- **Nothing named at all** still says "in Untitled". So does a document that is really untitled.
- **A share, a mail and a reminder** still name the object itself: the file shared, the mail's subject, the reminder.

**Where it is worked out:**
- On the Mac, and in the app on iOS, from what the device holds.
- In the push extension (0144), by asking the server for each container with `objects.get`, in the same session as `notifications.fetch`. The server is not changed. A container that cannot be fetched in time leaves the alert saying "in Untitled", and the alert is still shown.

## Why

- **0048's own example** names the place, "in Roadmap", not the message.
- **No server change.** The session already lets the person fetch what they can see, and they can see the conversation of a message they were told of. The phone's alert is fixed with the app, and the box needs no update.

## Consequences

- `fetch_pushed` gives `place_name` and `in_direct`. `place_step` is tested for a message, a named channel, a direct conversation and a nameless object. The end-to-end push test checks that a mention in #home is "in home", against a real server.
- The app's `placeStep` and `alertFor` are tested the same way. The new string is `notify-not-sent-kept-direct`.
