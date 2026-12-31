import UIKit
import XCTest

/// The app joins a real server, with the real core, as Sam does (spec 5.2, 5.3): the address
/// and code typed, the org's key compared by eye, this device named. Then it is opened again
/// and is still in the org, chats, reads and writes mail, works on an issue and files one, writes
/// a document and comments on it, finds the document on Home, searches, chooses what to be
/// notified of in Settings, and opens what a push is about. `apps/ios/join-test.sh` starts the
/// server, invites Sam, sends Sam mail, files Sam an issue, and pushes.
final class JoinAndReturn: XCTestCase {
    private func given(_ name: String) throws -> String {
        try XCTUnwrap(ProcessInfo.processInfo.environment["SCRIBANT_\(name)"], "join-test.sh gives SCRIBANT_\(name)")
    }

    /// A picture of the screen, kept in SCRIBANT_PICTURES when join-test.sh is given IOS_PICTURES.
    private func picture(_ name: String) {
        guard let folder = ProcessInfo.processInfo.environment["SCRIBANT_PICTURES"], !folder.isEmpty else { return }
        let url = URL(filePath: folder).appending(path: "\(name).png")
        try? XCUIScreen.main.screenshot().pngRepresentation.write(to: url)
    }

    func testJoinsAndComesBack() throws {
        let address = try given("ADDRESS")
        let code = try given("CODE")
        let org = try given("ORG")

        let app = XCUIApplication()
        app.launch()

        let addressField = app.textFields["address"]
        XCTAssert(addressField.waitForExistence(timeout: 60), "the app shows joining, on a device in no org")
        picture("1-details")
        addressField.tap()
        addressField.typeText(address)
        let codeField = app.textFields["code"]
        codeField.tap()
        codeField.typeText(code)
        app.buttons["Continue"].tap()

        // Typed, the code brings no key: the person compares the fingerprint.
        XCTAssert(app.staticTexts["Join \(org)"].waitForExistence(timeout: 60), "the org is found at the address")
        let join = app.buttons["Join"]
        XCTAssertFalse(join.isEnabled, "nothing is joined before the key is compared")
        app.switches["matches"].switches.firstMatch.tap()
        XCTAssert(join.isEnabled)
        picture("2-org")
        join.tap()

        // In the org: Home, the app it opens on, under the org's name. Once the org has caught
        // up, the app asks to send notifications, as it registers for push (spec 5.10, decision
        // 0144), in the system's alert, which is allowed.
        let organisation = app.buttons["Organisation, \(org)"]
        XCTAssert(organisation.waitForExistence(timeout: 90), "the device joined, and shows the org's apps")
        // A simulator that held the app before can remember the answer through its removal, and
        // then iOS does not ask again: join-test.sh finds the token on the server either way.
        let allow = springboard.buttons["Allow"]
        if allow.waitForExistence(timeout: 30) { allow.tap() }
        XCTAssert(app.staticTexts["Home"].exists)
        picture("3-joined")

        // Opened again, it is still in the org: its key and its store are where it left them.
        app.terminate()
        app.launch()
        XCTAssert(organisation.waitForExistence(timeout: 60), "the org is still on the device")
        XCTAssertFalse(app.textFields["address"].exists)

        try chats(in: app)
        mails(in: app)
        issues(in: app)
        docs(in: app)
        folders(in: app)
        home(in: app)
        search(in: app)
        settings(in: app)
        admin(in: app)
        pushed(to: app)
    }

    private var springboard: XCUIApplication {
        XCUIApplication(bundleIdentifier: "com.apple.springboard")
    }

    /// A push (spec 5.10, decision 0144): with the app in the background, join-test.sh has the
    /// Owner write to Sam, and pushes the alert the Notification Service Extension shows for it.
    /// A tap on it opens the conversation.
    private func pushed(to app: XCUIApplication) {
        XCUIDevice.shared.press(.home)
        print("SCRIBANT-TEST: push me")
        let alert = springboard.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS %@", "Pushed: A word in private")).firstMatch
        XCTAssert(alert.waitForExistence(timeout: 120), "the pushed alert shows")
        picture("7-pushed")
        alert.tap()
        XCTAssert(app.wait(for: .runningForeground, timeout: 30), "a tap on the alert opens the app")
        XCTAssert(app.staticTexts["A word in private"].waitForExistence(timeout: 30), "the app opens the conversation the notification is about")
        picture("8-opened")
    }

