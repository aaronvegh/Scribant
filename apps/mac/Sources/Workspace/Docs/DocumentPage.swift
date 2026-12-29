#if os(macOS)
import AppKit
#else
import UIKit
#endif
import SwiftUI
import UniformTypeIdentifiers
import WebKit

/// The window's own colours and fonts, as the custom properties the page's styles read, so
/// that the page is of a piece with the window round it (decision 0178).
enum DocumentLook {
    #if os(macOS)
    static func properties(_ appearance: NSAppearance? = nil) -> [String: String] {
        let appearance = appearance ?? NSApp?.effectiveAppearance ?? NSAppearance(named: .aqua) ?? NSAppearance.currentDrawing()
        func colour(_ colour: Color, alpha: Double = 1) -> String {
            var written = ""
            appearance.performAsCurrentDrawingAppearance {
                let resolved = NSColor(colour).usingColorSpace(.sRGB) ?? .black
                let parts = [resolved.redComponent, resolved.greenComponent, resolved.blueComponent].map { String(Int(($0 * 255).rounded())) }
                written = "rgb(\(parts.joined(separator: " ")) / \(alpha))"
            }
            return written
        }
        return look(colour)
    }
    #else
    static func properties(_ traits: UITraitCollection = .current) -> [String: String] {
        func colour(_ colour: Color, alpha: Double = 1) -> String {
            var (red, green, blue, opacity): (CGFloat, CGFloat, CGFloat, CGFloat) = (0, 0, 0, 0)
            UIColor(colour).resolvedColor(with: traits).getRed(&red, green: &green, blue: &blue, alpha: &opacity)
            let parts = [red, green, blue].map { String(Int((min(max($0, 0), 1) * 255).rounded())) }
            return "rgb(\(parts.joined(separator: " ")) / \(alpha))"
        }
        return look(colour)
    }
    #endif

    // The touch idiom's sizes on the iPhone and iPad (decision 0132), the Mac's on the Mac.
    #if os(macOS)
    private static let bodySize = "15.3px"
    private static let smallSize = "13px"
    private static let titleSize = "28px"
    #else
    private static let bodySize = "18px"
    private static let smallSize = "15px"
    private static let titleSize = "30px"
    #endif

    /// The page's properties, with each colour written as `colour` writes it.
    private static func look(_ write: (Color, Double) -> String) -> [String: String] {
        func colour(_ value: Color, alpha: Double = 1) -> String { write(value, alpha) }
        return [
            "--cl-workspace": colour(Brand.paper),
            "--cl-tile": colour(Brand.paper),
            "--cl-ink": colour(Brand.text),
            "--cl-muted": colour(Brand.text, alpha: 0.62),
            "--cl-faint": colour(Brand.text, alpha: 0.42),
            "--cl-border": colour(Brand.line),
            "--cl-separator": colour(Brand.line),
            "--cl-accent": colour(Brand.tint),
            "--cl-highlight": colour(Brand.gold, alpha: 0.28),
            "--cl-highlight-line": colour(Brand.gold),
            // The words in the system's reading face, as the mock set them; the rest in its own.
            "--cl-heading-font": "ui-serif, 'New York', Georgia, serif",
            "--cl-body-font": "-apple-system, system-ui, sans-serif",
            "--cl-mono-font": "ui-monospace, Menlo, monospace",
            "--cl-body-size": bodySize,
            "--cl-small-size": smallSize,
            "--cl-title-size": titleSize,
            "--cl-heading-weight": "700",
            "--cl-letter-spacing": "0",
        ].merging(Brand.people.indices.flatMap { index in
            // People's colours, the window's own, in the page's glyph slots (`person(_:)`).
            [("--cl-glyph-\(slots[index])", colour(Brand.people[index].fill)),
             ("--cl-glyph-\(slots[index])-text", colour(Brand.people[index].text))]
        }, uniquingKeysWith: { first, _ in first })
    }

    /// The page's glyph colours that hold people's, one for each of `Brand.people`, in order:
    /// the first of the page's `GLYPH_COLORS`.
    private static let slots = ["slate", "teal", "blue", "violet", "orange", "pink", "green"]

    /// The page's glyph slot holding the person's colour, so that the page draws them as the
    /// window does.
    static func person(_ id: String) -> String {
        slots[Brand.person(id)]
    }
}

/// Where the page's files are: built from the web editor (`pnpm --filter @scribant/client
/// build:document`) and put in the app's bundle by `apps/mac/build.sh`. A developer may name
/// another folder with `SCRIBANT_DOCUMENT_PAGE`.
enum DocumentPageFiles {
    static let scheme = "docs-page"
    static let pictures = "docs-file"
    static let address = URL(string: "\(scheme)://app/document.html")

