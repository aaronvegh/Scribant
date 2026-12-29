# The native app

SwiftUI on the Rust client core (decision 0174). The core is linked into the app as a static library, `crates/scribant-bridge`, and the two talk in lines of JSON. This package is the Mac's app and the `Workspace` library the iPhone and iPad app is built on too (`apps/ios`, decision 0186): each app's model, the core's client and the look are shared, and each platform has screens of its own.

    apps/mac/build.sh              # build build/<name>.app
    apps/mac/build.sh --test       # run the tests
    apps/mac/build.sh --open DIR   # open it on an enrolled `scribant` CLI's --data-dir
    apps/mac/join-test.sh          # join a real server of the test's own, and use each app on it (needs Docker)
    apps/mac/build.sh --release VERSION BUILD   # build it as it is published, unsigned (the release workflow signs it)
    apps/mac/update-test.sh        # an older build updates itself to a newer one, from a signed feed on this Mac
    SCRIBANT_OPEN=mail …             # with --open: which app's window to open first, or settings

Building the app also builds the page a document's window shows, from the web editor (`pnpm --filter @scribant/client build:document`), and puts it in the bundle. That needs the workspace's packages: `pnpm install`, once.

The app is built against Sparkle, the updater, and carries it: `build.sh` fetches the version `scripts/sparkle.sh` pins. To build with `swift build` or Xcode instead, run `scripts/sparkle.sh` once first.

## The published app

The release workflow publishes this app in the place of the one before it (decision 0180): `scripts/release/build-mac-app.sh` builds it with `--release`, checks it (`scripts/release/check-mac-app.sh`) and signs it. `Release/` holds what only the published app has: its entitlements, Sparkle's settings with the release key's public half, and the invitation link's schemes. It has the earlier app's identifier, so it finds the accounts already on a Mac; a build made here has its own, keeps its keys in the keychain only when signed, and never updates itself.

`update-test.sh` proves the updater: it builds the app twice as it is published, sandboxed, under an identifier and a release key of the test's own, opens the older, and checks that Sparkle installs the newer when it quits. Run it after changing `Sources/Updater`, `UpdatesModel`, `Release/` or the version of Sparkle. The release workflow runs it before it signs anything, so no release goes out with an updater that cannot update.

## What is here

