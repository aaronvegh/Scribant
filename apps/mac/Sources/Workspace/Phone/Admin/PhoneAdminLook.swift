#if os(iOS)
import SwiftUI

// What Admin's screens share on the iPhone and iPad (mocked in spikes/6-native-mac/iOS): the
// areas down the sidebar, a list on the page, and the parts of what is chosen.

/// Admin's areas, as the Mac's sidebar: Getting Started until it is hidden, then the org's
/// areas and those that watch over it, each with a count of what waits in it, and the
/// person's role at its foot, since that decides what is here.
struct PhoneAdminAreas: View {
    @Environment(AdminModel.self) private var model
    @Environment(\.phoneLayout) private var layout
    @OrgSidebarColour private var colour
    /// Over the tabs, what closes Admin.
    let close: (() -> Void)?
    /// An area was chosen.
    let choose: (AdminArea) -> Void

    init(close: (() -> Void)?, choose: @escaping (AdminArea) -> Void) {
        self.close = close
        self.choose = choose
    }

    var body: some View {
        @Bindable var model = model
        let areas = model.areas
        let stacked = layout == .stack
        List {
            // Beside the list it narrows, the field is here, as on the Mac. In a stack the list
            // is pushed over this screen, and has the field itself.
            ListTop(app: .admin, filter: stacked ? nil : $model.filter, filtering: "Filter", choosesOrg: !stacked)
                .listRowBackground(Color.clear)
                .listRowSeparator(.hidden)
                .listRowInsets(EdgeInsets(top: 4, leading: 20, bottom: 8, trailing: 20))
            if model.showsStarted {
                Section { entry(.gettingStarted) }
            }
            section("Organisation", AdminArea.organisation.filter { areas.contains($0) })
            section("Oversight", AdminArea.oversight.filter { areas.contains($0) })
        }
        .listStyle(.plain)
        .listSectionSpacing(4)
        .modifier(SidebarLook())
        .safeAreaInset(edge: .bottom, spacing: 0) {
            if let role = AdminWords.youAre(model.roles) {
                Label {
                    Text(verbatim: role)
                } icon: {
                    Image(systemName: AdminRules.role(of: model.roles) == "auditor" ? "eye" : "key.horizontal")
                }
                .font(.system(size: 14, weight: .medium))
                .foregroundStyle(Brand.cream.opacity(0.7))
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, 22)
                .padding(.vertical, 12)
                // The areas scroll under it, not through it.
                .background(colour.foot.ignoresSafeArea(edges: .bottom))
            }
        }
        .navigationTitle(ScribantApp.admin.title)
        .toolbarTitleDisplayMode(.inline)
        .toolbar {
            // The list's own top names the app; the bar holds only its buttons.
            ToolbarItem(placement: .principal) { Color.clear.frame(width: 1, height: 1) }
            if let close {
                ToolbarItem(placement: .topBarLeading) {
                    Button("Close", systemImage: "xmark", action: close)
                }
            }
        }
    }

    @ViewBuilder
    private func section(_ title: LocalizedStringKey, _ areas: [AdminArea]) -> some View {
        if !areas.isEmpty {
            Section {
                ForEach(areas) { entry($0) }
            } header: {
                Text(title)
                    .textCase(.uppercase)
                    .font(.caption.weight(.semibold))
                    .tracking(0.8)
                    .foregroundStyle(Brand.cream.opacity(0.6))
                    .padding(.top, 10)
                    .accessibilityAddTraits(.isHeader)
            }
        }
    }

    private func entry(_ area: AdminArea) -> some View {
        let count = model.count(of: area)
        // In a stack nothing is shown beside the areas, so none is marked.
        let chosen = layout != .stack && model.area == area
        let roomy = layout == .stack
        return HStack(spacing: 12) {
            Image(systemName: area.symbol)
                .font(.system(size: roomy ? 18 : 16))
                .frame(width: 26)
                .opacity(0.8)
                .accessibilityHidden(true)
            Text(verbatim: AdminWords.title(of: area))
                .font(.system(size: 17, weight: count.count > 0 ? .semibold : .regular))
                .lineLimit(1)
            Spacer(minLength: 4)
            if count.count > 0 {
                Text(count.count, format: .number)
                    .font(.system(size: 13, weight: .bold))
                    .monospacedDigit()
                    .foregroundStyle(count.urgent ? Brand.cream : Brand.ink)
                    .padding(.horizontal, 8)
                    .padding(.vertical, 2)
                    .background(count.urgent ? Brand.red : Brand.gold, in: Capsule())
            }
        }
        .foregroundStyle(Brand.cream)
        .padding(.vertical, roomy ? 4 : 2)
        .contentShape(Rectangle())
        .onTapGesture { choose(area) }
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(chosen ? [.isButton, .isSelected] : .isButton)
        .accessibilityAction { choose(area) }
        .listRowBackground(
            RoundedRectangle(cornerRadius: 10, style: .continuous)
                .fill(.white.opacity(chosen ? 0.2 : 0))
                .padding(.horizontal, 10)
        )
        .listRowSeparator(.hidden)
        .listRowInsets(EdgeInsets(top: roomy ? 6 : 2, leading: 20, bottom: roomy ? 6 : 2, trailing: 20))
    }
}

