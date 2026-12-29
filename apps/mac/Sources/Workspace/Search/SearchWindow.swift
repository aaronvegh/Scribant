#if os(macOS)
import SwiftUI

/// Search across every app, a window of its own (spec 8.6; decisions 0078, 0179): the words in
/// the toolbar, filters above what was found, and saved and recent searches in the sidebar.
/// Opening a result shows it at the item in its app; a space narrows the search to it.
struct SearchWindow: View {
    @Environment(SearchModel.self) private var model
    @Environment(Org.self) private var org
    @Environment(ChatModel.self) private var chat
    @Environment(\.openOrgLink) private var openOrgLink
    @State private var naming = false
    @State private var name = ""
    @State private var choosingDates = false

    var body: some View {
        @Bindable var model = model
        NavigationSplitView {
            SearchSidebar(places: places)
                .navigationSplitViewColumnWidth(min: 210, ideal: 240, max: 320)
        } detail: {
            VStack(spacing: 0) {
                SearchFilters(places: places, choosingDates: $choosingDates)
                results
            }
            .background(Brand.paper.ignoresSafeArea())
        }
        .tint(Brand.tint)
        .focusEffectDisabled()
        .navigationTitle(model.shownSaved?.name ?? String(localized: "Search"))
        .navigationSubtitle(Text(verbatim: model.orgName))
        .searchable(text: $model.query.text, placement: .toolbar, prompt: Text("Search everything"))
        .onSubmit(of: .search) { model.remember() }
        .toolbar {
            ToolbarItem {
                Picker("Order", selection: $model.query.order) {
                    Text("Best Match").tag(SearchRules.Query.Order.relevance)
                    Text("Newest").tag(SearchRules.Query.Order.newest)
                }
                .pickerStyle(.segmented)
                .fixedSize()
                .help("The order of what was found")
            }
            ToolbarItem {
                Button("Save Search…", systemImage: "bookmark") {
                    name = model.query.text.trimmed
                    naming = true
                }
                .disabled(model.query.isEmpty)
                .help("Keep this search in the sidebar")
            }
        }
        .alert("Save Search", isPresented: $naming) {
            TextField("Name", text: $name)
            Button("Save") { model.save(as: name) }
                .disabled(name.trimmed.isEmpty)
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("It is kept in the sidebar, on your other devices too.")
        }
        .sheet(isPresented: $choosingDates) {
            ChooseDates(from: SearchRules.date(model.query.modifiedFrom), before: SearchRules.date(model.query.modifiedTo).map { $0.addingTimeInterval(-1) }) { from, before in
                model.choose(from: from, before: before)
            }
        }
    }

    /// What the app knows of the places a result is in.
    private var places: SearchRules.Places {
        SearchRules.Places(
            containers: Dictionary(model.containers.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first }),
            conversation: { [chat] id in chat.entries[id].map { (chat.title(of: $0), $0.isDirect) } }
        )
    }

    @ViewBuilder
    private var results: some View {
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
                SearchResults(page: found, places: places, open: open)
            }
        } else {
            ProgressView()
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }

    private func open(_ hit: SearchRules.Hit) {
        model.selected = hit.id
        model.remember()
        // A space narrows the search to what is in it (decision 0078).
        if hit.typeName == SearchRules.Types.space {
            model.query.within = hit.id
            return
        }
        openOrgLink("coldline:\(hit.id)")
    }
}

/// Search's sidebar: the app's mark, then the saved searches and the recent ones.
private struct SearchSidebar: View {
    let places: SearchRules.Places
    @Environment(SearchModel.self) private var model
    @Environment(Org.self) private var org
    @OrgSidebarColour private var colour

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 1) {
                SidebarHeading(title: "Saved Searches")
                if model.saved.isEmpty {
                    Text("Save a search to keep it here.")
                        .font(.system(size: 12))
                        .opacity(0.6)
                        .padding(.horizontal, 8)
                        .padding(.vertical, 4)
                }
                ForEach(model.saved) { search in
                    SidebarItem(symbol: "bookmark", title: search.name, selected: model.shownSaved?.id == search.id) {
                        model.open(search)
                    }
                    .help(describe(search.query))
                    .contextMenu {
                        Button("Delete Saved Search", role: .destructive) { model.delete(search) }
                    }
                }
                if !model.recent.isEmpty {
                    SidebarHeading(title: "Recent")
                    ForEach(Array(model.recent.enumerated()), id: \.offset) { _, query in
                        SidebarItem(symbol: "clock.arrow.circlepath", title: describe(query), selected: model.shownSaved == nil && model.query == query) {
                            model.show(query)
                        }
                    }
                    Button("Clear Recent Searches") { model.clearRecent() }
                        .buttonStyle(.plain)
                        .font(.system(size: 12))
                        .opacity(0.6)
                        .padding(.horizontal, 8)
                        .padding(.top, 8)
                }
            }
            .padding(.horizontal, 10)
            .padding(.bottom, 12)
        }
        .safeAreaInset(edge: .top, spacing: 0) { SidebarHeader(app: .search, org: model.orgName) }
        .foregroundStyle(Brand.cream)
        .background(colour.fill.ignoresSafeArea())
        .environment(\.colorScheme, .dark)
    }

    private func describe(_ query: SearchRules.Query) -> String {
        SearchRules.describe(query, places: places, name: org.names.name(of:))
    }
}

