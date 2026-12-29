import Foundation

/// A channel's details as its pane shows them: what it says of itself, how the user is
/// notified of it, and who is in it.
struct ChannelDetails: Equatable {
    let channel: String
    /// The version a change is based on.
    var version = 0
    var description: String?
    var mentionAll = false
    /// Who joined it.
    var joined: [String] = []
    /// Who was given a place in it, as the server has it: nil until it has said, which it
    /// does only online.
    var grants: [Grant]?
    /// The level the user chose here, and the one it follows when they chose none.
    var level: String?
    var inherited = "mentions"
}

/// Making, joining, changing and leaving channels, and making spaces (spec 8.2; decisions
/// 0059, 0061, 0062).
extension ChatModel {
    private struct ChannelObject: Decodable {
        let version: Int
        let body: [String: JSONValue]?
    }

    private struct Held: Decodable {
        let kind: String
        let holder: String?
    }

    private struct Level: Decodable {
        let level: String?
        let inherited: String
    }

    // MARK: Details

    /// Shows the open conversation's details beside it, and follows them while they show.
    func showDetails() {
        guard let id = opened, let core else { return }
        closeThread()
        closePins()
        stopDetails()
        detailsOpen = true
        details = ChannelDetails(channel: id)
        let channel = entries[id]?.isDirect == false
        Task {
            do {
                // A direct conversation has only how the user is notified of it to show.
                let level = try await core.watch(["kind": "notificationLevel", "container": id], as: Level.self) { [weak self] in self?.took($0, for: id) }
                var watches = [level.id]
                if channel {
                    let object = try await core.watch(["kind": "object", "id": id], as: ChannelObject?.self) { [weak self] in self?.took($0, for: id) }
                    let held = try await core.watch(["kind": "annotations", "object": id], as: [Held].self) { [weak self] in self?.took($0, for: id) }
                    // A change sent is a reason to ask the server again who is in it.
                    let outbox = try await core.watch(["kind": "outbox"], as: [Present].self) { [weak self] _ in self?.readGrants(of: id) }
                    watches += [object.id, held.id, outbox.id]
                    took(object.first, for: id)
                    took(held.first, for: id)
                }
                guard details?.channel == id else {
                    watches.forEach(core.unwatch)
                    return
                }
                detailsWatches = watches
                took(level.first, for: id)
                if channel { readGrants(of: id) }
            } catch {
                trouble = error.said
            }
        }
    }

    func closeDetails() {
        detailsOpen = false
        stopDetails()
    }

    private func stopDetails() {
        detailsWatches.forEach { core?.unwatch($0) }
        detailsWatches = []
        details = nil
    }

    private func took(_ object: ChannelObject?, for id: String) {
        guard details?.channel == id, let object else { return }
        details?.version = object.version
        details?.description = object.body?["description"]?.text
        details?.mentionAll = object.body?["mention_all"] == .bool(true)
    }

    private func took(_ held: [Held], for id: String) {
        guard details?.channel == id else { return }
        var seen = Set<String>()
        details?.joined = held.filter { $0.kind == "coldline.chat.membership" }.compactMap(\.holder).filter { seen.insert($0).inserted }
    }

    private func took(_ level: Level, for id: String) {
        guard details?.channel == id else { return }
        details?.level = level.level
        details?.inherited = level.inherited
    }

    private func readGrants(of id: String) {
        guard let core else { return }
        Task {
            guard let grants: [Grant] = try? await core.request("grants", ["object": id]), details?.channel == id else { return }
            details?.grants = grants
        }
    }

    /// Whether an id is one of the org's groups, not a person.
    func isGroup(_ id: String) -> Bool {
        groups.contains { $0.id == id }
    }

    /// What a person or group is called.
    func principalName(_ id: String) -> String {
        groups.first { $0.id == id }?.name ?? name(of: id)
    }

    // MARK: Changing a channel

    func saveDetails(of entry: Entry, name: String, topic: String, description: String, mentionAll: Bool) {
        guard let details, details.channel == entry.id else { return }
        var change: [String: Any] = ["channel": entry.id, "base": details.version, "name": ChatRules.channelName(name), "topic": topic.trimmed, "description": description.trimmed]
        if entry.kind != "announcement" { change["mentionAll"] = mentionAll }
        run("changeChannel", change)
    }

