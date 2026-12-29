#if os(macOS)
import SwiftUI

/// Audit (spec 6.12, 10.1): the org's audit log, newest first, narrowed by who, what and the
/// words typed in the sidebar's field; how its hash chain stands; and for the row chosen,
/// everything the log recorded of it. An Auditor's Admin is this alone.
struct AdminAudit: View {
    @Environment(AdminModel.self) private var model

    var body: some View {
        @Bindable var model = model
        let shown = model.entries ?? []
        let chosen = shown.first { $0.seq == model.entry } ?? shown.first
        AdminSplit {
            chain
            narrowing
            AdminColumns {
                Text("When").frame(width: 76, alignment: .leading)
                Text("Who").frame(width: 120, alignment: .leading)
                Text("What, and on What").frame(maxWidth: .infinity, alignment: .leading)
            }
            AdminRows(loaded: model.entries != nil, isEmpty: shown.isEmpty, nothing: "No Rows Match", symbol: "list.bullet.rectangle") {
                ForEach(shown) { entry in
                    AdminRow(selected: chosen?.seq == entry.seq) {
                        model.entry = entry.seq
                    } content: {
                        Text(verbatim: AdminWords.seen(entry.at)).foregroundStyle(.secondary).frame(width: 76, alignment: .leading)
                        Text(verbatim: AdminWords.actor(entry, name: model.name(of:))).frame(width: 120, alignment: .leading)
                        VStack(alignment: .leading, spacing: 1) {
                            HStack(spacing: 6) {
                                Text(verbatim: AdminWords.action(entry.action)).fontWeight(.medium)
                                // What was done under emergency access stands out in the log.
                                if AdminRules.underEmergency(entry) {
                                    Pill(text: String(localized: "Emergency access"), tone: AdminTone.wrong)
                                }
                            }
                            if let subject = AdminWords.subject(of: entry, known: model.known) {
                                Text(verbatim: subject).font(.system(size: 12)).foregroundStyle(.secondary)
                            }
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                    }
                    .font(.system(size: 13))
                    .lineLimit(1)
                }
                if model.moreEntries {
                    // Earlier rows are read as the end of those shown comes into view.
                    ProgressView()
                        .controlSize(.small)
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 10)
                        .task { await model.readMoreAudit() }
                        .id(shown.count)
                }
            }
        } detail: {
            if let chosen {
                AdminEntryDetail(entry: chosen).id(chosen.seq)
            } else {
                AdminNothingChosen(title: "No Row Selected", symbol: "list.bullet.rectangle")
            }
        }
        .modifier(AdminAuditSearching())
    }

    /// How the hash chain stands, as the server last walked it, and walking it again.
    private var chain: some View {
        let broken = AdminRules.chainBroken(model.chain)
        let tone = broken ? AdminTone.wrong : AdminTone.good
        return HStack(spacing: 8) {
            if let chain = model.chain, let checked = model.chainChecked {
                Image(systemName: broken ? "xmark.shield.fill" : "checkmark.shield.fill")
                    .foregroundStyle(tone)
                    .accessibilityHidden(true)
                Text(verbatim: AdminWords.chain(chain, checked: checked)).font(.system(size: 12.5, weight: .medium))
            } else {
                ProgressView().controlSize(.small)
                Text("Checking the chain…").font(.system(size: 12.5, weight: .medium))
            }
            Spacer()
            Button("Check Now") { Task { await model.checkChain() } }
                .controlSize(.small)
                .disabled(model.busy)
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 8)
        .background(tone.opacity(0.1))
        .overlay(alignment: .bottom) { Brand.line.frame(height: 1) }
    }

    /// Whose rows, and of which action.
    private var narrowing: some View {
        @Bindable var model = model
        let people = model.auditActors
        return HStack(spacing: 8) {
            Picker("Who", selection: $model.auditActor) {
                Text("Who: anyone").tag(nil as String?)
                ForEach(people) { person in
                    Text("Who: \(person.name)").tag(person.id as String?)
                }
            }
            Picker("What", selection: $model.auditAction) {
                Text("What: anything").tag(nil as String?)
                ForEach(AdminRules.auditActions, id: \.self) { action in
                    Text("What: \(AdminWords.action(action))").tag(action as String?)
                }
            }
            Spacer(minLength: 0)
        }
        .labelsHidden()
        .controlSize(.small)
        .fixedSize(horizontal: false, vertical: true)
        .adminStrip()
    }
}

/// A row of the audit log, chosen.
private struct AdminEntryDetail: View {
    @Environment(AdminModel.self) private var model
    let entry: AdminAuditEntry

    var body: some View {
        let recorded = AdminWords.details(of: entry)
        AdminDetail {
            VStack(alignment: .leading, spacing: 4) {
                Text(verbatim: AdminWords.action(entry.action)).font(.system(size: 20, weight: .bold, design: .serif))
                HStack(spacing: 8) {
                    Text(verbatim: AdminWords.moment(entry.at)).font(.system(size: 12.5)).foregroundStyle(.secondary)
                    if AdminRules.underEmergency(entry) {
                        Pill(text: String(localized: "Emergency access"), tone: AdminTone.wrong)
                    }
                }
            }
            AdminFacts(facts: model.facts(of: entry))
            if !recorded.isEmpty {
                AdminHeading("Recorded with It")
                AdminFacts(facts: recorded.map { AdminFacts.Fact(name: $0.name, value: $0.value, mono: true) })
            }
            if model.checked(entry) {
                Label("This row is part of the checked chain. It cannot be changed or deleted.", systemImage: "checkmark.seal")
                    .font(.system(size: 12))
                    .foregroundStyle(.secondary)
            }
        }
    }
}
#endif
