# 0025: Phase 1's scope: Claude as a user, attachments, read receipts, the host and the Mac build

- **Date:** 2026-11-14
- **Status:** Decided by Aaron
- **Spec sections:** 5.9, 8.3, 8.7, 9.5, 10.2, 11, 12

## Question

The Phase 1 plan (phase-1-plan.md) left five questions for Aaron, and its gate needed a definition:

1. How does Claude use Coldline, given that it cannot use the Mac app?
2. Where does our own instance run?
3. Are attachments in Phase 1, when the file service is otherwise Phase 2 work?
4. Are read receipts on internal mail on or off by default (an open question in spec 12)?
5. Is the Mac app signed, notarized and updated automatically from Phase 1?

## Decision

1. **Claude is a user like any other.** The `coldline` CLI enrols as a device for Claude's own account, with a software key, labelled as such (spec 5.3). A small MCP server on top of it lets Claude Code read and post in Chat and Mail. Claude holds only the grants any member would. It has no admin role, and no access that goes around the SDK.
2. **The instance runs on our CI Mac**, a machine of Aaron's, with the Docker Compose package. *Replaced by 0041: it runs on Aaron's data-centre machine instead.*
3. **Attachments are in Phase 1.** The file service (`coldline-files`) is built now, so that Chat and Mail are complete. It covers resumable uploads, downloads with tickets, encrypted content-addressed blobs and image previews. The Files app, previews of PDF and Office files, and the sandboxed converter stay in Phase 2.
4. **Read receipts are on by default.** Org policy can turn them off (spec 10.2).
5. **The Mac app is signed with Aaron's Developer ID, notarized, and updated with the Tauri updater from Phase 1.** Aaron holds the Developer ID certificate and the updater's signing key. Claude never holds either. *Sparkle replaces the Tauri updater, which cannot install inside the App Sandbox ([0050](0050-signing-and-updates.md)).*

**The gate,** as the plan defines it:

- four weeks in a row of Aaron and Claude's work running through Coldline, with no data or outbox message lost;
- no bug that blocks daily work left open for more than a day;
- at least two upgrades during those weeks;
- a backup restored on a second machine.

## Why

1. The gate says "Aaron and Claude's own work". The CLI already authenticates as an enrolled device (spec 8.7), so Claude needs no new kind of access, and using Coldline through its own client tests the protocol and permissions from a second kind of client.
2. An always-on machine keeps the instance up when Aaron's Mac sleeps. Aaron chose our CI Mac.
3. Messages and mail attach files as links to file objects (spec 8.1). Without the file service, both apps would ship incomplete, against the rule that each app is carried to feature-complete.
4. Mail is the formal, accountable channel (spec 8.3), and read receipts are part of that accountability.
5. We install every update during the four weeks of the gate, so updates should arrive the way they will for every team.

## Consequences

- **Spec changes:**
  - 11's Phase 1 row gains the file service for attachments, and states the gate as above;
  - 8.3 and 10.2 give read receipts' default;
  - 12's open question on read receipts is closed;
  - 8.7 notes that Claude uses the same CLI.
- Our CI Mac's details (operating system, architecture, domain name and TLS) are recorded when step 15 deploys to it.
- Release signing for the Mac app needs Aaron at each release until it is automated in CI with secrets that only Aaron configures.
