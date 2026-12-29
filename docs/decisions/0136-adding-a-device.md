# 0136: A device offers a code for its user's next, and one link carries it

- **Date:** 2026-11-28
- **Status:** Decided by Claude (technical, delegated). The plan's starting point for step 4 ("the device the person has asks the server for a code for themselves, good once and for ten minutes; it shows the address, the org's fingerprint and the code as one QR code") is taken as it stands.
- **Spec sections:** 5.3, 10.3
- **Plan:** phase-3-plan.md, step 4
- **Builds on:** [0011](0011-enrolment-and-revocation.md), [0042](0042-admin-cli.md), [0120](0120-phase-3-scope.md)

## Question

Spec 5.3 lets a person enrol further devices from one they already have, and decision 0120 lets either device show the code. Until now every code came from an Owner or Admin, or from the server's machine. How does a device get a code for its own user, and what does a QR code, or an invitation's link (spec 10.3), give the new device?

## Decision

### A code a device offers

- **A new call, `Devices.offer`,** gives the caller a code for another device of their own. It is offered by the device they are signed in on.
  - **No Owner or Admin is needed.** Any active user adds their own devices, as they already list and revoke them. Only their own: the store takes the user from the permission context and never from the request.
  - **It works once and for ten minutes** (`OFFER_MINUTES`). That is long enough to pick up the other device and scan, and no longer. An admin's code still lasts 72 hours.
  - **It is an enrolment code like any other.** It has 20 symbols, and the server keeps only its hash. It is checked by the same `enrol`, and it is refused alike whatever is wrong. As for any code, issuing it withdraws the user's earlier unused code.
  - **It names the device that offered it** (`enrolment_codes.offered_by`). Revoking that device withdraws the code unused. A code shown on a phone that is then lost stops working when the phone is revoked. A device that is revoked or not the caller's offers nothing: it is "not found", as another person's device is.
  - **The journal records** who issued it, the device that offered it, and when it expires.
- **Which device shows the code:** the device the person already has always shows it, whichever kind it is, and the new device scans it or types it. This gives 0120 its two directions without a second protocol:
  - to add a phone, the Mac shows the code and the phone scans it;
  - to add a Mac, the phone shows it and the Mac's person types it.
  - The spec's first form, where the new device shows a code and the old one approves it, would need the server to hold a request for approval. Nothing needs that yet.

### One link for a QR code and an invitation

```text
coldline://enrol?address=<host[:port]>&fingerprint=<64 hex>&code=<XXXXX-XXXXX-XXXXX-XXXXX>
```

- **What it carries:** the org's address, the fingerprint of its signing key, and the code. A device adding another shows this link as a QR code. `coldline admin invite` and `admin issue-code` print it with the code, so an invitation can carry it.
- **The fingerprint lets the new device check the server before it sends the code,** as it checks a fingerprint the person confirmed by eye (0011). A server holding another key is refused, and the code is never sent to it.
- **The link is read strictly** (`EnrolmentLink`, in `coldline-model`), because a camera reads whatever it is pointed at and any app can open a link:
  - the three fields, once each, in any order, and nothing else;
  - characters that need no escaping;
  - at most 512 bytes;
  - a host name or IPv4 address with an optional port, a 64-hex fingerprint, and a code as `EnrolmentCode` reads it.
  - Its `Debug` hides the code.
  - A fuzz target, `enrolment_link`, checks that anything is refused cleanly or reads back as itself.
- **A custom scheme, not a web link.** An org's own domain would need `apple-app-site-association` on every org's server and that domain in the app's entitlements, which no shared build can know. `coldline:` already names objects inside the app (0027). `coldline://enrol` is a separate form, so the two cannot be mistaken.

## Consequences

- **The schema** gains `Devices.offer`. The store gains a migration (`offered_by`) and `offer_device_code`. Revoking a device withdraws its offers. The client core gains `offer_device` and `enrolment_link`.
- **This is a server change:** the box needs the new server before any app offers a code.
- **Tests:**
  - The store's tests against PostgreSQL, on a clock they move: once, ten minutes, only the offering user, withdrawn with its device, withdrawn by a newer code, none from a disabled user.
  - An end-to-end test through the real server: a member's laptop offers a code, the link round-trips, a phone enrols as the same person, the code fails a second time, and the laptop's next code fails once the laptop is revoked.
  - The RPC fuzzer's seed session calls `offer`.
- **Still to come in step 4:** Settings, Devices, which shows the code; scanning it on iOS; opening the link; and the enrolment screen at a phone's size. Each waits for its mockup under the touch idiom.