    static func folder(_ environment: [String: String] = ProcessInfo.processInfo.environment) -> URL? {
        let folder = environment["SCRIBANT_DOCUMENT_PAGE"].map { URL(fileURLWithPath: $0, isDirectory: true) } ?? Bundle.main.resourceURL?.appending(path: "document", directoryHint: .isDirectory)
        guard let folder, FileManager.default.fileExists(atPath: folder.appending(path: "document.html").path) else { return nil }
        return folder
    }

    /// The file a page's address names, inside the folder and nowhere else.
    static func file(for url: URL, in folder: URL) -> URL? {
        guard url.scheme == scheme, url.host() == "app" else { return nil }
        let wanted = folder.appending(path: url.path(percentEncoded: false)).standardizedFileURL
        let root = folder.standardizedFileURL.path
        guard wanted.path.hasPrefix(root.hasSuffix("/") ? root : root + "/") else { return nil }
        return wanted
    }

    static func mediaType(of file: URL) -> String {
        switch file.pathExtension.lowercased() {
        case "html": "text/html"
        case "js": "text/javascript"
        case "css": "text/css"
        case "woff2": "font/woff2"
        case "svg": "image/svg+xml"
        case "json": "application/json"
        default: UTType(filenameExtension: file.pathExtension)?.preferredMIMEType ?? "application/octet-stream"
        }
    }

    /// The file a picture's address names: `docs-file://file/<id>`.
    static func picture(_ url: URL) -> String? {
        guard url.scheme == pictures, url.host() == "file" else { return nil }
        let id = url.path(percentEncoded: false).dropFirst()
        return id.isEmpty || id.contains("/") ? nil : String(id)
    }

    /// The page loads its own files and the document's pictures, and nothing from a network.
    static let rules = """
    [{"trigger": {"url-filter": ".*"}, "action": {"type": "block"}},
     {"trigger": {"url-filter": "^\(scheme):"}, "action": {"type": "ignore-previous-rules"}},
     {"trigger": {"url-filter": "^\(pictures):"}, "action": {"type": "ignore-previous-rules"}},
     {"trigger": {"url-filter": "^about:"}, "action": {"type": "ignore-previous-rules"}},
     {"trigger": {"url-filter": "^data:"}, "action": {"type": "ignore-previous-rules"}},
     {"trigger": {"url-filter": "^blob:"}, "action": {"type": "ignore-previous-rules"}}]
    """
}

#if os(macOS)
/// A document's web view. Picture files dropped on it are the window's to take: they are
/// uploaded beside the document and put in the words where they were dropped. Anything else
/// dropped is the page's own, as text is.
final class DocumentWebView: WKWebView {
    /// Whether pictures can be dropped now.
    var takesPictures: () -> Bool = { false }
    var dropped: ([URL], CGPoint) -> Void = { _, _ in }

    private func pictures(_ sender: any NSDraggingInfo) -> [URL] {
        guard takesPictures() else { return [] }
        let urls = sender.draggingPasteboard.readObjects(forClasses: [NSURL.self], options: [.urlReadingFileURLsOnly: true]) as? [URL] ?? []
        return DocumentRules.pictures(among: urls)
    }

    override func draggingEntered(_ sender: any NSDraggingInfo) -> NSDragOperation {
        pictures(sender).isEmpty ? super.draggingEntered(sender) : .copy
    }

    override func draggingUpdated(_ sender: any NSDraggingInfo) -> NSDragOperation {
        pictures(sender).isEmpty ? super.draggingUpdated(sender) : .copy
    }

    override func performDragOperation(_ sender: any NSDraggingInfo) -> Bool {
        let found = pictures(sender)
        guard !found.isEmpty else { return super.performDragOperation(sender) }
        // The page's coordinates run down from its top left, as the view's do.
        let point = convert(sender.draggingLocation, from: nil)
        dropped(found, CGPoint(x: point.x, y: isFlipped ? point.y : bounds.height - point.y))
        return true
    }
}
#else
/// A document's web view. On the iPhone and iPad pictures are put in from the formatting
/// bar's Picture button, not dropped.
final class DocumentWebView: WKWebView {
    var takesPictures: () -> Bool = { false }
    var dropped: ([URL], CGPoint) -> Void = { _, _ in }
}
#endif

/// The web view a document's page is in, and what passes between the page and the window's
/// model: the page posts messages, and the model's are handed to the page's `receive`.
final class DocumentPageHost: NSObject, WKNavigationDelegate {
    let view: DocumentWebView
    private weak var model: (any DocumentPageOwner)?
    private let folder: URL?
    private var running: [ObjectIdentifier: Task<Void, Never>] = [:]
    /// What the model said before the page was loaded.
    private var loaded = false

