import Foundation
import Network
import Testing
import WebKit
@testable import Workspace

/// Waits for a web view to finish loading.
private final class Loaded: NSObject, WKNavigationDelegate {
    private var waiting: CheckedContinuation<Void, Never>?
    private var done = false

    func wait() async {
        if done { return }
        await withCheckedContinuation { waiting = $0 }
    }

    private func finish() {
        done = true
        waiting?.resume()
        waiting = nil
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) { finish() }
    func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: any Error) { finish() }
    func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: any Error) { finish() }
}

/// A server on this Mac that counts who connects to it.
private nonisolated final class Listener: @unchecked Sendable {
    let listener: NWListener
    private let lock = NSLock()
    private var count = 0

    init() throws {
        listener = try NWListener(using: .tcp, on: .any)
        listener.newConnectionHandler = { [self] connection in
            lock.withLock { count += 1 }
            connection.cancel()
        }
        listener.start(queue: .global())
    }

    var connections: Int { lock.withLock { count } }

    func port() async throws -> UInt16 {
        for _ in 0..<100 {
            if let port = listener.port?.rawValue, port != 0 { return port }
            try await Task.sleep(for: .milliseconds(20))
        }
        throw URLError(.cannotConnectToHost)
    }
}

/// A one-pixel PNG.
private let pixel = Data(base64Encoded: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==")!

@Suite(.serialized) struct MailHTMLTests {
    private func show(_ html: String, images: MailImages, held: Bool = false) async -> MailWebView {
        let view = MailHTML.makeView(images: images)
        view.frame = CGRect(x: 0, y: 0, width: 600, height: 10)
        let loaded = Loaded()
        view.navigationDelegate = loaded
        // The rules must be ones WebKit takes: a list it refuses blocks nothing.
        #expect(await MailHTML.block(in: view))
        view.loadHTMLString(MailHTML.document(html, textSize: 15, dark: false, images: !held), baseURL: nil)
        await loaded.wait()
        return view
    }

    @Test func nothingInThePageRuns() async throws {
        let view = await show("""
        <script>document.title = "ran"</script><p onclick="document.title = 'clicked'">Hello from outside.</p>
        <img src="x" onerror="document.title = 'errored'">
        """, images: MailImages { _ in throw URLError(.badURL) })
        try await Task.sleep(for: .milliseconds(300))
        #expect(try await view.evaluateJavaScript("document.title") as? String == "")
        #expect(try await view.evaluateJavaScript("document.body.innerText.trim()") as? String == "Hello from outside.")
        // The page is measured, so that it can be shown whole.
        // It is as tall as its words, whatever the view's height was: here a few lines.
        view.frame.size.height = 900
        let tall = try await MailHTML.height(of: view)
        #expect(tall > 10 && tall < 200)
    }

    @Test func nothingLoadsFromTheNetwork() async throws {
        let server = try Listener()
        let port = try await server.port()
        var asked: [String] = []
        let images = MailImages { url in
            asked.append(url.absoluteString)
            return (pixel, "image/png")
        }
        let view = await show("""
        <link rel="stylesheet" href="http://127.0.0.1:\(port)/style.css">
        <style>@import url("http://127.0.0.1:\(port)/more.css"); p { background: url("http://127.0.0.1:\(port)/bg.png"); }</style>
        <p>Hello</p>
        <img src="http://127.0.0.1:\(port)/tracker.png">
        <img id="remote" src="coldline-remote:http://127.0.0.1:\(port)/held.png">
        <img id="own" src="coldline-attachment:0">
        <iframe src="http://127.0.0.1:\(port)/frame.html"></iframe>
        <video src="http://127.0.0.1:\(port)/film.mp4" autoplay></video>
        """, images: images)
        try await Task.sleep(for: .milliseconds(800))
        // Only the two kinds of image Mail answers itself were asked for, and they are shown.
        #expect(asked.sorted() == ["coldline-attachment:0", "coldline-remote:http://127.0.0.1:\(port)/held.png"])
        #expect(try await view.evaluateJavaScript("document.getElementById('remote').naturalWidth") as? Int == 1)
        #expect(try await view.evaluateJavaScript("document.getElementById('own').naturalWidth") as? Int == 1)
        #expect(server.connections == 0)
        server.listener.cancel()
    }

    @Test func anImageThatMayNotBeShownIsNot() async throws {
        let view = await show("""
        <img id="held" src="coldline-remote:https://example.com/a.png"><img id="text" src="coldline-attachment:1">
        """, images: MailImages { url in
            // Remote images are held back; and what is not an image is not shown as one.
            if url.scheme == MailHTML.remote { throw URLError(.noPermissionsToReadFile) }
            return (Data("<svg onload=alert(1)>".utf8), "text/html")
        })
        try await Task.sleep(for: .milliseconds(500))
        #expect(try await view.evaluateJavaScript("document.getElementById('held').naturalWidth") as? Int == 0)
        #expect(try await view.evaluateJavaScript("document.getElementById('text').naturalWidth") as? Int == 0)
    }

    @Test func heldImagesTakeNoRoomAndThePageIsMeasuredWhole() async throws {
        let html = "<p>One line.</p><img src=\"coldline-remote:https://example.com/a.png\" width=\"400\" height=\"300\"><p>Another.</p>"
        let held = await show(html, images: MailImages { _ in throw URLError(.noPermissionsToReadFile) }, held: true)
        let shown = await show(html, images: MailImages { _ in (pixel, "image/png") })
        try await Task.sleep(for: .milliseconds(400))
        let short = try await MailHTML.height(of: held)
        let tall = try await MailHTML.height(of: shown)
        // Two paragraphs with their margins, top and bottom; and the picture's room besides.
        #expect(short > 70 && short < 140)
        #expect(tall > short + 100)
    }

    @Test func theViewShowsItsMailAndGoesNowhereElse() throws {
        var opened: [URL] = []
        func policy(_ text: String?, clicked: Bool) -> WKNavigationActionPolicy {
            MailHTML.policy(for: text.flatMap(URL.init(string:)), clicked: clicked) { opened.append($0) }
        }
        // The page itself is shown; anything it would go to by itself is not.
        #expect(policy("about:blank", clicked: false) == .allow)
        #expect(policy("https://example.com/redirect", clicked: false) == .cancel)
        #expect(policy(nil, clicked: false) == .cancel)
        #expect(opened.isEmpty)
        // A link the person clicks opens outside the app, when it is one to follow.
        #expect(policy("https://example.com/page", clicked: true) == .cancel)
        #expect(policy("mailto:dana@plumbing.example", clicked: true) == .cancel)
        #expect(policy("file:///etc/passwd", clicked: true) == .cancel)
        #expect(policy("javascript:alert(1)", clicked: true) == .cancel)
        #expect(policy("scribant://enrol?x", clicked: true) == .cancel)
        #expect(opened.map(\.absoluteString) == ["https://example.com/page", "mailto:dana@plumbing.example"])
    }

    @Test func aPageIsMadeForItsAppearance() {
        #expect(MailHTML.domain(of: "Dana@Plumbing.Example") == "plumbing.example")
        #expect(MailHTML.domain(of: "plumbing.example") == "plumbing.example")
        #expect(!MailHTML.setsColours("<p>Hello <b>there</b></p>"))
        #expect(MailHTML.setsColours("<p style=\"COLOR: #333\">Hello</p>"))
        #expect(MailHTML.setsColours("<table bgcolor=\"#fff\"><tr><td>Hello</td></tr></table>"))
        let light = MailHTML.document("<p>Hi</p>", textSize: 16, dark: false)
        #expect(light.contains("16.0px") && light.contains("#1B1414") && light.contains("<body><p>Hi</p></body>"))
        #expect(light.contains("default-src 'none'"))
        #expect(MailHTML.document("<p>Hi</p>", textSize: 15, dark: true).contains("#F2EBDD"))
        // Held back, remote images take no room; let through, they do.
        #expect(light.contains("display: none"))
        #expect(!MailHTML.document("<p>Hi</p>", textSize: 15, dark: false, images: true).contains("display: none"))
    }
}
