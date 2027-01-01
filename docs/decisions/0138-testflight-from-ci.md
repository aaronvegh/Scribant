# 0138: TestFlight from CI

- **Date:** 2026-11-28
- **Status:** Decided by Claude (technical, delegated). Aaron set up the app in App Store Connect, the internal testers, the Apple Distribution certificate and the App Store profile, and gave them to CI as secrets, on 2026-11-28. Claude handles none of them (0120).
- **Spec sections:** 9.5
- **Plan:** phase-3-plan.md, step 6
- **Builds on:** [0006](0006-ios-app-shell.md), [0050](0050-signing-and-updates.md), [0120](0120-phase-3-scope.md), [0121](0121-the-ios-app.md)

## Question

Step 6 says every merge to `main` uploads a build to TestFlight, as it publishes a Nightly for the Mac, with nothing done by hand. How is the app signed in CI, what number does each build carry, and what is checked before it goes?

## Decision

### Where it runs

- **A second job of the Release workflow, `iOS app`**, on the same self-hosted Mac as the Mac app's job. It runs on the same events:
  - **A push to `main` or a release tag** builds, checks and uploads.
  - **A pull request that touches the release's files** builds, signs and validates with App Store Connect, and uploads nothing. The files now include the iOS project's description and its folder, so a change to signing is proven before it merges, as for the Mac (0050).
- **The runner needs, once:**
  - the full Xcode at `/Applications/Xcode.app`, with its licence accepted and its iOS platform. The job names it in `DEVELOPER_DIR` for itself alone, and puts its tools first on the `PATH`, because Tauri runs `xcodebuild` with only `HOME`, `PATH`, `TERM` and `SSH_AUTH_SOCK`. The runner's own developer folder stays the Command Line Tools, which the other Mac jobs use;
  - `xcodegen`;
  - Apple's WWDR G3 intermediate, which issued the Distribution certificate. Xcode installs it.

  The job checks each first and says in words how to install what is missing. It checks the intermediate by its SHA-256, as the Mac job checks the Developer ID G2. It installs the Tauri CLI itself, at the version in `apps/client/package.json`, because the Xcode project's build phase runs `cargo tauri`.

### Signing: a certificate and a profile, not cloud signing

- **The team's Apple Distribution certificate and an App Store profile** for `com.innoveghtive.Coldline` are secrets, as base64:
  - `IOS_DISTRIBUTION_P12`, with `IOS_DISTRIBUTION_PASSWORD`;
  - `IOS_PROVISIONING_PROFILE`.

  Tauri's CLI takes them from its own environment variables. It imports the certificate into a keychain of its own for the build and signs the project by hand with it and the profile. The job checks that each file secret reads as base64, and says so if it does not.
- **Not Xcode's cloud signing with the API key.** That needs no certificate on the runner, but it needs an Admin key. An Admin key on a CI runner can do far more than upload builds. The key CI already has is enough to upload.
- **The secrets and the profile are removed when the job ends**, whatever its outcome.

### The version and the build number

- **The version people see** is the release's, from `scripts/release/version.mjs`: the workspace's version, or the tag's. Tauri drops a pre-release label, which App Store Connect does not take.
- **The workspace's version is 0.2.0** (2026-11-28, Aaron). The first build from CI went up as 0.0.0, and TestFlight lists it below Spike 1's 0.1.0 (0006). So the version is raised above that one, for the Mac's Nightly too.
- **The build number** (`CFBundleVersion`) is the release run's number. That is the same number the Mac's build carries for the same commit. It only grows, so every upload is newer than the last. It is one number, because App Store Connect takes at most three.

### What is checked before it goes

- **`scripts/release/check-ios-app.sh`** reads the `.ipa` and says in words what is wrong, if anything. It checks that:
  - the signature holds over everything inside;
  - it is by `Apple Distribution: Innoveghtive Inc. (9P5W2L6F6B)`;
  - the identifier and the build number are this run's;
  - the app cannot be debugged;
  - the profile is the team's, names no devices, is not an enterprise profile and has not run out.
- **Then App Store Connect validates it** (`altool --validate-app`), on every run, pull requests included. That checks the app record, the profile and the signature as Apple sees them.
- **On `main` and tags, `altool --upload-app` sends it.** App Store Connect processes it, and the internal testers' group gets it in TestFlight. Internal testers need no review by Apple (0120).
- **Export compliance needs no answer by hand.** The app already declares `ITSAppUsesNonExemptEncryption` false (0006, 0121).

### Not in this step

- **The simulator test in CI** (step 3) needs PostgreSQL on the Mac runner, which has no Docker. It stays with step 3.
- **The push extension's profile** comes with step 8, which adds the extension.

## Consequences

- **The Release workflow** gains the `iOS app` job. `scripts/release/check-ios-app.sh` is new.
- **Spec 9.5** records it.
- **Done when** a merge reaches Aaron's iPhone and iPad through TestFlight with no step by hand (plan, step 6). On 2026-11-28 the merge of PR #179 did, as 0.0.0 (168).

## Addendum, 2026-12-01: the extension's profile

The app now holds a Notification Service Extension with its own App Store profile ([0144](0144-push-in-the-app.md)). The job needs a fourth secret, `IOS_NSE_PROVISIONING_PROFILE`, set as base64 as the others are. Tauri can sign only the app's own target, so the job imports the identity itself and signs both targets by hand through `scripts/release/sign-ios-project.sh`. `check-ios-app.sh` checks the extension too. The pull request's paths now include the extension's folder, its crate and `ExportOptions.plist`.

## Addendum, 2026-12-31: a release's build goes to the public group

Aaron asked that a release's build reach the public group, External Testers, with nothing done by hand.

- **Releases only.** After a release's tag has uploaded its build, the Release workflow waits for App Store Connect to process it, writes What to Test from the release's notes, adds the build to the group and submits it to Beta App Review. When Apple approves it, TestFlight tells the testers. Builds from `main` and betas stay with the internal testers: Apple takes only a few builds a day for review, and other teams run releases ([0191](0191-releases.md)).
- **With the App Store Connect API and the key CI already has**, in `scripts/release/testflight.mjs`. No new tool or secret is needed.
- **It checks the group first.** It stops if the group's public link is not the one the website gives.
- **It can be run again**, or by hand for a build that is already on TestFlight: `gh workflow run TestFlight -f version=0.8.0 -f build=431`. What is already done is left as it is.