- `Sources/CBridge`: the bridge's C functions, as Swift sees them.
- `Sources/Workspace/Core`: the core's client (`Core`), what it sends (`Models`), where it keeps its data (`Settings`), how its failures are worded (`Failures`), who a principal is (`Names`), opening and saving attached files (`Files`), and the one `Session` every window shares: the core and the org this Mac is in. `OrgLinks` says where a link to something in the org leads, and `OpensOrgLinks` takes every window's links there: a `coldline:` link in a message, mail, an issue or a document opens the thing in the window of the app that shows it.
- `Sources/Workspace/Join`: joining an org, shown in place of an app's window while this Mac is in none.
- `Sources/Workspace/Shared`: the look every app's window shares, and the product's name.
- `Sources/Workspace/Phone`: the iPhone's and iPad's screens (`apps/ios`): the shell, each app's, Home, Search and Settings, on the same models as the Mac's windows.
- `Sources/Workspace/Chat`: Chat. `ChatModel` is its window (the conversations, the one open, a thread beside it); `ChatWriting` sends with files, changes and deletes a message and starts a conversation; `ChatSearch` searches and goes to a message; `ChatRules` holds what does not depend on the look (whom an "@" could mean, who may change a message, how what is found is grouped).
- `Sources/Workspace/Mail`: Mail. `MailModel` is its window (mailboxes, the list, what is chosen); `MailThread` is a conversation that is open, in Mail's window or in one of its own; `ComposeModel` is mail being written, in `MailComposeWindow`, a window for each draft; `MailDrafts` is the Drafts list; `MailWriting` holds the rules for replies, recipients and sending; `MailSupport` is a ticket's fields, its notes and held mail; `MailSetup` and `MailSettingsPane` are what a person sets up for their mail, in the Settings window (`Settings/`); `MailHTML` shows mail from outside as its sender wrote it, with nothing running and nothing loading from the network.
- `Sources/WorkspaceApp`: the app's entry, and nothing else.
- `Sources/Workspace/Settings`: the Settings window (decision 0176), a tab for each part: Appearance (Light or Dark, the text size and the sidebar's colour, kept on this Mac); Notifications (`NotificationPreferences`: the person's level in the org, quiet hours and muting this Mac, kept by the core and read live, decision 0078); Mail; Devices (`DevicesModel`: theirs, this Mac first, signing one out, and a code for the next, decisions 0136, 0137); and Updates.
- `Sources/Workspace/Updates` and `Sources/Updater`: the app's updates (spec 9.5). `UpdatesModel` is the updater as Settings' Updates tab shows it; the core keeps the release channel. `Updater` is the one target built against Sparkle: `SparkleUpdater` is Sparkle's driver and delegate, which show nothing and tell the model.
- `Sources/Workspace/Issues`: Issues. `IssuesModel` is its window (the lists, the one chosen, the place in it); `IssueThread` is the issue that is open; `IssuePlaces` holds the rules that do not depend on the look (each place's filter, a list's groups and a board's columns, how history reads); `IssueWriteWindow` writes an issue in a window of its own.
- `Sources/Workspace/Notifications`: the org's notifications on this Mac (spec 8.6, decision 0048). The core decides what alerts and says so in its `notified` change; `NotificationsModel` words it (`AlertWords`, as the phone's push extension words what is pushed), posts it, keeps the count of unread notifications on the Dock's icon, and opens what a clicked alert is about, marked read. `SystemAlerts` is Apple's notification centre, made its delegate as the app launches so that a click that launched it is heard. `Away` tells the server when the person has stopped using the app, so that it pushes to their phone (decision 0144).
- `Sources/Workspace/Home`: Home. `HomeModel` watches the core's `home` query, which decides what needs the person and what each list holds; `HomeWords` says each item; `HomeWindow` opens an item in the window of the app that shows it.
- `Sources/Workspace/Docs`: Docs. `DocsModel` is its browser's window (the tree, the place shown, the item chosen, uploads, sharing); `DocsRules` holds what does not depend on the look (filter and order, who can be shared with, where something can be moved); `DocsBrowse` is a place as icons, a list or columns; `DocsDetail` is what is known of the chosen item; `DocsSheets` names, moves, shares and makes from a template. A document opens in a window of its own (`DocumentWindow`): `DocumentModel` is its session with the core, its comments and its versions; `DocumentPage` hosts the web editor's page in a web view, serves the page's files and the document's pictures, and passes messages each way; the toolbar, the formatting bar and `DocumentPanel` are the Mac's own (decision 0178). A text or Markdown file opens in a window like a document's (`TextFileWindow`, `TextFileModel`): the same page in its file mode, saved as the file's next version a moment after the typing stops (decisions 0115, 0179). `DocsItemWatch` follows an item for either window.
- `Sources/Workspace/Search`: Search across every app, a window of its own, and Go To (spec 8.6). `SearchModel` is the window: the words and filters, what the server found for them a page at a time, and the saved and recent searches, which the core keeps on the org and syncs. `GoTo` is the panel ⌘K opens over the window in front, which finds a place, a person or a saved search by name as it is typed, from what the Mac holds and then the server's titles, and the Go menu. `SearchRules` holds what does not depend on the look: the kinds and periods searched by, and how a result and an entry are named and placed. A result opens at the item in its app, through `OrgLinks`; a space narrows the search to it.
- `Tests/WorkspaceTests`: the tests, with the bridge linked in as the app has it.

## What is not here yet

- **Invitation links from outside the app, in a build made here.** Only the published app registers the `scribant://enrol` scheme. A link pasted into the join form is followed.
- **A second org.** The app holds one org.
- **In Mail:** Discuss in Chat (spec 8.3), which waits for Chat to start a direct conversation.
- **In Issues:** Discuss in Chat.
- **In Home:** the switch to every org, which waits for a second org.
- **In Chat:** a channel's details, with its own notification level; making a channel, pinning and saving a message, reminders and sending later, and Discuss in Chat from Mail and Issues.
- **Translation.** The words on screen are in English in the code, and are to move to a string catalogue.