/// The filters over what was found, each a menu, and how many were found.
private struct SearchFilters: View {
    let places: SearchRules.Places
    @Binding var choosingDates: Bool
    @Environment(SearchModel.self) private var model

    var body: some View {
        @Bindable var model = model
        let kind = SearchRules.Kind.of(model.query.types)
        HStack(spacing: 8) {
            Menu("Kind: \(kind?.title ?? String(localized: "Several"))") {
                Picker("Kind", selection: Binding(get: { kind ?? .any }, set: { model.choose($0) })) {
                    ForEach(SearchRules.Kind.allCases) { Text(verbatim: $0.title).tag($0) }
                }
                .pickerStyle(.inline)
                .labelsHidden()
            }
            .fixedSize()
            if kind == .channels {
                Menu("State: \(model.query.states.first.map(SearchRules.stateTitle) ?? String(localized: "Any"))") {
                    Picker("State", selection: Binding(get: { model.query.states.first }, set: { model.query.states = $0.map { [$0] } ?? [] })) {
                        Text("Any").tag(String?.none)
                        ForEach(SearchRules.channelStates, id: \.self) { Text(verbatim: SearchRules.stateTitle($0)).tag(Optional($0)) }
                    }
                    .pickerStyle(.inline)
                    .labelsHidden()
                }
                .fixedSize()
            }
            Menu("In: \(model.query.within.map { places.name(of: $0) ?? String(localized: "A Place") } ?? String(localized: "Anywhere"))") {
                Picker("In", selection: $model.query.within) {
                    Text("Anywhere").tag(String?.none)
                    ForEach(model.containers) { place in
                        Label(places.name(of: place.id) ?? place.name, systemImage: SearchRules.symbol(for: place.typeName)).tag(Optional(place.id))
                    }
                    if let within = model.query.within, !model.containers.contains(where: { $0.id == within }) {
                        Text(verbatim: places.name(of: within) ?? String(localized: "A Place")).tag(Optional(within))
                    }
                }
                .pickerStyle(.inline)
                .labelsHidden()
            }
            .fixedSize()
            Menu("From: \(author)") {
                Picker("From", selection: $model.query.author) {
                    Text("Anyone").tag(String?.none)
                    if let me = model.me {
                        Text("Me").tag(Optional(me))
                    }
                    Divider()
                    ForEach(model.people.filter { $0.id != model.me }) { person in
                        Text(verbatim: person.name).tag(Optional(person.id))
                    }
                }
                .pickerStyle(.inline)
                .labelsHidden()
            }
            .fixedSize()
            Menu("Changed: \(changed)") {
                Picker("Changed", selection: Binding(get: { model.period }, set: { model.choose($0) })) {
                    ForEach(SearchRules.Period.allCases.filter { $0 != .chosen }) { Text(verbatim: $0.title).tag($0) }
                    if model.period == .chosen {
                        Text(verbatim: SearchRules.Period.chosen.title).tag(SearchRules.Period.chosen)
                    }
                }
                .pickerStyle(.inline)
                .labelsHidden()
                Divider()
                Button("Choose Dates…") { choosingDates = true }
            }
            .fixedSize()
            Menu("More") {
                Toggle("Has Attachments", isOn: $model.query.hasAttachment)
                Toggle("Include the Trash", isOn: $model.query.includeTrashed)
                if model.query.filtered {
                    Divider()
                    Button("Clear Filters") { model.clearFilters() }
                }
            }
            .fixedSize()
            Spacer(minLength: 8)
            if let found = model.found, model.foundFor == model.query, !found.hits.isEmpty {
                Text(verbatim: SearchRules.count(found.hits.count, more: found.next != nil))
                    .font(.system(size: 12))
                    .foregroundStyle(.secondary)
            } else if model.searching {
                ProgressView().controlSize(.small)
            }
        }
        .controlSize(.small)
        .padding(.horizontal, 14)
        .padding(.vertical, 8)
        .background(Brand.paperShade)
        .overlay(alignment: .bottom) { Brand.line.frame(height: 1) }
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

/// What was found, a row each, with more read as the end comes into view.
private struct SearchResults: View {
    let page: SearchRules.Page
    let places: SearchRules.Places
    let open: (SearchRules.Hit) -> Void
    @Environment(SearchModel.self) private var model
    @Environment(Org.self) private var org
    @FocusState private var focused: Bool

    var body: some View {
        ScrollViewReader { scroller in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 2) {
                    ForEach(page.hits) { hit in
                        SearchRow(hit: hit, places: places, selected: model.selected == hit.id) { open(hit) }
                            .id(hit.id)
                    }
                    if page.next != nil {
                        HStack {
                            Spacer()
                            if model.loadingMore {
                                ProgressView().controlSize(.small)
                            } else {
                                Button("Load More") { model.more() }
                            }
                            Spacer()
                        }
                        .padding(.vertical, 10)
                        .onAppear { model.more() }
                    }
                }
                .padding(10)
            }
            .focusable()
            .focused($focused)
            .onKeyPress(.downArrow) {
                model.move(by: 1)
                return .handled
            }
            .onKeyPress(.upArrow) {
                model.move(by: -1)
                return .handled
            }
            .onKeyPress(.return) {
                guard let id = model.selected, let hit = page.hits.first(where: { $0.id == id }) else { return .ignored }
                open(hit)
                return .handled
            }
            .onChange(of: model.selected) { _, id in
                if let id { withAnimation { scroller.scrollTo(id) } }
            }
        }
    }
}

