#if os(macOS)
import AppKit
#else
import UIKit
#endif

/// The files that messages and mail attach (decision 0076). Their content is kept sealed in
/// the device's cache; a plain copy is written only when the person opens a file in another
/// app, or saves it where they choose.
struct Files {
    /// What the core says of a file once its content is on this device.
    struct Content: Decodable {
        let name: String
        let mediaType: String
        let size: Int
    }

    let core: Core

    /// The folder plain copies are opened from, each in a folder of its own. It is emptied
    /// when the app starts: what is there was opened in a run that has ended.
    static let opened = FileManager.default.temporaryDirectory.appending(path: "\(Bundle.main.bundleIdentifier ?? "workspace").opened")

    static func clearOpened() {
        try? FileManager.default.removeItem(at: opened)
    }

    /// A file's name as a file on disk may be named: no path, nothing hidden, not too long.
    static func safeName(_ name: String) -> String {
        let cleaned = String(name.map { $0 == "/" || $0 == ":" || $0.unicodeScalars.allSatisfy(CharacterSet.controlCharacters.contains) ? "-" : $0 })
        let shown = String(String(cleaned.trimmed.drop { $0 == "." }).trimmed.prefix(200))
        return shown.isEmpty ? String(localized: "Attachment") : shown
    }

    /// Writes a plain copy of a file in a folder of its own inside `folder`, under its own
    /// name. Where it is.
    func copy(_ file: String, into folder: URL = Files.opened) async throws -> URL {
        let content: Content = try await core.request("openFile", ["file": file])
        let own = folder.appending(path: UUID().uuidString)
        try FileManager.default.createDirectory(at: own, withIntermediateDirectories: true)
        let copy = own.appending(path: Self.safeName(content.name))
        try await core.perform("exportFile", ["file": file, "dest": copy.path])
        return copy
    }

    /// Attaches a file: it is copied, sealed, into the cache and uploaded, and has its id at
    /// once, for a message, mail or an issue to name.
    func attach(_ url: URL) async throws -> Attachment {
        struct Upload: Decodable {
            let attachment: String?
            let name: String
            let size: Int
            let mediaType: String
        }
        let upload: Upload = try await core.request("attachFile", ["path": url.path])
        guard let file = upload.attachment else {
            throw Core.Failure(kind: .failed, message: String(localized: "the file could not be attached"))
        }
        return try Core.decoder.decode(Attachment.self, from: JSONSerialization.data(withJSONObject: [
            "id": file, "name": upload.name, "mediaType": upload.mediaType, "size": upload.size, "thumbnail": false,
            "width": NSNull(), "height": NSNull(), "restricted": false, "upload": NSNull(),
        ]))
    }

    #if os(macOS)
    /// Opens a file in the app that opens its kind.
    func open(_ file: String) async throws {
        guard NSWorkspace.shared.open(try await copy(file)) else {
            throw Core.Failure(kind: .notAllowed, message: String(localized: "no app could open the file"))
        }
    }

    /// Asks where to save a file, and saves a plain copy there. Whether it was saved.
    func save(_ file: String) async throws -> Bool {
        let content: Content = try await core.request("openFile", ["file": file])
        let panel = NSSavePanel()
        panel.nameFieldStringValue = Self.safeName(content.name)
        panel.canCreateDirectories = true
        guard await panel.begin() == .OK, let chosen = panel.url else { return false }
        try await core.perform("exportFile", ["file": file, "dest": chosen.path])
        return true
    }
    #endif
}