/// An area's list on the page: with nothing to show, why.
struct PhoneAdminList<Content: View>: View {
    /// Whether the area has been read.
    let loaded: Bool
    let isEmpty: Bool
    /// What is said when it holds nothing.
    let nothing: LocalizedStringKey
    let symbol: String
    @ViewBuilder let content: Content

    var body: some View {
        List { content }
            .listStyle(.plain)
            .scrollContentBackground(.hidden)
            .background(Brand.paper)
            .overlay {
                Group {
                    if !loaded {
                        ProgressView()
                    } else if isEmpty {
                        ContentUnavailableView(nothing, systemImage: symbol)
                    }
                }
                // What is over the list, as its scopes, is still to be pressed.
                .allowsHitTesting(false)
            }
    }
}

/// Which part of an area's list is shown, with how many are in each: a row over the list.
struct PhoneAdminScopes<Scope: Hashable & Identifiable>: View {
    let scopes: [Scope]
    @Binding var chosen: Scope
    /// A scope's name with its count: "Invited (1)".
    let title: (Scope) -> String

    var body: some View {
        Picker("Show", selection: $chosen) {
            ForEach(scopes) { scope in
                Text(verbatim: title(scope)).tag(scope)
            }
        }
        .pickerStyle(.segmented)
        .listRowBackground(Color.clear)
        .listRowSeparator(.hidden)
        .listRowInsets(EdgeInsets(top: 8, leading: 16, bottom: 4, trailing: 16))
    }
}

/// A heading over part of a list, in the serif, as the Mac's.
struct PhoneAdminHeading<Leading: View>: View {
    let title: String
    @ViewBuilder let leading: Leading

    var body: some View {
        HStack(spacing: 8) {
            leading
            Text(verbatim: title).font(.heading(18))
        }
        .foregroundStyle(Brand.text)
        .textCase(nil)
        .padding(.top, 6)
        .accessibilityAddTraits(.isHeader)
    }
}

extension PhoneAdminHeading where Leading == EmptyView {
    init(title: String) {
        self.init(title: title) { EmptyView() }
    }
}

extension View {
    /// A row of an area's list: chosen by a tap, and marked when it is what is shown beside
    /// the list.
    func adminRow(selected: Bool, choose: @escaping () -> Void) -> some View {
        foregroundStyle(Brand.text)
            .contentShape(Rectangle())
            .onTapGesture(perform: choose)
            .accessibilityElement(children: .combine)
            .accessibilityAddTraits(selected ? [.isButton, .isSelected] : .isButton)
            .accessibilityAction(.default, choose)
            .listRowBackground(
                RoundedRectangle(cornerRadius: 12, style: .continuous)
                    .fill(Brand.tint.opacity(selected ? 0.13 : 0))
                    .padding(.horizontal, 8)
            )
            .listRowSeparatorTint(Brand.line)
            .listRowInsets(EdgeInsets(top: 10, leading: 16, bottom: 10, trailing: 16))
    }

    /// The page of what is chosen: its sections on paper.
    func adminPage() -> some View {
        scrollContentBackground(.hidden)
            .background(Brand.paper)
            .toolbarTitleDisplayMode(.inline)
    }
}

/// How something stands, as a small label, at the size of the iPhone's and iPad's type.
struct PhoneAdminPill: View {
    let status: AdminStatus

    var body: some View {
        Pill(text: status.text, tone: status.tone, symbol: status.symbol, size: 13)
            .fixedSize()
    }
}

/// The top of what is chosen: a mark, its name in the serif with what is said under it, and
/// how it stands.
struct PhoneAdminTop<Mark: View>: View {
    let name: String
    /// What is said under the name, a line each.
    var about: [String] = []
    var status: AdminStatus?
    @ViewBuilder let mark: Mark

    var body: some View {
        HStack(spacing: 14) {
            mark
            VStack(alignment: .leading, spacing: 2) {
                Text(verbatim: name)
                    .font(.heading(24))
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityAddTraits(.isHeader)
                ForEach(about, id: \.self) { line in
                    Text(verbatim: line)
                        .font(.system(size: 15))
                        .foregroundStyle(.secondary)
                        .textSelection(.enabled)
                }
            }
            Spacer(minLength: 4)
            if let status { PhoneAdminPill(status: status) }
        }
        .foregroundStyle(Brand.text)
        .listRowBackground(Color.clear)
        .listRowInsets(EdgeInsets(top: 4, leading: 4, bottom: 8, trailing: 4))
    }
}

