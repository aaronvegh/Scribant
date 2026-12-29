# 0098: Mail coming in

- **Date:** 2026-11-21
- **Status:** Decided by Claude, delegated by Aaron. Aaron allowed one licence for it: CDLA-Permissive-2.0, for `webpki-root-certs` alone.
- **Spec sections:** 4.8, 6.1, 6.8, 8.3
- **Plan:** Phase 2 step 4

## Question

Step 4 brings mail from the internet into Coldline (spec 6.8). It needs answers to these questions:

- Where does the gateway live?
- Who does it act as?
- What does it accept, and what does it refuse?
- How are spam and malware handled?
- What does a message become?

## Decision

### A crate of its own: `coldline-smtp`

- Spec 6.1 named `coldline-mail` twice, once for the Mail app and once for the gateway. The Mail app keeps the name.
- The gateway is a new server crate, `coldline-smtp`, named after the `smtp` role in spec 6.9. It holds:
  - the listener;
  - the checks, spam scoring and the ClamAV client;
  - parsing and sanitising.
- It reaches PostgreSQL only through `coldline-store`, and files only through `coldline-files`.
- The server runs it when its settings have an `[smtp]` section. The server has no `roles` setting yet (spec 6.9); the section stands in for the `smtp` role until it does. The section has:
  - `listen`, which defaults to port 25 on every address;
  - `hostname`, the name the greeting gives, which the orgs' MX records point at;
  - `clamav`, clamd's address, as `unix:/path` or `tcp:host:port`.

### The listener

- **SMTP is written by hand** (RFC 5321). Its command parser is a module of its own, fuzzed as `smtp_command`.
  - Extensions: `STARTTLS` (RFC 3207), `SIZE` (RFC 1870), `8BITMIME`, `SMTPUTF8`, `PIPELINING` and `ENHANCEDSTATUSCODES`.
  - Commands: `EHLO`, `HELO`, `MAIL`, `RCPT`, `DATA`, `RSET`, `NOOP`, `QUIT`, and `VRFY`, which answers 252 and so reveals nothing.
  - There is no `AUTH`. Mail is only received here; people send from Coldline's apps.
- **STARTTLS uses the instance's own certificate,** the one HTTPS serves (decision 0037), with TLS 1.2 or later, since many mail servers do not speak 1.3 yet. Mail without TLS is accepted, as ordinary mail servers accept it, and the item records whether it came over TLS.
  - With ACME, a sending server that names no host, or another one, is given the instance's certificate, since senders seldom send a name.
  - Behind a TLS proxy (`tls.mode = "proxy"`) the server holds no certificate, so the gateway offers no STARTTLS.
- **Limits:**
  - 25 MiB a message, announced in `SIZE`;
  - 100 recipients a message;
  - command lines of up to 2,048 octets, which is more than RFC 5321's 512 so that long addresses with parameters fit. The lines of a message are not limited on their own: old mail breaks the 1,000-octet rule often, and only the message's size counts;
  - five minutes for each command;
  - 200 sessions at once, and 20 from one address.

### Who the gateway acts as

- It acts for the instance, not for a person, as the jobs do. The store's functions for it take an org and no actor. Like `mailbox_for_external_address`, they do only what receiving mail needs.
- **The sender's external contact creates and owns what a message becomes.** Contacts never sign in, and the write's permission context is the contact with nothing granted, so the platform writes the objects itself, as `make_mailbox` does, with the system fields' grants. The store makes these hold:
  - the item is from that contact;
  - it is addressed only to the org's own mailboxes and to contacts;
  - it is marked external.
- **One transaction** makes the contacts, the files and the item. `Files::receive_mail` seals each file's content first. If the transaction fails, it deletes them all; if a file's content was kept already, it deletes the copy.
- **Files** are made in the org's Attachments container, owned by the contact, without inheriting its access. They are reached through the item, as every attachment is (decision 0077). A contact is never among an attachment's viewers, since it can hold no grant.
- **Routing across orgs.** `Store::org_for_mail_domain` reads `mail_routes`, a table of the instance's verified domains and their orgs that every org may read. A trigger keeps it to the verified rows of `mail_domains`, whose rows stay private to their org.
- **Delivered once.** A message from the same sender with the same `Message-ID` gives back the item made the first time, and the new copies of its files are deleted. A sending server that did not hear the `250` sends it again, and nobody sees it twice.

### What is accepted, and what is refused during the session

