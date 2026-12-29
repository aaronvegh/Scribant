import Foundation

/// Searching Chat, and going to a message that was found.
extension ChatModel {
    /// Whether what a search found is shown in place of the conversation.
    var isSearching: Bool { !search.trimmed.isEmpty }

    /// The conversation a search of "this conversation" looks in.
    private var searched: String? { scope == .conversation ? opened : nil }

    /// Asks again a moment after the words or the scope change, so that typing a word is
    /// one question.
    func searchChanged() {
        searching?.cancel()
        searchFailure = nil
        guard isSearching, let core else {
            found = nil
            return
        }
        let text = search
        let within = searched
        searching = Task { [weak self] in
            try? await Task.sleep(for: .milliseconds(300))
            guard !Task.isCancelled else { return }
            do {
                let began = ContinuousClock.now
                let page: ChatRules.Page = try await core.request("search", ["query": ChatRules.query(text, within: within)])
                guard !Task.isCancelled, let self, self.search == text else { return }
                Measure.record("search", since: began)
                self.found = page
            } catch {
                guard !Task.isCancelled, let self, self.search == text else { return }
                self.found = ChatRules.Page()
                self.searchFailure = error.said
            }
        }
    }

    /// Reads the next page of what was found.
    func moreFound() {
        guard let page = found, let next = page.next, let core else { return }
        let text = search
        let within = searched
        Task {
            guard let more: ChatRules.Page = try? await core.request("search", ["query": ChatRules.query(text, within: within), "after": next]), search == text else { return }
            found = ChatRules.Page(hits: page.hits + more.hits, next: more.next)
        }
    }

    /// Goes to a message that was found: its conversation, shown back to it, and for a reply
    /// the thread it is in.
    func go(to hit: ChatRules.Hit) {
        guard let core else { return }
        Task {
            var conversation = ChatRules.conversation(of: hit) { entries[$0] != nil }
            if conversation == nil, case .leads(.message(_, let found, _)) = await OrgOpener.seek(hit.id, core: core) { conversation = found }
            guard let conversation else {
                searchFailure = ThisDevice.says(mac: String(localized: "That message is not on this Mac, or you can no longer see it."), pad: String(localized: "That message is not on this iPad, or you can no longer see it."), phone: String(localized: "That message is not on this iPhone, or you can no longer see it."))
                return
            }
            // A reply's parent is the message it replies to, not the conversation.
            let root = hit.parent.flatMap { $0 == conversation ? nil : $0 }
            search = ""
            land(on: hit.id, in: conversation, thread: root)
        }
    }

    /// Shows a message where it was said: its conversation is opened back to it, it is
    /// brought into view and marked for a moment; a reply's thread is opened beside it.
    func land(on message: String, in conversation: String, thread root: String? = nil) {
        let shownIn = root ?? message
        closeSaved()
        through = (conversation, shownIn)
        if selection == conversation {
            // The window does not open what is already chosen.
            watch(conversation, began: nil)
        } else {
            selection = conversation
        }
        landed = shownIn
        if let root { openThread(root: root) }
        Task {
            try? await Task.sleep(for: .seconds(3))
            if landed == shownIn { landed = nil }
        }
    }
}