    /// The page's messages and its requests for files reach the host through this, which the
    /// web view may keep: it holds the host weakly, so the window can let both go. A view's
    /// configuration must have it before the view, and so before the host, is made.
    private final class Relay: NSObject, WKScriptMessageHandler, WKURLSchemeHandler {
        weak var host: DocumentPageHost?

        func userContentController(_ controller: WKUserContentController, didReceive message: WKScriptMessage) {
            host?.userContentController(controller, didReceive: message)
        }

        func webView(_ webView: WKWebView, start task: any WKURLSchemeTask) {
            guard let host else {
                task.didFailWithError(URLError(.cancelled))
                return
            }
            host.webView(webView, start: task)
        }

        func webView(_ webView: WKWebView, stop task: any WKURLSchemeTask) {
            host?.webView(webView, stop: task)
        }
    }

    init(model: any DocumentPageOwner) {
        self.model = model
        folder = DocumentPageFiles.folder()
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = .nonPersistent()
        let relay = Relay()
        configuration.userContentController.add(relay, name: "document")
        // A page that breaks says so, and the window says why in its place: never a blank page.
        configuration.userContentController.addUserScript(WKUserScript(source: Self.watchForFaults, injectionTime: .atDocumentStart, forMainFrameOnly: true))
        configuration.setURLSchemeHandler(relay, forURLScheme: DocumentPageFiles.scheme)
        configuration.setURLSchemeHandler(relay, forURLScheme: DocumentPageFiles.pictures)
        view = DocumentWebView(frame: .zero, configuration: configuration)
        super.init()
        relay.host = self
        view.takesPictures = { [weak model] in model?.takesPictures ?? false }
        view.dropped = { [weak model] urls, point in model?.dropPictures(urls, at: point) }
        view.navigationDelegate = self
        view.allowsBackForwardNavigationGestures = false
        #if os(macOS)
        view.underPageBackgroundColor = NSColor(Brand.paper)
        view.allowsMagnification = false
        view.setAccessibilityLabel(String(localized: "Document"))
        #else
        // The page is the screen's paper, under the words and past their ends; the keyboard
        // goes as the page is dragged down, as in Notes.
        view.underPageBackgroundColor = UIColor(Brand.paper)
        view.isOpaque = false
        view.backgroundColor = UIColor(Brand.paper)
        view.scrollView.backgroundColor = UIColor(Brand.paper)
        view.scrollView.keyboardDismissMode = .interactive
        view.accessibilityLabel = String(localized: "Document")
        #endif
        #if DEBUG
        view.isInspectable = true
        #endif
        model.pageHost = self
        model.toPage = { [weak self] in self?.send($0) }
    }

    func load() {
        guard !loaded else { return }
        loaded = true
        guard folder != nil, let address = DocumentPageFiles.address else {
            model?.failure = String(localized: "This build of the app has no editor in it.")
            return
        }
        Task {
            // Without its rules the page is not loaded: it would be free to ask a network.
            do {
                guard let store = WKContentRuleListStore.default(),
                      let list = try await store.compileContentRuleList(forIdentifier: "a-document-loads-nothing-from-a-network", encodedContentRuleList: DocumentPageFiles.rules)
                else { throw URLError(.cannotLoadFromNetwork) }
                view.configuration.userContentController.add(list)
                view.load(URLRequest(url: address))
            } catch {
                model?.failure = String(localized: "The editor could not be made safe to load.")
            }
        }
    }

    /// The window closed.
    func end() {
        // Only if this is still the window's page: a new one may have taken its place.
        if model?.pageHost === self {
            model?.toPage = nil
            model?.pageHost = nil
        }
        view.configuration.userContentController.removeScriptMessageHandler(forName: "document")
        view.stopLoading()
        running.values.forEach { $0.cancel() }
        running = [:]
    }

    private func send(_ message: [String: Any]) {
        view.callAsyncJavaScript("window.nativeDocument && window.nativeDocument.receive(message)", arguments: ["message": message], in: nil, in: .page) { _ in }
    }

    func userContentController(_ controller: WKUserContentController, didReceive message: WKScriptMessage) {
        guard message.frameInfo.isMainFrame, let body = message.body as? [String: Any] else { return }
        if body["kind"] as? String == "broke" {
            let why = (body["message"] as? String ?? "").prefix(300)
            FileHandle.standardError.write(Data("the document's page broke: \(why)\n".utf8))
            model?.failure = String(localized: "The editor stopped: \(String(why))")
            return
        }
        model?.received(body)
    }