- **`RCPT TO`**
  - The address's domain is looked up across the instance, among verified domains only, by `Store::org_for_mail_domain`. This uses the instance-wide view decision 0096 called for, with a policy like `org_hosts`'.
  - A domain that isn't one of ours is refused with `550 5.7.1`, because the gateway relays nothing.
  - An address with no mailbox is refused with `550 5.1.1`. Unknown mail is never accepted and then bounced, so nobody else's address is sent backscatter.
  - Recipients in two orgs of one instance get a copy each.
- **After `DATA`**
  - Malware in the message is refused with `554 5.7.1`, and nothing is kept.
  - A DMARC failure under a `p=reject` policy is refused with `550 5.7.1`. That is what the sender's domain asked for, and what the large mail providers do.
  - If ClamAV cannot scan, the message is refused for now with `451 4.7.1`. The sender's server keeps it and tries again, so mail is held, not delivered, while scanning is down (plan, step 4).
  - Everything else is accepted, with `250`, once the item is stored.

### Checks, spam and quarantine

- **Authentication.** SPF (for `MAIL FROM` and `HELO`), DKIM, ARC and DMARC are checked with `mail-auth`, on its `aws-lc-rs` backend. Queries go to the servers in `[mail] nameservers`, or the system's when none are set. The results are kept on the item.
- **Spam scoring is built in.** It adds up rules, each with a name and a score. Some rules use the checks: DMARC, SPF or DKIM failing, no signature at all, or an ARC chain that does not hold. Others use the message:
  - a missing `Message-ID` or `Date`, or a `Date` far from now;
  - HTML with no text part;
  - links to a bare IP address;
  - executable attachments;
  - a `From` display name that is an address on another domain.

  Scores are in tenths, so they add exactly. No rule reaches the threshold alone except an executable attachment (5.0); the others score between 0.5 (no subject) and 4.0 (DMARC failing). The rules that matched, and the total, are kept on the item, such as `score=7.5 SPF_SOFTFAIL=1.5 HTML_ONLY=1.0 …`. rspamd remains an option for larger installs, for later.
- **Quarantine.** A message is quarantined if:
  - its DMARC fails under any other policy;
  - its SPF fails outright; or
  - it scores 5 or more.

  A quarantined item is stored in full, sanitised like any other, with the reason. It is out of the mailbox's Inbox and lists, and nobody is notified. Mail's rules, out-of-office and forwarding do not run for it. The mailbox's people see it in the mailbox's Quarantine (step 6). There they can release it or delete it.
  - **Releasing** sets `coldline.mail.released`, a shared, audited annotation of Mail's on the item, with the time. It is refused on an item that is not quarantined, refused a second time, and cannot be cleared. Releasing delivers the item as if it had just arrived: the mailbox's people are told, except the one who released it, and Mail's delivery runs. Mail's action for it comes with the Quarantine, in step 6.
  - **Expiry.** A job runs 30 days after the item arrives and moves it to the trash unless it was released. From there it is deleted as everything in the trash is.
- **Malware scanning.** ClamAV runs in its own container in the Compose package, `clamav/clamav-debian`, pinned by digest: ClamAV's image for both amd64 and arm64. Its signatures are kept up to date by `freshclam` in the same container. The gateway reaches it over its socket, `[smtp] clamav`, with clamd's `INSTREAM` command, in 64 KiB chunks, giving up after two minutes. The whole message is scanned, attachments included. A server with no `[smtp] clamav` does not scan, warns at start, and its items say `scan=none`.
  - ClamAV needs about 1.5 GB of memory, so the container runs only with the Compose package's `mail` profile, on an install that receives mail. Step 7 turns it on for our instance, with `[smtp] clamav = "tcp:clamav:3310"`.

### What a message becomes

- **The sender, and every outside address in `To` and `Cc`,** is found or made as an external contact, with its display name.
- **The item's addressing.**
  - Addresses on the org's own domains become their mailboxes.
  - An envelope recipient that is not in `To` or `Cc` is added to `bcc`, which is hidden. That gives its mailbox access, and keeps it from the others.
- **Fields added to `coldline.mail.item`:**
  - `external` (boolean, a column): true for mail from outside.
  - `message_id` (text, a column): the message's `Message-ID`, to find a conversation by.
  - `html` (a file): the sanitised HTML, if the message had any.
  - `original` (a file): the message exactly as it came, sealed like every file.
  - `checks` (text): the authentication results and the spam rules that matched.
  - `quarantine` (enum, a column): `spam`, `forged` or `failed`, if it was quarantined. `failed` is for a message whose checks could not run.
  - `remote_images` (a list of text): the remote images its HTML names, which are the only ones the server fetches for it.
  - `more_attachments` (integer): how many attachments past the first 20 it had, kept only in `original`.
  - `subject` may now be empty, as mail's may.
