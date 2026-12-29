# 0099: Mail going out

- **Date:** 2026-11-21
- **Status:** Decided by Claude, delegated by Aaron.
- **Spec sections:** 6.8, 8.3, 10.2
- **Plan:** Phase 2 step 5, and its decision on bounces

## Question

Step 5 sends mail from Coldline to the internet (spec 6.8). It needs answers to these questions:

- Who may send outside, and from what address?
- When is a message sent, by what, and how is it retried?
- What does the message look like outside, and what never leaves?
- How do bounces come back, and what stops mail to an address that keeps bouncing?

## Decision

### Who may send outside

- **`mail.send_external` is a verb of `coldline.mail.mailbox`.** A mailbox's audience holds Manager on it (decision 0065), and so holds the verb: every member may send from their own mailbox, and a role mailbox's people from it. That is the default the spec's policy table gives (10.2). The policy that narrows it arrives with the admin console, as link previews' does.
- **The store checks it,** when a mail item that names an external contact in To, Cc or Bcc is written, so the rule holds however a client calls and for mail Mail sends by itself. It also refuses such an item when its sending mailbox has no external address on a verified domain: mail from outside must have an address to come from and to be answered at.
- **The address it comes from** is the sending mailbox's external address. A mailbox with several uses the first one given to it.

### What sends it

- **A job, `SendMail`, queued in the item's own transaction.** Writing the item stays fast and never waits on the network, and a server that stops part way sends the rest when it starts again. The job runs on the server, which holds the master key for the DKIM key and the network for the relay.
- **Through a relay, or directly.** With `[mail.relay]` set, every message goes to that host, on port 587 with STARTTLS (or 465 with `tls = "implicit"`), with the user name and the password read from `password_file`, a Docker secret. Its certificate is checked against the system's roots, or `ca_file` for a private relay. Without a relay, each recipient's domain is looked up by MX, through `[mail] nameservers`, and each MX is tried in order of preference on port 25.
- **Direct delivery uses TLS when it is offered,** without requiring a certificate that checks, as mail servers do (RFC 7435): many servers' certificates do not, and plain text is worse. MTA-STS and DANE, which make TLS required for the domains that ask, come later.
- **The SMTP client is written here,** beside the gateway, in `coldline-smtp`: `client` speaks to one server, `outbound` delivers through the relay or by MX (a domain with no MX takes its own mail, RFC 5321 5.1; one that does not exist, or has a null MX, RFC 7505, fails at once), `compose` builds and signs the message, and `report` reads bounces. Coldline needs each recipient's own answer from `RCPT`, so that one refused address does not stop the rest, and its own TLS settings. Its reply parser is fuzzed, as every parser of network input is.
- **The message is composed with `mail-builder`** (Stalwart, Apache-2.0 or MIT) and signed with `mail-auth`, which the gateway uses already: `rsa-sha256`, relaxed canonicalisation, with the domain's active key (decision 0096). The key is opened for each message and dropped after.
- **Retries.** A temporary failure (a `4xx` reply, no answer, or no MX reachable) is tried again after 1, 5, 15 and 30 minutes, then every hour to 8 hours, then every 4 hours, for 5 days. The job queues its next attempt itself, for the recipients still waiting, rather than failing, so the job queue's own backoff and parking stay for jobs that break. After 5 days a recipient is given up. A message that cannot be sent at all, such as one too large or from a domain with no DKIM key, fails every recipient; a database or storage failure fails the job instead, for the queue to try again.
- **What happened to each recipient** is a shared annotation of Mail's on the item, `coldline.mail.outgoing`, keyed by the contact: `waiting`, `sent` or `failed`, when, and for a failure the server's reply. The platform writes it; nobody else may. Step 6 shows it in the Mac app.
- **Size.** A message is at most 25 MiB as sent, attachments included, which is what Mailgun and most providers take. A larger one fails for every recipient without being sent.

### What the message looks like

- **Headers:**
  - `From`: the mailbox's name and external address.
  - `To` and `Cc`: the external contacts, and the internal recipients that have an external address, so a reply-all reaches them. Internal recipients with no external address are left out: they have no address outside.
  - `Bcc` is never written. Its contacts are only in the envelope.
  - `Message-ID`: `<item id@domain>`. A reply that names it is threaded by the item's id, as the gateway already threads by `message_id`.
  - `In-Reply-To` and `References`, from the item it answers and that item's own.
  - `Date` (when the item was sent), `Subject`, `MIME-Version`, and `Auto-Submitted: auto-replied` or `auto-generated` on mail Mail sends by itself.
