# 0102: Mailgun's delivery events

- **Date:** 2026-11-21
- **Status:** Decided by Claude, delegated by Aaron, who asked for it before step 8. The notice in the Inbox is Aaron's choice. Passed on 2026-11-21, in Aaron's test.
- **Spec sections:** 6.8, 6.9, 9.7
- **Follows:** [0099](0099-mail-going-out.md), [0101](0101-the-gateway-deployed.md)

## Question

Step 7 found that Mailgun keeps bounces (decision 0101). It sends with an envelope sender of its own, and most refusals happen while it is talking to the other server. So Coldline is told only that Mailgun took the message. A recipient Mailgun could not reach stays `sent`, and its sender never sees "Not delivered".

Mailgun reports each outcome to a webhook instead, as JSON signed with the domain's HTTP webhook signing key. The event carries the message's `Message-ID`, which is the item's id at the sending domain, and the recipient and the other server's reply. These questions need answers:

- Where does the server take the events?
- How is it sure an event is Mailgun's, when anyone can post one?
- What does each event change?
- How does a Compose install get the key, without editing files by hand?

## Decision

### The route

- **`POST /mail/relay/mailgun`, on the server's own HTTPS listener.** Mailgun must reach it from the internet, as the apps do. It is there only when `[mail.relay.mailgun] signing_key_file` is set.
- **This is the second way in for anyone outside, after port 25,** and it is held to the same standard. Nothing in an event is believed before its signature is checked. What is read is cut to limits: 256 KiB for the body, 1,000 characters for the server's words. The parser, `coldline_smtp::relay_events::read`, is fuzzed.

### Believing an event

- **The signature** is HMAC-SHA256, keyed by the signing key, over the timestamp, as Mailgun gives it, followed by the token. It is checked in constant time with `ring`. An event without a good signature gets `401`.
- **Its age:** an event more than 9 hours from now gets `406`, so Mailgun does not post it again. The window is that wide because Mailgun posts an event again, as it was signed, for 8 hours while the server cannot take it.
- **Each token is taken once** within that window. A repeat gets `200` and changes nothing. Recording a failure twice would change nothing anyway: a recipient already failed is not counted again.

### What an event changes

- **A permanent failure** is recorded as a bounce is, through `record_bounce`:
  - the item comes from the `Message-ID`'s local part, and the org from its domain;
  - the recipient is marked `failed`, with the other server's words, and the sender sees "Not delivered" (decision 0100).
  - It is a **hard** failure, counting toward the address being undeliverable (decision 0099), when the status is `5.x.x`, or Mailgun refused to send because the address bounced before (`suppress-bounce`).
  - It is soft otherwise, such as when Mailgun gave up after trying for hours (`old`).
- **A notice joins the conversation, as a bounce report does** (Aaron's choice). Without it, the failure showed only on the message and its row in Sent, where nobody looks. The server writes a short message, as automatic mail from "Mail Delivery Subsystem" `<mailer-daemon@mailgun.org>`, the name Gmail's reports use. It is kept for the mailbox that sent the item, answering it, so it arrives unread in that mailbox's Inbox, in the conversation:
  - its subject is "Not delivered: " and the item's;
  - it says who was not reached and what their server said, and that Mailgun reported it;
  - it is made only when the event is news, a recipient not failed before, so a repeat makes none.
  - Its checks say `relay=mailgun; signature=pass`, not the gateway's. The reader shows no gateway banner on it, since there is no sender to check: the event's signature was checked instead.
  - If it cannot be kept, the recipient is marked failed all the same, and the error is logged.
- **The server's words read as one line.** Gmail's replies run over several lines, each starting with the status code, and Mailgun joins them as they came: "Please try 5.1.1 double-checking". Only the first line keeps its code.
- **A temporary failure changes nothing.** Mailgun tries again, and reports a permanent failure if it gives up. Marking the recipient `waiting` would need a time for the next try, which Mailgun does not give.
- **Everything else is answered `200` and passed over:**
  - other events, such as delivered;
  - mail Coldline did not send, or whose domain is no org's;
  - an item the org did not send outside.
  
  Mailgun's "Test webhook" button sends such an event.
- **A database failure** gets `503`, and the token is taken back, so that Mailgun's next post is recorded.

### `coldline init-mailgun`

- **A command of the setup image,** run once, as root, after `init-mail`, like it. It needs a relay in the settings, and `.env`'s `COMPOSE_FILE` as `init-mail` wrote it. It never replaces anything, and checks everything first. It adds:
  - `[mail.relay.mailgun]` to `config/server.toml`, a table of its own, since TOML cannot add a key to `[mail.relay]` after it;
  - the key to `secrets/mailgun_signing_key`, readable only by the server;
  - `compose.mailgun.yaml`, which hands the server the key as a Docker secret;
  - that file to `COMPOSE_FILE`.
- **Why another command, not a flag of `init-mail`:** our instance has run `init-mail` already, and `init-mail` never changes an install it has set up. A new install runs both.
- **In Mailgun,** the URL `https://<the org's address>/mail/relay/mailgun` is added for Permanent failure and Temporary failure.

## Result

**Passed.** Aaron sent mail from Coldline to a Gmail address that does not exist. Gmail refused it, Mailgun posted the failure to `https://our-instance.example:8443/mail/relay/mailgun`, and within seconds the message showed "Not delivered to …" with Gmail's words, and its row in Sent was marked. Port 8443 works for Mailgun.

The first try, a minute after the webhook was saved, was never posted, though Mailgun's own test posts were taken: the server logged nothing for it. Mailgun had not yet started delivering events to the new webhook. The server now also logs a post it cannot read, and an event with nothing to record, so the next such question is answered from the log.

### Also found

- **Inter turned `8f3k2x9w` into `8f3k2×9w`.** Its contextual alternates make an x between digits a multiplication sign, and `->` an arrow. That misquotes addresses and what people write, which a Mac app shows as typed. `fonts.css` turns contextual alternates off for the whole app (spec 9.7).

## Consequences

- A recipient Mailgun could not reach is marked failed within seconds, as one refused by a server Coldline talks to directly is.
- The end-to-end test sends through a relay stand-in, then posts forged, stale, genuine, repeated and temporary events to a real server. The package test runs `init-mailgun` and posts to the upgraded server over TLS.
- Another relay's events, such as Postmark's or Amazon SES's, would take a route and a table of their own beside Mailgun's.
