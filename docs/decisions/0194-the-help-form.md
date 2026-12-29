# 0194: The help form: a service of its own that sends mail, and replies that follow Reply-To

- **Date:** 2026-12-26
- **Status:** Decided by Claude, as the Phase 4 plan's table sets out for step 11. The page is the mockup Aaron approved on 2026-12-04.
- **Spec sections:** 6.8, 8.3, 10.5
- **Builds on:** [0098](0098-mail-coming-in.md), [0103](0103-tickets-in-mail.md), [0143](0143-the-push-relay.md), [0162](0162-phase-4-plan-approved.md), [0193](0193-the-website.md)

## Question

A person asks a question on the public website, and it arrives in our support mailbox as a ticket (the plan's answer 6). An instance takes nothing from anyone who is not enrolled (spec 2). What takes the question, how does it become a ticket, and how does the answer reach the person who asked?

## Decision

**A service of its own takes the form's post and sends mail.** `crates/scribant-help` is a small HTTP service. It keeps nothing and reaches no database. It composes one message for each question, signs it, and hands it to the support address's mail server, as any server on the internet hands over mail. Our instance takes it at its gateway with every check (0098), and a support mailbox makes it a ticket (0103). The instance gains no new way in.

**The mail is from the form, and names the asker in `Reply-To`.** The form cannot prove who anyone is. Mail that claims the asker's address would be forged, and a careful server refuses it, ours among them. So the message is from the form's own address, signed with DKIM for the form's domain, and the asker's name and address are its `Reply-To`.

**Mail from outside keeps its `Reply-To`, and a reply follows it.** This is how mail behaves, and Mail did not do it. The gateway now reads `Reply-To` (at most five addresses) and the item keeps them as `answer_to`: addresses as written, not contacts, since nothing shows that the sender speaks for them. An address on one of the org's own domains is left out, and so is the sender's own. The apps and the assistant's tools address a reply to them, and the item's header says where replies go. A contact is made only when a reply is sent.

**What turns a post away**, in order:

1. It is not from a page of the site (its `Origin`), or is not a form's post.
2. Its token is not ours, is younger than a few seconds, older than two hours, or used. The page gets a token when it opens. The token is in the post's address, so it is checked before the body is read.
3. Too many posts are being read at once.
4. The field that no person sees is filled in. This post is told that it was sent.
5. It is not a question within the limits: a name, an email address, one of five subjects, 10 to 5,000 characters with at most two links, and perhaps a version.
6. Its file is larger than 10 MB, or is neither a picture nor text. What a file is comes from its content. Its name is made safe and given the ending of what it is, and text is sent as plain text whatever it was called.
7. Its address has sent three questions in the hour, or everyone together has sent thirty.

The service answers when the mail has been taken, so "sent" is true when the asker reads it. If the mail is not taken, the asker is told to try again, and nothing is kept to send later.

**The post is read by hand**, as `multipart/form-data` whole in memory. What a form needs of the format is small, and the reader is fuzzed with the token's (`crates/scribant-help/fuzz`).

**It runs from the server's image**, as the push relay does (0143): `help-form` in the entrypoint, `deploy/compose.help.yaml`, on our instance alone. The site's web server passes the form's address on to it.

**The site is published by a release's last job**, `scripts/release/publish-site.sh`: it builds the site as published and puts every file beside the feed, with a list of them. A file of the list before that the site no longer has is removed. The feed is never touched. Nothing is put while `website/site.json` says `"published": false`, which it says until Aaron settles the name.

## Considered

- **The instance takes the form's post itself.** Refused by spec 2: nothing anonymous reaches an instance.
- **Mail from the asker's own address.** It is forgery, and is refused where it matters most.
- **A captcha from another company.** The site loads nothing from another site (0193). The token, the hidden field, the limits and the gateway's own spam score do the work.
- **A library for `multipart/form-data`.** A new dependency for eighty lines that we then fuzz ourselves.
