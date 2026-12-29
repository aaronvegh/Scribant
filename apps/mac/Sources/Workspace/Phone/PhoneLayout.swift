#if os(iOS)
import SwiftUI

/// How a window lays an app out, by the room it has (Aaron, 2026-12-22):
///
/// - `stack`: a compact width, as an iPhone's or the iPhone Duo's outer display. One screen
///   at a time, under the tab bar of the apps.
/// - `wide`: a regular width without room for three columns, as the iPhone Duo open, or an
///   iPad upright or sharing its screen. The app's sidebar, with the apps' switcher at its
///   foot, and one column beside it: what is opened in that column is pushed over its list.
/// - `columns`: room for the iPad's columns, the list and what is open side by side.
enum PhoneLayout: Equatable {
    case stack, wide, columns

    /// The width from which the sidebar, a list and what is open fit side by side: 280, 360
    /// and a page of 360 at the least.
    static let columnsFrom: CGFloat = 1000

    /// A window's layout. An iPhone never has the columns: its inner display, open, is the
    /// wide layout on its side too.
    static func of(size: UserInterfaceSizeClass?, width: CGFloat) -> Self {
        if size == .compact { return .stack }
        if UIDevice.current.userInterfaceIdiom == .phone || width < columnsFrom { return .wide }
        return .columns
    }

    /// Whether what is opened is pushed over its list, not shown beside it.
    var pushes: Bool { self != .columns }

    /// Whether the app has a sidebar, with the apps' switcher.
    var sidebar: Bool { self != .stack }
}

extension EnvironmentValues {
    /// The window's layout, which the shell sets. A screen shown over Search's results is
    /// told `stack`, as it is pushed there.
    @Entry var phoneLayout = PhoneLayout.stack
}

/// An app's sidebar in the wide layout: the apps' switcher at its foot, always in sight, and
/// the same width in every app, so that the switcher keeps its place from one app to the next.
struct WideSidebar: ViewModifier {
    func body(content: Content) -> some View {
        content
            .safeAreaInset(edge: .bottom, spacing: 0) { AppSwitcher() }
            .toolbar(removing: .sidebarToggle)
            .navigationSplitViewColumnWidth(min: 260, ideal: 290, max: 320)
    }
}
#endif
