import SwiftUI

/// What a message or a piece of mail carries besides its words: pictures, files, and what
/// its links lead to.

/// A message's pictures, laid out together: one alone at its own shape, more as a grid.
struct PictureGroup: View {
    let files: [Attachment]
    let pictures: Pictures
    let open: (Attachment) -> Void
    /// How wide they are laid out at most: narrower on a phone.
    var width: CGFloat = 460
    private let gap: CGFloat = 3

    var body: some View {
        Group {
            switch files.count {
            case 0:
                EmptyView()
            case 1:
                let ratio = files[0].ratio ?? 4 / 3
                tile(files[0])
                    .aspectRatio(ratio, contentMode: .fit)
                    .frame(maxWidth: ratio < 1 ? 220 : width)
            case 2:
                HStack(spacing: gap) {
                    tile(files[0])
                    tile(files[1])
                }
                .frame(width: width, height: 220)
            case 3:
                HStack(spacing: gap) {
                    tile(files[0]).frame(width: width * 0.62)
                    VStack(spacing: gap) {
                        tile(files[1])
                        tile(files[2])
                    }
                }
                .frame(width: width, height: 290)
            default:
                VStack(spacing: gap) {
                    HStack(spacing: gap) {
                        tile(files[0])
                        tile(files[1])
                    }
                    HStack(spacing: gap) {
                        tile(files[2])
                        tile(files[3])
                            .overlay {
                                if files.count > 4 {
                                    ZStack {
                                        Color.black.opacity(0.55)
                                        Text(verbatim: "+\(files.count - 4)")
                                            .font(.system(size: 26, weight: .semibold, design: .rounded))
                                            .foregroundStyle(.white)
                                    }
                                    .allowsHitTesting(false)
                                    .accessibilityLabel("\(files.count - 4) more pictures")
                                }
                            }
                    }
                }
                .frame(width: width, height: 300)
            }
        }
        .framed()
    }

    private func tile(_ file: Attachment) -> some View {
        Button {
            open(file)
        } label: {
            PictureTile(image: pictures.picture(of: file, small: files.count > 1), gif: file.mediaType == "image/gif")
        }
        .buttonStyle(.plain)
        .accessibilityLabel(file.name ?? String(localized: "A picture"))
        .help(file.name ?? "")
    }
}

/// One picture, filling the room it is given; the page's shade until it has been read.
struct PictureTile: View {
    let image: PlatformImage?
    var gif = false

    var body: some View {
        Brand.paperShade
            .overlay {
                if let image {
                    Image(platformImage: image)
                        .resizable()
                        .aspectRatio(contentMode: .fill)
                }
            }
            .clipped()
            .overlay(alignment: .topLeading) {
                if gif {
                    Text(verbatim: "GIF")
                        .font(.system(size: 10.5, weight: .bold))
                        .tracking(0.4)
                        .foregroundStyle(.white)
                        .padding(.horizontal, 6)
                        .padding(.vertical, 2.5)
                        .background(.black.opacity(0.55), in: RoundedRectangle(cornerRadius: 5, style: .continuous))
                        .padding(8)
                }
            }
            .contentShape(Rectangle())
    }
}

/// A file that is not a picture: pressed, it is looked at; its menu and its arrow save it. On
/// the iPhone and iPad it is only looked at, and Quick Look's own share button saves it.
struct FileRow: View {
    let file: Attachment
    let look: () -> Void
    var open: (() -> Void)?
    var save: (() -> Void)?
    /// Where the file can be taken off, as on mail being written: how.
    var remove: (() -> Void)?
    @State private var hovered = false

    private var kind: String {
        guard let name = file.name, let dot = name.lastIndex(of: "."), name[dot...].count <= 6 else { return "" }
        return name[name.index(after: dot)...].uppercased()
    }

    private var tone: Color {
        switch kind {
        case "PDF": Brand.red
        case "ZIP": Color(hex: 0x6B6460)
        case "KEY": Brand.blue
        case "CSV", "XLSX": Brand.green
        default: Color(hex: 0x5B4A8A)
        }
    }

    private var name: String {
        file.restricted ? String(localized: "A file you can’t open") : (file.name ?? String(localized: "A file"))
    }

