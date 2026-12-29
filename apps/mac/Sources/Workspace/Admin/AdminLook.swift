#if os(macOS)
import AppKit
import SwiftUI

// What Admin's areas share on the Mac (spec 10.1): a list beside what is chosen in it, as
// Issues lays out its own, and the parts of a detail. Its tones, and what its screens show
// that the iPhone and iPad show too, are in AdminShown.swift.

/// Which part of an area's list is shown, with how many are in each: the strip over the list.
struct AdminScopes<Scope: Hashable & Identifiable>: View {
    let scopes: [Scope]
    @Binding var chosen: Scope
    /// A scope's name with its count: "Invited (1)".
    let title: (Scope) -> String

    var body: some View {
        HStack {
            Picker("Show", selection: $chosen) {
                ForEach(scopes) { scope in
                    Text(verbatim: title(scope)).tag(scope)
                }
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .fixedSize()
            Spacer()
        }
        .adminStrip()
    }
}

extension View {
    /// A strip over an area's list: its scopes, or what narrows it.
    func adminStrip() -> some View {
        padding(.horizontal, 14)
            .padding(.vertical, 8)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(Brand.paperShade)
            .overlay(alignment: .bottom) { Brand.line.frame(height: 1) }
    }
}

/// The names over a list's columns.
struct AdminColumns<Content: View>: View {
    @ViewBuilder let content: Content

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 12) { content }
                .font(.system(size: 11.5, weight: .semibold))
                .foregroundStyle(.secondary)
                .padding(.horizontal, 22)
                .padding(.vertical, 7)
            Brand.line.frame(height: 1)
        }
        .accessibilityHidden(true)
    }
}

/// A row of an area's list: pressed, it is what the detail shows.
struct AdminRow<Content: View>: View {
    let selected: Bool
    let choose: () -> Void
    @ViewBuilder let content: Content
    @State private var hovered = false

    var body: some View {
        Button(action: choose) {
            HStack(spacing: 12) { content }
                .padding(.horizontal, 10)
                .padding(.vertical, 7)
                .rowHighlight(selected: selected, hovered: hovered)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hovered = $0 }
        .padding(.horizontal, 12)
        .accessibilityAddTraits(selected ? .isSelected : [])
    }
}

/// A group's name within a list: a person over their devices, Now over what waits.
struct AdminGroupHeading<Leading: View>: View {
    let title: String
    @ViewBuilder let leading: Leading

    var body: some View {
        HStack(spacing: 7) {
            leading
            Text(verbatim: title).font(.system(size: 14, weight: .semibold, design: .serif))
        }
        .padding(.horizontal, 22)
        .padding(.top, 14)
        .padding(.bottom, 3)
        .accessibilityAddTraits(.isHeader)
    }
}

extension AdminGroupHeading where Leading == EmptyView {
    init(title: String) {
        self.init(title: title) { EmptyView() }
    }
}

/// A list and what is chosen in it, side by side.
struct AdminSplit<Rows: View, Detail: View>: View {
    @ViewBuilder let list: Rows
    @ViewBuilder let detail: Detail

    var body: some View {
        HStack(spacing: 0) {
            VStack(spacing: 0) { list }
                .frame(minWidth: 380, maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
            Rectangle().fill(Brand.line).frame(width: 1)
            detail
                .frame(width: 420)
                .frame(maxHeight: .infinity, alignment: .top)
                .background(Brand.paper)
        }
        .foregroundStyle(Brand.text)
        .background(Brand.paper.ignoresSafeArea())
    }
}

/// What is chosen, beside the list.
struct AdminDetail<Content: View>: View {
    @ViewBuilder let content: Content

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) { content }
                .foregroundStyle(Brand.text)
                .padding(20)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}

/// An area's rows, scrolled: with nothing to show, why.
struct AdminRows<Content: View>: View {
    /// Whether the area has been read.
    let loaded: Bool
    let isEmpty: Bool
    /// What is said when it holds nothing.
    let nothing: LocalizedStringKey
    let symbol: String
    @ViewBuilder let content: Content

    var body: some View {
        if !loaded {
            ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
        } else if isEmpty {
            ContentUnavailableView(nothing, systemImage: symbol)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else {
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 1) { content }
                    .padding(.vertical, 6)
            }
        }
    }
}

