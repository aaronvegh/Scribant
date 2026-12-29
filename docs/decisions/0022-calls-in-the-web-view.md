# 0022: Calls in the web view (Spike 2)

- **Date:** 2026-11-13
- **Status:** Provisionally decided: LiveKit's web SDK in the web view. First results are in, and the main risk has a working answer. On 2026-11-14 Aaron deferred the plan's full pass test (a 30-minute call, with background audio on iOS) to Phase 4, when the video app is built in the context of the complete application. See "Deferred to Phase 4" below.
- **Spec sections:** 6.7, 9.2, 9.3

## Question

Can LiveKit's web SDK run calls inside WKWebView well enough to ship (Phase 0 plan, Spike 2)?

**Passes when:**

- a 30-minute call with four people, video and Mac screen sharing holds without dropping, on both platforms;
- camera and microphone permission prompts behave;
- on iOS, CallKit shows the call and audio continues in the background.

**If it fails:** the call surface on Apple platforms uses LiveKit's Swift SDK in a native view, and everything around it stays in React.

## What was done

`spikes/2-calls-webview/` has a Tauri app for the Mac, iPhone and iPad. It joins a LiveKit room with `livekit-client` in the web view, and on iOS it reports the call to CallKit through a small Swift file. LiveKit 1.13.11 ran on the Mac on the LAN. A helper on the Mac issued room tokens, as `coldline-media` will (spec 6.7). It also collected every device's events, plus a stats sample every 10 seconds, into one log (`evidence/2026-11-13-first-calls.log`).

**Participants.** There were four: the Mac, an iPhone, an iPad (iPad Air 11-inch M2) and a LiveKit CLI bot sending demo video. The calls ran for about 15 minutes in all.

**Versions:**

- `livekit-client` 2.24.0 and LiveKit server 1.13.11.
- Tauri 2.12.5 and wry 0.57.2.
- Xcode 27.1, macOS 27.2 and iOS 27.

## Results so far

| Condition | Result |
| --- | --- |
| Joining from the web view | Pass on all three devices. Each joined LiveKit in 0.2 to 0.3 s, first time. |
| Video, four participants | Pass in short calls. Every device sent 540p at 24 to 26 fps and received the others at about 20 fps, with almost no loss. This held only after the CallKit fix below. |
| Mac screen sharing | Pass. `getDisplayMedia` exists in the Mac's WKWebView, macOS's picker appeared, and a shared window went out at 15 fps. The other three participants received it. |
| Permission prompts | They appeared and worked: camera and microphone on all three devices, and local network on iOS. They were not checked on purpose from a fresh install. |
| CallKit shows the call | CallKit accepted the call and activated its audio session. That the system UI showed it (lock screen, Dynamic Island) was not checked. |
| Audio in the background on iOS | **Not tested.** |
| 30 minutes without dropping | **Not run.** |

## Findings

1. **CallKit interrupts the web view's media, and the app must resume it.**
   - About 250 ms after CallKit activates the call's audio session, WebKit mutes the page's camera and microphone and suspends its playback.
   - The tracks stay "live" but send about one frame a second, and received video stops drawing.
   - WebKit does not recover by itself, and asking for the camera again (`restartTrack`) returns a track that is already muted.
   - The fix is WebKit's public API (iOS 15 and later). A second after the activation, the app calls `setCameraCaptureState(.active)`, `setMicrophoneCaptureState(.active)` and `setAllMediaPlaybackSuspended(false)` on the web view.
   - Capture and playback came back within 80 ms on both the iPhone and the iPad, and stayed up.
   - This is native glue of the kind spec 9.3 already expects ("CallKit glue … (Swift)").
2. **The app must not set the audio session's category itself.**
   - Setting `.playAndRecord` with `.videoChat` when the call starts stopped received video from playing: it was decoded but not drawn.
   - Leaving the session to WebKit fixed that.
3. **Without CallKit, everything worked on iOS from the start.** The problem is only how CallKit and WebKit share the audio session.
4. **Plain `ws://` on the LAN works from the web view** on the Mac and on iOS (with `NSAllowsLocalNetworking`). This only mattered for the spike: the product connects over TLS.
5. **The web view's user agent says nothing reliable about the device.** The iPhone reports iOS 18.7 and the iPad reports a Mac. The client must ask the Rust core for the platform, as the spike does.
6. **A linker fault in Xcode 27.1.**
   - Its `ld` (ld-27037.1) sometimes writes a proc-macro library that dyld refuses to load ("mis-aligned LINKEDIT string pool"). The build then fails with "can't find crate" for `tauri_macros`, `phf_macros` and others.
   - Building build scripts and proc-macros without optimisation avoids it: `[profile.release.build-override] opt-level = 0` in the spike's `Cargo.toml`.
   - The main workspace has not hit it yet. If it does, the same setting is the fix.

## What follows

The fallback (LiveKit's Swift SDK in a native view) is not needed on what has been seen. The web SDK works in WKWebView on all three devices once the app resumes WebKit's capture after CallKit. The conditions still to show, in the later test:

- a 30-minute call with all four, with the Mac sharing its screen throughout;
- audio continuing on the iPhone while it is locked, and on the iPad while it is in the background. Whether capture needs resuming again on return also needs checking;
- CallKit's call UI on the lock screen and in the Dynamic Island;
- the permission prompts from a fresh install.

`spikes/2-calls-webview/run.sh` starts LiveKit, the helper and the bot for that test.

## Deferred to Phase 4

On 2026-11-14 Aaron deferred the full test until calls are built (spec 11, Phase 4: "Calls and meetings"). (Changed 2026-12-04: calls are now Phase 7, so the test waits for Phase 7. "Phase 4" below means the phase that builds calls ([0159](0159-polish-and-self-hosting-before-outside-teams.md)).) He wants it run against the video app inside the complete application, not against the spike. Until then:

- The call surface on Apple platforms is LiveKit's web SDK in the web view, with the CallKit resume of finding 1. Nothing built before Phase 4 depends on this choice.
- Phase 0's gate counts this record as Spike 2's written result. The plan's Spike 2 item is ticked on that basis.
- Phase 4 begins with the test above, on the real call screen. If it fails, the fallback (LiveKit's Swift SDK in a native view) is chosen then, and this record is replaced.
