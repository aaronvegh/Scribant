#if os(macOS)
import SwiftUI

/// Mail Domains (spec 6.8, 10.1): the domains the org sends and receives mail on, and for the
/// one chosen the DNS records it needs, what the last check found of each, and the
/// addresses on it.
struct AdminMailDomains: View {
    @Environment(AdminModel.self) private var model

    var body: some View {
        let shown = model.shownDomains
        let chosen = shown.first { $0.id == model.domain } ?? shown.first
        AdminSplit {
            AdminRows(loaded: model.domains != nil, isEmpty: shown.isEmpty, nothing: "No Mail Domains", symbol: "at") {
                ForEach(shown) { domain in
                    AdminRow(selected: chosen?.id == domain.id) {
                        model.domain = domain.id
                    } content: {
                        Image(systemName: "at")
                            .font(.system(size: 15, weight: .medium))
                            .foregroundStyle(.secondary)
                            .frame(width: 30)
                            .accessibilityHidden(true)
                        VStack(alignment: .leading, spacing: 1) {
                            Text(verbatim: domain.name).font(.system(size: 13.5, weight: .semibold))
                            Text(verbatim: AdminWords.checked(domain)).font(.system(size: 12)).foregroundStyle(.secondary)
                        }
                        .lineLimit(1)
                        Spacer(minLength: 8)
                        let status = AdminWords.status(of: domain)
                        Pill(text: status.text, tone: status.tone, symbol: status.symbol)
                    }
                }
            }
        } detail: {
            if let chosen {
                AdminDomainDetail(domain: chosen).id(chosen.id)
            } else {
                AdminNothingChosen(title: "No Domain Selected", symbol: "at")
            }
        }
    }
}

/// A domain chosen in Mail Domains.
private struct AdminDomainDetail: View {
    @Environment(AdminModel.self) private var model
    let domain: AdminMailDomain
    @State private var removing = false

    var body: some View {
        let addresses = AdminRules.addresses(model.addresses, on: domain)
        AdminDetail {
            HStack(alignment: .top) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: domain.name)
                        .font(.system(size: 20, weight: .bold, design: .serif))
                        .textSelection(.enabled)
                    Text(verbatim: AdminWords.checked(domain)).font(.system(size: 12.5)).foregroundStyle(.secondary)
                }
                Spacer()
                Button("Check Again", systemImage: "arrow.clockwise") { Task { await model.check(domain) } }
                    .disabled(model.busy)
            }
            if !AdminRules.verified(domain) {
                AdminNotice(
                    symbol: "exclamationmark.circle",
                    tone: AdminTone.wrong,
                    lead: String(localized: "Mail cannot be sent from this domain yet."),
                    rest: String(localized: "Set the records marked below with your DNS provider, then check again. Changes can take an hour to appear.")
                )
            }
            AdminHeading("DNS Records")
            VStack(spacing: 8) {
                ForEach(domain.records) { record in card(record) }
            }
            AdminHeading("Addresses")
            if addresses.isEmpty {
                AdminCaption("No mailbox has an address on this domain yet. Addresses are given in People, to a person or a shared mailbox, once the domain is verified.")
            } else {
                AdminFacts(facts: addresses.map { address in
                    AdminFact(name: address.address, value: model.reaches(address))
                })
            }
            VStack(alignment: .leading, spacing: 8) {
                Button("Remove Domain…", systemImage: "trash", role: .destructive) { removing = true }
                    .disabled(model.busy)
                AdminCaption("Removing a domain stops mail being sent and received on it.")
            }
        }
        .confirmationDialog(Text("Remove “\(domain.name)”?"), isPresented: $removing) {
            Button("Remove", role: .destructive) { Task { await model.remove(domain) } }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Mail is no longer sent or received on it.")
        }
    }

    /// One record: whether the last check found it, where it is published, what to publish
    /// there, and what was found instead.
    private func card(_ record: AdminMailDomain.Record) -> some View {
        let wrong = AdminRules.isWrong(record)
        return VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 7) {
                AdminRecordMark(record: record)
                Text(verbatim: AdminWords.record(record.kind)).font(.system(size: 13, weight: .semibold))
                Text(verbatim: "\(record.recordType)  \(record.name)")
                    .font(.system(size: 11.5, design: .monospaced))
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                    .truncationMode(.middle)
                    .textSelection(.enabled)
                Spacer(minLength: 4)
                Button("Copy") { Clipboard.copy(record.value) }
                    .controlSize(.small)
                    .help("Copy the record’s value")
                    .accessibilityLabel("Copy the \(AdminWords.record(record.kind)) record’s value")
            }
            Text(verbatim: record.value)
                .font(.system(size: 12, design: .monospaced))
                .textSelection(.enabled)
                .lineLimit(4)
                .fixedSize(horizontal: false, vertical: true)
            if let found = AdminWords.found(record) {
                Text(verbatim: found)
                    .font(.system(size: 12))
                    .foregroundStyle(AdminTone.found(record))
                    .fixedSize(horizontal: false, vertical: true)
                    .textSelection(.enabled)
            }
        }
        .padding(10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Brand.paperShade, in: RoundedRectangle(cornerRadius: 9, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 9, style: .continuous).strokeBorder(wrong ? AdminTone.wrong.opacity(0.5) : Brand.line))
    }
}
#endif
