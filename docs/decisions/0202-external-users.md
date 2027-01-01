# 0202: External users in Chat

- **Date:** 2027-01-01
- **Status:** Decided by Aaron. The technical choices are Claude's, under Aaron's standing delegation.
- **Spec sections:** 2.4, 4.8, 8.2, 10.3
- **Changes:** spec 2.4, which had no guest or client accounts.

## Question

A team works with people outside it: clients, contractors, partners. How can they join certain channels, without becoming members of the org?

## Decision

**An external user** is a user of the org, marked as external for good, with the name of their company.

- **They join as anyone does:** a code, and a device with a key of its own. They need a Mac, an iPhone or an iPad. Only Owners and Admins invite them, with an end date if they choose one.
- **They reach shared channels and their own direct conversations, and nothing else.** A shared channel is a private channel that someone who manages it has marked as shared, after a warning that external users will read all its history. Its managers then add external users who have already been invited.
- **The server refuses everything else,** whoever asks for it. An external user is in no group, All Members included. They hold no org role, and no grant on anything but a shared channel. They have no mailbox and no My files, and they create no spaces. A file attached to a message they can read opens, as it does for anyone.
- **They see only the people they work with:** the people in their shared channels, and anyone named in what they can already read. They see no groups and no other channels.

**Labels go both ways.** The org's people see "External" and the company beside an external user. An external user sees the org's name beside the org's people. Everyone in a shared channel sees that it is shared, beside the composer too.

**Direct conversations** with an external user:

- Either side starts one while they share a channel.
- It holds one external user at most, and everyone else in it shares a channel with them.
- When one of them no longer shares a channel with the external user, the conversation can still be read, and nobody posts in it until they do again.

**Every app must know the labels first.** The server refuses to invite an external user while a device of the org's people has an app that would not show them.

## Why

- Shared channels between two instances would need federation (2.2), and would leave out anyone with no Scribant of their own.
- One narrow rule in the store is easier to prove than an exception in each app. It is tested against the reference model, as all access is.
- Cutting someone off must cut all contact, or removing them from a channel would mean little.

## Consequences

- A threat model is written and agreed before any of it is built, then the screens are mocked, then the server's rules come with their tests, then the apps.
- What an external user's device has already synced is deleted when they lose access (5.6). A copy they made elsewhere is not.
