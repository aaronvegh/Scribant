#if os(iOS)
import SwiftUI
import UIKit

/// The Mac's look on the iPhone and iPad (mocked in spikes/6-native-mac/iOS, approved by Aaron
/// on 2026-12-20): every app's list is the Mac's sidebar, in the org's colour with cream type,
/// under the app's name in the serif.

extension Font {
    /// The Mac's headings: the system's serif, bold.
    static func heading(_ size: CGFloat) -> Font {
        .system(size: size, weight: .bold, design: .serif)
    }
}

/// The top of every app's list, as the top of the Mac's sidebars: the app's mark and name, the
/// org under it, which is a menu of this device's orgs, the gold rule, how the org is doing while it
/// cannot be reached, and a field to filter the list by, where it has one.
struct ListTop: View {
    let app: ScribantApp
    var filter: Binding<String>?
    var filtering: LocalizedStringKey = "Filter"
    /// Whether the org under the name is the menu of this device's orgs. Not over the tabs,
    /// as Admin is on the iPhone: what the menu opens is shown under it.
    var choosesOrg = true
    @Environment(Org.self) private var org

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 12) {
                AppGlyph(app: app, size: 44)
                VStack(alignment: .leading, spacing: 2) {
                    Text(app.title)
                        .font(.heading(30))
                        .lineLimit(1)
                        .accessibilityAddTraits(.isHeader)
                    if choosesOrg { orgMenu } else { orgName(menu: false) }
                }
            }
            GoldRule()
            if OrgRules.unreachable(org.account), let status = OrgRules.status(of: org.account) {
                HStack(alignment: .firstTextBaseline, spacing: 6) {
                    Image(systemName: "icloud.slash")
                        .foregroundStyle(Brand.gold)
                        .accessibilityHidden(true)
                    Text(status)
                    Spacer(minLength: 0)
                }
                .font(.system(size: 14, weight: .medium))
                .padding(10)
                .background(.white.opacity(0.1), in: RoundedRectangle(cornerRadius: 10, style: .continuous))
                .accessibilityElement(children: .combine)
            }
            if let filter {
                HStack(spacing: 6) {
                    Image(systemName: "magnifyingglass").opacity(0.6).accessibilityHidden(true)
                    TextField(filtering, text: filter, prompt: Text(filtering).foregroundStyle(Brand.cream.opacity(0.55)))
                        .submitLabel(.search)
                    if !filter.wrappedValue.isEmpty {
                        Button("Clear", systemImage: "xmark.circle.fill") { filter.wrappedValue = "" }
                            .labelStyle(.iconOnly)
                            .buttonStyle(.plain)
                            .opacity(0.6)
                    }
                }
                .font(.system(size: 16))
                .padding(.horizontal, 10)
                .padding(.vertical, 9)
                .background(.white.opacity(0.12), in: RoundedRectangle(cornerRadius: 10, style: .continuous))
            }
        }
        .foregroundStyle(Brand.cream)
    }

    /// The org, as a menu of this device's orgs, with joining one more and Settings.
    private var orgMenu: some View {
        PhoneOrgMenu(home: app == .home) { orgName(menu: true) }
    }

    /// The org's mark and name, with the mark of a menu where it is one.
    private func orgName(menu: Bool) -> some View {
        HStack(spacing: 6) {
            OrgMark(org: org, size: 16)
            Text(org.name)
                .font(.system(size: 14, weight: .medium))
                .opacity(0.8)
                .lineLimit(1)
            if OrgRules.unreachable(org.account) {
                Image(systemName: "icloud.slash")
                    .font(.system(size: 11, weight: .semibold))
                    .foregroundStyle(Brand.gold)
                    .accessibilityHidden(true)
            }
            if menu {
                Image(systemName: "chevron.down")
                    .font(.system(size: 10, weight: .bold))
                    .opacity(0.6)
                    .accessibilityHidden(true)
            }
        }
    }
}

/// A page with a field to write in at its foot puts the keyboard away as Messages does: by
/// dragging the page down, or by a tap on it (Aaron, 2026-12-22).
struct PutsKeyboardAway: ViewModifier {
    func body(content: Content) -> some View {
        content
            .scrollDismissesKeyboard(.interactively)
            .background(TapsPutKeyboardAway())
    }
}

/// Marks what it is put behind as part of what is being written: a tap there, as on a name
/// offered for an "@", leaves the keyboard up (`PutsKeyboardAway`).
struct KeepsKeyboard: UIViewRepresentable {
    func makeUIView(context: Context) -> Area { Area() }
    func updateUIView(_ view: Area, context: Context) {}

    final class Area: UIView {
        /// Whether a touch is on one of these, anywhere in `page`.
        static func holds(_ touch: UITouch, in page: UIView) -> Bool {
            var waiting = [page]
            while let view = waiting.popLast() {
                if let area = view as? Area, area.bounds.contains(touch.location(in: area)) { return true }
                waiting.append(contentsOf: view.subviews)
            }
            return false
        }
    }
}