    /// In the org's #home (spec 4.1): a message sent, a reaction to it, and a reply in its
    /// thread, each seen in the conversation as it is on the server. Then a person's card.
    private func chats(in app: XCUIApplication) throws {
        let layout = layout(of: app)
        let chat = appButton("Chat", in: app, layout)
        XCTAssert(chat.waitForExistence(timeout: 10), "the apps include Chat")
        chat.tap()
        let home = app.buttons["conversation home"]
        XCTAssert(home.waitForExistence(timeout: 60), "Chat lists the org's #home")
        picture("4-conversations")
        // Beside its list, Chat opens the first channel by itself; a stack shows its list.
        if layout == .stack || !field(app, "composer").waitForExistence(timeout: 10) {
            home.tap()
        }

        let composer = field(app, "composer")
        XCTAssert(composer.waitForExistence(timeout: 30), "#home opens, with the composer")
        composer.tap()
        let words = "Hello from the iPhone and iPad test"
        composer.typeText(words)
        app.buttons["composer send"].tap()
        let sent = app.staticTexts[words]
        XCTAssert(sent.waitForExistence(timeout: 30), "the message sent shows in the conversation")

        // A reaction, from the message's menu.
        sent.press(forDuration: 1.2)
        let thumbs = app.buttons["👍"]
        XCTAssert(thumbs.waitForExistence(timeout: 10), "the message's menu offers reactions")
        thumbs.tap()
        let reaction = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "👍")).firstMatch
        XCTAssert(reaction.waitForExistence(timeout: 30), "the reaction shows under the message")
        picture("5-conversation")

        // A reply in its thread: pushed on the iPhone, beside the conversation on the iPad.
        sent.press(forDuration: 1.2)
        let replyInThread = app.buttons["Reply in Thread"]
        XCTAssert(replyInThread.waitForExistence(timeout: 10))
        replyInThread.tap()
        let reply = field(app, "reply")
        XCTAssert(reply.waitForExistence(timeout: 30), "the thread opens, with its composer")
        reply.tap()
        let answer = "And a reply in its thread"
        reply.typeText(answer)
        app.buttons["reply send"].tap()
        XCTAssert(app.staticTexts[answer].waitForExistence(timeout: 30), "the reply shows in the thread")
        XCTAssert(app.staticTexts["1 reply"].exists, "the thread counts its reply")
        picture("6-thread")

        // With its columns, the thread is beside the conversation; otherwise it is pushed.
        if layout == .columns {
            app.buttons["Close Thread"].tap()
        } else {
            back(in: app)
        }
        let replies = app.buttons.matching(NSPredicate(format: "label CONTAINS %@", "1 reply")).firstMatch
        XCTAssert(replies.waitForExistence(timeout: 30), "the conversation shows the message has a reply")

        // A person's card (Aaron, 2026-12-22): Ada is mentioned from the names offered for an
        // "@", her card opens from the mention, and its Message opens the conversation with her.
        composer.tap()
        composer.typeText("Thanks @Ad")
        let offered = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Ada")).firstMatch
        XCTAssert(offered.waitForExistence(timeout: 10), "an @ being typed offers Ada")
        offered.tap()
        app.buttons["composer send"].tap()
        let mention = app.links.matching(NSPredicate(format: "label BEGINSWITH %@", "@Ada")).firstMatch
        XCTAssert(mention.waitForExistence(timeout: 30), "the message shows its mention, a link to Ada")
        mention.tap()
        let message = app.buttons["Message"].firstMatch
        XCTAssert(message.waitForExistence(timeout: 10), "Ada's card opens, with the ways to reach her")
        picture("6-person")
        message.tap()
        let direct = app.descendants(matching: .any).matching(identifier: "composer").matching(NSPredicate(format: "label CONTAINS %@", "Ada")).firstMatch
        XCTAssert(direct.waitForExistence(timeout: 30), "the conversation with Ada opens")
    }

    /// Mail (spec 8.3): join-test.sh has Ada send Sam mail, which is read in the Inbox and
    /// answered from the reply under it; then new mail is written to Ada in the writing sheet,
    /// her name chosen from those offered. join-test.sh finds both in Ada's Inbox.
    private func mails(in app: XCUIApplication) {
        print("SCRIBANT-TEST: mail me")
        // In a stack a conversation hides the tab bar: back to Chat's list first.
        let layout = layout(of: app)
        if layout == .stack { back(in: app) }
        let mail = appButton("Mail", in: app, layout)
        XCTAssert(mail.waitForExistence(timeout: 10), "the apps include Mail")
        mail.tap()

        let row = labelled(app, "Quarterly numbers")
        XCTAssert(row.waitForExistence(timeout: 120), "Ada's mail arrives in Sam's Inbox")
        picture("mail-1-inbox")
        row.tap()
        XCTAssert(labelled(app, "The numbers for the quarter are in.").waitForExistence(timeout: 30), "the conversation opens, with what Ada wrote")

        let reply = field(app, "mail-reply")
        XCTAssert(reply.waitForExistence(timeout: 30), "the conversation has a reply under it")
        reply.tap()
        let answer = "Thanks, Ada. Read on the iPhone."
        reply.typeText(answer)
        app.buttons["Send"].firstMatch.tap()
        XCTAssert(labelled(app, answer).waitForExistence(timeout: 30), "the reply shows in the conversation")
        picture("mail-2-conversation")

        // New mail, to Ada, chosen from the names offered as hers is typed.
        if layout != .columns { back(in: app) }
        app.buttons["New Message"].firstMatch.tap()
        let to = app.textFields["To"]
        XCTAssert(to.waitForExistence(timeout: 30), "the writing sheet opens")
        to.tap()
        to.typeText("Ada")
        let ada = app.buttons["Ada"].firstMatch
        XCTAssert(ada.waitForExistence(timeout: 10), "Ada is offered as her name is typed")
        ada.tap()
        let subject = app.textFields["Subject"]
        subject.tap()
        subject.typeText("From the iPhone test")
        let words = field(app, "mail-words")
        words.tap()
        words.typeText("Written in Mail on the iPhone and iPad.")
        picture("mail-3-writing")
        let send = app.buttons["mail-send"]
        XCTAssert(send.isEnabled, "addressed and written, the mail can be sent")
        send.tap()
        XCTAssert(send.waitForNonExistence(timeout: 30), "sent, the writing sheet closes")
    }

    /// Issues (spec 8.11): join-test.sh has the Owner make a list in the org's space and file an
    /// issue for Sam. Sam comments on it, marks it fixed, and files one of their own.
    private func issues(in app: XCUIApplication) {
        print("SCRIBANT-TEST: issue me")
        let layout = layout(of: app)
        let issues = appButton("Issues", in: app, layout)
        XCTAssert(issues.waitForExistence(timeout: 10), "the apps include Issues")
        issues.tap()

        let row = labelled(app, "Invoices round wrongly")
        XCTAssert(row.waitForExistence(timeout: 120), "the issue filed for Sam shows in the list")
        picture("issues-1-list")
        row.tap()
        XCTAssert(labelled(app, "The total is a cent off.").waitForExistence(timeout: 30), "the issue opens, with what it says")

        let comment = field(app, "issue-comment")
        XCTAssert(comment.waitForExistence(timeout: 30), "the issue has a comment under it")
        comment.tap()
        comment.typeText("Fixed it on the iPhone.")
        app.buttons["issue-comment-send"].tap()
        let said = app.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS %@ AND identifier != %@", "Fixed it on the iPhone.", "issue-comment")).firstMatch
        XCTAssert(said.waitForExistence(timeout: 30), "the comment shows on the issue")

        // Sam has it, so Sam may mark it fixed; then it can be reopened.
        let fixed = app.buttons["Mark Fixed"].firstMatch
        XCTAssert(fixed.waitForExistence(timeout: 30), "the issue's bar has Mark Fixed")
        let enabled = expectation(for: NSPredicate(format: "isEnabled == true"), evaluatedWith: fixed)
        wait(for: [enabled], timeout: 30)
        fixed.tap()
        XCTAssert(app.buttons["Reopen"].firstMatch.waitForExistence(timeout: 30), "marked fixed, it can be reopened")
        picture("issues-2-issue")

        // A new issue, filed in the list.
        if layout != .columns { back(in: app) }
        app.buttons["New Issue"].firstMatch.tap()
        let title = field(app, "issue-title")
        XCTAssert(title.waitForExistence(timeout: 30), "the New Issue sheet opens")
        title.tap()
        title.typeText("Filed from the iPhone")
        let words = field(app, "issue-words")
        words.tap()
        words.typeText("The board's columns are too narrow.")
        picture("issues-3-new")
        let file = app.buttons["issue-file"]
        XCTAssert(file.isEnabled, "titled, the issue can be filed")
        file.tap()
        XCTAssert(file.waitForNonExistence(timeout: 30), "filed, the sheet closes")
        XCTAssert(labelled(app, "Filed from the iPhone").waitForExistence(timeout: 30), "the issue filed opens")
    }

    /// Docs (spec 8.4): a new document in the org's space, written in, and a comment on its
    /// words. join-test.sh finds the comment, with the words it is about, on the server.
    private func docs(in app: XCUIApplication) {
        let layout = layout(of: app)
        // In a stack the issue hides the tab bar: back to the list first.
        if layout == .stack { back(in: app) }
        let docs = appButton("Docs", in: app, layout)
        XCTAssert(docs.waitForExistence(timeout: 10), "the apps include Docs")
        docs.tap()

        // Docs opens at the org's space, where Sam may make things.
        let new = app.buttons["New"].firstMatch
        XCTAssert(new.waitForExistence(timeout: 60), "the space has a New menu")
        let enabled = expectation(for: NSPredicate(format: "isEnabled == true"), evaluatedWith: new)
        wait(for: [enabled], timeout: 60)
        picture("docs-1-folder")
        new.tap()
        app.buttons["New Document"].firstMatch.tap()

        // The document's page, the web editor, takes what is typed.
        let page = app.webViews.textViews.firstMatch
        XCTAssert(page.waitForExistence(timeout: 60), "the new document opens to be written in")
        page.tap()
        page.typeText("Quarterly forecast written here.")
        let written = app.webViews.staticTexts.matching(NSPredicate(format: "label CONTAINS %@", "forecast")).firstMatch
        XCTAssert(written.waitForExistence(timeout: 30), "the words typed show on the page")
        picture("docs-2-document")

        // A word chosen, a comment on it.
        written.doubleTap()
        let begin = app.buttons["doc-comment-begin"].firstMatch
        XCTAssert(begin.waitForExistence(timeout: 30), "the formatting bar has Comment")
        let chosen = expectation(for: NSPredicate(format: "isEnabled == true"), evaluatedWith: begin)
        wait(for: [chosen], timeout: 30)
        begin.tap()
        let comment = field(app, "doc-comment")
        XCTAssert(comment.waitForExistence(timeout: 30), "the comment is written beside the words")
        comment.tap()
        comment.typeText("Checked on the iPhone.")
        app.buttons["doc-comment-post"].tap()
        let said = app.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS %@ AND identifier != %@", "Checked on the iPhone.", "doc-comment")).firstMatch
        XCTAssert(said.waitForExistence(timeout: 30), "the comment shows with the document's comments")
        picture("docs-3-comment")
        print("SCRIBANT-TEST: docs done")

        // Back to the page, and to the folder, where the document is listed. With its columns
        // the document has the window, and the sidebar's button shows the columns again.
        if layout == .columns {
            let sidebar = app.buttons.matching(NSPredicate(format: "identifier == %@ OR label == %@", "ToggleSidebar", "Show Sidebar")).firstMatch
            XCTAssert(sidebar.waitForExistence(timeout: 10), "an open document can show the sidebar again")
            sidebar.tap()
            picture("docs-4-sidebar")
            XCTAssert(app.buttons["Home"].firstMatch.waitForExistence(timeout: 10), "the sidebar shows, with the apps")
        } else {
            back(in: app)
            back(in: app)
        }
    }

    /// Docs' folders (spec 8.4): three made in the org's space, and the last dragged onto the
    /// first to move into it. Opened, that folder is pushed over the space with the one moved
    /// in it, and going back shows the space again. join-test.sh finds the one in the other
    /// on the server.
    private func folders(in app: XCUIApplication) {
        // A row's label is its name, then what is known of it: the folders' names begin alike.
        func row(_ name: String) -> XCUIElement {
            app.descendants(matching: .any).matching(NSPredicate(format: "label BEGINSWITH %@", name + ",")).firstMatch
        }
        for name in ["Untitled folder", "Untitled folder 2", "Untitled folder 3"] {
            app.buttons["New"].firstMatch.tap()
            app.buttons["New Folder"].firstMatch.tap()
            // The sheet offers a name no folder there has.
            let create = app.buttons["Create"].firstMatch
            XCTAssert(create.waitForExistence(timeout: 10), "a new folder is named in a sheet")
            create.tap()
            XCTAssert(row(name).waitForExistence(timeout: 30), "the folder made is in the space")
        }
        let outer = row("Untitled folder")
        let inner = row("Untitled folder 3")
        picture("docs-5-folders")

        // Held and dragged onto the other, it moves into it. Not the row beside it: held, a
        // row shows its menu, and it is lifted from the menu only once it is dragged further
        // than a row. Slowly, and held there a moment, as a hand does: flung and let go at
        // once, it is not taken.
        inner.press(forDuration: 1, thenDragTo: outer, withVelocity: .slow, thenHoldForDuration: 1)
        XCTAssert(inner.waitForNonExistence(timeout: 30), "a folder dragged onto another leaves the space for it")
        picture("docs-6-moved")

        // The folder opens over the space, and the way back shows the space again.
        outer.tap()
        XCTAssert(inner.waitForExistence(timeout: 30), "the folder holds the one dragged onto it")
        picture("docs-7-pushed")
        back(in: app)
        XCTAssert(row("Untitled folder 2").waitForExistence(timeout: 30), "going back from a folder shows the space")
        XCTAssertFalse(inner.exists, "the folder moved is not in the space")
        print("SCRIBANT-TEST: folders done")
    }

    /// Home (spec 8.6): the greeting, by Sam's name, and the document Sam made among the recent
    /// ones, which opens in Docs' tab (decision 0152).
    private func home(in app: XCUIApplication) {
        let layout = layout(of: app)
        let home = appButton("Home", in: app, layout)
        XCTAssert(home.waitForExistence(timeout: 10), "the apps include Home")
        home.tap()
        let greeting = app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH %@ AND label CONTAINS %@", "Good ", "Sam")).firstMatch
        XCTAssert(greeting.waitForExistence(timeout: 30), "Home greets Sam by name")
        let recent = app.staticTexts["Recent documents"].firstMatch
        XCTAssert(recent.waitForExistence(timeout: 60), "Home lists the document Sam made among the recent ones")
        picture("home-1-home")
        let row = app.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS %@ AND label CONTAINS %@", "Untitled", "Acme")).firstMatch
        XCTAssert(row.waitForExistence(timeout: 10), "the document's row says where it is")
        row.tap()
        XCTAssert(app.webViews.textViews.firstMatch.waitForExistence(timeout: 60), "the document opens in Docs")
        picture("home-2-opened")
        if layout != .columns { back(in: app) }
    }

    /// Search (spec 8.6): the issue filed for Sam found, opened over the results in Issues'
    /// screens, and the results there again on going back (decisions 0152, 0153). Under the tab
    /// bar the field is Home's; with a sidebar Search is an app of its own.
    private func search(in app: XCUIApplication) {
        let layout = layout(of: app)
        if layout != .stack {
            app.buttons["Search"].firstMatch.tap()
            let field = app.textFields["Search everything"].firstMatch
            XCTAssert(field.waitForExistence(timeout: 10), "Search has its field in the sidebar")
            field.tap()
            field.typeText("Invoices\n")
        } else {
            appButton("Home", in: app, layout).tap()
            let field = app.searchFields.firstMatch
            XCTAssert(field.waitForExistence(timeout: 10), "Home has the field that searches everything")
            field.tap()
            XCTAssert(app.staticTexts["Saved Searches"].waitForExistence(timeout: 10), "the search's first screen offers saved searches")
            field.typeText("Invoices\n")
        }
        let found = app.buttons.matching(NSPredicate(format: "label CONTAINS %@", "Invoices round wrongly")).firstMatch
        XCTAssert(found.waitForExistence(timeout: 60), "the search finds the issue filed for Sam")
        picture("search-1-results")
        found.tap()
        XCTAssert(labelled(app, "The total is a cent off.").waitForExistence(timeout: 30), "the issue opens over the results")
        XCTAssert(app.buttons["Reopen"].firstMatch.exists, "it is Issues' own page, with its bar")
        picture("search-2-result")
        back(in: app)
        XCTAssert(found.waitForExistence(timeout: 10), "going back returns to the results")
        if layout == .stack {
            // The issue was shown in Home's tab: Issues' tab was not brought forward.
            XCTAssert(appButton("Home", in: app, layout).isSelected, "Home's tab is still the one shown")
            back(in: app)
            // The field's own button leaves it: Cancel, or on iOS 26 a cross named Close.
            let leave = app.buttons.matching(NSPredicate(format: "label IN %@", ["Cancel", "Close"])).firstMatch
            if leave.waitForExistence(timeout: 5) { leave.tap() }
        }
    }

    /// Settings (spec 8.6, decision 0078): Notifications, and Everything chosen; join-test.sh
    /// finds Sam's level on the server.
    private func settings(in app: XCUIApplication) {
        appButton("Home", in: app, layout(of: app)).tap()
        let open = app.buttons["Settings"].firstMatch
        XCTAssert(open.waitForExistence(timeout: 10), "Home's bar has the person's mark, which opens Settings")
        open.tap()
        let notifications = app.buttons["Notifications"].firstMatch
        XCTAssert(notifications.waitForExistence(timeout: 10), "Settings lists Notifications")
        picture("settings-1-settings")
        notifications.tap()
        let everything = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Everything")).firstMatch
        XCTAssert(everything.waitForExistence(timeout: 30), "Notifications offers what to be notified of")
        everything.tap()
        XCTAssert(everything.isSelected || everything.waitForSelection(), "Everything is chosen")
        picture("settings-2-notifications")
        print("SCRIBANT-TEST: settings done")
        back(in: app)
        app.buttons["Done"].firstMatch.tap()
    }

    /// Admin (spec 10.1): someone with no org role has no way in. Made an Admin, which
    /// join-test.sh does when asked, Sam finds Admin: the shield in Home's bar where the apps
    /// are tabs, and the sixth app in the switcher beside a sidebar. Sam opens Policies and has
    /// new devices wait for approval, then chooses in People which of Sam's two addresses mail
    /// goes out from; join-test.sh finds both on the server.
    private func admin(in app: XCUIApplication) {
        let layout = layout(of: app)
        appButton("Home", in: app, layout).tap()
        let open = app.buttons["Admin"].firstMatch
        XCTAssertFalse(open.exists, "someone with no org role has no way into Admin")
        print("SCRIBANT-TEST: admin me")
        XCTAssert(open.waitForExistence(timeout: 120), "made an Admin, Sam has a way into Admin")
        open.tap()
        let policies = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Policies")).firstMatch
        XCTAssert(policies.waitForExistence(timeout: 60), "Admin lists its areas")
        picture("admin-1-areas")
        policies.tap()
        let approve = app.switches.matching(NSPredicate(format: "label BEGINSWITH %@", "Approve new devices")).firstMatch
        XCTAssert(approve.waitForExistence(timeout: 60), "Policies has the policy for new devices")
        // A switch in a list is tapped on its own control, not its row.
        let control = approve.switches.firstMatch
        (control.exists ? control : approve).tap()
        let turnedOn = NSPredicate(format: "value == %@", "1")
        XCTAssertEqual(XCTWaiter().wait(for: [XCTNSPredicateExpectation(predicate: turnedOn, object: approve)], timeout: 30), .completed, "the policy is on")
        picture("admin-2-policies")
        if layout == .stack { back(in: app) }
        let people = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "People")).firstMatch
        XCTAssert(people.waitForExistence(timeout: 10), "Admin lists People")
        people.tap()
        let sam = app.buttons.matching(NSPredicate(format: "label CONTAINS %@", "Sam Ortiz")).firstMatch
        XCTAssert(sam.waitForExistence(timeout: 30), "People lists Sam")
        sam.tap()
        let sending = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Send from")).firstMatch
        XCTAssert(sending.waitForExistence(timeout: 30), "with two addresses, Sam has a choice")
        for _ in 0..<4 where !sending.isHittable { app.swipeUp() }
        picture("admin-3-addresses")
        sending.tap()
        let second = app.buttons["sam@new.example"].firstMatch
        XCTAssert(second.waitForExistence(timeout: 10), "the menu offers the other address")
        second.tap()
        let chosen = NSPredicate(format: "label CONTAINS %@ OR value CONTAINS %@", "sam@new.example", "sam@new.example")
        XCTAssertEqual(XCTWaiter().wait(for: [XCTNSPredicateExpectation(predicate: chosen, object: sending)], timeout: 30), .completed, "the other address is chosen")
        picture("admin-4-chosen")
        print("SCRIBANT-TEST: admin done")
        // Back among the apps: over the tabs Admin is closed; beside a sidebar Home is chosen.
        if layout == .stack {
            back(in: app)
            back(in: app)
            let close = app.buttons["Close"].firstMatch
            XCTAssert(close.waitForExistence(timeout: 10), "Admin over the tabs has a way out")
            close.tap()
        } else {
            appButton("Home", in: app, layout).tap()
        }
    }

    /// Anything whose label holds the words.
    /// How the window lays the app out, as the app decides it by the room it has (PhoneLayout).
    private enum Layout {
        case stack, wide, columns
    }

    private func layout(of app: XCUIApplication) -> Layout {
        // The apps' switcher is at a sidebar's foot; under the tab bar there is none.
        guard app.otherElements["Apps"].firstMatch.exists else { return .stack }
        if UIDevice.current.userInterfaceIdiom == .phone || app.windows.firstMatch.frame.width < 1000 { return .wide }
        return .columns
    }

    /// One of the apps: in the switcher, or in the tab bar. On the iPhone Duo's outer display
    /// the tab bar stands down the side, and is no tab bar to a test: the button is found by
    /// its name.
    private func appButton(_ name: String, in app: XCUIApplication, _ layout: Layout) -> XCUIElement {
        let tab = app.tabBars.buttons[name]
        return layout == .stack && tab.exists ? tab : app.buttons[name].firstMatch
    }

    /// Goes back from what is pushed, by its bar's own button: beside a sidebar the first bar is
    /// the sidebar's.
    private func back(in app: XCUIApplication) {
        let back = app.buttons.matching(identifier: "BackButton").firstMatch
        XCTAssert(back.waitForExistence(timeout: 10), "what is pushed has a way back")
        back.tap()
    }

    private func labelled(_ app: XCUIApplication, _ words: String) -> XCUIElement {
        app.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS %@", words)).firstMatch
    }

    /// A text field by its identifier: one line or several.
    private func field(_ app: XCUIApplication, _ identifier: String) -> XCUIElement {
        app.descendants(matching: .any).matching(identifier: identifier).matching(NSPredicate(format: "elementType == %d OR elementType == %d", XCUIElement.ElementType.textField.rawValue, XCUIElement.ElementType.textView.rawValue)).firstMatch
    }
}

private extension XCUIElement {
    /// Waits for the element to be chosen, as a picker's row is once tapped.
    func waitForSelection(timeout: TimeInterval = 10) -> Bool {
        let chosen = XCTNSPredicateExpectation(predicate: NSPredicate(format: "isSelected == true"), object: self)
        return XCTWaiter.wait(for: [chosen], timeout: timeout) == .completed
    }
}
