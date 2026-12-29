#if os(iOS)
import SwiftUI

/// What is pushed in Search's stack: the results, and over them the screens of the app that
/// shows a result (decisions 0152, 0153).
enum SearchRoute: Hashable {
    case results
    case chat(ChatRoute)
    case mail(MailRoute)
    case issues(IssueRoute)
    case docs(DocsRoute)

    /// The app whose screen it is; none for the results.
    var app: ScribantApp? {
        switch self {
        case .results: nil
        case .chat: .chat
        case .mail: .mail
        case .issues: .issues
        case .docs: .docs
        }
    }

    var chat: ChatRoute? {
        if case .chat(let route) = self { route } else { nil }
    }
}

/// Search on the iPad (mocked in spikes/6-native-mac/iOS, approved by Aaron on 2026-12-22): an
/// app of its own beside the others, at the switcher's end. The field and the saved and recent
/// searches are in the sidebar, and the results beside them follow the field as the person
/// types, as on the Mac. A result is pushed over the results in its app's screens (0153). In a
/// window too narrow for both, it is the iPhone's two screens.
struct PhoneSearch: View {
    @Environment(SearchModel.self) private var model
    @Environment(PhoneApps.self) private var apps
    @Environment(\.phoneLayout) private var layout

    var body: some View {
        @Bindable var model = model
        @Bindable var apps = apps
        if layout == .stack {
            NavigationStack(path: $apps.searchPath) {
                PhoneSearchStart()
                    .modifier(PhoneLentScreens(path: $apps.searchPath))
            }
            .searchable(text: $model.query.text, placement: .navigationBarDrawer(displayMode: .always), prompt: Text("Search Chat, Mail, Docs and Issues"))
            .onSubmit(of: .search) { apps.showResults() }
        } else {
            NavigationSplitView {
                PhoneSearchSidebar()
                    .navigationSplitViewColumnWidth(min: 260, ideal: layout == .wide ? 290 : 300, max: layout == .wide ? 320 : 340)
            } detail: {
                // Beside the sidebar the results are the stack's root: what is pushed is a
                // result's screens.
                NavigationStack(path: Binding(get: { apps.searchPath.filter { $0 != .results } }, set: { apps.searchPath = [.results] + $0 })) {
                    PhoneSearchResults(beside: true)
                        .modifier(PhoneLentScreens(path: Binding(get: { apps.searchPath.filter { $0 != .results } }, set: { apps.searchPath = [.results] + $0 })))
                }
            }
            .navigationSplitViewStyle(.balanced)
        }
    }
}

extension PhoneApps {
    /// Shows what was found, over the search: what Search showed over them before goes.
    func showResults() {
        searchPath = [.results]
    }
}

/// The iPad's sidebar: the field, then the saved and recent searches, in the org's colour, with
/// the apps' switcher at its foot.
private struct PhoneSearchSidebar: View {
    @Environment(SearchModel.self) private var model
    @Environment(PhoneApps.self) private var apps
    @Environment(\.searchPlaces) private var places
    @Environment(Org.self) private var org

    var body: some View {
        @Bindable var model = model
        List {
            ListTop(app: .search, filter: $model.query.text, filtering: "Search everything")
                .onSubmit { model.remember() }
                .listRowBackground(Color.clear)
                .listRowSeparator(.hidden)
                .listRowInsets(EdgeInsets(top: 4, leading: 20, bottom: 8, trailing: 20))
            Section {
                if model.saved.isEmpty {
                    Text("Save a search to keep it here.")
                        .font(.system(size: 15))
                        .foregroundStyle(Brand.cream.opacity(0.6))
                        .listRowBackground(Color.clear)
                        .listRowSeparator(.hidden)
                        .listRowInsets(EdgeInsets(top: 4, leading: 20, bottom: 4, trailing: 20))
                }
                ForEach(model.saved) { search in
                    entry(search.name, "bookmark", selected: model.shownSaved?.id == search.id) {
                        model.open(search)
                        apps.showResults()
                    }
                    .contextMenu {
                        Button("Delete Saved Search", systemImage: "trash", role: .destructive) { model.delete(search) }
                    }
                    .swipeActions {
                        Button("Delete", systemImage: "trash", role: .destructive) { model.delete(search) }
                    }
                }
            } header: {
                heading("Saved Searches")
            }
            if !model.recent.isEmpty {
                Section {
                    ForEach(Array(model.recent.enumerated()), id: \.offset) { _, query in
                        entry(describe(query), "clock.arrow.circlepath", selected: model.shownSaved == nil && model.query == query) {
                            model.show(query)
                            apps.showResults()
                        }
                    }
                    Button("Clear Recent Searches") { model.clearRecent() }
                        .font(.system(size: 15))
                        .foregroundStyle(Brand.cream.opacity(0.6))
                        .listRowBackground(Color.clear)
                        .listRowSeparator(.hidden)
                        .listRowInsets(EdgeInsets(top: 8, leading: 20, bottom: 8, trailing: 20))
                } header: {
                    heading("Recent")
                }
            }
        }
        .listStyle(.plain)
        .listSectionSpacing(4)
        .modifier(SidebarLook())
        .safeAreaInset(edge: .bottom, spacing: 0) { AppSwitcher() }
        .toolbar(removing: .sidebarToggle)
        .navigationTitle("Search")
        .toolbarTitleDisplayMode(.inline)
        .toolbar { ToolbarItem(placement: .principal) { Color.clear.frame(width: 1, height: 1) } }
    }

