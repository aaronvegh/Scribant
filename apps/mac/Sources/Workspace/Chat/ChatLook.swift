import SwiftUI

/// What Chat shows the same way on the Mac, the iPhone and the iPad.

/// How a day is named over its messages: Today, Yesterday, or its date.
enum ChatWords {
    static func day(_ day: Date) -> String {
        let calendar = Calendar.current
        if calendar.isDateInToday(day) { return String(localized: "Today") }
        if calendar.isDateInYesterday(day) { return String(localized: "Yesterday") }
        let sameYear = calendar.isDate(day, equalTo: .now, toGranularity: .year)
        return day.formatted(sameYear ? .dateTime.weekday(.wide).month(.wide).day() : .dateTime.month(.wide).day().year())
    }
}

/// What a message is marked with, above it: pinned, saved, and when the user is reminded of it.
struct MessageMarks: View {
    let message: Message

    var body: some View {
        if message.pinned || message.saved || message.reminder != nil {
            HStack(spacing: 10) {
                if message.pinned { Label("Pinned", systemImage: "pin.fill") }
                if message.saved { Label("Saved", systemImage: "bookmark.fill") }
                if let reminder = message.reminder { Label(ChatRules.reminder(reminder), systemImage: "bell.fill") }
            }
            .font(.system(size: 11.5, weight: .medium))
            .foregroundStyle(Brand.tint)
            .labelStyle(TightLabel())
        }
    }
}

/// An icon close to its words, for the small marks on a message.
struct TightLabel: LabelStyle {
    func makeBody(configuration: Configuration) -> some View {
        HStack(spacing: 4) {
            configuration.icon.font(.system(size: 9.5))
            configuration.title
        }
    }
}

/// Every emoji the system draws as one, by its Unicode name.
enum EmojiCatalogue {
    struct Emoji: Identifiable, Equatable {
        let character: String
        let name: String

        var id: String { character }
    }

    /// The emoji that show as emoji on their own: faces and hands first, as a keyboard has
    /// them (Aaron, 2026-12-22), then the rest, each block in Unicode's order, which keeps like
    /// with like.
    static let all: [Emoji] = {
        var found: [Emoji] = []
        let blocks = [
            0x1F600...0x1F64F, 0x1F910...0x1F9FF, 0x1FA70...0x1FAFF, 0x1F300...0x1F5FF, 0x1F680...0x1F6FF,
            0x2300...0x27BF, 0x2B00...0x2BFF, 0x1F000...0x1F2FF, 0x1F650...0x1F67F, 0x1F700...0x1F90F, 0x1FA00...0x1FA6F,
        ]
        for range in blocks {
            for value in range {
                guard let scalar = Unicode.Scalar(value), scalar.properties.isEmojiPresentation,
                      !(0x1F1E6...0x1F1FF).contains(value), !(0x1F3FB...0x1F3FF).contains(value),
                      let name = scalar.properties.name else { continue }
                found.append(Emoji(character: String(Character(scalar)), name: name.capitalized))
            }
        }
        return found
    }()

    /// Those whose name holds every word typed.
    static func matching(_ search: String) -> [Emoji] {
        let words = search.lowercased().split(separator: " ")
        guard !words.isEmpty else { return all }
        return all.filter { emoji in
            let name = emoji.name.lowercased()
            return words.allSatisfy { name.contains($0) }
        }
    }

    /// The emoji used lately, the newest first, after one more is used: eighteen at most.
    static func used(_ emoji: String, recent: [String]) -> [String] {
        Array(([emoji] + recent.filter { $0 != emoji }).prefix(18))
    }
}

/// How a channel is shown: its symbol, and what kind it is and where.
enum ChannelViews {
    static func symbol(of entry: Entry) -> String {
        switch entry.kind {
        case "private": "lock"
        case "announcement": "megaphone"
        case "direct": "person.2"
        default: "number"
        }
    }

    static func kind(of entry: Entry) -> String {
        let space = entry.spaceName ?? ""
        switch entry.kind {
        case "private": return space.isEmpty ? String(localized: "Private channel") : String(localized: "Private channel in \(space)")
        case "announcement": return space.isEmpty ? String(localized: "Announcement channel") : String(localized: "Announcement channel in \(space)")
        case "direct": return String(localized: "Direct conversation")
        default: return space.isEmpty ? String(localized: "Open channel") : String(localized: "Open channel in \(space)")
        }
    }
}

/// What is said of a channel name already used in its space (POL-4).
enum ChannelWords {
    static func taken(_ typed: String, in space: String?) -> some View {
        Text(takenText(typed, in: space))
            .font(.system(size: 11.5))
            .foregroundStyle(.red)
            .fixedSize(horizontal: false, vertical: true)
    }

    static func takenText(_ typed: String, in space: String?) -> String {
        let name = ChatRules.channelName(typed)
        guard let space, !space.isEmpty else { return String(localized: "There’s already a channel called #\(name) here.") }
        return String(localized: "\(space) already has a channel called #\(name).")
    }
}

/// The person a card is shown of.
struct PersonRef: Identifiable, Equatable {
    let id: String
}

/// Whether a person is here, as their card says it: a dot and a few words.
struct PersonStanding: View {
    let standing: ChatRules.PersonCard.Standing
    let orgName: String

    var body: some View {
        HStack(spacing: 6) {
            if standing == .here || standing == .away {
                Circle()
                    .fill(standing == .here ? Brand.green : Color.secondary.opacity(0.5))
                    .frame(width: 8, height: 8)
                    .accessibilityHidden(true)
            }
            switch standing {
            case .me: Text("You")
            case .here: Text("Here now")
            case .away: Text("Away")
            case .left: Text("No longer in \(orgName)")
            }
        }
        .foregroundStyle(.secondary)
        .accessibilityElement(children: .combine)
    }
}
