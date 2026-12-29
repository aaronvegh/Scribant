# 0171: The large org ends at half a year

- **Date:** 2026-12-10
- **Status:** Decided by Aaron: the large org's build stops at the half year it has reached, and measuring begins on it. Decided by Claude, as delegated: how a build is ended where it was saved, and the fixture's server sending no pushes. Phase 4's step 4.
- **Spec sections:** 9.4
- **Builds on:** [0167](0167-the-large-fixture-org.md), [0170](0170-the-large-org-built-in-stages.md)

## Question

Decision 0170 builds the large org over one year, on the Mac. The build reached 25 June of its history: 140,356 of 258,798 changes, with about 44,000 objects the Owner's device can see. Each time it stopped, the cause was the build or the machine rather than our instance: memory, disk, a wait too short for a device to catch up, and last, three push jobs that the fixture's server took and never finished.

The build has already found what step 5 is for:
- A device that reconnects after a change of access anywhere in the org is sent everything it can see again (spec 5.6).
- A team member's device holds about 150 MB after half a year.
- The statement that fills a large holder's window takes 3 to 8 seconds.

Should the build keep going to a year?

## Decision

**Half a year is enough.** The org ends where the build was saved, and step 5 measures it.

**`scribant fixtures --end-here`** ends a build kept with `--state` where it was saved, rather than playing the rest:
- No more history is played.
- Each team's last state is set as of that day: chat read up to two days before, older mail read and filed, a draft.
- The Owner's mail scheduled for the next Monday is scheduled after the day the org is handed over, so it is still to come.
- The codes are issued as for any build.
- The day the history ended is saved, so a build stopped while it finishes is ended there again.

A build that was never saved cannot be ended.

**The fixture's server sends no pushes.** Its devices have no phones to wake, so it never needs to.

## Why

- **The size is there.** Half a year of 16 teams has more messages, mail and objects than any team of ours will make in years. The budgets in 9.4 measure lists, searches and cold starts against it.
- **The findings are there.** What the build found is what measuring needs to fix. A second half year would find the same things, more slowly.
- **The machine's limits are the fixture's, not the server's.** The ~210 devices' own stores filled the disk, and their process outgrew Docker's memory. An instance holds neither.
- **No pushes, no stall.** A push job with no phone to reach does nothing. Without the pusher there is no network call and no presence check to wait on.

## Consequences

- `scribant-cli`: `scribant fixtures --end-here`. A test stops a large build, ends it where it was saved, and checks that the history ends days before today and that the scheduled mail has not gone out. The fixture's server has push turned off.
- `deploy/README.md` says how to end a build where it was saved.
- Spec 9.4 and the Phase 4 plan say so.
- The server is unchanged.
