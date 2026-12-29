#if os(macOS)
import SwiftUI

/// What is known of the item that is chosen: what it is, who has it checked out, its
/// versions, and who can reach it (decisions 0094, 0112).
struct DocsDetail: View {
    @Environment(DocsModel.self) private var model
    let item: DocsItem
    let open: (DocsItem) -> Void

    private var me: String { model.account?.user ?? "" }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 12) {
                if !item.isFolder {
                    DocsPreview(item: item)
                        .frame(height: 150)
                        .framed(8)
                }
                Text(verbatim: item.name)
                    .font(.system(size: 16, weight: .bold, design: .serif))
                    .fixedSize(horizontal: false, vertical: true)
                    .textSelection(.enabled)
                Text(verbatim: summary)
                    .font(.system(size: 12))
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
                actions
                if model.isAway(item) {
                    Button("Show in Enclosing Folder") { model.reveal(item.id, in: item.parent) }
                        .controlSize(.small)
                }
                if item.isFile { checkOut }
                if item.isFile, let versions = model.versions, !versions.isEmpty {
                    heading("Versions")
                    ForEach(Array(versions.enumerated()), id: \.element.id) { index, version in
                        self.version(version, current: index == 0)
                    }
                }
                if let access = model.access {
                    heading("Who has access")
                    ForEach(DocsRules.access(access, on: item.id, groups: model.names.groups)) { entry in
                        DocsAccessLine(entry: entry, object: item.id, size: 22)
                    }
                    if model.itemVerbs.contains("share") {
                        Button("Share…") { model.sheet = .share(item) }.controlSize(.small)
                    }
                }
                heading("About")
                fact("Owner", model.names.name(of: item.owner))
                fact("Modified", item.modified.formatted(date: .abbreviated, time: .shortened))
                fact("Created", item.created.formatted(date: .abbreviated, time: .shortened))
                fact("Access", DocsWords.access(item.access))
            }
            .foregroundStyle(Brand.text)
            .padding(16)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .background(Brand.paperShade.opacity(0.6))
        .accessibilityElement(children: .contain)
        .accessibilityLabel("About \(item.name)")
    }

    /// What it is, how large, and where: "PDF, 2.4 MB — Beacon › Release plans".
    private var summary: String {
        var what = DocsWords.kind(of: item)
        if item.isFile, item.size != nil { what += ", \(DocsWords.size(item.size))" }
        if item.isFolder { what = DocsWords.note(of: item, names: model.names.name(of:), me: me).isEmpty ? what : "\(what), \(DocsWords.note(of: item, names: model.names.name(of:), me: me))" }
        let place = model.whereIs(item)
        return place.isEmpty ? what : "\(what) — \(place)"
    }

    @ViewBuilder private var actions: some View {
        HStack {
            if item.isFile {
                // A text or Markdown file is changed in Docs itself; its own app is the other way.
                let text = DocsRules.textFormat(name: item.name, mediaType: item.mediaType) != nil
                if text {
                    Button("Open") { open(item) }
                        .buttonStyle(.borderedProminent)
                        .tint(Brand.plum)
                }
                if let app = model.appName(for: item.name) {
                    if text {
                        Button("Open in \(app)") { model.openInApp(item) }
                    } else {
                        Button("Open in \(app)") { model.openInApp(item) }
                            .buttonStyle(.borderedProminent)
                            .tint(Brand.plum)
                    }
                }
                Button("Quick Look") { model.look(item) }
            } else {
                Button("Open") { open(item) }
                    .buttonStyle(.borderedProminent)
                    .tint(Brand.plum)
                if item.isDocument {
                    Menu("Export As") {
                        Button("Markdown…") { model.export(item, as: "markdown") }
                        Button("Word…") { model.export(item, as: "docx") }
                        Button("PDF…") { model.export(item, as: "pdf") }
                    }
                    .fixedSize()
                }
            }
        }
        .controlSize(.small)
    }

    /// Who has the file checked out, and what the user can do about it: check it out while
    /// nobody has, check their own back in, and check another's in if they manage the file.
    @ViewBuilder private var checkOut: some View {
        if let out = item.checkOut {
            let mine = out.by == me
            HStack(spacing: 8) {
                Image(systemName: "lock.fill").foregroundStyle(mine ? Brand.green : Brand.gold).accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 1) {
                    Text(mine ? "Checked out by you" : "Checked out by \(model.names.name(of: out.by))")
                        .font(.system(size: 12.5, weight: .semibold))
                    Text(verbatim: out.at.formatted(date: .abbreviated, time: .shortened))
                        .font(.system(size: 11.5))
                        .foregroundStyle(.secondary)
                }
                Spacer(minLength: 4)
                if mine || model.itemVerbs.contains("manage") {
                    Button("Check In") { model.checkOut(item, false) }.controlSize(.small)
                }
            }
            .padding(9)
            .background((mine ? Brand.green : Brand.gold).opacity(0.1), in: RoundedRectangle(cornerRadius: 9, style: .continuous))
        } else if model.itemVerbs.contains("edit") {
            HStack(spacing: 8) {
                Image(systemName: "lock.open").foregroundStyle(.secondary).accessibilityHidden(true)
                Text("Check it out to keep others from changing it while you work.")
                    .font(.system(size: 11.5))
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
                Spacer(minLength: 4)
                Button("Check Out") { model.checkOut(item, true) }.controlSize(.small)
            }
        }
    }

    private func version(_ version: DocsFileVersion, current: Bool) -> some View {
        HStack {
            VStack(alignment: .leading, spacing: 1) {
                Text(current ? "Version \(version.version) (current)" : "Version \(version.version)")
                    .font(.system(size: 12.5, weight: .medium))
                Text(verbatim: "\(model.names.name(of: version.by)) · \(MailWords.short(version.at)) · \(DocsWords.size(version.size))")
                    .font(.system(size: 11.5))
                    .foregroundStyle(.secondary)
            }
            Spacer(minLength: 4)
            Button("Download…") { model.download(item, version: current ? nil : version.version) }
                .controlSize(.small)
                .buttonStyle(.link)
                .accessibilityLabel("Download Version \(version.version)")
            if !current {
                // Another person's check-out keeps the file as it is.
                if model.itemVerbs.contains("edit"), item.checkOut.map({ $0.by == me }) ?? true {
                    Button("Restore") { model.restore(version, of: item) }
                        .controlSize(.small)
                        .accessibilityLabel("Restore Version \(version.version)")
                }
            }
        }
    }

    private func heading(_ text: LocalizedStringKey) -> some View {
        Text(text)
            .textCase(.uppercase)
            .font(.system(size: 11, weight: .semibold))
            .tracking(0.7)
            .foregroundStyle(.secondary)
            .padding(.top, 6)
            .accessibilityAddTraits(.isHeader)
    }

    private func fact(_ name: LocalizedStringKey, _ value: String) -> some View {
        HStack(alignment: .firstTextBaseline) {
            Text(name).foregroundStyle(.secondary).frame(width: 70, alignment: .leading)
            Text(verbatim: value)
        }
        .font(.system(size: 12.5))
        .accessibilityElement(children: .combine)
    }
}

