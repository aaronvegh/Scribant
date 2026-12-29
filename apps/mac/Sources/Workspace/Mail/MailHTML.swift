import SwiftUI
import WebKit

/// Mail from outside as its sender wrote it (decisions 0098, 0100): the HTML the server
/// sanitised, in a web view where nothing runs and nothing loads but what Mail hands it.
/// Remote images come through the server, and only when the person asked for them; links open
/// outside the app.
enum MailHTML {
    /// How the server writes the source of a remote image, and of one the item attaches:
    /// stored mail holds these, so they keep the product's first name.
    static let remoteSource = "coldline-remote:"
    static let attachedSource = "coldline-attachment:"
    /// The two as the schemes the web view asks Mail for.
    static let remote = String(remoteSource.dropLast())
    static let attached = String(attachedSource.dropLast())

    /// The domain of an address, lowercased.
    static func domain(of address: String) -> String {
        (address.split(separator: "@").last.map(String.init) ?? address).lowercased()
    }

    /// Whether the sender chose colours of their own. Such mail was written for a light page,
    /// and is shown on one whatever the window's appearance.
    static func setsColours(_ html: String) -> Bool {
        let html = html.lowercased()
        return html.contains("color") || html.contains("background")
    }

    /// The page the web view shows: the sender's HTML in the app's type and colours. The
    /// policy lets nothing run and nothing load but images from the two sources above; while
    /// remote images are held back, they take no room on the page.
    static func document(_ html: String, textSize: Double, dark: Bool, images: Bool = false) -> String {
        let text = dark ? "#F2EBDD" : "#1B1414"
        let link = dark ? "#9DBBF2" : "#1E4E9C"
        let line = dark ? "#3A3130" : "#E6DFCF"
        return """
        <!doctype html><html><head><meta charset="utf-8">
        <meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src \(remote): \(attached): data:; style-src 'unsafe-inline'">
        <style>
        :root { color-scheme: \(dark ? "dark" : "light"); }
        html, body { margin: 0; padding: 0; background: transparent; }
        body { display: flow-root; font: \(textSize)px/1.5 -apple-system, sans-serif; color: \(text); overflow-wrap: anywhere; }
        a { color: \(link); }
        img { max-width: 100%; height: auto; }
        \(images ? "" : "img[src^=\"\(remote):\"] { display: none; }")
        table { max-width: 100%; }
        pre { white-space: pre-wrap; }
        blockquote { margin: 0.6em 0; padding-left: 0.9em; border-left: 3px solid \(line); }
        </style></head><body>\(html)</body></html>
        """
    }

    /// What blocks every load from the network. Images from the two sources go to Mail, which
    /// answers them itself.
    /// One rule for each source let through: WebKit's filters take no `a|b`, and a list with
    /// one in it is refused whole.
    static let rules = """
    [{"trigger": {"url-filter": ".*"}, "action": {"type": "block"}},
     {"trigger": {"url-filter": "^\(remote):"}, "action": {"type": "ignore-previous-rules"}},
     {"trigger": {"url-filter": "^\(attached):"}, "action": {"type": "ignore-previous-rules"}},
     {"trigger": {"url-filter": "^about:"}, "action": {"type": "ignore-previous-rules"}},
     {"trigger": {"url-filter": "^data:"}, "action": {"type": "ignore-previous-rules"}}]
    """

    /// A link the person may follow: to the web, or to write mail.
    static func followable(_ url: URL) -> Bool {
        ["http", "https", "mailto"].contains(url.scheme?.lowercased() ?? "")
    }
}

/// Answers the web view's requests for images, through Mail: nothing else is fetched.
final class MailImages: NSObject, WKURLSchemeHandler {
    /// An image's bytes and media type, or a failure when it may not be shown.
    typealias Fetch = (URL) async throws -> (Data, String)

    var fetch: Fetch
    private var running: [ObjectIdentifier: Task<Void, Never>] = [:]

    init(fetch: @escaping Fetch) {
        self.fetch = fetch
    }

    func webView(_ webView: WKWebView, start task: any WKURLSchemeTask) {
        let id = ObjectIdentifier(task)
        guard let url = task.request.url else {
            task.didFailWithError(URLError(.badURL))
            return
        }
        running[id] = Task {
            do {
                let (data, type) = try await fetch(url)
                // Once stopped, a task must be told nothing more.
                guard running[id] != nil else { return }
                guard type.lowercased().hasPrefix("image/") else { throw URLError(.cannotDecodeContentData) }
                task.didReceive(URLResponse(url: url, mimeType: type, expectedContentLength: data.count, textEncodingName: nil))
                task.didReceive(data)
                task.didFinish()
            } catch {
                guard running[id] != nil else { return }
                task.didFailWithError(error)
            }
            running[id] = nil
        }
    }