    var body: some View {
        HStack(spacing: 4) {
            Button(action: look) {
                HStack(spacing: 11) {
                    RoundedRectangle(cornerRadius: 6, style: .continuous)
                        .fill(tone.gradient)
                        .frame(width: 34, height: 42)
                        .overlay(alignment: .bottom) {
                            Text(verbatim: kind)
                                .font(.system(size: 9, weight: .heavy))
                                .foregroundStyle(.white)
                                .padding(.bottom, 5)
                        }
                        .accessibilityHidden(true)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(verbatim: name)
                            .font(.system(size: 13.5, weight: .semibold))
                            .lineLimit(1)
                            .truncationMode(.middle)
                        if let upload = file.upload, upload.status != "failed" {
                            ProgressView(value: Double(upload.sent), total: Double(max(upload.size, 1)))
                                .controlSize(.small)
                                .frame(maxWidth: 160)
                                .accessibilityLabel("Uploading")
                        } else if file.upload != nil {
                            Text("Stopped uploading")
                                .font(.system(size: 12))
                                .foregroundStyle(Brand.red)
                        } else if let size = file.size {
                            let bytes = ByteCountFormatter.string(fromByteCount: Int64(size), countStyle: .file)
                            Text(verbatim: kind.isEmpty ? bytes : "\(bytes) · \(kind)")
                                .font(.system(size: 12))
                                .foregroundStyle(.secondary)
                        }
                    }
                    Spacer(minLength: 8)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .help("Quick Look")
            if let remove {
                Button(action: remove) {
                    Image(systemName: "xmark.circle.fill")
                        .font(.system(size: 17))
                        .foregroundStyle(hovered ? AnyShapeStyle(.secondary) : AnyShapeStyle(.tertiary))
                }
                .buttonStyle(.plain)
                .help("Remove")
                .accessibilityLabel("Remove \(name)")
            } else if !file.restricted, let save {
                Button(action: save) {
                    Image(systemName: "arrow.down.circle")
                        .font(.system(size: 18))
                        .foregroundStyle(hovered ? AnyShapeStyle(Brand.tint) : AnyShapeStyle(.tertiary))
                }
                .buttonStyle(.plain)
                .help("Save As…")
                .accessibilityLabel("Save \(name) As…")
            }
        }
        .disabled(file.restricted)
        .foregroundStyle(Brand.text)
        .padding(.horizontal, 10)
        .padding(.vertical, 8)
        .frame(maxWidth: 360)
        .card()
        .onHover { hovered = $0 }
        .contextMenu {
            if !file.restricted {
                Button("Quick Look", action: look)
                if let open { Button("Open", action: open) }
                if let save { Button("Save As…", action: save) }
            }
            if let remove {
                Divider()
                Button("Remove", action: remove)
            }
        }
    }
}

/// What a link in a message leads to: a page outside, with its site, title and picture; or
/// something in the org, by its name and where it is.
struct LinkCard: View {
    let link: String
    let preview: LinkPreview
    let pictures: Pictures

    var body: some View {
        if let url = URL(string: link), let words {
            Link(destination: url) {
                HStack(alignment: .top, spacing: 12) {
                    words
                    if let key = preview.image?.key, let image = pictures.preview(key) {
                        Image(platformImage: image)
                            .resizable()
                            .aspectRatio(contentMode: .fill)
                            .frame(width: 92, height: 92)
                            .clipShape(RoundedRectangle(cornerRadius: 7, style: .continuous))
                            .accessibilityHidden(true)
                    }
                }
                .padding(12)
                .frame(maxWidth: 460, alignment: .leading)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .foregroundStyle(Brand.text)
            .card()
        }
    }

    private var words: AnyView? {
        switch preview.kind {
        case "external":
            guard let title = preview.title, !title.isEmpty else { return nil }
            let site = preview.siteName ?? URL(string: preview.url ?? link)?.host() ?? ""
            return AnyView(VStack(alignment: .leading, spacing: 5) {
                HStack(spacing: 6) {
                    Circle()
                        .fill(Brand.colour(for: site).fill)
                        .frame(width: 16, height: 16)
                        .overlay {
                            Text(verbatim: site.prefix(1).uppercased())
                                .font(.system(size: 9, weight: .bold))
                                .foregroundStyle(Brand.colour(for: site).text)
                        }
                        .accessibilityHidden(true)
                    Text(verbatim: site)
                        .font(.system(size: 12, weight: .medium))
                        .foregroundStyle(.secondary)
                }
                Text(verbatim: title)
                    .font(.system(size: 15, weight: .semibold, design: .serif))
                    .lineLimit(2)
                    .multilineTextAlignment(.leading)
                if let description = preview.description, !description.isEmpty {
                    Text(verbatim: description)
                        .font(.system(size: 13))
                        .foregroundStyle(.secondary)
                        .lineLimit(3)
                        .lineSpacing(2)
                        .multilineTextAlignment(.leading)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading))
        case "object":
            guard let object = preview.object else { return nil }
            return AnyView(VStack(alignment: .leading, spacing: 3) {
                Text(verbatim: object.name ?? String(localized: "Untitled"))
                    .font(.system(size: 15, weight: .semibold, design: .serif))
                    .lineLimit(2)
                if let place = preview.place?.name, !place.isEmpty {
                    Text(verbatim: place)
                        .font(.system(size: 12.5))
                        .foregroundStyle(.secondary)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading))
        default:
            return nil
        }
    }
}
