# 0137: Adding a device in the app: Settings, Devices, Join, the camera and the link

- **Date:** 2026-11-28
- **Status:** Decided by Claude (technical, delegated), on the mockups Aaron approved by merging them on 2026-11-28 (`Mockups/Adding a device`, PR #176).
- **Spec sections:** 5.3, 9.2, 10.3
- **Plan:** phase-3-plan.md, step 4
- **Builds on:** [0129](0129-ios-sheets.md), [0132](0132-the-touch-idiom.md), [0136](0136-adding-a-device.md)

## Question

Decision 0136 gave the server a code a device offers for its person's next, and one link for it. What does the app show, and how does it reach the camera, the link and the screens the mockups drew?

## Decision

### Settings, Devices

- **A section of Settings on the Mac and on iOS.** It lists the person's devices in one org, this one first, each other one with Sign Out. Sign Out asks first, then revokes the device (spec 5.3). With more than one org, a menu chooses whose devices, as Notifications does.
- **Add a device offers a code** (`offerADevice`): the client core asks for the code, builds the link, and gives its QR code as modules (`qrcodegen`, MIT, at medium error correction). The page draws them. The words are shown under it for a Mac, which has no camera.
- **While the code is shown**, the list is read again every four seconds. Once a new device has joined, the code goes, and the list has the new device. A code that runs out while it is shown is replaced by a new one.

### Settings on iOS: the sheet's own screens

- **The approved mockup puts Devices on a screen pushed in the Settings sheet**, with the back button named Settings, and the code on a screen pushed over that. So on iOS the Settings sheet (0129) has screens of its own. Its first screen lists the sections, as iOS lists them, and each section is pushed.
- **The page tells the sheet its screens** (`sheet_stack`), as the main page tells a tab its levels (0127). It asks for a picture of what it shows (`sheet_cover`) before it draws the next. Going back by the back button or the edge swipe is told to the page (`sheet_watch`, a `back` event), which draws the screen now in front.
- **The gate takes these from the Settings window alone**, as it takes the detail column's from its own window (0128).
- **On iOS, Settings opens on its list** (`settings.html#list`). The Mac's window keeps its sidebar.

### Join, on an iPhone or iPad

- **The first screen of a device with no org** is Join, as drawn. Scan a code is the system's camera, VisionKit's `DataScannerViewController`, at the whole screen, reading QR codes. The page's words sit under it, with the way to the details by hand (`scan`).
- **The camera is asked for only when Scan a code is chosen.** No camera, or none allowed, is told to the page, which says so.
- **The Swift side gives back only a code that starts as an enrolment link**, at most 512 bytes. The page has the core read it strictly (`readEnrolmentLink`). Anything else is passed over, and the camera reads on.
- **From a code**, the org is looked up and its key compared with the link's. A different key stops there: it is not the org the person was sent to (spec 5.2). The same key needs no comparing by eye. **Typed by hand**, the person compares the fingerprint and says it matches, as before (0011).
- **An org with its own certificate authority** is found by hand, with its certificate, as the Mac's form allowed. A link to such an org fails to find it at first. Its details are then shown filled in, and with the certificate given, the link's key is still the one checked.
- **On the Mac, the first run keeps its form.** A link opened on the Mac shows the org to join, as on iOS.

### The link, opened from outside

- **`coldline` is the app's URL scheme** (`CFBundleURLTypes`) on the Mac and on iOS. The system gives the app a link as Tauri's `Opened` event.
- **The link is read strictly and kept** until the main page takes it (`openedLink`), because it may come before the page is there. Then the page is told (`enrolmentLink`).
- **With no org yet, the page shows the link's org to join. With an org already, it shows it in the Add Organisation sheet.** Nothing is joined until the person chooses Join.
- **The link holds a code, so it is never logged.** Only its address is.

## Consequences

- **The client core** gains `devices::{own_devices, offer_a_device, read_link, qr_modules}` and their views.
- **The app** gains:
  - the commands `ownDevices`, `offerADevice`, `signOutDevice`, `readEnrolmentLink` and `openedLink`;
  - the event `enrolmentLink`;
  - the shell's commands `scan`, `sheet_watch`, `sheet_stack` and `sheet_cover`, each in the contract's examples, which Rust and Swift both read.
- **iOS's `Info.plist`** gains `NSCameraUsageDescription` and the URL scheme. The Mac's gains the URL scheme.
- **Tests:**
  - End to end through the real server: the QR code the Mac draws is read back, by `rqrr`, to the link. The phone enrols with it, the Mac's list has the phone after itself, and Sign Out takes it away.
  - The simulator test enrols through Join by hand, with the org's certificate. The simulator has no camera to scan with, so the test checks that this is said. It then walks Settings, Devices and Add a device, back by the edge swipe and the back button.
- **Seen on a device:** on 2026-11-28, a code shown by the Mac was scanned with the iPad's camera and the iPad joined, against the box's updated server. A link opened from Mail or Messages is still to be seen on a device.
- **Known gap:** an iPad enrols as `ios`, as the client core is built for iOS as a whole, so it is listed with a phone's icon. Telling the two apart needs the device's idiom at enrolment.
