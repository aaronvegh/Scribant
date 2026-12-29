# 0187: Other platforms left open

- **Date:** 2026-12-22
- **Status:** Decided by Aaron.
- **Spec sections:** 9, 9.1
- **Changes:** [0174](0174-the-mac-app-goes-native.md)'s "remains the base for platforms that are not Apple's"
- **Builds on:** [0174](0174-the-mac-app-goes-native.md), [0186](0186-native-ios-and-ipados-apps.md)

## Question

The Mac, the iPhone and the iPad are native apps on the Rust core (0174, 0186). The spec still said every client is a Tauri app. What is the earlier app for now?

## Decision

- **The Apple apps are native,** and the spec says so: SwiftUI, one Swift package, through `scribant-bridge`.
- **How Windows, Linux and Android are built is left open** until their phase begins. The earlier app, the React UI in its Tauri shell, stays in the repository, frozen, as one way, not the plan.

## Consequences

- The Tauri iOS project and its CI test go once the native app is on TestFlight. `apps/client` stays: its editor draws a document's page in the native apps (0178).
