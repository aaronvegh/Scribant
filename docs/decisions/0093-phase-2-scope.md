# 0093: Phase 2's scope and Aaron's answers

- **Date:** 2026-11-20
- **Status:** Decided by Aaron.
- **Spec sections:** 6.8, 8.11, 11
- **Plan:** phase-2-plan.md

## Question

The Phase 2 plan sets out Phase 2, "Documents and support" ([0091](0091-phase-2-documents-and-support.md)), in steps. It needed Aaron's answers on the demo's org, mail delivery, the order of the work, mockups, the support address, malware scanning and milestones.

## Decision

Aaron:

1. **The demo runs on a real org for us.** It replaces the Harbor fixture org on our instance. Harbor stays available for development, through `scripts/dev-server.sh fixtures`, and in CI.
2. **Outgoing mail goes through Mailgun,** which Aaron already uses, as the relay. Incoming mail comes straight to the instance on port 25 (6.8). Sending directly by MX lookup is still built, for teams without a relay.
3. **Support comes first:** the gateway, then tickets, then Issues, then Docs.
4. **Mockups come first** for every screen without one, drawn by Claude in Pencil and approved by Aaron before their UI is built. (Changed 2026-11-20 by Aaron: the mockups are Storybook stories, not drawings. Each screen is put together from the real shell and components, with its new parts as first drafts of real components, so that it cannot drift from the app; the approved screenshots go in `docs/design/mockups/`. Pen's files could not be reviewed in a diff and copied the tokens by hand, which put a wrong title bar in the first drawing.)
5. **The support address is on `our-instance.example`.** Aniline Applications' real support mail stays on its main domain; the subdomain is for testing.
6. **Malware scanning uses ClamAV,** if it is the best choice. It is: the open-source scanner with maintained signatures that runs as a service. Its licence, GPL-2.0, is not on the list in `deny.toml`. It runs in its own container, and Coldline talks to it over its socket without linking any of its code, so `cargo deny` and Coldline's own licence are unaffected.
7. **Issues have a milestone in Phase 2,** as `focus-bug-triage.png` shows.

## Consequences

- The plan's status is approved, with these answers in it.
- Spec 6.8 says how malware is scanned; spec 8.11 adds the milestone.
- The Compose package gains a ClamAV service in step 4.
- Aaron sets the subdomain's DNS records (MX, SPF, DKIM and DMARC) in step 7.
