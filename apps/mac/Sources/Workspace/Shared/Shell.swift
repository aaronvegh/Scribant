import SwiftUI

/// What every app's window shares: the apps' marks, and the top of the sidebar.

/// One of Scribant's apps, with its mark and its colour.
enum ScribantApp: String, CaseIterable, Identifiable {
    case home, chat, mail, docs, issues, search
    /// The org's admin console (spec 10.1): only for who holds an org role.
    case admin

    var id: String { rawValue }

    var title: String { rawValue.prefix(1).uppercased() + rawValue.dropFirst() }

    var symbol: String {
        switch self {
        case .home: "house.fill"
        case .chat: "bubble.left.and.bubble.right.fill"
        case .mail: "envelope.fill"
        case .docs: "doc.text.fill"
        case .issues: "ladybug.fill"
        case .search: "magnifyingglass"
        case .admin: "checkmark.shield.fill"
        }
    }

    var colour: Color {
        switch self {
        case .home: Brand.gold
        case .chat: Brand.blue
        case .mail: Brand.green
        case .docs: Color(hex: 0x5B4A8A)
        case .issues: Brand.red
        case .search: Color(hex: 0x3E4A5C)
        case .admin: Color(hex: 0x86580F)
        }
    }
}

/// An app's mark: its symbol on its colour.
struct AppGlyph: View {
    let app: ScribantApp
    var size: CGFloat = 28

    var body: some View {
        RoundedRectangle(cornerRadius: size * 0.28, style: .continuous)
            .fill(app.colour.gradient)
            .frame(width: size, height: size)
            .overlay {
                Image(systemName: app.symbol)
                    .font(.system(size: size * 0.46, weight: .semibold))
                    .foregroundStyle(app == .home ? Brand.ink : Brand.cream)
            }
            .accessibilityHidden(true)
    }
}

/// The top of every sidebar: the app's mark and name, the org under it with its mark, the
/// gold rule, how the org is doing when it cannot be reached, and a field to
/// filter the sidebar by, where it has one. The name says which app's window this is, and
/// whose, since the windows look alike.
struct SidebarHeader: View {
    let app: ScribantApp
    let org: String
    var filter: Binding<String>?
    /// What the filter field says it filters.
    var filtering: LocalizedStringKey?
    @Environment(\.org) private var shown

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            VStack(alignment: .leading, spacing: 8) {
                HStack(spacing: 10) {
                    AppGlyph(app: app, size: 34)
                    VStack(alignment: .leading, spacing: 0) {
                        Text(app.title)
                            .font(.system(size: 22, weight: .bold, design: .serif))
                            .lineLimit(1)
                        HStack(spacing: 5) {
                            if let shown { OrgMark(org: shown, size: 13) }
                            Text(shown?.name ?? org)
                                .font(.system(size: 12, weight: .medium))
                                .opacity(0.8)
                                .lineLimit(1)
                            if let shown, OrgRules.unreachable(shown.account) {
                                Image(systemName: "icloud.slash")
                                    .font(.system(size: 10, weight: .semibold))
                                    .foregroundStyle(Brand.gold)
                                    .accessibilityHidden(true)
                            }
                        }
                    }
                }
                .accessibilityElement(children: .combine)
                GoldRule()
            }
            // Only while it cannot be reached: changes waiting while it is live are on their
            // way, and the Go menu says so.
            if let shown, OrgRules.unreachable(shown.account), let status = OrgRules.status(of: shown.account) {
                HStack(alignment: .firstTextBaseline, spacing: 6) {
                    Image(systemName: "icloud.slash")
                        .foregroundStyle(Brand.gold)
                        .accessibilityHidden(true)
                    Text(status)
                    Spacer(minLength: 0)
                }
                .font(.system(size: 11.5, weight: .medium))
                .padding(8)
                .background(.white.opacity(0.1), in: RoundedRectangle(cornerRadius: 8, style: .continuous))
                .accessibilityElement(children: .combine)
            }
            if let filter, let filtering {
                HStack(spacing: 6) {
                    Image(systemName: "magnifyingglass").opacity(0.6).accessibilityHidden(true)
                    TextField(filtering, text: filter)
                        .textFieldStyle(.plain)
                        .accessibilityLabel(Text(filtering))
                    if !filter.wrappedValue.isEmpty {
                        Button {
                            filter.wrappedValue = ""
                        } label: {
                            Image(systemName: "xmark.circle.fill").opacity(0.6)
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("Clear")
                    }
                }
                .font(.system(size: 13))
                .padding(.horizontal, 8)
                .padding(.vertical, 6)
                .background(.white.opacity(0.12), in: RoundedRectangle(cornerRadius: 8, style: .continuous))
            }
        }
        .padding(.horizontal, 16)
        .padding(.top, 4)
        .padding(.bottom, 10)
    }
}