/// Where the detail is, with nothing chosen.
struct AdminNothingChosen: View {
    let title: LocalizedStringKey
    let symbol: String

    var body: some View {
        ContentUnavailableView(title, systemImage: symbol)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(Brand.paperShade.opacity(0.6))
    }
}

/// The facts of what is chosen: a name and its value on each line.
struct AdminFacts: View {
    typealias Fact = AdminFact

    let facts: [AdminFact]

    var body: some View {
        FactsLayout(across: 18, down: 8) {
            ForEach(facts) { fact in
                Text(verbatim: fact.name).foregroundStyle(.secondary)
                Text(verbatim: fact.value)
                    .font(fact.mono ? .system(size: 12, design: .monospaced) : .system(size: 13))
                    .textSelection(.enabled)
            }
        }
        .font(.system(size: 13))
    }
}

/// A heading in the detail or on a page.
struct AdminHeading: View {
    let text: Text

    init(_ title: LocalizedStringKey) {
        text = Text(title)
    }

    init(verbatim title: String) {
        text = Text(verbatim: title)
    }

    var body: some View {
        text
            .font(.system(size: 15, weight: .semibold, design: .serif))
            .accessibilityAddTraits(.isHeader)
    }
}

/// What someone should know before they act: on a tone of its own.
struct AdminNotice: View {
    let symbol: String
    let tone: Color
    let lead: String
    var rest = ""

    /// The lead in a heavier weight, then the rest.
    private var words: AttributedString {
        var said = AttributedString(lead)
        said.font = .system(size: 12.5, weight: .semibold)
        return rest.isEmpty ? said : said + AttributedString(" " + rest)
    }

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Image(systemName: symbol)
                .foregroundStyle(tone)
                .font(.system(size: 12, weight: .semibold))
                .accessibilityHidden(true)
            Text(words)
                .font(.system(size: 12.5))
                .fixedSize(horizontal: false, vertical: true)
            Spacer(minLength: 0)
        }
        .padding(11)
        .background(tone.opacity(0.1), in: RoundedRectangle(cornerRadius: 9, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 9, style: .continuous).strokeBorder(tone.opacity(0.22)))
        .accessibilityElement(children: .combine)
    }
}

/// Small words under a control or a set of buttons, saying what it does.
struct AdminCaption: View {
    let text: Text

    init(_ words: LocalizedStringKey) {
        text = Text(words)
    }

    init(verbatim words: String) {
        text = Text(verbatim: words)
    }

    var body: some View {
        text
            .font(.system(size: 12))
            .foregroundStyle(.secondary)
            .fixedSize(horizontal: false, vertical: true)
    }
}

/// A sheet of Admin's: its title and what it is for, its fields grouped as Settings groups
/// its own, why what it asked could not be done, and its buttons.
struct AdminSheet<Content: View, Buttons: View>: View {
    @Environment(AdminModel.self) private var model
    let title: String
    let about: String
    var height: CGFloat = 260
    @ViewBuilder let content: Content
    @ViewBuilder let buttons: Buttons

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            VStack(alignment: .leading, spacing: 4) {
                Text(verbatim: title)
                    .font(.system(size: 18, weight: .bold, design: .serif))
                    .accessibilityAddTraits(.isHeader)
                Text(verbatim: about)
                    .font(.system(size: 12.5))
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            .padding(.horizontal, 22)
            .padding(.top, 20)
            .padding(.bottom, 6)
            Form { content }
                .formStyle(.grouped)
                .scrollContentBackground(.hidden)
                .frame(height: height)
            // The window's alert waits for the sheet to close, so the sheet says it itself.
            if let failure = model.failure {
                Label {
                    Text(verbatim: failure).fixedSize(horizontal: false, vertical: true)
                } icon: {
                    Image(systemName: "exclamationmark.triangle")
                }
                .font(.system(size: 12.5))
                .foregroundStyle(AdminTone.wrong)
                .padding(.horizontal, 22)
                .padding(.bottom, 10)
            }
            Brand.line.frame(height: 1)
            HStack(spacing: 8) {
                Spacer()
                buttons
            }
            .padding(14)
        }
        .foregroundStyle(Brand.text)
        .frame(width: 520)
        .background(Brand.paper)
        .tint(Brand.tint)
        .onAppear { model.failure = nil }
        .onDisappear { model.failure = nil }
    }
}
#endif
