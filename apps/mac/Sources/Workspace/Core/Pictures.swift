#if os(macOS)
import AppKit
#else
import UIKit
#endif
import Observation
import SwiftUI

/// A picture as the platform holds one.
#if os(macOS)
typealias PlatformImage = NSImage
#else
typealias PlatformImage = UIImage
#endif

extension Image {
    /// A picture the platform holds, to show.
    init(platformImage image: PlatformImage) {
        #if os(macOS)
        self.init(nsImage: image)
        #else
        self.init(uiImage: image)
        #endif
    }
}

/// Pictures shown inside the app: the thumbnails of attached files, and the pictures of link
/// previews. Each is read from the core once, when it is first shown, and kept while the app
/// runs; nothing is written in the clear.
@Observable
final class Pictures {
    private var images: [String: PlatformImage] = [:]
    @ObservationIgnored private var asked: Set<String> = []
    @ObservationIgnored private var core: Core?

    private struct Bytes: Decodable {
        let mediaType: String
        let data: String
    }

    /// Reads through `core` from now on; what was read for another account is let go.
    func use(_ core: Core?) {
        self.core = core
        images = [:]
        asked = []
    }

    /// An attached picture, to show: the picture itself, or, where it is shown small among
    /// others and has one, its thumbnail. Nil until it has been read.
    func picture(of file: Attachment, small: Bool = false) -> PlatformImage? {
        guard file.isPicture else { return nil }
        let thumbnail = small && file.thumbnail
        return image("file:\(file.id):\(thumbnail)") { core in
            try await core.request("readFile", ["file": file.id, "rendition": thumbnail ? "thumbnail" : "content"], as: Bytes.self)
        }
    }

    /// The small picture the server made of a file in Docs, by the file's id and version.
    func thumbnail(of file: String, version: Int?) -> PlatformImage? {
        image("thumbnail:\(file):\(version ?? 0)") { core in
            try await core.request("readFile", ["file": file, "rendition": "thumbnail"], as: Bytes.self)
        }
    }

    /// A link preview's picture, by its key. Nil until read, or when the device keeps none.
    func preview(_ key: String) -> PlatformImage? {
        image("preview:\(key)") { core in
            try await core.request("previewImage", ["key": key], as: Bytes?.self)
        }
    }

    private func image(_ key: String, read: @escaping (Core) async throws -> Bytes?) -> PlatformImage? {
        if let image = images[key] { return image }
        guard let core, asked.insert(key).inserted else { return nil }
        Task {
            guard let bytes = try? await read(core), self.core === core,
                  let data = Data(base64Encoded: bytes.data), let image = PlatformImage(data: data)
            else {
                // Not read this time, as when the device is offline: asked again when next shown.
                asked.remove(key)
                return
            }
            images[key] = image
        }
        return nil
    }
}