    private func describe(_ query: SearchRules.Query) -> String {
        SearchRules.describe(query, places: places, name: org.names.name(of:))
    }

    private func heading(_ text: LocalizedStringKey) -> some View {
        Text(text)
            .textCase(.uppercase)
            .font(.system(size: 12, weight: .semibold))
            .tracking(0.8)
            .foregroundStyle(Brand.cream.opacity(0.6))
            .padding(.top, 10)
            .accessibilityAddTraits(.isHeader)
    }

    private func entry(_ text: String, _ symbol: String, selected: Bool, choose: @escaping () -> Void) -> some View {
        Button(action: choose) {
            HStack(spacing: 12) {
                Image(systemName: symbol).font(.system(size: 16)).frame(width: 26).opacity(0.8)
                Text(verbatim: text).font(.system(size: 17)).lineLimit(2)
                Spacer(minLength: 4)
            }
            .foregroundStyle(Brand.cream)
            .padding(.vertical, 2)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(selected ? .isSelected : [])
        .listRowBackground(
            RoundedRectangle(cornerRadius: 10, style: .continuous)
                .fill(.white.opacity(selected ? 0.2 : 0))
                .padding(.horizontal, 10)
        )
        .listRowSeparator(.hidden)
        .listRowInsets(EdgeInsets(top: 2, leading: 20, bottom: 2, trailing: 20))
    }
}

/// The search's first screen, in one column: the filters, then the saved and recent searches
/// (0152). Choosing one pushes its results.
struct PhoneSearchStart: View {
    @Environment(SearchModel.self) private var model
    @Environment(PhoneApps.self) private var apps
    @Environment(\.searchPlaces) private var places
    @Environment(Org.self) private var org

    var body: some View {
        List {
            Section {
                PhoneSearchFilters()
                    .listRowInsets(EdgeInsets(top: 4, leading: 0, bottom: 4, trailing: 0))
                    .listRowBackground(Color.clear)
            }
            Section {
                if model.saved.isEmpty {
                    Text("Save a search to keep it here.")
                        .foregroundStyle(.secondary)
                }
                ForEach(model.saved) { search in
                    Button {
                        model.open(search)
                        apps.showResults()
                    } label: {
                        Label(search.name, systemImage: "bookmark")
                    }
                    .swipeActions {
                        Button("Delete", systemImage: "trash", role: .destructive) { model.delete(search) }
                    }
                }
            } header: {
                Text("Saved Searches")
            }
            if !model.recent.isEmpty {
                Section {
                    ForEach(Array(model.recent.enumerated()), id: \.offset) { _, query in
                        Button {
                            model.show(query)
                            apps.showResults()
                        } label: {
                            Label(SearchRules.describe(query, places: places, name: org.names.name(of:)), systemImage: "clock.arrow.circlepath")
                        }
                    }
                } header: {
                    HStack {
                        Text("Recent")
                        Spacer()
                        Button("Clear") { model.clearRecent() }
                            .font(.system(size: 15))
                            .textCase(nil)
                            .accessibilityLabel("Clear Recent Searches")
                    }
                }
            }
        }
        .foregroundStyle(Brand.text)
        .scrollContentBackground(.hidden)
        .background(Brand.paper)
        .navigationTitle("Search")
        .toolbarTitleDisplayMode(.inline)
    }
}

/// The filters, as the Mac's row of menus, which scrolls sideways where there is no room.
struct PhoneSearchFilters: View {
    @Environment(SearchModel.self) private var model
    @Environment(\.searchPlaces) private var places
    @State private var choosingDates = false