    func webView(_ webView: WKWebView, stop task: any WKURLSchemeTask) {
        running.removeValue(forKey: ObjectIdentifier(task))?.cancel()
    }
}

#if os(macOS)
/// A web view that leaves scrolling to the page it sits on: it is as tall as what it shows.
final class MailWebView: WKWebView {
    override func scrollWheel(with event: NSEvent) {
        nextResponder?.scrollWheel(with: event)
    }
}

/// An item's HTML on the page, as tall as it is.
struct MailHTMLView: NSViewRepresentable {
    /// The page, from `MailHTML.document`.
    let page: String
    /// Changes when the page is to be shown again: when images are let through.
    let version: Int
    let fetch: MailImages.Fetch
    @Binding var height: CGFloat

    func makeCoordinator() -> Coordinator { Coordinator(height: $height, fetch: fetch) }

    func makeNSView(context: Context) -> MailWebView {
        let view = MailHTML.makeView(images: context.coordinator.images)
        view.navigationDelegate = context.coordinator
        view.postsFrameChangedNotifications = true
        context.coordinator.observe(view)
        return view
    }

    func updateNSView(_ view: MailWebView, context: Context) {
        context.coordinator.images.fetch = fetch
        context.coordinator.show(page, version: version, in: view)
    }

    final class Coordinator: NSObject, WKNavigationDelegate {
        let images: MailImages
        private var height: Binding<CGFloat>
        private var shown: (page: String, version: Int)?
        private var width: CGFloat = 0
        private var observer: (any NSObjectProtocol)?

        init(height: Binding<CGFloat>, fetch: @escaping MailImages.Fetch) {
            self.height = height
            images = MailImages(fetch: fetch)
        }

        func show(_ page: String, version: Int, in view: MailWebView) {
            guard shown?.page != page || shown?.version != version else { return }
            shown = (page, version)
            Task {
                guard await MailHTML.block(in: view), shown?.page == page, shown?.version == version else { return }
                view.loadHTMLString(page, baseURL: nil)
            }
        }

        /// The page is laid out again when the view's width changes, so it is measured again.
        func observe(_ view: MailWebView) {
            observer = NotificationCenter.default.addObserver(forName: NSView.frameDidChangeNotification, object: view, queue: .main) { [weak self, weak view] _ in
                MainActor.assumeIsolated {
                    guard let self, let view, abs(view.frame.width - self.width) > 0.5 else { return }
                    self.width = view.frame.width
                    self.measure(view)
                }
            }
        }

        func measure(_ view: WKWebView) {
            Task {
                if let tall = try? await MailHTML.height(of: view), abs(tall - height.wrappedValue) > 0.5 {
                    height.wrappedValue = tall
                }
            }
        }

        func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
            measure(webView)
            // Images that arrive later make the page taller.
            Task {
                try? await Task.sleep(for: .milliseconds(600))
                measure(webView)
            }
        }

        func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction) async -> WKNavigationActionPolicy {
            MailHTML.policy(for: action.request.url, clicked: action.navigationType == .linkActivated) { NSWorkspace.shared.open($0) }
        }
    }
}

#else
/// An item's HTML on the page, as tall as it is: the page around it scrolls, not the view.
struct MailHTMLView: UIViewRepresentable {
    /// The page, from `MailHTML.document`.
    let page: String
    /// Changes when the page is to be shown again: when images are let through.
    let version: Int
    let fetch: MailImages.Fetch
    @Binding var height: CGFloat

    func makeCoordinator() -> Coordinator { Coordinator(height: $height, fetch: fetch) }

    func makeUIView(context: Context) -> WKWebView {
        let view = MailHTML.makeView(images: context.coordinator.images)
        view.navigationDelegate = context.coordinator
        context.coordinator.observe(view)
        return view
    }

    func updateUIView(_ view: WKWebView, context: Context) {
        context.coordinator.images.fetch = fetch
        context.coordinator.show(page, version: version, in: view)
    }

    final class Coordinator: NSObject, WKNavigationDelegate {
        let images: MailImages
        private var height: Binding<CGFloat>
        private var shown: (page: String, version: Int)?
        private var width: CGFloat = 0
        private var observation: NSKeyValueObservation?

