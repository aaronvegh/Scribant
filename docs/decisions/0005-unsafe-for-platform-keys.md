# 0005: `unsafe` for platform key access

- **Date:** 2026-11-12
- **Status:** Decided
- **Spec sections:** 5.3, 6.1

## Question

CLAUDE.md forbids `unsafe` without a written justification and Aaron's agreement. Creating and finding a Secure Enclave key from Rust needs a few `unsafe` blocks. Should the product allow them, or put the key code in Swift behind a generated bridge?

## Decision

Aaron agreed to **allow `unsafe` narrowly:**

- Only in one module of `coldline-client-core`: the platform key module, which creates, finds and uses the device key (5.3).
- Each `unsafe` block carries a `// SAFETY:` comment that states why it is sound.
- The module is covered by tests that run on a real Mac in CI (the self-hosted runner, decision 0002), and on devices when iOS work begins.
- Everywhere else, the workspace lint `unsafe_code = "deny"` stays. The key module opts out with a scoped `#[allow(unsafe_code)]`, so any other use still fails the build.

Any other `unsafe` still needs its own justification and Aaron's agreement.

## Why

- Spike 1 (`spikes/1-tauri-ios`, finding 1) showed that `security-framework` 3.7 cannot make a usable iOS key through its safe API. On iOS, `GenerateKeyOptions` drops the private-key attributes and has no access group. The attribute dictionary has to be built by hand. Reading the Security framework's constant attribute names (`kSecAttrTokenID` and similar) is `unsafe` in Rust, because they are foreign statics.
- The blocks are few and simple: reading immutable constants that live for the whole process, and wrapping them as Core Foundation objects. See `spikes/1-tauri-ios/app/src-tauri/src/enclave.rs`.
- The alternative, a Swift layer called through UniFFI, removes our hand-written `unsafe` but not `unsafe` itself, which moves into generated bridge code. It also adds a Swift module and a build step for the sake of a few lines.

## Consequences

- `coldline-client-core` gets a platform key module at step 6 (enrolment with a Secure Enclave key on the Mac). It was the only place in the workspace that may contain `unsafe` until [0048](0048-os-notifications.md) allowed a second module, for the Mac's notification centre, on the same terms.
- Reviews treat any change to that module as security-sensitive.
- **Not covered by this decision:** the iOS push bridge. Spike 1 called an Objective-C function from Rust and received the APNs token through `extern "C"` functions, which is also `unsafe`. iOS work is Phase 3. When it begins, push registration should go through a Tauri mobile plugin written in Swift. If it still needs `unsafe` in our Rust, that needs its own decision.
- CLAUDE.md's rule is unchanged. This record is the written justification and agreement it asks for.
