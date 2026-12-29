import SwiftUI

/// How the words of mail being written look: plain text in the window's font, with the lines
/// it quotes, those beginning with ">", lighter, as the mail they come from. Nothing else
/// can be styled, so what shows is what is sent.
nonisolated struct MailWritingFormat: AttributedTextFormattingDefinition {
    struct Scope: AttributeScope {
        let foregroundColor: AttributeScopes.SwiftUIAttributes.ForegroundColorAttribute
        let quoted: QuotedLine
    }

    var body: some AttributedTextFormattingDefinition<Scope> {
        QuotedIsLighter()
    }

    /// A line that quotes other mail.
    enum QuotedLine: AttributedStringKey {
        typealias Value = Bool
        static let name = "MailWriting.quoted"
    }

    /// Only quoted lines have a colour of their own.
    struct QuotedIsLighter: AttributedTextValueConstraint {
        typealias Scope = MailWritingFormat.Scope
        typealias AttributeKey = AttributeScopes.SwiftUIAttributes.ForegroundColorAttribute

        func constrain(_ container: inout Attributes) {
            container.foregroundColor = container[QuotedLine.self] == true ? .secondary : nil
        }
    }

    /// The words, with each line that quotes marked.
    static func marked(_ text: String) -> AttributedString {
        var words = AttributedString(text)
        mark(&words)
        return words
    }

    /// Marks the lines that quote, and unmarks the others; changes nothing if they are as
    /// they should be. True if it changed them.
    @discardableResult
    static func mark(_ words: inout AttributedString) -> Bool {
        var changed = false
        for (range, quoted) in lines(of: words) {
            let wanted: Bool? = quoted ? true : nil
            if words[range].runs[QuotedLine.self].contains(where: { $0.0 != wanted }) {
                words[range][QuotedLine.self] = wanted
                changed = true
            }
        }
        return changed
    }

    /// Each line, without its line break, and whether it quotes: begins with ">", after any
    /// spaces.
    static func lines(of words: AttributedString) -> [(Range<AttributedString.Index>, Bool)] {
        let characters = words.characters
        var lines: [(Range<AttributedString.Index>, Bool)] = []
        var start = characters.startIndex
        while start < characters.endIndex {
            let end = characters[start...].firstIndex(of: "\n") ?? characters.endIndex
            let quoted = characters[start..<end].first { $0 != " " } == ">"
            if start < end { lines.append((start..<end, quoted)) }
            start = end < characters.endIndex ? characters.index(after: end) : end
        }
        return lines
    }
}
