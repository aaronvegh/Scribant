# 0198: A private demo server for each visitor, for a day

- **Date:** 2026-12-29
- **Status:** Decided by Aaron: private one-off demos, on the machine we have, at `scribant.app/try` and `demo.scribant.app`, built before the app goes back to Apple. He approved the mock-ups in `spikes/7-try-page` the same day.
- **Spec sections:** 2, 5.3, 5.11, 6.9
- **Builds on:** 0041, [0071](0071-fixture-org.md), [0136](0136-adding-a-device.md), [0194](0194-the-help-form.md)

## Question

Apple refused the iOS app for beta testing, because its reviewers had no server to try it with. Anyone else who finds the app has the same trouble. How does someone try it without running a server, and without the perimeter opening (spec 2)?

## Decision

**Each visitor gets a server of their own for 24 hours.** It holds the fixture's small org, made-up people with three months of history, and the visitor is its Owner. Nobody else can enter it. The Try page gives an invitation's link, its QR code, and the address and code to type.

**Ten places, on our machine.** A place is one server with its own database, files, master key and port, in containers of their own, apart from our real install. Places are built ahead, so that a demo starts at once. When one ends, all it held is deleted and the place is built afresh. A place nobody takes is rebuilt each day, so that its history stays recent. When all are taken, the page says when the next is free.

**Two places are kept for Apple's reviewers,** behind a link that only the review notes hold. Each opening of the link gives a working demo while any place is ready, however long the review takes.

**A demo can reach nothing.** The places are on a network with no way out and no way to our real install. One small service, the desk, is on both sides: it answers the Try page, and passes each port's connections to its place without opening them, since TLS ends in the place ([0010](0010-protocol-and-sign-in.md)). So a demo sends no mail outside, no pushes and fetches no previews of links. No part of it is given Docker's socket. The desk empties and builds the places' databases and files, since it alone holds the demo database's administrator password; a place only runs its server while the desk has it run, and its container starts afresh after each demo. Each place has limits on memory, processor and storage, and the desk limits how many demos one network address starts.

**The app knows when a demo ends.** The server's configuration may say when it ends, and the org's account carries it. The app shows the time, and at that time deletes what it holds of the org, also when it is offline, and says why. A server with no such setting is as before.

**The iPhone and iPad get "Remove … from This iPhone…"**, which the Mac has.

**The app's first screen offers a demo** to someone with no invitation, by opening the Try page.

**The website's home page gets a "Try it" button** beside "Install", once the demos have run well for a few days. (Added 2026-12-31, to the left of "Install" there and at the top of every page.)

## Considered

- **One public org, wiped each night.** Strangers would read each other's words, and anyone could post anything to an App Review tester.
- **A demo built when it is asked for.** Building the org takes over a minute, and a burst of visitors would load the machine that our own work is on.
- **A code in the review notes.** A code works once and for 72 hours (spec 5.3), and a review may start later than that.
- **A second machine.** It keeps the demos further from our real org, and costs another machine to look after. Aaron chose the one we have. The places are an install of their own, so they can move.

## Consequences

- Visitors' demos and our real org share a kernel and a disk. The limits and the separate network are what stand between them, and are tested before the page is linked.
- The next build sent to Apple needs a version after 0.5.2.
- Measured with the real image on a Mac (2026-12-29): an org takes a minute to build and 21 MB of database, a demo opens in under half a second, and ten running at once use about 600 MB of memory together, idle. It is measured again on the machine itself before the page is linked.
- `crates/scribant-demo` is the desk and the place, and `deploy/demo` their install. The Compose package's test joins a demo as a visitor does, finds that its place reaches nothing outside, ends it, and finds another org there.
