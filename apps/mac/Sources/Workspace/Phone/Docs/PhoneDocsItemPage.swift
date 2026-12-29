#if os(iOS)
import SwiftUI

/// What is known of an item, as the Mac's detail pane: what it is, a way to look at it, who has
/// it checked out, its versions, and who can reach it (decisions 0094, 0112).
struct PhoneDocsItemPage: View {
    @Environment(DocsModel.self) private var model
    @Environment(\.docsActions) private var actions
    @Environment(\.phoneLayout) private var layout
    let id: String
    @State private var newVersion = false

    private var me: String { model.account?.user ?? "" }

    var body: some View {
        Group {
            if let item = model.listing.items.first(where: { $0.id == id }) {
                page(item)
            } else {
                ProgressView()
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .background(Brand.paper)
            }
        }
        .toolbarVisibility(.hidden, for: .tabBar)
        // Back on this page, as from a folder pushed over it, the item is the one chosen.
        .onAppear { if model.selection != id { model.selection = id } }
    }

    private func page(_ item: DocsItem) -> some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                if !item.isFolder { preview(item) }
                VStack(alignment: .leading, spacing: 4) {
                    Text(verbatim: item.name)
                        .font(.heading(layout.pushes ? 24 : 28))
                        .fixedSize(horizontal: false, vertical: true)
                        .textSelection(.enabled)
                        .accessibilityAddTraits(.isHeader)
                    Text(verbatim: summary(item))
                        .font(.system(size: 15))
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
                actionButtons(item)
                if model.isAway(item), let parent = item.parent {
                    Button("Show in Enclosing Folder", systemImage: "folder") { actions.reveal(item.id, parent) }
                        .font(.system(size: 16, weight: .medium))
                }
                if item.isFile { checkOut(item) }
                if item.isFile, let versions = model.versions, !versions.isEmpty {
                    PhoneDocsPart(text: "Versions")
                    PhoneDocsCard {
                        ForEach(Array(versions.enumerated()), id: \.element.id) { index, version in
                            if index > 0 { PhoneDocsCardLine() }
                            self.version(version, of: item, current: index == 0)
                        }
                    }
                }
                if let access = model.access {
                    PhoneDocsPart(text: "Who has access")
                    PhoneDocsCard {
                        let entries = DocsRules.access(access, on: item.id, groups: model.names.groups)
                        ForEach(Array(entries.enumerated()), id: \.element.id) { index, entry in
                            if index > 0 { PhoneDocsCardLine() }
                            PhoneDocsAccessLine(entry: entry, object: item.id, inSheet: false)
                                .padding(.horizontal, 14)
                                .padding(.vertical, 10)
                        }
                        if entries.isEmpty {
                            Text("Nobody else.")
                                .font(.system(size: 16))
                                .foregroundStyle(.secondary)
                                .padding(.horizontal, 14)
                                .padding(.vertical, 12)
                                .frame(maxWidth: .infinity, alignment: .leading)
                        }
                        if model.itemVerbs.contains("share") {
                            PhoneDocsCardLine()
                            Button {
                                model.sheet = .share(item)
                            } label: {
                                Label("Share…", systemImage: "person.crop.circle.badge.plus")
                                    .font(.system(size: 16, weight: .medium))
                                    .frame(maxWidth: .infinity, alignment: .leading)
                                    .padding(.horizontal, 14)
                                    .padding(.vertical, 12)
                                    .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                            .foregroundStyle(Brand.tint)
                        }
                    }
                }
                PhoneDocsPart(text: "About")
                PhoneDocsCard {
                    fact("Owner", model.names.name(of: item.owner))
                    PhoneDocsCardLine()
                    fact("Modified", item.modified.formatted(date: .abbreviated, time: .shortened))
                    PhoneDocsCardLine()
                    fact("Created", item.created.formatted(date: .abbreviated, time: .shortened))
                    PhoneDocsCardLine()
                    fact("Access", DocsWords.access(item.access))
                }
            }
            .foregroundStyle(Brand.text)
            .frame(maxWidth: 640, alignment: .leading)
            .padding(.horizontal, layout.pushes ? 18 : 24)
            .padding(.vertical, 18)
            .frame(maxWidth: .infinity)
        }
        .background(Brand.paper)
        .navigationTitle(item.name)
        .toolbarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .principal) { Color.clear.frame(width: 1, height: 1) }
            ToolbarItemGroup(placement: .topBarTrailing) {
                if model.itemVerbs.contains("share") {
                    Button("Share", systemImage: "person.crop.circle.badge.plus") { model.sheet = .share(item) }
                }
                Menu("More", systemImage: "ellipsis") { more(item) }
            }
        }
        .fileImporter(isPresented: $newVersion, allowedContentTypes: [.item]) { result in
            if case .success(let url) = result { model.uploadVersion(of: item, from: url) }
        }
    }

    /// What it is, how large, and where: "PDF · 2.4 MB · Beacon › Release plans".
    private func summary(_ item: DocsItem) -> String {
        var parts = [DocsWords.kind(of: item)]
        if item.isFile, item.size != nil { parts.append(DocsWords.size(item.size)) }
        if item.isFolder {
            let note = DocsWords.note(of: item, names: model.names.name(of:), me: me)
            if !note.isEmpty { parts.append(note) }
        }
        let place = model.whereIs(item)
        if !place.isEmpty { parts.append(place) }
        return parts.joined(separator: " · ")
    }

    /// The file's own picture, where the server made one, or what it is.
    private func preview(_ item: DocsItem) -> some View {
        let tall: CGFloat = layout.pushes ? 200 : 260
        return RoundedRectangle(cornerRadius: 14, style: .continuous)
            .fill(Brand.paperShade)
            .frame(height: tall)
            .overlay {
                if item.isFile, item.thumbnail, let image = model.pictures.thumbnail(of: item.id, version: item.fileVersion) {
                    Image(platformImage: image)
                        .resizable()
                        .scaledToFit()
                        .clipShape(RoundedRectangle(cornerRadius: 4))
                        .shadow(color: .black.opacity(0.12), radius: 6, y: 2)
                        .padding(18)
                } else {
                    PhoneDocsIcon(item: item, size: 84)
                }
            }
            .overlay(alignment: .bottomTrailing) {
                if item.isFile {
                    Text(verbatim: DocsWords.kind(of: item))
                        .font(.system(size: 13, weight: .heavy, design: .rounded))
                        .foregroundStyle(.white)
                        .padding(.horizontal, 8)
                        .padding(.vertical, 3)
                        .background(DocsTones.tone(of: item), in: Capsule())
                        .padding(12)
                }
            }
            .overlay(RoundedRectangle(cornerRadius: 14, style: .continuous).strokeBorder(Brand.line))
            .contentShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
            .onTapGesture { if item.isFile { model.look(item) } }
            .accessibilityElement()
            .accessibilityLabel("Preview of \(item.name)")
            .accessibilityAddTraits(item.isFile ? .isButton : [])
    }

    /// What can be done with the item, in one row: each button one line and the same height.
    /// Where the row has no room for their names, the buttons are their symbols alone (Aaron,
    /// 2026-12-22).
    private func actionButtons(_ item: DocsItem) -> some View {
        ViewThatFits(in: .horizontal) {
            actionRow(item)
                .labelStyle(.titleAndIcon)
                .fixedSize(horizontal: true, vertical: false)
            actionRow(item)
                .labelStyle(.iconOnly)
        }
        .lineLimit(1)
        .controlSize(.large)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    @ViewBuilder private func actionRow(_ item: DocsItem) -> some View {
        HStack(spacing: 10) {
            if item.isFile {
                // A text or Markdown file is changed in Docs itself.
                if DocsRules.textFormat(name: item.name, mediaType: item.mediaType) != nil {
                    Button("Open", systemImage: "doc.plaintext") { actions.show(.textFile(item.id)) }
                        .buttonStyle(.glassProminent)
                        .foregroundStyle(.white)
                        .tint(Brand.plum)
                    Button("Quick Look", systemImage: "eye") { model.look(item) }
                        .buttonStyle(.glass)
                } else {
                    Button("Quick Look", systemImage: "eye") { model.look(item) }
                        .buttonStyle(.glassProminent)
                        .foregroundStyle(.white)
                        .tint(Brand.plum)
                }
                Button("Open In…", systemImage: "arrow.up.forward.app") { model.openIn(item) }
                    .buttonStyle(.glass)
            } else {
                Button("Open", systemImage: item.isFolder ? "folder" : "doc.text") { actions.open(item) }
                    .buttonStyle(.glassProminent)
                    .foregroundStyle(.white)
                    .tint(Brand.plum)
                if item.isDocument {
                    Menu {
                        Button("PDF") { model.export(item, as: "pdf") }
                        Button("Word") { model.export(item, as: "docx") }
                        Button("Markdown") { model.export(item, as: "markdown") }
                    } label: {
                        Label("Export", systemImage: "arrow.down.circle")
                    }
                    .buttonStyle(.glass)
                }
            }
        }
    }

    /// Who has the file checked out, and what the user can do about it: check it out while
    /// nobody has, check their own back in, and check another's in if they manage the file.
    @ViewBuilder private func checkOut(_ item: DocsItem) -> some View {
        if let out = item.checkOut {
            let mine = out.by == me
            let tone = mine ? Brand.green : Brand.gold
            HStack(spacing: 12) {
                Image(systemName: "lock.fill").foregroundStyle(tone).accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 2) {
                    Text(mine ? "Checked out by you" : "Checked out by \(model.names.name(of: out.by))")
                        .font(.system(size: 16, weight: .semibold))
                    Text(mine
                        ? "\(out.at.formatted(date: .abbreviated, time: .shortened)). Others can open it, but not change it, until you check it in."
                        : "\(out.at.formatted(date: .abbreviated, time: .shortened)). You can open it, but not change it, until it is checked in.")
                        .font(.system(size: 14))
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
                Spacer(minLength: 6)
                if mine || model.itemVerbs.contains("manage") {
                    Button("Check In") { model.checkOut(item, false) }
                        .buttonStyle(.glass)
                        .lineLimit(1)
                        .fixedSize()
                }
            }
            .padding(14)
            .background(tone.opacity(0.1), in: RoundedRectangle(cornerRadius: 14, style: .continuous))
            .overlay(RoundedRectangle(cornerRadius: 14, style: .continuous).strokeBorder(tone.opacity(0.3)))
        } else if model.itemVerbs.contains("edit") {
            HStack(spacing: 12) {
                Image(systemName: "lock.open").foregroundStyle(.secondary).accessibilityHidden(true)
                Text("Check it out to keep others from changing it while you work.")
                    .font(.system(size: 14))
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
                Spacer(minLength: 6)
                Button("Check Out") { model.checkOut(item, true) }
                    .buttonStyle(.glass)
                    .lineLimit(1)
                    .fixedSize()
            }
            .padding(14)
            .background(Brand.paperShade, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
            .overlay(RoundedRectangle(cornerRadius: 14, style: .continuous).strokeBorder(Brand.line))
        }
    }

    private func version(_ version: DocsFileVersion, of item: DocsItem, current: Bool) -> some View {
        let name = current ? String(localized: "Version \(version.version) (current)") : String(localized: "Version \(version.version)")
        // Another person's check-out keeps the file as it is.
        let restores = !current && model.itemVerbs.contains("edit") && (item.checkOut.map { $0.by == me } ?? true)
        return HStack(spacing: 10) {
            VStack(alignment: .leading, spacing: 2) {
                Text(verbatim: name).font(.system(size: 16, weight: .medium))
                Text(verbatim: "\(model.names.name(of: version.by)) · \(MailWords.short(version.at)) · \(DocsWords.size(version.size))")
                    .font(.system(size: 14))
                    .foregroundStyle(.secondary)
            }
            Spacer(minLength: 6)
            Menu {
                Button("Save to Files", systemImage: "folder") { model.download(item, version: current ? nil : version.version) }
                if restores {
                    Button("Restore This Version", systemImage: "clock.arrow.circlepath") { model.restore(version, of: item) }
                }
            } label: {
                Image(systemName: "ellipsis.circle").font(.system(size: 20))
            }
            .accessibilityLabel("\(name) actions")
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
    }

    private func fact(_ name: LocalizedStringKey, _ value: String) -> some View {
        HStack {
            Text(name).foregroundStyle(.secondary)
            Spacer(minLength: 8)
            Text(verbatim: value).multilineTextAlignment(.trailing)
        }
        .font(.system(size: 16))
        .padding(.horizontal, 14)
        .padding(.vertical, 11)
        .accessibilityElement(children: .combine)
    }

    @ViewBuilder private func more(_ item: DocsItem) -> some View {
        if item.isFile {
            Button("Save to Files", systemImage: "folder") { model.download(item) }
            if model.itemVerbs.contains("edit"), item.checkOut.map({ $0.by == me }) ?? true {
                Button("Upload a New Version…", systemImage: "arrow.up.doc") { newVersion = true }
            }
        }
        Button("Copy Link", systemImage: "link") { model.copyLink(to: item) }
        Button(item.starred ? "Remove Star" : "Star", systemImage: item.starred ? "star.slash" : "star") { model.star(item) }
        Divider()
        Button("Rename…", systemImage: "pencil") { model.sheet = .rename(item) }
        Button("Move…", systemImage: "folder") { model.sheet = .move(item) }
        if model.isAway(item), let parent = item.parent {
            Button("Show in Enclosing Folder", systemImage: "folder") { actions.reveal(item.id, parent) }
        }
        Divider()
        Button("Move to Trash", systemImage: "trash", role: .destructive) {
            model.trash(item)
            actions.close()
        }
    }
}

/// A part of a page, by its name.
struct PhoneDocsPart: View {
    let text: LocalizedStringKey

    var body: some View {
        Text(text)
            .textCase(.uppercase)
            .font(.system(size: 13, weight: .semibold))
            .tracking(0.7)
            .foregroundStyle(.secondary)
            .padding(.top, 4)
            .accessibilityAddTraits(.isHeader)
    }
}

/// Rows on a card, as Issues' fields.
struct PhoneDocsCard<Content: View>: View {
    @ViewBuilder let content: Content

    var body: some View {
        VStack(spacing: 0) { content }
            .background(Brand.paperShade, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
            .overlay(RoundedRectangle(cornerRadius: 14, style: .continuous).strokeBorder(Brand.line))
    }
}

struct PhoneDocsCardLine: View {
    var body: some View { Brand.line.frame(height: 1).padding(.leading, 14) }
}

/// Someone who can reach an item: who, as what, and where their access comes from.
struct PhoneDocsAccessLine: View {
    @Environment(DocsModel.self) private var model
    let entry: DocsRules.AccessEntry
    /// The item whose access is shown.
    let object: String
    /// In the sharing sheet, where a role given on the item itself has its own control.
    let inSheet: Bool

    var body: some View {
        let name = model.names.name(of: entry.grant.principal)
        HStack(spacing: 10) {
            if entry.group {
                Image(systemName: "person.2.fill")
                    .font(.system(size: 14))
                    .frame(width: 32, height: 32)
                    .background(Brand.tint.opacity(0.1), in: RoundedRectangle(cornerRadius: 9, style: .continuous))
                    .foregroundStyle(Brand.tint)
                    .accessibilityHidden(true)
            } else {
                Avatar(id: entry.grant.principal, name: name, size: 32)
            }
            VStack(alignment: .leading, spacing: 1) {
                Text(verbatim: name).font(.system(size: 16, weight: .medium)).lineLimit(1)
                Text(verbatim: detail)
                    .font(.system(size: 14))
                    .foregroundStyle(.secondary)
                    .lineLimit(2)
            }
            Spacer(minLength: 0)
        }
        .accessibilityElement(children: .combine)
    }

    private var detail: String {
        let source = DocsWords.source(of: entry.grant, on: object, names: model.names.name(of:), container: model.container)
        return inSheet && entry.direct ? source : "\(DocsWords.role(entry.role)) · \(source)"
    }
}
#endif
