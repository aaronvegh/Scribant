# 0174: The Mac app goes native

- **Date:** 2026-12-13
- **Status:** Decided by Aaron, on trying Spike 6.
- **Spec sections:** 9.1, 9.2
- **Changes:** spec 9.1's "Tauri with a React and TypeScript UI" for the Mac; [0173](0173-stabilisation-and-a-lighter-process.md)'s first step
- **Builds on:** [0017](0017-client-core-and-mac-app.md), [0173](0173-stabilisation-and-a-lighter-process.md)

## Question

Decision 0173 made Chat on the Mac the test of the web view. Aaron's first round of notes (POL-1 to POL-3) asked instead whether the Mac app should be native, as iOS's navigation became, and found the app's look too close to Slack's. Spike 6 built Chat as a SwiftUI app on the existing Rust client core, against the large fixture org, to run beside the web app.

## Result

**Passed.** Aaron: "far better than the web-based app", and its speed "feels excellent". Measured on the large org: switching conversation reaches the screen in about 60 ms at the median and 77 ms at the 95th percentile (budget 100 ms); a message sent shows in 13 ms (budget 50 ms). The core was not changed.

## Decision

- **The Mac app is native:** SwiftUI, with AppKit where SwiftUI falls short, on the Rust client core. Chat is first, grown from the spike by rounds of Aaron's notes. Mail, Issues and Home follow.
- **The web stays where it is the right tool:** the document editor and the bodies of HTML mail are web views inside the native app.
- **The look is the app's own:** the system's light and dark appearance with Scribant's colours (decision 0165). The five themes are not carried over.
- **The web UI is frozen.** It is not polished further. It stays in the repository until the native app replaces it, and remains the base for platforms that are not Apple's.
- **Chat has one transcript style,** the one the spike called Comfortable.
- **The style is approved** (Aaron, 2026-12-13): the sash's colours, a sidebar in one of them, a paper page, serif day labels and titles, and the cards for pictures, files and links that the spike's design samples show. Every app takes this look, so they read as one product.

## Decided since, by Aaron on 2026-12-13

- **A window for each app** (POL-1). Home, Chat, Mail, Docs and Issues each have a window with a layout of its own, and each document opens in its own window. It is one application: one Dock icon, one enrolment and one connection for each org. A link from one app to another opens the other's window.
- **The core is linked into the app, through one bridge crate.** iOS allows no helper process, so the iPhone needs the core in the app's own process, and the Mac uses the same way in. Aaron agrees to `unsafe` in that one crate, for the few functions at the boundary between Swift and Rust, each with its reason written beside it. Every other crate keeps the workspace's rule. The spike's helper process is not carried into the product.
- **The other apps are mocked first.** Mail, Issues, Docs and Home are shown with made-up content in the approved style, for Aaron to judge the common look, and then built one at a time, Mail first.

## Still open

- **The iPhone and iPad.** Whether they share this SwiftUI code is decided when the Mac's Chat meets Aaron's bar.

## Consequences

- Stabilisation's first step (0173) is now this: the native Chat taken to Aaron's threshold.
- The stories and their screenshots check a UI that is frozen. They keep running until it is removed.
- Tests for the native app are to be chosen as it leaves the spike.
