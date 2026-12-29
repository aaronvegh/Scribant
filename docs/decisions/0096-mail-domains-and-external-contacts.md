# 0096: Mail domains, external addresses and external contacts

- **Date:** 2026-11-20
- **Status:** Decided by Claude, under Aaron's standing delegation of technical choices.
- **Spec sections:** 4.8, 6.5, 6.8, 8.3, 10.1
- **Plan:** phase-2-plan.md, step 3

## Question

Step 3 gives an org its mail domains, each with a DKIM key sealed under the org key, external addresses for users and role mailboxes, and external contacts: principals that only receive mail (4.8). Several choices were open:

- how a contact can sit in To, Cc and Bcc, which grant a role, yet hold no grant;
- which key and libraries sign mail;
- which records a domain needs, and what counts as set up;
- what happens when someone writes to one of the org's own addresses.

## Decision

### External contacts

- **A contact is a principal of kind `contact`,** with its address in `external_contacts`. One normalised address (`coldline_model::EmailAddress`, fuzzed) is one contact in the org. Any active member finds or makes one by its address. A contact's id alone reveals nothing: a member may read a contact they found by its address, or one named on an object they can view.
- **The database keeps the rule that a contact holds no grant.** Triggers refuse a contact in `grants` and in `group_members`. Org roles already need a user. `access_entries` and boundaries never see one.
- **In a granting field, a contact gets a row in `field_contacts`, not in `grants`.** The row keeps the same field, place and hiddenness. The field reads back whole, and a Bcc to a customer stays hidden by the rules of decision 0030. Naming a contact is not sharing, so it is not checked as sharing.
- **Only a field that declares `contacts = true` may name a contact.** These are the mail item's From, To, Cc and Bcc, and the draft's To, Cc and Bcc. The store refuses a contact in any other field, and in a mention, whichever app writes it. The mail rule's senders and forwarding come with step 5.
- **Contacts are not in the directory.** Mail reads them through the SDK's `Directory::contacts`.

### Mail domains

- **A domain belongs to one org on the whole instance,** because incoming mail is routed by its domain. Adding, checking and removing domains, and giving out addresses, need the new `ManageMail` org action, held by Owners and Admins (10.1).
- **DKIM uses an RSA-2048 key,** made with the `rsa` crate 0.10. Version 0.9 had the Marvin timing advisory, RUSTSEC-2023-0071, which 0.10 fixes.
  - The private key is stored as PKCS#8, sealed under the org key, bound to the org, the purpose `dkim` and the domain. `coldline-files` gains a general `seal_secret` and `open_secret` beside its data-key wrap.
  - The selector is `coldline-YYYYMM`, so a key can be rotated later under a new name.
  - `mail-auth` was not used. It still needs rsa 0.9, or aws-lc, whose OpenSSL licence `deny.toml` does not allow. Step 4 chooses how incoming signatures are verified.
- **The records a domain needs:**

  | Record | Value |
  | --- | --- |
  | MX | `10` and the org's own host name, since each org has its own host |
  | SPF | `v=spf1 a:<host> ~all`, plus an `include:` for each relay named in the server's `[mail] spf_include` |
  | DKIM | `v=DKIM1; k=rsa; p=…` at `<selector>._domainkey` |
  | DMARC | `v=DMARC1; p=quarantine; adkim=r; aspf=r` at `_dmarc` |

- **`coldline admin domain check` asks DNS afresh,** through hickory-resolver, using the system's resolver or the server's `[mail] nameservers`.
  - **MX** must point at the host.
  - **SPF** must authorise the host, through `a:`, `mx` or a configured include. The org's own record may authorise other senders too.
  - **DKIM** must publish this key.
  - **DMARC** must have a policy; `p=none` passes with a warning.
  - A domain is verified while every record passes, and stops being verified when a later check fails. Each change is audited.
- **External addresses** take the role-mailbox rules for the part before `@`. Each points at a mailbox: a person's own, made then if they have none yet, or a role mailbox. A domain is not removed while addresses use it.

### One's own addresses

- **Mail to one of the org's own addresses stays inside.** Mail's address lookup, and saving a draft, ask for the mailbox with that address first (`Messaging::mailbox_at`). Mail to `support@` the org's domain goes to Support's mailbox, as if it had been picked.
- **An address on one of the org's domains that no mailbox has is refused,** and no contact is made for it. Otherwise mail to it would go out and come back in.

## Why

- **A contact is a principal,** so To, Cc and Bcc keep one list each in the composer, in replies and on the wire. Keeping contacts out of `grants` by schema, with triggers, makes "holds no grant" a property of the database rather than of each code path.
- **RSA-2048 is the DKIM key every receiver verifies.** Ed25519 (RFC 8463) is not yet verified everywhere.
- **The SPF check accepts any record that authorises us,** because an org may already send from its domain through other services. Demanding our exact record would break them.

## Consequences

- **The plan's step 3 is done.**
  - Server tests add a domain over RPC, and check it against an in-process DNS server: records missing, then served, verified, then unverified when the MX goes.
  - The sealed DKIM key opens only for its domain, and signs what its published key verifies.
  - Store and Mail tests address contacts, keep a Bcc to one hidden, and refuse a grant, a group, or a field without the flag for one.
- **Two new fuzz targets:** `email_address` and `mail_records`.
- **Step 4 needs to find, across the whole instance, which org a domain belongs to.** Today the domains are visible only inside their org. Step 4 adds an instance-wide lookup, as `org_hosts` has.
- **Step 7 documents `[mail] spf_include = ["mailgun.org"]` in `deploy/README.md`,** when the gateway is deployed.
- **The client cannot name a contact yet.** Step 6 shows contacts in the Mac app, with the External badge (8.3).