    func setArchived(_ entry: Entry, _ on: Bool) {
        guard let details, details.channel == entry.id else { return }
        run("archiveChannel", ["channel": entry.id, "base": details.version, "on": on])
    }

    /// Adds someone to a private channel, or names a poster in an announcement one; or takes
    /// them off.
    func setPerson(_ principal: String, in entry: Entry, _ on: Bool) {
        run("channelPerson", ["channel": entry.id, "principal": principal, "on": on])
    }

    /// The level the user is notified at here; nil follows the level they set for the org.
    func setLevel(_ level: String?, for entry: Entry) {
        details?.level = level
        if entry.id == opened, let open = openLevel { openLevel = (level, open.inherited) }
        run("setNotificationLevel", ["container": entry.id, "level": level ?? NSNull()])
    }

    /// Follows how the user is notified of a conversation, for a menu that changes it; nil
    /// lets go of the one followed.
    func followLevel(of id: String?) {
        if let levelWatch { core?.unwatch(levelWatch) }
        levelWatch = nil
        openLevel = nil
        guard let id, let core else { return }
        Task {
            guard let watched = try? await core.watch(["kind": "notificationLevel", "container": id], as: Level.self, onChange: { [weak self] level in
                if self?.opened == id { self?.openLevel = (level.level, level.inherited) }
            }) else { return }
            guard opened == id, levelWatch == nil else {
                core.unwatch(watched.id)
                return
            }
            levelWatch = watched.id
            openLevel = (watched.first.level, watched.first.inherited)
        }
    }

    // MARK: Joining and leaving

    func join(_ entry: Entry) {
        run("join", ["channel": entry.id, "on": true])
    }

    /// Leaves a channel. A private one gives up the place in it, so it is asked first
    /// (decision 0062).
    func leave(_ entry: Entry, asked: Bool = false) {
        if entry.kind == "private", !asked {
            leaving = entry
            return
        }
        leaving = nil
        run("join", ["channel": entry.id, "on": false])
    }

    /// Whether a channel is the org's #home, which nobody leaves or archives (decision 0061).
    func isHome(_ entry: Entry) -> Bool {
        entry.id == home
    }

    // MARK: Making channels and spaces

    /// The spaces where the user may make a channel, by name.
    func creatableSpaces() async -> [DirectoryPlace] {
        struct Verbs: Decodable {
            let verbs: [String]
        }
        guard let core else { return [] }
        var found: [DirectoryPlace] = []
        for space in spaces {
            if let verbs: Verbs = try? await core.request("verbs", ["object": space.id]), verbs.verbs.contains("create_child") {
                found.append(space)
            }
        }
        return found.sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    }

    /// Whether another channel the user can see in `space` is already called `name`.
    func nameTaken(_ name: String, in space: String, except: String? = nil) -> Bool {
        ChatRules.nameTaken(name, in: space, among: channels, except: except)
    }

    /// Makes a channel, which is chosen once the list has it.
    func makeChannel(in space: String, name: String, kind: String, topic: String, description: String) {
        guard let core else { return }
        var asked: [String: Any] = ["space": space, "name": ChatRules.channelName(name), "kind": kind]
        if !topic.trimmed.isEmpty { asked["topic"] = topic.trimmed }
        if !description.trimmed.isEmpty { asked["description"] = description.trimmed }
        Task {
            do {
                let made: String = try await core.request("makeChannel", asked)
                if entries[made] != nil { selection = made } else { wanted = made }
            } catch {
                trouble = error.said
            }
        }
    }

    /// Makes a space: open to everyone in the org, or only to those added. Returns it.
    func makeSpace(name: String, description: String, open: Bool) async -> DirectoryPlace? {
        guard let core else { return nil }
        var asked: [String: Any] = ["name": name.trimmed, "open": open]
        if !description.trimmed.isEmpty { asked["description"] = description.trimmed }
        do {
            let made: String = try await core.request("makeSpace", asked)
            return DirectoryPlace(id: made, parent: nil, typeName: "coldline.space", name: name.trimmed)
        } catch {
            trouble = error.said
            return nil
        }
    }
}