- **The body** is the rich text as HTML and as plain text, in `multipart/alternative`. Mentions become their label; a link to a Coldline object becomes its text, since it means nothing outside. An image in the body is sent as an inline part named by `cid:`.
- **Attachments** are sent as they are, with their names and media types.
- **The envelope sender** is `bounce+<item id>@domain`, so a bounce names the item it is about (VERP).
- **What never leaves:** Bcc, as above; internal notes, which come with step 8 and are never sent; and the internal recipients' Coldline identities.

### Outside contacts in Mail's settings

- **Forwarding** may send a person's mail on to outside addresses, which need `mail.send_external` like any mail. Setting it is refused unless the person's mailbox has an external address, which Mail asks with the SDK's `Messaging::outside_address`, so it never fails quietly on every message.
- **A rule's senders** may be outside addresses, to file mail from them.
- **Out-of-office** answers outside senders too, once per sender per absence, as it answers people inside. It never answers mail that was itself sent automatically: the gateway marks an item `automatic` when it has `Auto-Submitted` other than `no`, `Precedence: bulk`, `list` or `junk`, a `List-Id`, or a null sender. That keeps two out-of-office replies from answering each other, and Coldline from answering bounces and lists.

### Bounces

- **A bounce comes to `bounce+<item id>@domain`.** The gateway takes an address of that form on a verified domain when it names an item the org sent outside, and refuses any other in the session. It reads the delivery status report (RFC 3464) in it: each `Final-Recipient`, its `Action` and `Status`. A report sent to the mailbox's own address is read too, when the message it returns is one of the org's.
- **It is kept in the conversation.** The report becomes a mail item from the reporting server's contact, addressed to the sending mailbox and answering the item it is about, so the sender sees why. A `failed` action sets that recipient's `coldline.mail.outgoing` to `failed`, with the status.
- **Repeated hard bounces stop mail to an address.** A permanent failure (`5.x.x`) counts against the contact; a delivery or a message from the address clears the count. After 3 in a row the contact is marked undeliverable for 30 days, and mail to it fails at once with no attempt, until then, until a message comes from the address, or until an Owner or Admin clears the mark (`Store::clear_undeliverable`, audited). Thirty days lets an address that was fixed be tried again without anyone's help. Temporary failures do not count.
- **The parser of reports is fuzzed,** as the MIME parser is.
- **Through Mailgun.** A relay may send bounces back to the envelope sender, or keep them. Step 7 checks what Mailgun does with ours. If it keeps them, reading its event webhooks is added then.

### Settings

`[mail]` gains:

- `hostname`: the name the client gives in `EHLO`. It defaults to `[smtp] hostname`. Mail cannot go out without one or the other; the server says so when it starts, and its `send_mail` jobs fail until one is set.
- `direct_port`: the port MX hosts are reached on, 25 unless a test says otherwise.
- `[mail.relay]`: `host`, `port` (587), `tls` (`starttls` or `implicit`), `username`, `password_file`, and `ca_file`.

## Why

- **A job per item** keeps sending out of the write and survives restarts. Retrying in the job, by its own schedule, matches how long mail is retried elsewhere, which a general backoff capped at an hour and ten attempts does not.
- **The store checks the verb and the address,** like every other rule of Mail's, so a client or an app that goes wrong cannot send outside for someone who may not.
- **Our own client** gives each recipient its own answer and keeps TLS under our control. It is small, since it only sends.
- **VERP** ties a bounce to its item without reading the returned message, which servers often cut short.

## Consequences

- Step 6 shows each recipient's delivery, the mixed-recipients warning, and bounces in the conversation.
- The admin console lists undeliverable addresses and clears them, and gives `mail.send_external` its setting.
- Step 7 sets `[mail.relay]` for our instance with Mailgun's settings as a secret, and checks how Mailgun returns bounces.
- Step 8 keeps internal notes out of what is sent.
- New fuzz targets: `smtp_reply` and `delivery_report`.
