import SwiftUI

/// Whether a place a window shows is on this Mac (decision 0184): a channel, a folder, a list
/// or something opened, which the Mac keeps once it has been opened. The core says so through
/// its `holding` query, which also opens the place.
struct Holding: Decodable, Equatable {
    struct State: Decodable, Equatable {
        /// `held`, `getting`, `missing` or `unavailable`.
        let kind: String
        /// While getting: how much has come, and of how much once the server has said.
        var received: Int?
        var total: Int?
    }

    let name: String?
    let state: State

    /// How far it has come, while it is arriving.
    var getting: (received: Int, total: Int?)? {
        state.kind == "getting" ? (state.received ?? 0, state.total) : nil
    }

    /// Not on this Mac, and the Mac is offline.
    var missing: Bool { state.kind == "missing" }

    /// The query for the place `id`.
    static func query(_ id: String) -> [String: Any] { ["kind": "holding", "id": id] }
}

/// The strip under the title bar, in a space of its own, while something's newest messages or
/// files arrive: what, how many have come, and how many there are, as the org's first sync
/// shows it (decision 0172).
struct GettingLine: View {
    let what: String
    let received: Int
    let total: Int?

    var body: some View {
        HStack(spacing: 10) {
            ProgressView().controlSize(.small)
            Text("Getting \(what)…").fontWeight(.medium)
            if let total, total > 0 {
                ProgressView(value: Double(min(received, total)), total: Double(total))
                    .progressViewStyle(.linear)
                    .frame(maxWidth: 220)
                Text("\(received) of \(total)").monospacedDigit().foregroundStyle(.secondary)
            }
            Spacer(minLength: 0)
        }
        .font(.system(size: 12))
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .background(Brand.paperShade, in: RoundedRectangle(cornerRadius: 9, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 9, style: .continuous).strokeBorder(Brand.line))
        .padding(.horizontal, 16)
        .padding(.top, 12)
        .padding(.bottom, 4)
        .accessibilityElement(children: .combine)
    }
}

/// What shows in place of something the Mac does not keep, while it is offline.
struct NotHere: View {
    let name: String
    let why: String

    var body: some View {
        VStack(spacing: 10) {
            Image(systemName: "icloud.slash")
                .font(.system(size: 34, weight: .regular))
                .foregroundStyle(.secondary)
            Text(verbatim: ThisDevice.says(mac: String(localized: "\(name) isn’t on this Mac"), pad: String(localized: "\(name) isn’t on this iPad"), phone: String(localized: "\(name) isn’t on this iPhone")))
                .font(.system(size: 17, weight: .semibold, design: .serif))
            Text(why)
                .font(.system(size: 13))
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.center)
                .frame(maxWidth: 360)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .accessibilityElement(children: .combine)
    }
}

extension View {
    /// Shows, for the place `holding` describes, the Getting line under the title bar while it
    /// arrives, and `NotHere` in place of the content while it is missing offline.
    func holding(_ holding: Holding?, what: String, why: String) -> some View {
        safeAreaInset(edge: .top, spacing: 0) {
            if let getting = holding?.getting {
                GettingLine(what: what, received: getting.received, total: getting.total)
            }
        }
        .overlay {
            if holding?.missing == true {
                NotHere(name: what, why: why).background(Brand.paper)
            }
        }
    }
}
