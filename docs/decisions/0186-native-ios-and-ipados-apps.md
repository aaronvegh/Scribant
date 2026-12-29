# 0186: Native iOS and iPadOS apps, before self-hosting

- **Date:** 2026-12-20
- **Status:** Decided by Aaron: the remaining performance measuring is skipped for now, and the iOS and iPadOS apps are brought in line with the native Mac app next, before Phase 4's steps 6 to 11. The native app replaces the TestFlight app in place, and Chat comes first after the shell. How it is built is Claude's, as delegated.
- **Spec sections:** 9.1, 9.2, 9.3, 9.5
- **Builds on:** [0174](0174-the-mac-app-goes-native.md), [0180](0180-the-native-mac-app-replaces-the-earlier-one.md), [0173](0173-stabilisation-and-a-lighter-process.md), [0006](0006-ios-app-shell.md)

## Question

The Mac app went native (0174) and met Aaron's threshold for quality (2026-12-20). The iOS and iPadOS apps still run the frozen web UI inside Tauri, with a thin native shell for the tab bar, sheets and push (0006). Step 5's budgets were met on the Mac where measured; the iPhone's were not measured. What comes next?

## Decision

- **Step 5 stops here.** The Mac's budgets were measured on the large org and its misses fixed, and the server holds 200 people in CI. The rest (a run on a quiet Mac, memory with three orgs, the iPhone) is left until Aaron wants to optimise.
- **iOS and iPadOS go native next**, before steps 6 to 11. Each app is carried to feature-complete, as on the Mac.
- **The same code as the Mac where it can be.** One Swift package holds both apps: the core's client through `scribant-bridge`, each app's model, and the shared look. The screens are written for the iPhone and the iPad, with the system's own containers (tab bar, split views, navigation bars, toolbars), which also lay themselves out on the iPhone Duo's two displays.
- **Mocked first.** The shell and each app are shown to Aaron with made-up content in `spikes/6-native-mac`, on the iPhone and the iPad, and built once he approves them. After the shell, Chat comes first, with push and enrolment.
- **In place of the TestFlight app.** The same identifier, `com.innoveghtive.Coldline`, the same app group, keychain group and push extension, shipped as its next update, as the Mac app replaced its earlier one (0180).

## Consequences

- The web UI and Tauri stay in the repository, frozen, until the native iOS app replaces them; then they are removed.
- The release workflow builds the native iOS app once it can replace the TestFlight one.
