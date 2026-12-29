# 0101: The gateway deployed

- **Date:** 2026-11-21
- **Status:** Decided by Claude, delegated by Aaron. Passed on 2026-11-21, in Aaron's test.
- **Spec sections:** 6.8, 6.9
- **Plan:** Phase 2 step 7, and its answers 2 and 5

## Question

Steps 4 and 5 built the gateway, in and out. Step 7 runs it for our instance, `our-instance.example`: mail comes in on port 25, goes out through Mailgun, and the domain's records are set and checked. It needs answers to these questions:

- How does a Compose install, already running, turn mail on, without editing its settings by hand?
- Where does the gateway listen, and how is Mailgun's password kept?
- What must be set outside Coldline: the firewall, DNS, and Mailgun?

## Decision

### `coldline init-mail`

- **A command of the setup image,** run once, as root, after `init`, like `init`: `docker compose run --rm setup init-mail …`. It works on a new install and on one that has run for a while, such as ours.
- **It adds, and never replaces.**
  - It appends `[smtp]`, `[mail]` and `[mail.relay]` to `config/server.toml`, and refuses if mail settings are there already.
  - It writes `secrets/mail_relay_password` from a file the operator puts in the install directory, readable only by the server's user, and says to delete that file.
  - It writes `compose.mail.yaml`, which publishes the host's port and hands the server the password as a Docker secret.
  - It adds `COMPOSE_FILE` (with `compose.mail.yaml`) and `COMPOSE_PROFILES=mail` (for ClamAV) to `.env`, and refuses if `.env` sets either already.
  - Everything is checked first, with the server's own parser for the settings. The settings and `.env` are written beside their old files and renamed over them, so neither is ever half written.
- **The gateway listens on 2525 in the container,** above 1024 like the server's other ports, and the host's port 25 (or `--port`) is published to it.
- **Its name is the org's address** by default, the first of the ACME domains: the name the server's certificate already gives, which STARTTLS needs. `--hostname` gives another.
- **ClamAV is on** unless a test turns it off: mail is held back with `451` until it has its signatures (decision 0098).
- **The relay** is given by `--relay-host`, `--relay-port` (587), `--relay-tls` and `--relay-username`. `--spf-include` adds each sender the domain's SPF record must name, such as `mailgun.org`, so `coldline admin domain` prints and checks it.
- **Why a command, not instructions to edit files:** the password must be owned by the server's user, the settings must stay valid, and an install's own files must not be replaced. A command run in the setup image does all three, and the package test runs it.

### For our instance

- **Settings:** `init-mail --relay-host smtp.mailgun.org` (or `smtp.eu.mailgun.org` for an EU Mailgun account), `--relay-username` the domain's Mailgun SMTP login, `--relay-password-file`, and `--spf-include mailgun.org`.
- **Port 25:** opened in the box's firewall. Nothing else on the box may hold it; if a local mail server, such as Postfix, holds it, that server is stopped first.
- **The domain** is added from Aaron's Owner device with `coldline admin domain add our-instance.example`, and its MX, SPF, DKIM and DMARC records are published in Fastmail's DNS. A record on the `coldline` name overrides any wildcard (`*`) record Fastmail keeps for the domain, so mail to the subdomain reaches the box, not Fastmail.
- **Mailgun:** the same domain is added there, with the DKIM key it gives published beside Coldline's own. Click and open tracking are turned off: tracking rewrites the links in mail. Mailgun's MX records are not published, since our MX points at the box.
- **The test address** is an external address on the domain for Aaron's own mailbox: `coldline admin address add aaron@our-instance.example --user <Aaron>`.

### Bounces through Mailgun

Decision 0099 left this to step 7: does Mailgun send bounces back to `bounce+<item id>@domain`, or keep them? **It keeps them.** Mailgun sends with an envelope sender of its own, `bounce+<its id>-<recipient>@domain`, so a late bounce reaches the box under an address that names no item, and the gateway refuses it. Most bounces never get that far: a server that refuses a recipient does so while Mailgun is talking to it, and Mailgun records a `failed` event with the reply. Coldline is told only that Mailgun accepted the message, so the recipient stays `sent`.

Mailgun's event carries the message's `Message-ID`, which is the item's id, with the recipient, the severity and the other server's reply. So the follow-up decision 0099 named is direct: Mailgun calls a webhook on the server, signed with its webhook key, and the server marks the recipient `failed` or `waiting` as a bounce would. It needs a public HTTPS endpoint on the server and a decision of its own, and comes after step 7.

### Also found

- **An install from before mail keeps its old `compose.yaml`** through image upgrades, so ClamAV did not start, and every message would have been deferred. `init-mail` now refuses an install whose `compose.yaml` has no `clamav` service, and says to copy the release's file over first, as the README's Upgrade section says.
- **A list row is marked Outside** whenever any of its conversation's mail came from outside, or its newest item went outside. Before, only a row whose newest item was from outside was marked, so a conversation with a customer lost its mark as soon as a teammate replied. The core's `MailRow` gains `outside`.

## Test

The plan's test: Aaron sends mail from an outside account to the test address, it arrives in Coldline, he replies, and the reply arrives in his outside inbox, not in spam.

**Result: passed.**

- Aaron's mail from his own outside address reached `aaron@our-instance.example` through port 25, ClamAV and the checks, and was in his Inbox, marked Outside, with the gateway's banner.
- His reply from Coldline went out through Mailgun and landed in his outside inbox, not spam. Gmail found SPF pass (Mailgun's address, through `include:mailgun.org`), DKIM pass for both Coldline's own key (`coldline-202611`) and Mailgun's (`mx`), and DMARC pass under `p=quarantine`. TLS 1.3 carried it from the box to Mailgun, and TLS 1.2 from Mailgun to Gmail. `In-Reply-To` and `References` threaded it with his message.
- Mail to an address that does not exist failed at Mailgun with Gmail's `550 5.1.1`, and did not reach Coldline: see above.

## Consequences

- `coldline init-mail` is in the README, and the package test runs it: the gateway greets on its port and offers STARTTLS.
- A new install can turn mail on the same way, before or after its first start.
