#if os(macOS)
import SwiftUI

/// Emergency Access (spec 4.11, 10.1): the requests that wait or are open now, and those
/// that are over; and for the one chosen, why it was asked, and approving, refusing or
/// ending it. The server says who may do each.
struct AdminEmergency: View {
    @Environment(AdminModel.self) private var model

    var body: some View {
        let (now, history) = model.shownRequests
        let chosen = (now + history).first { $0.id == model.request } ?? now.first ?? history.first
        AdminSplit {
            AdminRows(loaded: model.requests != nil, isEmpty: now.isEmpty && history.isEmpty, nothing: "No Requests", symbol: "exclamationmark.shield") {
                if !now.isEmpty {
                    AdminGroupHeading(title: String(localized: "Now"))
                    ForEach(now) { row($0, chosen: chosen) }
                }
                if !history.isEmpty {
                    AdminGroupHeading(title: String(localized: "History"))
                    ForEach(history) { row($0, chosen: chosen) }
                }
            }
        } detail: {
            if let chosen {
                AdminRequestDetail(request: chosen).id(chosen.id)
            } else {
                AdminNothingChosen(title: "No Request Selected", symbol: "exclamationmark.shield")
            }
        }
    }

    private func row(_ request: AdminEmergencyRequest, chosen: AdminEmergencyRequest?) -> some View {
        let state = AdminRules.state(of: request)
        return AdminRow(selected: chosen?.id == request.id) {
            model.request = request.id
        } content: {
            VStack(alignment: .leading, spacing: 2) {
                Text(verbatim: model.title(of: request))
                    .font(.system(size: 13.5, weight: .semibold))
                Text(verbatim: "\(AdminWords.seen(request.requestedAt)) · \(request.reason)")
                    .font(.system(size: 12))
                    .foregroundStyle(.secondary)
            }
            .lineLimit(1)
            Spacer(minLength: 8)
            Pill(text: AdminWords.state(state), tone: AdminTone.of(state))
        }
    }
}

/// A request chosen in Emergency Access.
private struct AdminRequestDetail: View {
    @Environment(AdminModel.self) private var model
    let request: AdminEmergencyRequest

    var body: some View {
        let state = AdminRules.state(of: request)
        let requester = model.name(of: request.requester)
        let mine = request.requester == model.account?.user
        AdminDetail {
            HStack(alignment: .top) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: AdminWords.target(of: request)).font(.system(size: 20, weight: .bold, design: .serif))
                    Text("Asked by \(requester), \(AdminWords.moment(request.requestedAt))")
                        .font(.system(size: 12.5))
                        .foregroundStyle(.secondary)
                }
                Spacer()
                Pill(text: AdminWords.state(state), tone: AdminTone.of(state))
            }
            if let notice = model.notice(of: request) {
                AdminNotice(symbol: notice.symbol, tone: notice.tone, lead: notice.lead, rest: notice.rest)
            }
            AdminHeading("Their Reason")
            Text(verbatim: request.reason)
                .font(.system(size: 13.5))
                .italic()
                .textSelection(.enabled)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.leading, 12)
                .overlay(alignment: .leading) { Brand.line.frame(width: 3) }
            AdminFacts(facts: model.facts(of: request))
            HStack(spacing: 8) {
                Text("Done under it").foregroundStyle(.secondary)
                Button("Show in Audit") { Task { await model.showAudit(of: request) } }
                    .controlSize(.small)
            }
            .font(.system(size: 13))
            HStack(spacing: 8) {
                if state == .waiting, mine {
                    Button("Withdraw Request", systemImage: "arrow.uturn.backward") { Task { await model.end(request) } }
                } else if state == .waiting {
                    Button("Approve", systemImage: "checkmark") { Task { await model.decide(request, approve: true) } }
                        .buttonStyle(.borderedProminent)
                        .tint(Brand.plum)
                    Button("Refuse", systemImage: "xmark", role: .destructive) { Task { await model.decide(request, approve: false) } }
                } else if state == .open {
                    Button("End Access Now", systemImage: "xmark.circle", role: .destructive) { Task { await model.end(request) } }
                }
            }
            .disabled(model.busy)
            AdminCaption("Those who manage what it asks for, and every Owner and Admin, were told of this request. Everything done under it is in the audit log.")
        }
    }
}
#endif