extension View {
    /// The frame every picture and card sits in: rounded, with a hairline.
    func framed(_ radius: CGFloat = 12) -> some View {
        clipShape(RoundedRectangle(cornerRadius: radius, style: .continuous))
            .overlay(RoundedRectangle(cornerRadius: radius, style: .continuous).strokeBorder(Brand.line))
    }

    /// A group of things on the page, set apart from it.
    func card() -> some View {
        background(Brand.paperShade).framed()
    }
}

extension View {
    /// A row that is chosen, or under the pointer, on a page.
    func rowHighlight(selected: Bool, hovered: Bool) -> some View {
        background(selected ? AnyShapeStyle(Brand.tint.opacity(0.14)) : AnyShapeStyle(Brand.text.opacity(hovered ? 0.045 : 0)), in: RoundedRectangle(cornerRadius: 9, style: .continuous))
    }
}

/// A sidebar in the app's look, around whatever an app lists in it: with, where an app has
/// them, a menu for the space below its entries and a row along its foot.
struct SidebarShell<Content: View, Actions: View, Footer: View>: View {
    let app: ScribantApp
    let org: String
    @Binding var filter: String
    /// What the filter field says it filters.
    let filtering: LocalizedStringKey
    @OrgSidebarColour private var colour
    let content: Content
    /// The menu of the sidebar's empty space.
    let actions: Actions
    let footer: Footer

    init(
        app: ScribantApp,
        org: String,
        filter: Binding<String>,
        filtering: LocalizedStringKey,
        @ViewBuilder content: () -> Content,
        @ViewBuilder actions: () -> Actions,
        @ViewBuilder footer: () -> Footer
    ) {
        self.app = app
        self.org = org
        _filter = filter
        self.filtering = filtering
        self.content = content()
        self.actions = actions()
        self.footer = footer()
    }

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 1) { content }
                .padding(.horizontal, 10)
                .padding(.bottom, 12)
        }
        .modifier(EmptySpaceMenu(actions: actions))
        .safeAreaInset(edge: .top, spacing: 0) { SidebarHeader(app: app, org: org, filter: $filter, filtering: filtering) }
        .safeAreaInset(edge: .bottom, spacing: 0) {
            if Footer.self != EmptyView.self {
                footer
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 10)
                    .padding(.vertical, 8)
                    .background(colour.fill)
            }
        }
        .foregroundStyle(Brand.cream)
        .background(colour.fill.ignoresSafeArea())
        .environment(\.colorScheme, .dark)
    }
}

extension SidebarShell where Actions == EmptyView, Footer == EmptyView {
    init(app: ScribantApp, org: String, filter: Binding<String>, filtering: LocalizedStringKey, @ViewBuilder content: () -> Content) {
        self.init(app: app, org: org, filter: filter, filtering: filtering, content: content, actions: { EmptyView() }, footer: { EmptyView() })
    }
}

/// A menu for a sidebar's space outside its entries, where an app has one; an entry's own
/// menu is shown over it.
private struct EmptySpaceMenu<Actions: View>: ViewModifier {
    let actions: Actions

    func body(content: Content) -> some View {
        if Actions.self == EmptyView.self {
            content
        } else {
            content.contextMenu { actions }
        }
    }
}

/// The name of a group of a sidebar's entries.
struct SidebarHeading: View {
    let title: LocalizedStringKey

    var body: some View {
        Text(title)
            .textCase(.uppercase)
            .font(.system(size: 11, weight: .semibold))
            .tracking(0.7)
            .opacity(0.6)
            .padding(.horizontal, 8)
            .padding(.top, 16)
            .padding(.bottom, 5)
            .accessibilityAddTraits(.isHeader)
    }
}

/// One of a sidebar's entries: a place to go, with how much waits there.
struct SidebarItem: View {
    let symbol: String
    let title: String
    var count = 0
    var urgent = false
    var selected = false
    /// Something dragged is over it, to be dropped there.
    var targeted = false
    var action: () -> Void = {}
    @State private var hovered = false