/// Hears a tap anywhere on the page it is put behind, and has what is being written in give up
/// the keyboard. The tap still does whatever else it does: a button under it is pressed. A tap
/// in a field, which asks for the keyboard, is left alone, and so is one on what stands with
/// the field (`KeepsKeyboard`). It listens on the page's own view,
/// since a tap on words that can be selected, or on a page too short to scroll, reaches no
/// gesture of SwiftUI's.
private struct TapsPutKeyboardAway: UIViewRepresentable {
    func makeUIView(context: Context) -> Listener { Listener() }
    func updateUIView(_ view: Listener, context: Context) {}

    final class Listener: UIView, UIGestureRecognizerDelegate {
        private var tap: UITapGestureRecognizer?
        private weak var listening: UIView?

        override func didMoveToWindow() {
            super.didMoveToWindow()
            if let tap, let listening { listening.removeGestureRecognizer(tap) }
            tap = nil
            guard window != nil, let page else { return }
            let tap = UITapGestureRecognizer(target: self, action: #selector(tapped))
            tap.cancelsTouchesInView = false
            tap.delegate = self
            page.addGestureRecognizer(tap)
            self.tap = tap
            listening = page
        }

        /// The view of the screen this is in: the nearest one a view controller owns.
        private var page: UIView? {
            var view = superview
            while let here = view {
                if here.next is UIViewController { return here }
                view = here.superview
            }
            return nil
        }

        @objc private func tapped() {
            listening?.endEditing(true)
        }

        func gestureRecognizer(_ recognizer: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
            // Not in a field: the tap there is for the keyboard. Words that can only be selected
            // are text views too, and are no field.
            var view = touch.view
            while let here = view {
                if here is UITextField || (here as? UITextView)?.isEditable == true || here.isFirstResponder { return false }
                view = here.superview
            }
            if let listening, KeepsKeyboard.Area.holds(touch, in: listening) { return false }
            return true
        }

        func gestureRecognizer(_ recognizer: UIGestureRecognizer, shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer) -> Bool {
            true
        }
    }
}

/// The Mac's sidebar: the org's colour, cream type, and a dark scheme over it.
struct SidebarLook: ViewModifier {
    @OrgSidebarColour private var colour

    func body(content: Content) -> some View {
        content
            .scrollContentBackground(.hidden)
            .background(colour.fill.ignoresSafeArea())
            .foregroundStyle(Brand.cream)
            .environment(\.colorScheme, .dark)
    }
}

/// The apps as a segmented control on Liquid Glass at the foot of the iPad's sidebar, Admin
/// among them for who has it, with Search beside it, an app of its own: cream marks, and the
/// chosen app on a cream pill that slides between them (approved by Aaron on 2026-12-20, over
/// a strip of the apps' marks and the system's control).
/// Nothing on the iPhone, where the tab bar does this.
struct AppSwitcher: View {
    @Environment(PhoneApps.self) private var apps
    @Environment(Org.self) private var org
    @OrgSidebarColour private var colour
    @Namespace private var chosen

    var body: some View {
        GlassEffectContainer(spacing: 10) {
            HStack(spacing: 10) {
                HStack(spacing: 2) {
                    // Admin is the sixth, for who holds an org role in the org (spec 10.1).
                    ForEach(AdminRules.apps(PhoneApps.order, for: org.names.orgRoles)) { app in
                        segment(app)
                    }
                }
                .padding(4)
                // The pill slides to the app chosen, under that app as it comes.
                .animation(.snappy, value: apps.app)
                .glassEffect(.regular.tint(.white.opacity(0.16)).interactive(), in: .capsule)
                .accessibilityElement(children: .contain)
                .accessibilityLabel("Apps")

                // Search, an app of its own on the iPad, chosen as the others are.
                let searching = apps.app == .search
                Button("Search", systemImage: "magnifyingglass") {
                    apps.app = .search
                }
                .labelStyle(.iconOnly)
                .font(.system(size: 17, weight: .semibold))
                .foregroundStyle(searching ? Brand.pressed : Brand.cream)
                .frame(width: 44, height: 44)
                .background {
                    if searching { Circle().fill(Brand.cream).padding(4) }
                }
                .contentShape(Circle())
                .buttonStyle(.plain)
                .glassEffect(.regular.tint(.white.opacity(0.16)).interactive(), in: .circle)
                .accessibilityAddTraits(searching ? .isSelected : [])
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 12)
        .background(colour.foot.ignoresSafeArea(edges: .bottom))
        .overlay(alignment: .top) { Rectangle().fill(Brand.cream.opacity(0.1)).frame(height: 1) }
        .environment(\.colorScheme, .dark)
    }

    private func segment(_ app: ScribantApp) -> some View {
        let selected = app == apps.app
        // Not in an animation: the shell brings the app in (PhoneShell), and an app made in
        // an animation fades in part by part, over white.
        return Button {
            apps.app = app
        } label: {
            Image(systemName: app.symbol)
                .font(.system(size: 16, weight: .semibold))
                .foregroundStyle(selected ? Brand.pressed : Brand.cream)
                .frame(maxWidth: .infinity, minHeight: 36)
                .background {
                    if selected {
                        Capsule().fill(Brand.cream).matchedGeometryEffect(id: "chosen", in: chosen)
                    }
                }
                .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(app.title)
        .accessibilityAddTraits(selected ? .isSelected : [])
    }
}
#endif
