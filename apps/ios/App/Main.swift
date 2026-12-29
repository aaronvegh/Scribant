import SwiftUI
import Workspace

/// The app on an iPhone or iPad (decision 0186): everything but its entry is in the package
/// it shares with the Mac's (apps/mac).
@main
struct Main: App {
    @UIApplicationDelegateAdaptor(PhoneDelegate.self) private var delegate

    var body: some Scene {
        PhoneScene()
    }
}