- **The body** is the text part as rich text, or the HTML's text when there is none.
- **Attachments.** The first 20 become files; the rest stay in `original`, and the item says so. Inline images that the HTML names by `cid:` are kept as files too, and the HTML points at them.
- **Threading.** If `In-Reply-To` or `References` names the `message_id` of an item in the org, the new item joins that conversation, replying to it. Outgoing mail sets `message_id` in step 5, so a customer's reply finds its ticket.
- **HTML is sanitised on the server with `ammonia`.**
  - What it keeps: ammonia's allowlist of tags and attributes, with `font`, `center` and the layout attributes old mail uses; `href` to `http`, `https` and `mailto` only; and inline styles limited to text and layout properties, none of which takes a `url()`.
  - What it removes: scripts, forms, frames, embeds, event attributes and `<style>`.
  - A remote image's `src` becomes `coldline-remote:` followed by its address. That scheme loads nothing, so nothing loads by itself; the reader asks, and the server fetches it. Only `https` images of at most 2,048 bytes are kept so, the first 200 of them; any other loses its `src`, since the server would never fetch it.
  - An inline image's `cid:` becomes `coldline-attachment:` followed by its place in the item's attachments. One that names no attachment loses its `src`.
  - Relative addresses are dropped, since they mean nothing in mail and would resolve against Coldline. Links get `rel="noopener noreferrer nofollow"`.
- **Remote images, only when asked.** `Previews.mailImage` fetches an image for a person who can view the item, only if the item's `remote_images` names that address. It is an RPC call beside link previews (decision 0055), not an HTTP route, since the session already says who is asking. It uses the link-preview fetcher, and refuses:
  - anything but `https`, at every hop;
  - addresses that resolve to private, loopback or link-local ranges, checked after DNS resolution, for every hop;
  - more than 3 redirects, more than 10 MiB, or more than 30 seconds;
  - anything that is not a PNG, JPEG, GIF or WebP image, as its bytes say. SVG, which can hold scripts, is never served, nor is what the site claims a file is.

  The image comes back untouched, and nothing is kept. The sender learns only that the server fetched it, never the person's own address.

### Libraries

- Aaron allowed CDLA-Permissive-2.0 for one crate, `webpki-root-certs`, Mozilla's root certificates packaged as data, which `mail-auth` brings in. `deny.toml` names the exception for that crate alone.
- `mail-auth` is on `aws-lc-rs`, whose current licences `deny.toml` already allows. Decision 0096's note about aws-lc's OpenSSL licence was about older versions.
- `mail-parser` 1.0 and `ammonia` are Apache-2.0 or MIT.
- **Rust moves to 1.98.0,** because mail-parser 1.0, which mail-auth needs, needs it. It is the smallest step from 1.97 that does; the current release, 1.100, would bring more new lints for no need of ours. `rust-toolchain.toml`, the workspace's `rust-version`, the server image's pinned Rust image and the README all move. Two lints are new:
  - `result_large_err` found a function returning a whole HTTP response as its error, where a status code was enough; it now returns the status code.
  - `unused_async_trait_impl` is allowed across the workspace. Cap'n Proto's server traits are implemented with `async fn` throughout, and a method that happens not to await is written like its neighbours.

## Why

- **Refusing during the session is more honest than accepting and bouncing.** Unknown recipients, malware and `p=reject` forgeries are told to the sending server, which tells its sender. Nothing is sent to an address that may be forged.
- **Quarantine, not deletion,** for everything that only looks wrong. A real customer whose domain is badly set up must not lose mail. The mailbox's people decide.
- **Acting for the instance, through narrow store functions,** keeps the rules in the store. Even a gateway that goes wrong cannot write anything but external mail to the org's own mailboxes.
- **Keeping the original** lets step 6 show the source and the headers, and lets a quarantined item be checked again later.

## Consequences

- Step 5 sets `message_id` on outgoing mail and DKIM-signs it. Bounces then arrive here as `MAIL FROM:<>` and become items, as that step says.
- Step 6 shows `external`, `checks`, `quarantine`, the HTML and remote images in the Mac app, and adds Mail's action for releasing. The client core already leaves quarantined items out of every mail list until they are released. Search still finds them; step 6 decides how the Quarantine and search meet.
- Step 7 opens port 25, adds `[smtp]` to our instance's settings, and turns on the `mail` profile, which runs ClamAV.
- Fuzz targets are added for the SMTP command parser and for MIME parsing with sanitising.
