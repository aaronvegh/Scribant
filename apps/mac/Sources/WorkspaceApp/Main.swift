import SwiftUI
import Updater
import Workspace

@main
struct Main: App {
    @NSApplicationDelegateAdaptor(WorkspaceDelegate.self) private var delegate
    /// The app's updater, in a published build (spec 9.5).
    private let updater = SparkleUpdater()

    var body: some Scene {
        WorkspaceScenes(updater: updater)
    }
}
