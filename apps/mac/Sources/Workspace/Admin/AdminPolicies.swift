#if os(macOS)
import SwiftUI

/// Policies (spec 10.2): the org's name, which an Owner changes, then the policies of features
/// that exist, as a settings page. One set less
/// safely than it starts says so, and one that was changed says who changed it and when.
/// Every change is the server's to allow, and is recorded in the audit log.
struct AdminPoliciesPage: View {
    @Environment(AdminModel.self) private var model

    var body: some View {
        if let policies = model.policies {
            if model.shown(AdminPolicy.allCases).isEmpty, !model.showsOrgName {
                ContentUnavailableView.search(text: model.filter)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .background(Brand.paper.ignoresSafeArea())
            } else {
                Form {
                    if model.showsOrgName { organisation }
                    section("Devices", AdminPolicy.devices, policies)
                    section("Sharing and Mail", AdminPolicy.sharing, policies)
                    section("Keeping and Access", AdminPolicy.keeping, policies)
                }
                .formStyle(.grouped)
                .scrollContentBackground(.hidden)
                .frame(maxWidth: 760)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.leading, 4)
                .foregroundStyle(Brand.text)
                .background(Brand.paper.ignoresSafeArea())
            }
        } else {
            ProgressView()
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(Brand.paper.ignoresSafeArea())
        }
    }

    /// The org's name, with the button that changes it for an Owner.
    private var organisation: some View {
        Section("Organisation") {
            LabeledContent {
                HStack(spacing: 10) {
                    Text(verbatim: model.orgName)
                        .foregroundStyle(Brand.text)
                        .textSelection(.enabled)
                    if model.renamesOrg {
                        Button("Rename…") { model.sheet = .renameOrg }
                            .controlSize(.small)
                    }
                }
            } label: {
                VStack(alignment: .leading, spacing: 3) {
                    Text(verbatim: AdminWords.orgName).font(.system(size: 13.5, weight: .medium))
                    Text(verbatim: AdminWords.aboutOrgName)
                        .font(.system(size: 12))
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
                .padding(.vertical, 2)
            }
        }
    }

    /// One of the page's groups, while what was typed finds any of its policies.
    @ViewBuilder
    private func section(_ title: LocalizedStringKey, _ group: [AdminPolicy], _ policies: AdminPolicies) -> some View {
        let found = model.shown(group)
        if !found.isEmpty {
            Section(title) {
                ForEach(found) { policy in
                    row(policy, policies)
                }
            }
        }
    }

    @ViewBuilder
    private func row(_ policy: AdminPolicy, _ policies: AdminPolicies) -> some View {
        let value = policies[policy]
        if case .on(let on) = value {
            Toggle(isOn: Binding(get: { on }, set: { on in Task { await model.set(policy, to: .on(on)) } })) {
                words(policy, value, policies)
            }
        } else {
            Picker(selection: Binding(get: { value }, set: { chosen in Task { await model.set(policy, to: chosen) } })) {
                ForEach(AdminRules.choices(for: policy, now: value), id: \.self) { choice in
                    Text(verbatim: AdminWords.value(choice, of: policy)).tag(choice)
                }
            } label: {
                words(policy, value, policies)
            }
        }
    }

    /// A policy's name and what it does; that it is less safe than it starts, where it is;
    /// and who last changed it.
    private func words(_ policy: AdminPolicy, _ value: AdminPolicyValue, _ policies: AdminPolicies) -> some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(verbatim: AdminWords.title(of: policy)).font(.system(size: 13.5, weight: .medium))
            Text(verbatim: AdminWords.about(policy))
                .font(.system(size: 12))
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            if AdminRules.lessSafe(policy, value) {
                Label("Less safe than the default.", systemImage: "exclamationmark.triangle.fill")
                    .font(.system(size: 12, weight: .semibold))
                    .foregroundStyle(AdminTone.look)
            }
            if let change = policies.change(of: policy) {
                Text(verbatim: AdminWords.changed(by: model.name(of: change.by), on: change.at))
                    .font(.system(size: 11.5))
                    .italic()
                    .foregroundStyle(.secondary)
            }
        }
        .padding(.vertical, 2)
    }
}
#endif