        init(height: Binding<CGFloat>, fetch: @escaping MailImages.Fetch) {
            self.height = height
            images = MailImages(fetch: fetch)
        }

        func show(_ page: String, version: Int, in view: WKWebView) {
            guard shown?.page != page || shown?.version != version else { return }
            shown = (page, version)
            Task {
                guard await MailHTML.block(in: view), shown?.page == page, shown?.version == version else { return }
                view.loadHTMLString(page, baseURL: nil)
            }
        }

        /// The page is laid out again when the view's width changes, so it is measured again.
        func observe(_ view: WKWebView) {
            observation = view.observe(\.bounds, options: [.new]) { [weak self] view, _ in
                MainActor.assumeIsolated {
                    guard let self, abs(view.bounds.width - self.width) > 0.5 else { return }
                    self.width = view.bounds.width
                    self.measure(view)
                }
            }
        }

        func measure(_ view: WKWebView) {
            Task {
                if let tall = try? await MailHTML.height(of: view), abs(tall - height.wrappedValue) > 0.5 {
                    height.wrappedValue = tall
                }
            }
        }

        func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
            measure(webView)
            // Images that arrive later make the page taller.
            Task {
                try? await Task.sleep(for: .milliseconds(600))
                measure(webView)
            }
        }

        func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction) async -> WKNavigationActionPolicy {
            MailHTML.policy(for: action.request.url, clicked: action.navigationType == .linkActivated) { UIApplication.shared.open($0) }
        }
    }
}
#endif
extension MailHTML {
#if os(iOS)
    /// A web view for mail: scripts in the page do not run, nothing is kept, and the two
    /// image sources go to `images`. It does not scroll: the conversation around it does.
    static func makeView(images: MailImages) -> WKWebView {
        let configuration = WKWebViewConfiguration()
        configuration.defaultWebpagePreferences.allowsContentJavaScript = false
        configuration.websiteDataStore = .nonPersistent()
        configuration.dataDetectorTypes = []
        configuration.setURLSchemeHandler(images, forURLScheme: remote)
        configuration.setURLSchemeHandler(images, forURLScheme: attached)
        let view = WKWebView(frame: .zero, configuration: configuration)
        view.isOpaque = false
        view.backgroundColor = .clear
        view.scrollView.backgroundColor = .clear
        view.scrollView.isScrollEnabled = false
        view.scrollView.bounces = false
        view.allowsBackForwardNavigationGestures = false
        view.allowsLinkPreview = false
        return view
    }
#endif
#if os(macOS)
    /// A web view for mail: scripts in the page do not run, nothing is kept, and the two
    /// image sources go to `images`.
    static func makeView(images: MailImages) -> MailWebView {
        let configuration = WKWebViewConfiguration()
        configuration.defaultWebpagePreferences.allowsContentJavaScript = false
        configuration.websiteDataStore = .nonPersistent()
        configuration.setURLSchemeHandler(images, forURLScheme: remote)
        configuration.setURLSchemeHandler(images, forURLScheme: attached)
        let view = MailWebView(frame: .zero, configuration: configuration)
        view.underPageBackgroundColor = .clear
        view.setValue(false, forKey: "drawsBackground")
        view.allowsMagnification = false
        view.allowsBackForwardNavigationGestures = false
        return view
    }

#endif
    /// Puts the rules that block the network on a view. Whether they are on it: a view
    /// without them is shown no mail.
    static func block(in view: WKWebView) async -> Bool {
        guard let store = WKContentRuleListStore.default(),
              let list = try? await store.compileContentRuleList(forIdentifier: "mail-blocks-the-network", encodedContentRuleList: rules)
        else { return false }
        view.configuration.userContentController.removeAllContentRuleLists()
        view.configuration.userContentController.add(list)
        return true
    }

    /// How tall the page is, as laid out at the view's width.
    static func height(of view: WKWebView) async throws -> CGFloat {
        // The body's own height: the document's is never less than the view's.
        let value = try await view.evaluateJavaScript("Math.ceil(document.body.getBoundingClientRect().height)")
        return CGFloat((value as? NSNumber)?.doubleValue ?? 0)
    }

    /// Whether the web view may go somewhere. It shows the page it is given and nothing else:
    /// a link the person clicks is handed to `open` when it may be followed, and never shown
    /// in place of the mail.
    static func policy(for url: URL?, clicked: Bool, open: (URL) -> Void) -> WKNavigationActionPolicy {
        if clicked {
            if let url, followable(url) { open(url) }
            return .cancel
        }
        return url?.scheme == "about" ? .allow : .cancel
    }
}
