import Foundation

/// What is being written, kept as a draft on every device a moment after the typing stops
/// (decision 0056), and sending it later: scheduled, changed, sent at once, or not sent after
/// all (spec 8.2).
extension ChatModel {
    /// The words being written where `target` says: a conversation, or the message a thread
    /// replies to.
    func text(for target: String) -> String {
        writing[target] ?? ""
    }

    func write(_ text: String, for target: String) {
        guard (writing[target] ?? "") != text else { return }
        writing[target] = text
        typed(in: target, on: !text.isEmpty)
        keepDraft(target)
    }

    /// Keeps what is written as the draft, once the person has stopped for a moment.
    func keepDraft(_ target: String, after delay: Duration = .seconds(1)) {
        draftSaves[target]?.cancel()
        draftSaves[target] = Task { [weak self] in
            try? await Task.sleep(for: delay)
            guard !Task.isCancelled else { return }
            await self?.saveDraft(target)
        }
    }

    private func saveDraft(_ target: String) async {
        draftSaves[target] = nil
        guard let core else { return }
        let text = text(for: target).trimmed
        let files = (attached[target] ?? []).map(\.id)
        do {
            if let at = scheduled[target] {
                // A scheduled message emptied is not sent empty: it waits to be changed,
                // sent, or cancelled.
                guard !text.isEmpty || !files.isEmpty else { return }
                let _: String = try await core.request("scheduleMessage", ["on": target, "text": text, "attachments": files, "sendAt": at.formatted(.iso8601)])
            } else if text.isEmpty, files.isEmpty {
                guard drafted.remove(target) != nil else { return }
                try await core.perform("clearDraft", ["on": target])
            } else {
                drafted.insert(target)
                try await core.perform("saveDraft", ["on": target, "text": text, "attachments": files])
            }
        } catch {
            trouble = error.said
        }
    }

    /// The draft kept on the user's devices for `target`, as the core has it now. The first
    /// time it is seen, it is put in the composer, unless something is written there already.
    /// A scheduled message the server has sent leaves the composer with its draft.
    func took(_ draft: Draft?, for target: String) {
        let wasScheduled = scheduled[target] != nil
        scheduled[target] = draft?.sendAt
        if draft != nil { drafted.insert(target) }
        if wasScheduled, draft == nil, draftSaves[target] == nil {
            writing[target] = nil
            attached[target] = nil
            drafted.remove(target)
            return
        }
        guard let draft, restored.insert(target).inserted, text(for: target).isEmpty, attached[target] == nil, let core else { return }
        if !draft.attachments.isEmpty { attached[target] = draft.attachments }
        Task {
            guard let text: String = try? await core.request("toMarkdown", ["body": draft.body.any]) else { return }
            if self.text(for: target).isEmpty { writing[target] = text.trimmingCharacters(in: .newlines) }
        }
    }

    /// What is written, with the link it was opened to discuss.
    private func words(for target: String) -> String {
        let text = text(for: target).trimmed
        return linked[target].map { ChatRules.withLink(text, $0) } ?? text
    }

    // MARK: Sending later

    /// Schedules what is written to be sent at `time`, by the server, whether or not this
    /// Mac is on then.
    func schedule(_ target: String, at time: Date) {
        guard let core else { return }
        let text = words(for: target)
        let files = (attached[target] ?? []).map(\.id)
        guard !text.isEmpty || !files.isEmpty else { return }
        draftSaves[target]?.cancel()
        draftSaves[target] = nil
        writing[target] = text
        linked[target] = nil
        scheduled[target] = time
        drafted.insert(target)
        typed(in: target, on: false)
        Task {
            do {
                let _: String = try await core.request("scheduleMessage", ["on": target, "text": text, "attachments": files, "sendAt": time.formatted(.iso8601)])
            } catch {
                trouble = error.said
            }
        }
    }

    /// Sends a scheduled message now.
    func sendNow(_ target: String) {
        scheduled[target] = nil
        send(text(for: target).trimmed, to: target)
    }

    /// Leaves a scheduled message unsent: what it says stays, as a draft.
    func cancelSchedule(_ target: String) {
        scheduled[target] = nil
        keepDraft(target, after: .zero)
    }

    /// A time chosen in the time sheet.
    func chose(_ time: Date, for choice: ChatRules.TimeChoice) {
        switch choice {
        case .sendLater(let target): schedule(target, at: time)
        case .remind(let message): remind(message, at: time)
        }
    }
}