/// Someone who can reach an item: who, as what, and where their access comes from.
struct DocsAccessLine: View {
    @Environment(DocsModel.self) private var model
    let entry: DocsRules.AccessEntry
    /// The item whose access is shown.
    let object: String
    let size: CGFloat

    var body: some View {
        let name = model.names.name(of: entry.grant.principal)
        HStack(spacing: 8) {
            if entry.group {
                Image(systemName: "person.2.fill")
                    .font(.system(size: size * 0.5))
                    .frame(width: size, height: size)
                    .foregroundStyle(.secondary)
                    .accessibilityHidden(true)
            } else {
                Avatar(id: entry.grant.principal, name: name, size: size)
            }
            VStack(alignment: .leading, spacing: 1) {
                Text(verbatim: name).font(.system(size: size > 22 ? 13 : 12.5, weight: .medium)).lineLimit(1)
                Text(verbatim: detail)
                    .font(.system(size: 11.5))
                    .foregroundStyle(.secondary)
                    .lineLimit(2)
            }
        }
        .accessibilityElement(children: .combine)
    }

    /// The role and where it comes from; in the sheet, where a role given on the item itself
    /// has its own control, only where it comes from.
    private var detail: String {
        let source = DocsWords.source(of: entry.grant, on: object, names: model.names.name(of:), container: model.container)
        return size > 22 && entry.direct ? source : "\(DocsWords.role(entry.role)) · \(source)"
    }
}
#endif