    /// Run before the page's own script: what the page does not catch is told to the window.
    private static let watchForFaults = """
    (() => {
      const tell = (message) => window.webkit.messageHandlers.document.postMessage({ kind: "broke", message: String(message) });
      window.addEventListener("error", (event) => tell(event.message + (event.filename ? " (" + event.filename.split("/").pop() + ":" + event.lineno + ")" : "")));
      window.addEventListener("unhandledrejection", (event) => tell(event.reason && event.reason.message ? event.reason.message : event.reason));
    })();
    """

    // MARK: Where the page may go

    func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction) async -> WKNavigationActionPolicy {
        // The page stays the page: a link in the words is the window's to open.
        if action.request.url == DocumentPageFiles.address, action.navigationType != .linkActivated { return .allow }
        if action.navigationType == .linkActivated, let link = action.request.url?.absoluteString {
            model?.received(["kind": "openLink", "href": link])
        }
        return .cancel
    }

    func webView(_ webView: WKWebView, didFail navigation: WKNavigation?, withError error: any Error) {
        model?.failure = error.localizedDescription
    }

    func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation?, withError error: any Error) {
        model?.failure = error.localizedDescription
    }

    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) {
        // The page is gone with what it held; the core has every change it was sent.
        model?.failure = String(localized: "The editor stopped. Close this window and open the document again.")
    }

    // MARK: The page's files and the document's pictures

    func webView(_ webView: WKWebView, start task: any WKURLSchemeTask) {
        let id = ObjectIdentifier(task)
        guard let url = task.request.url else {
            task.didFailWithError(URLError(.badURL))
            return
        }
        running[id] = Task { [weak self] in
            do {
                guard let self else { return }
                let (data, type) = try await self.read(url)
                // Once stopped, a task must be told nothing more.
                guard self.running[id] != nil else { return }
                task.didReceive(HTTPURLResponse(url: url, statusCode: 200, httpVersion: "HTTP/1.1", headerFields: ["Content-Type": type, "Content-Length": String(data.count), "Cache-Control": "no-store"]) ?? URLResponse(url: url, mimeType: type, expectedContentLength: data.count, textEncodingName: nil))
                task.didReceive(data)
                task.didFinish()
            } catch {
                guard self?.running[id] != nil else { return }
                task.didFailWithError(error)
            }
            self?.running[id] = nil
        }
    }

    func webView(_ webView: WKWebView, stop task: any WKURLSchemeTask) {
        running.removeValue(forKey: ObjectIdentifier(task))?.cancel()
    }

    private func read(_ url: URL) async throws -> (Data, String) {
        if let folder, let file = DocumentPageFiles.file(for: url, in: folder) {
            let data = try await Task.detached { try Data(contentsOf: file) }.value
            return (data, DocumentPageFiles.mediaType(of: file))
        }
        if let picture = DocumentPageFiles.picture(url), let core = model?.core {
            struct Bytes: Decodable {
                let mediaType: String
                let data: String
            }
            let bytes: Bytes = try await core.request("readFile", ["file": picture, "rendition": "content"])
            // Only what is a picture is shown as one.
            guard bytes.mediaType.lowercased().hasPrefix("image/"), let data = Data(base64Encoded: bytes.data) else { throw URLError(.cannotDecodeContentData) }
            return (data, bytes.mediaType)
        }
        throw URLError(.fileDoesNotExist)
    }
}

#if os(macOS)
/// A document's page, or a text file's, in the window.
struct DocumentPageView: NSViewRepresentable {
    let model: any DocumentPageOwner

    func makeCoordinator() -> DocumentPageHost {
        DocumentPageHost(model: model)
    }

    func makeNSView(context: Context) -> DocumentWebView {
        context.coordinator.load()
        return context.coordinator.view
    }

    func updateNSView(_ view: DocumentWebView, context: Context) {}

    static func dismantleNSView(_ view: DocumentWebView, coordinator: DocumentPageHost) {
        coordinator.end()
    }
}
#else
/// A document's page, or a text file's, on the iPhone and iPad.
struct DocumentPageView: UIViewRepresentable {
    let model: any DocumentPageOwner

    func makeCoordinator() -> DocumentPageHost {
        DocumentPageHost(model: model)
    }

    func makeUIView(context: Context) -> DocumentWebView {
        context.coordinator.load()
        return context.coordinator.view
    }

    func updateUIView(_ view: DocumentWebView, context: Context) {}

    static func dismantleUIView(_ view: DocumentWebView, coordinator: DocumentPageHost) {
        coordinator.end()
    }
}
#endif
