#if os(iOS)
import CoreTransferable
import PhotosUI
import SwiftUI
import UIKit
import UniformTypeIdentifiers

/// Where a message is written, floating on glass over the messages as Messages' composer does
/// (mocked in spikes/6-native-mac/iOS). The + menu attaches photos, a picture taken now, or
/// files (step 9's choices). The face puts an emoji where the caret is (Aaron, 2026-12-22). The
/// "…" menu holds sending later, formatting and mentioning. A name after an "@" is drawn as a
/// mention as it is typed (`PhoneWritingField`). One's own message is changed here too, in
/// place of a new one.
struct PhoneComposer: View {
    @Environment(ChatModel.self) private var model
    let prompt: String
    /// Where it will be said: a conversation, or the message a thread replies to.
    let target: String
    /// In a thread, the channel a reply may also be sent to.
    var channel: String?
    /// The messages whose changes are made here, while one is being changed.
    var edits: Set<String> = []
    /// What the UI tests find the field by.
    var identifier = "composer"
    /// What is selected in the field, in UTF-16 units; nil before it has said.
    @State private var selection: NSRange?
    /// Where the composer last put the selection: after a name chosen, a mark, an emoji.
    @State private var placing: PhoneWritingField.Placing?
    @State private var alsoSend = false
    @State private var choosingPhotos = false
    @State private var photos: [PhotosPickerItem] = []
    @State private var takingPicture = false
    @State private var choosingFiles = false
    @State private var choosingEmoji = false
    @State private var focused = false

    private var editing: Bool { model.editing.map(edits.contains) ?? false }
    private var text: String { editing ? model.editText : model.text(for: target) }
    private var files: [Attachment] { model.attached[target] ?? [] }
    private var linked: ChatRules.Linked? { model.linked[target] }
    private var scheduled: Date? { model.scheduled[target] }

    private var written: Binding<String> {
        Binding(
            get: { text },
            set: { new in
                if editing { model.editText = new } else { model.write(new, for: target) }
            }
        )
    }