    var body: some View {
        @Bindable var model = model
        let kind = SearchRules.Kind.of(model.query.types)
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
                Menu {
                    Picker("Kind", selection: Binding(get: { kind ?? .any }, set: { model.choose($0) })) {
                        ForEach(SearchRules.Kind.allCases) { Text(verbatim: $0.title).tag($0) }
                    }
                } label: {
                    chip(String(localized: "Kind: \(kind?.title ?? String(localized: "Several"))"), on: kind != .any)
                }
                if kind == .channels {
                    Menu {
                        Picker("State", selection: Binding(get: { model.query.states.first }, set: { model.query.states = $0.map { [$0] } ?? [] })) {
                            Text("Any").tag(String?.none)
                            ForEach(SearchRules.channelStates, id: \.self) { Text(verbatim: SearchRules.stateTitle($0)).tag(Optional($0)) }
                        }
                    } label: {
                        chip(String(localized: "State: \(model.query.states.first.map(SearchRules.stateTitle) ?? String(localized: "Any"))"), on: !model.query.states.isEmpty)
                    }
                }
                Menu {
                    Picker("In", selection: $model.query.within) {
                        Text("Anywhere").tag(String?.none)
                        ForEach(model.containers) { place in
                            Label(places.name(of: place.id) ?? place.name, systemImage: SearchRules.symbol(for: place.typeName)).tag(Optional(place.id))
                        }
                        if let within = model.query.within, !model.containers.contains(where: { $0.id == within }) {
                            Text(verbatim: places.name(of: within) ?? String(localized: "A Place")).tag(Optional(within))
                        }
                    }
                } label: {
                    chip(String(localized: "In: \(model.query.within.map { places.name(of: $0) ?? String(localized: "A Place") } ?? String(localized: "Anywhere"))"), on: model.query.within != nil)
                }
                Menu {
                    Picker("From", selection: $model.query.author) {
                        Text("Anyone").tag(String?.none)
                        if let me = model.me {
                            Text("Me").tag(Optional(me))
                        }
                        ForEach(model.people.filter { $0.id != model.me }) { person in
                            Text(verbatim: person.name).tag(Optional(person.id))
                        }
                    }
                } label: {
                    chip(String(localized: "From: \(author)"), on: model.query.author != nil)
                }
                Menu {
                    Picker("Changed", selection: Binding(get: { model.period }, set: { model.choose($0) })) {
                        ForEach(SearchRules.Period.allCases.filter { $0 != .chosen }) { Text(verbatim: $0.title).tag($0) }
                        if model.period == .chosen {
                            Text(verbatim: SearchRules.Period.chosen.title).tag(SearchRules.Period.chosen)
                        }
                    }
                    Divider()
                    Button("Choose Dates…", systemImage: "calendar") { choosingDates = true }
                } label: {
                    chip(String(localized: "Changed: \(changed)"), on: model.period != .any)
                }
                Menu {
                    Toggle("Has Attachments", isOn: $model.query.hasAttachment)
                    Toggle("Include the Trash", isOn: $model.query.includeTrashed)
                    if model.query.filtered {
                        Divider()
                        Button("Clear Filters", systemImage: "xmark.circle") { model.clearFilters() }
                    }
                } label: {
                    chip(String(localized: "More"), on: model.query.hasAttachment || model.query.includeTrashed)
                }
            }
            .padding(.horizontal, 16)
        }
        .sheet(isPresented: $choosingDates) {
            PhoneChooseDates(from: SearchRules.date(model.query.modifiedFrom), before: SearchRules.date(model.query.modifiedTo).map { $0.addingTimeInterval(-1) }) { from, before in
                model.choose(from: from, before: before)
            }
        }
    }

    /// A filter's menu, as a capsule: tinted while it narrows the search.
    private func chip(_ text: String, on: Bool) -> some View {
        HStack(spacing: 5) {
            Text(verbatim: text)
            Image(systemName: "chevron.down")
                .font(.system(size: 11, weight: .bold))
                .opacity(0.6)
                .accessibilityHidden(true)
        }
        .font(.system(size: 15))
        .foregroundStyle(on ? Brand.tint : Brand.text)
        .padding(.horizontal, 12)
        .padding(.vertical, 7)
        .background(on ? Brand.tint.opacity(0.12) : Brand.paperShade, in: Capsule())
        .overlay(Capsule().strokeBorder(on ? Brand.tint.opacity(0.4) : Brand.line))
        .contentShape(Capsule())
    }

    private var author: String {
        guard let author = model.query.author else { return String(localized: "Anyone") }
        if author == model.me { return String(localized: "Me") }
        return model.people.first { $0.id == author }?.name ?? String(localized: "Someone")
    }

    private var changed: String {
        switch model.period {
        case .chosen:
            let from = SearchRules.date(model.query.modifiedFrom)
            let before = SearchRules.date(model.query.modifiedTo)?.addingTimeInterval(-1)
            switch (from, before) {
            case let (from?, before?): return "\(from.formatted(date: .abbreviated, time: .omitted)) – \(before.formatted(date: .abbreviated, time: .omitted))"
            case let (from?, nil): return String(localized: "Since \(from.formatted(date: .abbreviated, time: .omitted))")
            case let (nil, before?): return String(localized: "Until \(before.formatted(date: .abbreviated, time: .omitted))")
            case (nil, nil): return SearchRules.Period.any.title
            }
        default:
            return model.period.title
        }
    }
}

