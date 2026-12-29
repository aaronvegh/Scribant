# 0120: Phase 3's scope and Aaron's answers

- **Date:** 2026-11-24
- **Status:** Decided by Aaron.
- **Spec sections:** 5.3, 5.10, 8.9, 9.6, 10.3, 11
- **Plan:** phase-3-plan.md

## Question

The Phase 3 plan sets out Phase 3, "Mobile" ([0091](0091-phase-2-documents-and-support.md)), in steps. It needed Aaron's answers on the fault in `yrs`, adding a phone, the order of the work, what the phone leaves out, the iPad, the push relay's home, the badge, sharing from other apps, and TestFlight.

## Decision

Aaron agreed to each of the plan's recommendations:

1. **The fault in `yrs`** is dealt with by a patched copy, and Phase 2 closed with it carried into step 1 ([0118](0118-a-patched-copy-of-yrs.md), [0119](0119-phase-2-gate-closed.md)).
2. **Either device may show the code when a device is added,** and the other scans it. The spec had the new device show it. A Mac is poor at scanning a phone, so to add a phone the Mac shows the code and the phone scans. On the Mac this is a new part of Settings, Devices.
3. **Chat is built before push.** The app reaches Aaron's phone through TestFlight with Chat in it, daily use starts, and push is proven while Mail, Docs and Issues are built. The plan's steps keep their numbers; step 9 comes before steps 7 and 8.
4. **The phone has everything Phases 1 and 2 built,** but for three things that have no place on it: Split on the iPhone, the files' column view on the iPhone, and opening a file in its Mac app, which becomes the share sheet.
5. **The iPad has the Mac's layout under touch,** with Split, and a message is written in a sheet. Separate windows on the iPad wait.
6. **The push relay runs in its own container on our instance for now,** at `push.coldline.anilineapplications.com`, and moves with the hosted service in Phase 5. Aaron makes the Apple push key and gives it to the instance as a Docker secret, as with Mailgun's.
7. **The app's badge is the count of unread notifications,** which is what Home's "Needs you" is built from, not every unread message.
8. **Sharing into Coldline from other apps,** with a share extension, waits until after the gate. Phases 1 and 2 did not build it.
9. **TestFlight is for internal testers only,** our own team, which needs no review by Apple. The app keeps the Mac app's identifier, `com.innoveghtive.Coldline`.

## Consequences

- The plan's status is approved, with these answers in it.
- Spec 5.3 and 10.3 say either device may show the code; spec 5.10 says what the badge counts; spec 11's row for Phase 3 names what the phone leaves out.
- Aaron holds the signing identity, the App Store Connect key and the Apple push key. Claude handles none of them.
- Each mockup of step 2 is approved by Aaron before the step that builds its screens ([0093](0093-phase-2-scope.md)).
