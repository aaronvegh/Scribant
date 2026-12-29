# The iPhone and iPad app

The native app for the iPhone and iPad (decision 0186): a small Xcode project, written from `project.yml` by xcodegen, around the `Workspace` library of the package in `apps/mac`. Its screens are in `apps/mac/Sources/Workspace/Phone`, beside the Mac's; each app's model, the core's client and the look are the Mac's. The Notification Service Extension, in `NotificationService/`, words what is pushed, through the push extension's Rust half (decision 0144).

    apps/ios/build.sh              # build the bridge, the extension's library and the document page; generate the project; build for the simulator
    apps/ios/build.sh --project    # only generate the project, the Rust libraries being built
    apps/ios/join-test.sh [SIMULATOR]   # join a real server of the test's own in the simulator, and use each app on it (needs Docker)

Then open `apps/ios/Workspace.xcodeproj` in Xcode to run it on a simulator or a phone.

It has the identifier, App Group and keychain groups of the earlier app on TestFlight, so it arrives as that app's update and finds its accounts.