    var body: some View {
        Button(action: action) {
            HStack(spacing: 8) {
                Image(systemName: symbol)
                    .font(.system(size: 12, weight: .medium))
                    .frame(width: 18)
                    .opacity(0.7)
                    .accessibilityHidden(true)
                Text(verbatim: title)
                    .fontWeight(count > 0 ? .semibold : .regular)
                    .lineLimit(1)
                Spacer(minLength: 4)
                if count > 0 {
                    Text(count, format: .number)
                        .font(.system(size: 11, weight: .bold))
                        .monospacedDigit()
                        .foregroundStyle(urgent ? Brand.cream : Brand.ink)
                        .padding(.horizontal, 6)
                        .padding(.vertical, 1.5)
                        .background(urgent ? Brand.red : Brand.gold, in: Capsule())
                }
            }
            .font(.system(size: 13.5))
            .opacity(selected || count > 0 ? 1 : 0.82)
            .padding(.horizontal, 8)
            .padding(.vertical, 5)
            .background(.white.opacity(selected || targeted ? 0.2 : hovered ? 0.08 : 0), in: RoundedRectangle(cornerRadius: 7, style: .continuous))
            .overlay {
                RoundedRectangle(cornerRadius: 7, style: .continuous)
                    .strokeBorder(Brand.cream.opacity(targeted ? 0.75 : 0), lineWidth: 1.5)
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hovered = $0 }
        .accessibilityAddTraits(selected ? .isSelected : [])
    }
}

/// One of a sidebar's entries being renamed in place: its name in a field, kept on Return or
/// when the field is left, and as it was on Escape.
struct SidebarRenameField: View {
    let symbol: String
    @Binding var name: String
    let save: () -> Void
    let cancel: () -> Void
    @FocusState private var focused: Bool

    var body: some View {
        HStack(spacing: 8) {
            Image(systemName: symbol)
                .font(.system(size: 12, weight: .medium))
                .frame(width: 18)
                .opacity(0.7)
                .accessibilityHidden(true)
            TextField("Name", text: $name)
                .textFieldStyle(.plain)
                .focused($focused)
                .onSubmit(save)
                #if os(macOS)
                .onExitCommand(perform: cancel)
                #endif
        }
        .font(.system(size: 13.5))
        .padding(.horizontal, 8)
        .padding(.vertical, 5)
        .background(.white.opacity(0.16), in: RoundedRectangle(cornerRadius: 7, style: .continuous))
        .overlay {
            RoundedRectangle(cornerRadius: 7, style: .continuous)
                .strokeBorder(Brand.cream.opacity(0.6), lineWidth: 1)
        }
        .onAppear { focused = true }
        .onChange(of: focused) { _, now in
            if !now { save() }
        }
    }
}

/// A button along a sidebar's foot: a symbol alone, larger than an entry's, named for
/// VoiceOver and in its help.
struct SidebarFooterButton: View {
    let symbol: String
    let title: LocalizedStringKey
    /// What the pointer's tip says, if not its title: why it cannot be pressed, say.
    var help: LocalizedStringKey?
    let action: () -> Void
    @Environment(\.isEnabled) private var enabled
    @State private var hovered = false

    var body: some View {
        Button(action: action) {
            Image(systemName: symbol)
                .font(.system(size: 17, weight: .regular))
                .frame(width: 32, height: 32)
                .opacity(enabled ? (hovered ? 1 : 0.8) : 0.35)
                .background(.white.opacity(hovered && enabled ? 0.12 : 0), in: RoundedRectangle(cornerRadius: 8, style: .continuous))
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hovered = $0 }
        .help(Text(help ?? title))
        .accessibilityLabel(Text(title))
    }
}

/// A small label with a colour of its own: a status, a severity.
struct Pill: View {
    let text: String
    let tone: Color
    var symbol: String?
    /// Its type's size: the Mac's, unless a screen of the iPhone's and iPad's asks for more.
    var size: CGFloat = 11.5

    var body: some View {
        HStack(spacing: 4) {
            if let symbol {
                Image(systemName: symbol)
                    .font(.system(size: size - 2, weight: .bold))
                    .accessibilityHidden(true)
            }
            Text(verbatim: text).font(.system(size: size, weight: .semibold))
        }
        .foregroundStyle(tone)
        .padding(.horizontal, size - 4.5)
        .padding(.vertical, size - 9)
        .background(tone.opacity(0.14), in: Capsule())
    }
}