/// What was found, with the filters over it, and the order and Save Search in the bar. Pushed
/// over the search in one column; beside the sidebar in two, following the field.
struct PhoneSearchResults: View {
    /// Beside the sidebar, where the results follow the field and an empty search says what
    /// Search is for.
    var beside = false
    @Environment(SearchModel.self) private var model
    @Environment(\.searchOpening) private var opening
    @State private var naming = false
    @State private var name = ""

    var body: some View {
        @Bindable var model = model
        content
            .background(Brand.paper)
            .safeAreaInset(edge: .top, spacing: 0) {
                PhoneSearchFilters()
                    .padding(.vertical, 8)
                    .background(Brand.paper)
            }
            .navigationTitle(title)
            .toolbarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItemGroup(placement: .topBarTrailing) {
                    Menu("Order", systemImage: "arrow.up.arrow.down") {
                        Picker("Order", selection: $model.query.order) {
                            Text("Best Match").tag(SearchRules.Query.Order.relevance)
                            Text("Newest").tag(SearchRules.Query.Order.newest)
                        }
                    }
                    Button("Save Search…", systemImage: "bookmark") {
                        name = model.query.text.trimmed
                        naming = true
                    }
                    .disabled(model.query.isEmpty)
                }
            }
            .alert("Save Search", isPresented: $naming) {
                TextField("Name", text: $name)
                Button("Save") { model.save(as: name) }
                    .disabled(name.trimmed.isEmpty)
                Button("Cancel", role: .cancel) {}
            } message: {
                Text("It is kept with your saved searches, on your other devices too.")
            }
    }

    /// The words in quotation marks; "Results" for a search of filters alone (0152).
    private var title: String {
        let words = model.query.text.trimmed
        if words.isEmpty { return model.shownSaved?.name ?? (beside ? String(localized: "Search") : String(localized: "Results")) }
        return model.shownSaved?.name ?? "“\(words)”"
    }

    @ViewBuilder
    private var content: some View {
        let asked = model.query
        if asked.isEmpty {
            ContentUnavailableView {
                Label("Search Everything", systemImage: "magnifyingglass")
            } description: {
                Text("Messages, mail, documents, files and issues: whatever you can see in \(model.orgName).")
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else if let found = model.found, model.foundFor == asked || !model.searching {
            if found.hits.isEmpty {
                if let failure = model.failure {
                    ContentUnavailableView("Search Could Not Be Done", systemImage: "exclamationmark.magnifyingglass", description: Text(verbatim: failure))
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                } else {
                    ContentUnavailableView {
                        Label("Nothing Found", systemImage: "magnifyingglass")
                    } description: {
                        Text(asked.filtered ? "Nothing you can see matches. Try fewer words, or fewer filters." : "Nothing you can see matches. Try fewer words.")
                    } actions: {
                        if asked.filtered {
                            Button("Clear Filters") { model.clearFilters() }
                        }
                    }
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                }
            } else {
                list(found)
            }
        } else {
            ProgressView()
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }

    private func list(_ found: SearchRules.Page) -> some View {
        List {
            Section {
                ForEach(found.hits) { hit in
                    PhoneSearchRow(hit: hit, chosen: model.selected == hit.id) {
                        Task { await opening.open(hit) }
                    }
                    .listRowBackground(model.selected == hit.id && beside ? Brand.tint.opacity(0.1) : Brand.paper)
                }
                if found.next != nil {
                    HStack {
                        Spacer()
                        if model.loadingMore {
                            ProgressView()
                        } else {
                            Button("Load More") { model.more() }
                        }
                        Spacer()
                    }
                    .listRowBackground(Brand.paper)
                    .onAppear { model.more() }
                }
            } header: {
                Text(verbatim: SearchRules.count(found.hits.count, more: found.next != nil))
                    .font(.system(size: 14))
                    .foregroundStyle(.secondary)
                    .textCase(nil)
            }
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
    }
}

/// One thing found: its app's mark, what it is called and where, when it last changed, and
/// its words that matched.
private struct PhoneSearchRow: View {
    let hit: SearchRules.Hit
    let chosen: Bool
    let open: () -> Void
    @Environment(Org.self) private var org
    @Environment(\.searchPlaces) private var places

    var body: some View {
        Button(action: open) {
            HStack(alignment: .top, spacing: 12) {
                AppGlyph(app: SearchRules.app(of: hit.typeName), size: 32)
                VStack(alignment: .leading, spacing: 3) {
                    HStack(alignment: .firstTextBaseline) {
                        Text(verbatim: SearchRules.title(of: hit, places: places, name: org.names.name(of:)))
                            .font(.system(size: 17, weight: .semibold))
                            .lineLimit(2)
                        Spacer(minLength: 8)
                        Text(verbatim: SearchRules.when(hit.modifiedAt))
                            .font(.system(size: 14))
                            .foregroundStyle(.secondary)
                    }
                    HStack(spacing: 6) {
                        if hit.state == "trashed" {
                            Pill(text: String(localized: "In the Trash"), tone: .secondary, symbol: "trash")
                        }
                        Text(verbatim: SearchRules.place(of: hit, places: places))
                            .font(.system(size: 14))
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                    }
                    if !hit.snippet.isEmpty {
                        Text(snippet)
                            .font(.system(size: 15))
                            .lineLimit(2)
                    }
                }
                Image(systemName: "chevron.right")
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundStyle(.tertiary)
                    .padding(.top, 4)
                    .accessibilityHidden(true)
            }
            .foregroundStyle(Brand.text)
            .padding(.vertical, 4)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(chosen ? [.isButton, .isSelected] : .isButton)
    }

    /// The words that matched, marked.
    private var snippet: AttributedString {
        hit.snippet.reduce(into: AttributedString()) { text, part in
            var piece = AttributedString(part.text)
            if part.highlighted {
                piece.font = .system(size: 15, weight: .bold)
                piece.foregroundColor = Brand.tint
            }
            text += piece
        }
    }
}

/// Dates chosen by hand: changed on or after one day, and on or before another.
private struct PhoneChooseDates: View {
    let choose: (Date?, Date?) -> Void
    @State private var from: Date
    @State private var before: Date
    @State private var hasFrom: Bool
    @State private var hasBefore: Bool
    @Environment(\.dismiss) private var dismiss

    init(from: Date?, before: Date?, choose: @escaping (Date?, Date?) -> Void) {
        self.choose = choose
        _from = State(initialValue: from ?? Calendar.current.date(byAdding: .month, value: -1, to: .now) ?? .now)
        _before = State(initialValue: before ?? .now)
        _hasFrom = State(initialValue: from != nil || before == nil)
        _hasBefore = State(initialValue: before != nil)
    }

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    Toggle("From", isOn: $hasFrom)
                    if hasFrom {
                        DatePicker("From", selection: $from, displayedComponents: .date)
                    }
                    Toggle("Until", isOn: $hasBefore)
                    if hasBefore {
                        DatePicker("Until", selection: $before, in: (hasFrom ? from : .distantPast)..., displayedComponents: .date)
                    }
                }
            }
            .navigationTitle("Changed Between")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel", systemImage: "xmark", role: .cancel) { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Choose", systemImage: "checkmark") {
                        choose(hasFrom ? from : nil, hasBefore ? before : nil)
                        dismiss()
                    }
                }
            }
        }
        .presentationDetents([.medium, .large])
    }
}
#endif
