import SwiftUI

/// A block of a message's body, ready to draw.
indirect enum Block: Equatable {
    case paragraph(AttributedString)
    case heading(AttributedString)
    case code(String)
    case quote([Block])
    case list(items: [[Block]], ordered: Bool)

    /// The blocks of a body. With `people`, a mention of a person is a link to them
    /// (`PersonLink`), for a view that opens their card.
    static func blocks(of node: RichNode?, people: Bool = false) -> [Block] {
        guard let node else { return [] }
        return (node.content ?? []).compactMap { block($0, people: people) }
    }

    /// A body's words alone, its blocks on one line, for a list that shows the start of it.
    static func plain(of node: RichNode?) -> String {
        blocks(of: node).map(\.plain).filter { !$0.isEmpty }.joined(separator: " ")
    }

    private var plain: String {
        switch self {
        case .paragraph(let text), .heading(let text):
            String(text.characters).replacingOccurrences(of: "\n", with: " ")
        case .code(let text):
            text.replacingOccurrences(of: "\n", with: " ")
        case .quote(let blocks):
            blocks.map(\.plain).joined(separator: " ")
        case .list(let items, _):
            items.flatMap { $0.map(\.plain) }.joined(separator: " ")
        }
    }

    private static func block(_ node: RichNode, people: Bool) -> Block? {
        switch node.type {
        case "paragraph":
            let text = inline(node.content ?? [], people: people)
            return text.characters.isEmpty ? nil : .paragraph(text)
        case "heading":
            return .heading(inline(node.content ?? [], people: people))
        case "codeBlock":
            return .code((node.content ?? []).compactMap(\.text).joined())
        case "blockquote":
            return .quote((node.content ?? []).compactMap { block($0, people: people) })
        case "bulletList", "orderedList":
            let items = (node.content ?? []).map { ($0.content ?? []).compactMap { block($0, people: people) } }
            return .list(items: items, ordered: node.type == "orderedList")
        default:
            let text = inline(node.content ?? [], people: people)
            return text.characters.isEmpty ? nil : .paragraph(text)
        }
    }

    private static func inline(_ nodes: [RichNode], people: Bool) -> AttributedString {
        var whole = AttributedString()
        for node in nodes {
            switch node.type {
            case "text":
                var piece = AttributedString(node.text ?? "")
                var intent: InlinePresentationIntent = []
                for mark in node.marks ?? [] {
                    switch mark.type {
                    case "bold": intent.insert(.stronglyEmphasized)
                    case "italic": intent.insert(.emphasized)
                    case "code": intent.insert(.code)
                    case "strike": intent.insert(.strikethrough)
                    case "link":
                        if let href = mark.attrs?["href"]?.text, let url = URL(string: href) {
                            piece.link = url
                        }
                    default: break
                    }
                }
                if !intent.isEmpty { piece.inlinePresentationIntent = intent }
                whole.append(piece)
            case "hardBreak":
                whole.append(AttributedString("\n"))
            case "mention":
                var piece = AttributedString("@" + (node.attrs?["label"]?.text ?? ""))
                piece.foregroundColor = .accentColor
                piece.inlinePresentationIntent = .stronglyEmphasized
                if people, node.attrs?["kind"]?.text == "user", let id = node.attrs?["id"]?.text {
                    piece.link = PersonLink.to(id)
                }
                whole.append(piece)
            default:
                whole.append(inline(node.content ?? [], people: people))
            }
        }
        return whole
    }
}

/// A message's body.
struct RichTextView: View {
    let blocks: [Block]
    /// The space between blocks: close in a chat message, a line apart in mail.
    var spacing: CGFloat = 6

    var body: some View {
        VStack(alignment: .leading, spacing: spacing) {
            ForEach(Array(blocks.enumerated()), id: \.offset) { _, block in
                switch block {
                case .paragraph(let text):
                    Text(text)
                        .textSelection(.enabled)
                        .fixedSize(horizontal: false, vertical: true)
                case .heading(let text):
                    Text(text)
                        .font(.headline)
                        .textSelection(.enabled)
                case .code(let code):
                    Text(code)
                        .font(.system(.callout, design: .monospaced))
                        .textSelection(.enabled)
                        .padding(8)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(.quaternary.opacity(0.6), in: RoundedRectangle(cornerRadius: 6, style: .continuous))
                case .quote(let inner):
                    HStack(alignment: .top, spacing: 8) {
                        RoundedRectangle(cornerRadius: 1.5).fill(Brand.gold).frame(width: 3)
                        RichTextView(blocks: inner).foregroundStyle(.secondary)
                    }
                    .fixedSize(horizontal: false, vertical: true)
                case .list(let items, let ordered):
                    VStack(alignment: .leading, spacing: 3) {
                        ForEach(Array(items.enumerated()), id: \.offset) { index, item in
                            HStack(alignment: .firstTextBaseline, spacing: 6) {
                                Text(ordered ? "\(index + 1)." : "•")
                                    .monospacedDigit()
                                    .foregroundStyle(.secondary)
                                RichTextView(blocks: item)
                            }
                        }
                    }
                }
            }
        }
    }
}

/// A mention's link to its person: `person:` and their id. It leads to their card, where a
/// view shows one, and nowhere else.
enum PersonLink {
    private static let scheme = "person"

    static func to(_ id: String) -> URL? {
        URL(string: scheme + ":" + id)
    }

    /// The person a link is to, if it is one of these.
    static func person(of url: URL) -> String? {
        guard url.scheme == scheme else { return nil }
        let id = String(url.absoluteString.dropFirst(scheme.count + 1))
        return id.isEmpty ? nil : id
    }
}

extension RichNode {
    /// A body as the core gave it.
    init?(json: JSON) {
        guard let data = try? JSONEncoder().encode(json), let node = try? JSONDecoder().decode(RichNode.self, from: data) else { return nil }
        self = node
    }

    /// Its words alone, a space between its blocks.
    var plain: String {
        switch type {
        case "text": return text ?? ""
        case "hardBreak": return " "
        case "mention": return "@" + (attrs?["label"]?.text ?? "")
        default: break
        }
        let parts = (content ?? []).map(\.plain)
        let inline = (content ?? []).allSatisfy { ["text", "hardBreak", "mention"].contains($0.type) }
        return parts.filter { !$0.isEmpty }.joined(separator: inline ? "" : " ")
    }
}