    /// Words, files or a link, and no file that failed to upload.
    private var ready: Bool {
        if editing { return !model.editText.trimmed.isEmpty }
        return (!text.trimmed.isEmpty || !files.isEmpty || linked != nil) && !files.contains { model.upload(of: $0)?.failed == true }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            if editing {
                editingStrip
            } else {
                if let scheduled { PhoneScheduledStrip(target: target, time: scheduled) }
                if let linked { PhoneComposerLink(linked: linked) { model.unlink(target) } }
                if !files.isEmpty { attachedFiles }
            }
            if !mentions.isEmpty { mentionList }
            HStack(alignment: .bottom, spacing: 8) {
                if !editing { attachMenu }
                field
            }
            if let channel, !editing {
                Toggle("Also send to #\(channel)", isOn: $alsoSend)
                    .font(.footnote)
                    .tint(Brand.plum)
                    .padding(.horizontal, 6)
                    .disabled(scheduled != nil)
            }
        }
        .padding(.horizontal, 12)
        .padding(.top, 4)
        .padding(.bottom, 6)
        // A name chosen, a mark or an emoji put in: the person goes on writing.
        .background(KeepsKeyboard())
        .onChange(of: target) { alsoSend = false }
        .onChange(of: model.editing) { _, editing in
            if let editing, edits.contains(editing) {
                place(NSRange(location: (model.editText as NSString).length, length: 0))
                focused = true
            }
        }
        .photosPicker(isPresented: $choosingPhotos, selection: $photos, maxSelectionCount: 10, matching: .any(of: [.images, .videos]))
        .onChange(of: photos) { _, chosen in
            guard !chosen.isEmpty else { return }
            photos = []
            Task { await attach(chosen) }
        }
        .fullScreenCover(isPresented: $takingPicture) {
            PhoneCamera { url in
                takingPicture = false
                if let url { model.attach([url], to: target) }
            }
            .ignoresSafeArea()
        }
        .fileImporter(isPresented: $choosingFiles, allowedContentTypes: [.item], allowsMultipleSelection: true) { result in
            if case .success(let urls) = result { model.attach(urls, to: target) }
        }
        .sheet(isPresented: $choosingEmoji) {
            PhoneEmojiPicker(title: "Emoji") { emoji in
                choosingEmoji = false
                insert(emoji)
            }
        }
    }

    // MARK: The field

    private var field: some View {
        HStack(alignment: .bottom, spacing: 4) {
            let prompt = editing ? String(localized: "Edit Message") : prompt
            PhoneWritingField(text: written, selection: $selection, placing: placing, focused: $focused, names: model.mentionNames(in: place), prompt: prompt, identifier: identifier)
                .background(alignment: .topLeading) {
                    if text.isEmpty {
                        Text(verbatim: prompt)
                            .foregroundStyle(Color(uiColor: .placeholderText))
                            .lineLimit(1)
                            .accessibilityHidden(true)
                    }
                }
                .padding(.vertical, 10)
                .padding(.leading, 14)
                .onChange(of: text) { if !editing { model.keepDraft(target) } }
            emojiButton
            moreMenu
            sendButton
        }
        .glassEffect(.regular, in: .rect(cornerRadius: 20))
    }

    private var attachMenu: some View {
        Menu {
            Button("Photos", systemImage: "photo.on.rectangle") { choosingPhotos = true }
            if UIImagePickerController.isSourceTypeAvailable(.camera) {
                Button("Camera", systemImage: "camera") { takingPicture = true }
            }
            Button("File", systemImage: "doc") { choosingFiles = true }
        } label: {
            Image(systemName: "plus")
                .font(.system(size: 18, weight: .semibold))
                .frame(width: 40, height: 40)
        }
        .glassEffect(.regular.interactive(), in: .circle)
        .accessibilityLabel("Attach")
    }

    private var emojiButton: some View {
        Button {
            choosingEmoji = true
        } label: {
            Image(systemName: "face.smiling")
                .frame(width: 30, height: 40)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .foregroundStyle(.secondary)
        .accessibilityLabel("Insert Emoji")
    }

    private var moreMenu: some View {
        Menu {
            if !editing {
                Section("Send Later") {
                    ForEach(ChatRules.laterTimes(), id: \.self) { time in
                        Button("Send \(MailWords.whenTitle(time))") { model.schedule(target, at: time) }
                    }
                    Button("Send Later…", systemImage: "clock") { model.choosingTime = .sendLater(target: target) }
                }
                .disabled(!ready)
            }
            Menu("Formatting", systemImage: "textformat") {
                Button("Bold", systemImage: "bold") { wrap("**") }
                Button("Italic", systemImage: "italic") { wrap("_") }
                Button("Strikethrough", systemImage: "strikethrough") { wrap("~~") }
                Button("Code", systemImage: "chevron.left.forwardslash.chevron.right") { wrap("`") }
                Divider()
                Button("Quote", systemImage: "text.quote") { begin("> ") }
                Button("Bulleted List", systemImage: "list.bullet") { begin("- ") }
                Button("Numbered List", systemImage: "list.number") { begin("1. ") }
            }
            Button("Mention Someone", systemImage: "at") { insert("@") }
        } label: {
            Image(systemName: "ellipsis")
                .frame(width: 30, height: 40)
                .contentShape(Rectangle())
        }
        .foregroundStyle(.secondary)
        .accessibilityLabel("More")
    }

    private var sendButton: some View {
        Button {
            submit()
        } label: {
            Image(systemName: editing ? "checkmark" : (scheduled == nil ? "arrow.up" : "clock.arrow.circlepath"))
                .font(.system(size: 15, weight: .bold))
                .foregroundStyle(.white)
                .frame(width: 30, height: 30)
                .background(ready ? Brand.plum : Color.secondary.opacity(0.4), in: Circle())
        }
        .disabled(!ready)
        .padding(.trailing, 5)
        .padding(.bottom, 5)
        .accessibilityLabel(editing ? "Save" : (scheduled == nil ? "Send" : "Change When It Sends"))
        .accessibilityIdentifier(identifier + " send")
    }

    private func submit() {
        guard ready else { return }
        if editing {
            model.saveEdit()
            return
        }
        // A scheduled message keeps its time: changing it is asked for.
        if scheduled != nil {
            model.keepDraft(target, after: .zero)
            model.choosingTime = .sendLater(target: target)
            return
        }
        model.send(text.trimmed, to: target, also: channel != nil && alsoSend)
        alsoSend = false
        selection = nil
    }

    // MARK: Around the field

    private var editingStrip: some View {
        HStack(spacing: 8) {
            Image(systemName: "pencil").foregroundStyle(Brand.tint)
            Text("Editing Message").font(.footnote.weight(.semibold))
            Spacer()
            Button("Cancel") {
                model.cancelEdit()
                focused = false
            }
            .font(.footnote.weight(.semibold))
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .glassEffect(.regular, in: .rect(cornerRadius: 14))
    }

    private var attachedFiles: some View {
        ScrollView(.horizontal) {
            HStack(spacing: 8) {
                ForEach(files) { file in
                    PhoneComposerFile(file: file, upload: model.upload(of: file)) { model.detach(file, from: target) }
                }
            }
            .padding(.horizontal, 2)
        }
        .scrollIndicators(.never)
    }

    // MARK: Mentions

    /// What is written before the caret, while nothing is selected.
    private var beforeCaret: String? {
        let text = text
        guard let selection else { return text }
        guard selection.length == 0 else { return nil }
        guard let caret = Range(selection, in: text) else { return text }
        return String(text[..<caret.lowerBound])
    }

    /// Where the words will be said, for whom they can mention.
    private var place: String { editing ? (editedParent ?? target) : target }

    /// Whom an "@" being typed could mean.
    private var mentions: [ChatRules.Mention] {
        guard focused, let before = beforeCaret, ChatRules.mentionBegun(in: before) != nil else { return [] }
        return model.mentions(for: before, in: place)
    }

    /// Where the message being changed was said, for whom it can mention.
    private var editedParent: String? {
        guard let id = model.editing else { return nil }
        return (model.shown + model.thread).first { $0.id == id }?.message.parent
    }

    private var mentionList: some View {
        VStack(alignment: .leading, spacing: 0) {
            ForEach(mentions) { mention in
                Button {
                    pick(mention)
                } label: {
                    HStack(spacing: 10) {
                        Image(systemName: PhoneMentions.symbol(of: mention.kind))
                            .frame(width: 22)
                            .foregroundStyle(.secondary)
                        Text(verbatim: mention.kind == .everyone ? "@\(mention.name)" : mention.name)
                            .lineLimit(1)
                        Spacer(minLength: 0)
                    }
                    .padding(.horizontal, 14)
                    .frame(minHeight: 40)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
            }
        }
        .padding(.vertical, 4)
        .glassEffect(.regular, in: .rect(cornerRadius: 16))
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Mention")
    }

    /// Puts the name where the "@" and what follows it are, and the caret after it.
    private func pick(_ mention: ChatRules.Mention) {
        guard let before = beforeCaret else { return }
        let after = String(text.dropFirst(before.count))
        let completed = mention.completion.hasSuffix(" ") ? mention.completion : mention.completion + " "
        let new = completed + after
        written.wrappedValue = new
        place(NSRange(location: (completed as NSString).length, length: 0))
    }

    // MARK: Formatting

    /// The chosen words between two marks, or the marks at the caret with the caret between.
    private func wrap(_ mark: String) {
        let text = text
        let range = chosenRange(in: text)
        let chosen = String(text[range])
        let new = text.replacingCharacters(in: range, with: mark + chosen + mark)
        let start = text.distance(from: text.startIndex, to: range.lowerBound)
        written.wrappedValue = new
        let from = new.index(new.startIndex, offsetBy: start + mark.count)
        place(NSRange(from..<new.index(from, offsetBy: chosen.count), in: new))
        focused = true
    }

    /// The mark at the start of the line the caret is on.
    private func begin(_ mark: String) {
        let text = text
        let caret = chosenRange(in: text).lowerBound
        let lineStart = text[..<caret].lastIndex(of: "\n").map { text.index(after: $0) } ?? text.startIndex
        let offset = text.distance(from: text.startIndex, to: caret)
        let new = text.replacingCharacters(in: lineStart..<lineStart, with: mark)
        written.wrappedValue = new
        let moved = new.index(new.startIndex, offsetBy: offset + mark.count)
        place(NSRange(moved..<moved, in: new))
        focused = true
    }

    private func insert(_ words: String) {
        let text = text
        let range = chosenRange(in: text)
        // An "@" begins a word.
        var adding = words
        if words == "@", range.lowerBound > text.startIndex, !text[text.index(before: range.lowerBound)].isWhitespace {
            adding = " @"
        }
        let start = text.distance(from: text.startIndex, to: range.lowerBound)
        let new = text.replacingCharacters(in: range, with: adding)
        written.wrappedValue = new
        let caret = new.index(new.startIndex, offsetBy: start + adding.count)
        place(NSRange(caret..<caret, in: new))
        focused = true
    }

    /// Puts the field's selection somewhere, once.
    private func place(_ range: NSRange) {
        selection = range
        placing = PhoneWritingField.Placing(range: range, turn: (placing?.turn ?? 0) + 1)
    }

    /// What is selected, or the caret; the end of the words when the field has none.
    private func chosenRange(in text: String) -> Range<String.Index> {
        if let selection, let range = Range(selection, in: text) { return range }
        return text.endIndex..<text.endIndex
    }

    // MARK: Attaching

    /// Each photo or video chosen, as a file of its own.
    private func attach(_ chosen: [PhotosPickerItem]) async {
        var urls: [URL] = []
        for item in chosen {
            do {
                if let picked = try await item.loadTransferable(type: PickedFile.self) { urls.append(picked.url) }
            } catch {
                model.trouble = error.localizedDescription
            }
        }
        if !urls.isEmpty { model.attach(urls, to: target) }
    }
}

/// How each kind of name offered for an "@" is drawn.
enum PhoneMentions {
    static func symbol(of kind: ChatRules.Mention.Kind) -> String {
        switch kind {
        case .person: "person"
        case .group: "person.2"
        case .everyone: "megaphone"
        }
    }
}

/// A photo or video from the library, copied out as a file to attach.
nonisolated struct PickedFile: Transferable {
    let url: URL

    static var transferRepresentation: some TransferRepresentation {
        FileRepresentation(importedContentType: .movie) { received in try PickedFile(copying: received.file) }
        FileRepresentation(importedContentType: .image) { received in try PickedFile(copying: received.file) }
    }

    /// The system's copy goes when the import ends: the file is kept in a folder of its own.
    init(copying file: URL) throws {
        let folder = FileManager.default.temporaryDirectory.appending(path: "Attaching/\(UUID().uuidString)", directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let copy = folder.appending(path: file.lastPathComponent)
        try FileManager.default.copyItem(at: file, to: copy)
        url = copy
    }
}

/// The camera, for a picture to attach: it is kept as a JPEG named for when it was taken.
struct PhoneCamera: UIViewControllerRepresentable {
    let taken: (URL?) -> Void

    func makeUIViewController(context: Context) -> UIImagePickerController {
        let picker = UIImagePickerController()
        picker.sourceType = .camera
        picker.delegate = context.coordinator
        return picker
    }

    func updateUIViewController(_ picker: UIImagePickerController, context: Context) {}

    func makeCoordinator() -> Coordinator { Coordinator(taken: taken) }

    final class Coordinator: NSObject, UIImagePickerControllerDelegate, UINavigationControllerDelegate {
        let taken: (URL?) -> Void

        init(taken: @escaping (URL?) -> Void) {
            self.taken = taken
        }

        func imagePickerController(_ picker: UIImagePickerController, didFinishPickingMediaWithInfo info: [UIImagePickerController.InfoKey: Any]) {
            guard let image = info[.originalImage] as? UIImage, let data = image.jpegData(compressionQuality: 0.9) else {
                taken(nil)
                return
            }
            do {
                let folder = FileManager.default.temporaryDirectory.appending(path: "Attaching/\(UUID().uuidString)", directoryHint: .isDirectory)
                try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
                let name = String(localized: "Photo \(Date.now.formatted(.iso8601.year().month().day().time(includingFractionalSeconds: false).timeSeparator(.omitted)))")
                let file = folder.appending(path: name + ".jpg")
                try data.write(to: file)
                taken(file)
            } catch {
                taken(nil)
            }
        }

        func imagePickerControllerDidCancel(_ picker: UIImagePickerController) {
            taken(nil)
        }
    }
}

/// Above a message that is scheduled: when it goes, and changing it, sending it now, or not
/// sending it.
struct PhoneScheduledStrip: View {
    @Environment(ChatModel.self) private var model
    let target: String
    let time: Date

    var body: some View {
        HStack(spacing: 8) {
            Image(systemName: "clock").foregroundStyle(Brand.tint)
            Text(ChatRules.sends(time)).font(.footnote.weight(.medium)).lineLimit(2)
            Spacer(minLength: 4)
            Menu("Change") {
                Button("Change Time…", systemImage: "clock") { model.choosingTime = .sendLater(target: target) }
                Button("Send Now", systemImage: "paperplane") { model.sendNow(target) }
                Button("Keep as Draft", systemImage: "xmark") { model.cancelSchedule(target) }
            }
            .font(.footnote.weight(.semibold))
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .glassEffect(.regular.tint(Brand.tint.opacity(0.15)), in: .rect(cornerRadius: 14))
    }
}

/// What the conversation was opened to discuss, from Discuss in Chat: sent as a link after
/// the words.
private struct PhoneComposerLink: View {
    let linked: ChatRules.Linked
    let remove: () -> Void

    var body: some View {
        HStack(spacing: 10) {
            Image(systemName: linked.kind == .issue ? "ladybug" : "envelope")
                .foregroundStyle(Brand.tint)
            VStack(alignment: .leading, spacing: 1) {
                Text(verbatim: linked.title).font(.footnote.weight(.semibold)).lineLimit(1)
                Text(verbatim: linked.place).font(.caption).foregroundStyle(.secondary).lineLimit(1)
            }
            Spacer(minLength: 4)
            Button("Remove Link", systemImage: "xmark.circle.fill", action: remove)
                .labelStyle(.iconOnly)
                .foregroundStyle(.secondary)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .glassEffect(.regular, in: .rect(cornerRadius: 14))
        .accessibilityElement(children: .contain)
    }
}

/// A file attached to what is being written: its name, how far it has gone up, and the way
/// to take it off.
private struct PhoneComposerFile: View {
    let file: Attachment
    let upload: DocsUpload?
    let remove: () -> Void

    var body: some View {
        let name = file.name ?? String(localized: "A file")
        HStack(spacing: 8) {
            Image(systemName: file.isPicture ? "photo" : "doc.fill")
                .foregroundStyle(.secondary)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 3) {
                Text(verbatim: name).font(.footnote.weight(.medium)).lineLimit(1).truncationMode(.middle)
                if let upload, upload.failed {
                    Text("Couldn’t upload").font(.caption).foregroundStyle(Brand.red)
                } else if let upload {
                    ProgressView(value: upload.progress).frame(width: 110).accessibilityLabel("Uploading")
                } else {
                    Text(verbatim: DocsWords.size(file.size)).font(.caption).foregroundStyle(.secondary)
                }
            }
            .frame(maxWidth: 170, alignment: .leading)
            Button("Remove \(name)", systemImage: "xmark.circle.fill", action: remove)
                .labelStyle(.iconOnly)
                .foregroundStyle(.secondary)
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 7)
        .glassEffect(.regular, in: .rect(cornerRadius: 14))
        .accessibilityElement(children: .contain)
    }
}
#endif