extension PhoneAdminTop where Mark == EmptyView {
    init(name: String, about: [String] = [], status: AdminStatus? = nil) {
        self.init(name: name, about: about, status: status) { EmptyView() }
    }
}

/// What someone should know before they act: a row on a tone of its own.
struct PhoneAdminNotice: View {
    let symbol: String
    let tone: Color
    let lead: String
    var rest = ""

    /// The lead in a heavier weight, then the rest.
    private var words: AttributedString {
        var said = AttributedString(lead)
        said.font = .system(size: 15, weight: .semibold)
        return rest.isEmpty ? said : said + AttributedString(" " + rest)
    }

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Image(systemName: symbol)
                .foregroundStyle(tone)
                .font(.system(size: 15, weight: .semibold))
                .accessibilityHidden(true)
            Text(words)
                .font(.system(size: 15))
                .fixedSize(horizontal: false, vertical: true)
        }
        .listRowBackground(tone.opacity(0.12))
        .accessibilityElement(children: .combine)
    }
}

/// The facts of what is chosen, a row each.
struct PhoneAdminFacts: View {
    let facts: [AdminFact]

    var body: some View {
        ForEach(facts) { fact in
            LabeledContent {
                Text(verbatim: fact.value)
                    .font(fact.mono ? .system(size: 14, design: .monospaced) : .body)
                    .textSelection(.enabled)
            } label: {
                Text(verbatim: fact.name)
            }
        }
    }
}

/// A device in a list: its mark, its name and what kind it is.
struct PhoneAdminDeviceLabel: View {
    let device: AdminDevice

    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: AdminWords.symbol(of: device))
                .font(.system(size: 22))
                .foregroundStyle(.secondary)
                .frame(width: 36)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text(verbatim: device.name).font(.system(size: 17, weight: .medium))
                Text(verbatim: AdminWords.kind(of: device)).font(.system(size: 15)).foregroundStyle(.secondary)
            }
            .lineLimit(1)
        }
    }
}

/// Two things to do with what waits, side by side under it: the one that lets it in, and the
/// one that does not.
struct PhoneAdminDecision: View {
    let yes: LocalizedStringKey
    let no: LocalizedStringKey
    let approve: () -> Void
    let refuse: () -> Void

    var body: some View {
        HStack(spacing: 12) {
            Button(action: approve) {
                Label(yes, systemImage: "checkmark").frame(maxWidth: .infinity)
            }
            .buttonStyle(.borderedProminent)
            .tint(Brand.plum)
            Button(role: .destructive, action: refuse) {
                Label(no, systemImage: "xmark").frame(maxWidth: .infinity)
            }
            .buttonStyle(.bordered)
        }
        .controlSize(.large)
        .listRowBackground(Color.clear)
        .listRowInsets(EdgeInsets())
    }
}

/// People or groups to choose among, each ticked while it is chosen: pushed from the row
/// that names those chosen.
struct PhoneAdminChoices<More: View>: View {
    let title: String
    /// What can be chosen, by id and name, in sections.
    let choices: [(title: String, rows: [(id: String, name: String)])]
    let chosen: (String) -> Bool
    let set: (String, Bool) -> Void
    /// What else can be done here, under the choices.
    @ViewBuilder let more: More

    var body: some View {
        List {
            ForEach(choices, id: \.title) { group in
                if !group.rows.isEmpty {
                    Section {
                        ForEach(group.rows, id: \.id) { row in
                            let on = chosen(row.id)
                            Button {
                                set(row.id, !on)
                            } label: {
                                HStack {
                                    Text(verbatim: row.name).foregroundStyle(Brand.text)
                                    Spacer()
                                    if on {
                                        Image(systemName: "checkmark")
                                            .foregroundStyle(Brand.tint)
                                            .accessibilityHidden(true)
                                    }
                                }
                                .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                            .accessibilityAddTraits(on ? .isSelected : [])
                        }
                    } header: {
                        if !group.title.isEmpty { Text(verbatim: group.title) }
                    }
                }
            }
            more
        }
        .navigationTitle(Text(verbatim: title))
        .navigationBarTitleDisplayMode(.inline)
    }
}

extension PhoneAdminChoices where More == EmptyView {
    init(title: String, choices: [(title: String, rows: [(id: String, name: String)])], chosen: @escaping (String) -> Bool, set: @escaping (String, Bool) -> Void) {
        self.init(title: title, choices: choices, chosen: chosen, set: set) { EmptyView() }
    }
}
#endif
