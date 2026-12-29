#if os(macOS)
import SwiftUI

/// Devices (spec 10.1): every device of the org, grouped by whose it is, those that wait for
/// approval first; and for the one chosen, approving it, turning it down or revoking it.
struct AdminDevices: View {
    @Environment(AdminModel.self) private var model

    var body: some View {
        @Bindable var model = model
        let groups = model.shownDevices
        let chosen = groups.flatMap(\.devices).first { $0.id == model.device } ?? groups.first?.devices.first
        AdminSplit {
            AdminScopes(scopes: AdminDevicesScope.allCases, chosen: $model.devicesScope) { scope in
                AdminWords.scope(AdminWords.scope(scope), model.count(in: scope))
            }
            AdminRows(loaded: model.devices != nil, isEmpty: groups.isEmpty, nothing: "No Devices Here", symbol: "laptopcomputer.and.iphone") {
                ForEach(groups) { group in
                    AdminGroupHeading(title: group.name) {
                        Avatar(id: group.owner, name: group.name, size: 18)
                    }
                    ForEach(group.devices) { device in
                        AdminRow(selected: chosen?.id == device.id) {
                            model.device = device.id
                        } content: {
                            Image(systemName: AdminWords.symbol(of: device))
                                .font(.system(size: 17))
                                .foregroundStyle(.secondary)
                                .frame(width: 30)
                                .accessibilityHidden(true)
                            VStack(alignment: .leading, spacing: 1) {
                                Text(verbatim: device.name).font(.system(size: 13.5, weight: .medium))
                                Text(verbatim: AdminWords.kind(of: device)).font(.system(size: 12)).foregroundStyle(.secondary)
                            }
                            .lineLimit(1)
                            Spacer(minLength: 8)
                            if let status = AdminWords.status(of: device) {
                                Pill(text: status.text, tone: status.tone, symbol: status.symbol)
                            } else {
                                Text(verbatim: AdminWords.lastSeen(device.lastSeenAt)).font(.system(size: 12)).foregroundStyle(.secondary)
                            }
                        }
                    }
                }
            }
        } detail: {
            if let chosen {
                AdminDeviceDetail(device: chosen).id(chosen.id)
            } else {
                AdminNothingChosen(title: "No Device Selected", symbol: "laptopcomputer")
            }
        }
    }
}

/// A device chosen in Devices.
private struct AdminDeviceDetail: View {
    @Environment(AdminModel.self) private var model
    let device: AdminDevice
    @State private var revoking = false
    @State private var turningDown = false

    var body: some View {
        let owner = model.name(of: device.user)
        AdminDetail {
            HStack(spacing: 12) {
                Image(systemName: AdminWords.symbol(of: device))
                    .font(.system(size: 30, weight: .light))
                    .frame(width: 46)
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: device.name).font(.system(size: 20, weight: .bold, design: .serif))
                    Text("\(owner)’s device").font(.system(size: 12.5)).foregroundStyle(.secondary)
                }
            }
            if device.waiting {
                AdminNotice(
                    symbol: "clock",
                    tone: AdminTone.look,
                    lead: String(localized: "This device is waiting for approval."),
                    rest: String(localized: "\(owner) enrolled it with a code. Approve it only if you know it is theirs.")
                )
            }
            AdminFacts(facts: AdminWords.facts(of: device))
            if device.waiting {
                HStack(spacing: 8) {
                    Button("Approve", systemImage: "checkmark") { Task { await model.approve(device) } }
                        .buttonStyle(.borderedProminent)
                        .tint(Brand.plum)
                    Button("Turn Down…", systemImage: "xmark", role: .destructive) { turningDown = true }
                }
                .disabled(model.busy)
            } else if !device.revoked {
                VStack(alignment: .leading, spacing: 8) {
                    Button("Revoke…", systemImage: "xmark.circle", role: .destructive) { revoking = true }
                        .disabled(model.busy)
                    AdminCaption("Revoking stops the device connecting, at once. It deletes what it holds of the org when it next tries to connect.")
                }
            } else {
                AdminCaption("This device was revoked. It can never connect again; to use it, its person adds it as a new device.")
            }
        }
        .confirmationDialog(Text("Revoke “\(device.name)”?"), isPresented: $revoking) {
            Button("Revoke", role: .destructive) { Task { await model.revoke(device) } }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("It can never connect again, and it deletes what it holds of the org when it next tries.")
        }
        .confirmationDialog(Text("Turn down “\(device.name)”?"), isPresented: $turningDown) {
            Button("Turn Down", role: .destructive) { Task { await model.revoke(device) } }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("It is told it was not approved. To join, it needs a new invitation.")
        }
    }
}
#endif