/// One thing found: its app's mark, what it is called and where, when it last changed, and
/// its words that matched.
private struct SearchRow: View {
    let hit: SearchRules.Hit
    let places: SearchRules.Places
    let selected: Bool
    let open: () -> Void
    @Environment(Org.self) private var org
    @State private var hovered = false

    var body: some View {
        Button(action: open) {
            HStack(alignment: .top, spacing: 12) {
                AppGlyph(app: SearchRules.app(of: hit.typeName), size: 28)
                    .padding(.top, 2)
                VStack(alignment: .leading, spacing: 3) {
                    HStack(alignment: .firstTextBaseline) {
                        Text(verbatim: SearchRules.title(of: hit, places: places, name: org.names.name(of:)))
                            .font(.system(size: 14, weight: .semibold))
                            .lineLimit(1)
                        if hit.state == "trashed" {
                            Pill(text: String(localized: "In the Trash"), tone: .secondary, symbol: "trash")
                        }
                        Spacer(minLength: 8)
                        Text(verbatim: SearchRules.when(hit.modifiedAt))
                            .font(.system(size: 12))
                            .foregroundStyle(.secondary)
                    }
                    Text(verbatim: SearchRules.place(of: hit, places: places))
                        .font(.system(size: 12))
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                    if !hit.snippet.isEmpty {
                        Text(snippet)
                            .font(.system(size: 13))
                            .lineLimit(2)
                    }
                }
            }
            .foregroundStyle(Brand.text)
            .padding(.horizontal, 10)
            .padding(.vertical, 9)
            .rowHighlight(selected: selected, hovered: hovered)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hovered = $0 }
        .accessibilityAddTraits(selected ? .isSelected : [])
    }

    /// The words that matched, marked.
    private var snippet: AttributedString {
        hit.snippet.reduce(into: AttributedString()) { text, part in
            var piece = AttributedString(part.text)
            if part.highlighted {
                piece.font = .system(size: 13, weight: .bold)
                piece.foregroundColor = Brand.tint
            }
            text += piece
        }
    }
}

/// Dates chosen by hand: changed on or after one day, and on or before another.
private struct ChooseDates: View {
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
        VStack(alignment: .leading, spacing: 16) {
            Text("Changed Between")
                .font(.headline)
            Form {
                Toggle("From", isOn: $hasFrom)
                if hasFrom {
                    DatePicker("From", selection: $from, displayedComponents: .date)
                        .labelsHidden()
                }
                Toggle("Until", isOn: $hasBefore)
                if hasBefore {
                    DatePicker("Until", selection: $before, in: (hasFrom ? from : .distantPast)..., displayedComponents: .date)
                        .labelsHidden()
                }
            }
            HStack {
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }
                    .keyboardShortcut(.cancelAction)
                Button("Choose") {
                    choose(hasFrom ? from : nil, hasBefore ? before : nil)
                    dismiss()
                }
                .keyboardShortcut(.defaultAction)
            }
        }
        .padding(20)
        .frame(width: 340)
    }
}
#endif
