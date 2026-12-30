// Generated from apps/client/src-tauri/src/commands.rs by scripts/gen-bridge.sh.
// Do not edit: change the commands, or the types in Rust, and generate it again.

import { Channel, invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

/**
 * A grant that reaches an object, for the sharing dialog (spec 4.10, decision 0109).
 */
export type AccessView = { 
/**
 * The grant. Its `object` is where it comes from: the object itself, or a container it
 * inherits from.
 */
grant: GrantView, 
/**
 * Whether a container that caps what it inherits holds it to viewing and commenting.
 */
capped: boolean, };

/**
 * One account, as the UI lists it.
 */
export type AccountView = { 
/**
 * The account's local id.
 */
id: string, 
/**
 * The org's name.
 */
orgName: string, 
/**
 * The fingerprint of the org's signing key, in lower-case hex: the same on every device
 * of every member, so the UI derives the org's colour from it (decision 0044).
 */
orgFingerprint: string, 
/**
 * The org address.
 */
host: string, 
/**
 * The user's id.
 */
user: string, 
/**
 * The user's name, as the directory gives it; empty until the directory arrives.
 */
userName: string, 
/**
 * This device's id.
 */
device: string, 
/**
 * How the connection is doing.
 */
connection: ConnectionView, 
/**
 * The last sequence number applied.
 */
cursor: number, 
/**
 * Changes not yet final.
 */
pending: number, 
/**
 * How far the device has got in taking a snapshot of the org, while one arrives
 * (decision 0172); none otherwise.
 */
getting: Getting | null, 
/**
 * When the org's server ends, if it is a demo (decision 0198).
 */
endsAt: string | null, };

/**
 * An annotation on an object (decision 0028), with the user's changes that are not final
 * shown on top.
 */
export type AnnotationView = { 
/**
 * Its id; `None` for one set here that the server has not yet answered.
 */
id: string | null, 
/**
 * Its kind, such as `coldline.reaction`.
 */
kind: string, 
/**
 * The person it belongs to; `None` for a kind with one per object.
 */
holder: string | null, 
/**
 * Tells apart several of one kind held by one holder; empty for a kind without keys.
 */
key: string, 
/**
 * Its value.
 */
value: Record<string, unknown>, 
/**
 * The version the server last sent; 0 for one set here and not yet final.
 */
version: number, 
/**
 * When it was last set, in RFC 3339.
 */
setAt: string, 
/**
 * Who last set it.
 */
setBy: string, 
/**
 * Whether what is shown is the user's own change, not yet final.
 */
pending: boolean, };

/**
 * The appearance settings.
 */
export type AppearanceView = { 
/**
 * The theme.
 */
theme: string, 
/**
 * Which of its modes shows.
 */
mode: ThemeMode, 
/**
 * The density.
 */
density: Density, 
/**
 * An accent in place of the theme's own, or none for the theme's own.
 */
accent: string | null, };

/**
 * One file a message or mail item attaches.
 */
export type AttachmentView = { 
/**
 * The file's id.
 */
id: string, 
/**
 * Its name; none when it is restricted.
 */
name: string | null, 
/**
 * Its media type.
 */
mediaType: string | null, 
/**
 * Its size in bytes.
 */
size: number | null, 
/**
 * Whether the server made a thumbnail of it.
 */
thumbnail: boolean, 
/**
 * An image's width and height, in pixels, when known.
 */
width: number | null, 
/**
 * Its height.
 */
height: number | null, 
/**
 * Whether the reader cannot see it, or it has not arrived.
 */
restricted: boolean, 
/**
 * While this device is uploading it: how far along, or why it stopped.
 */
upload: UploadView | null, };

/**
 * Something changed; the UI reads again what it shows.
 */
export type Change = { "kind": "account", 
/**
 * The account.
 */
account: string, } | { "kind": "directory", 
/**
 * The account.
 */
account: string, } | { "kind": "objects", 
/**
 * The account.
 */
account: string, } | { "kind": "outbox", 
/**
 * The account.
 */
account: string, } | { "kind": "undone", 
/**
 * The account.
 */
account: string, 
/**
 * What was undone, and why.
 */
undone: UndoneView, } | { "kind": "uploads", 
/**
 * The account.
 */
account: string, } | { "kind": "presence", 
/**
 * The account.
 */
account: string, 
/**
 * The container.
 */
container: string, } | { "kind": "notified", 
/**
 * The account.
 */
account: string, 
/**
 * How many arrived.
 */
count: number, 
/**
 * The newest of them, to show.
 */
latest: NotificationView, } | { "kind": "live", 
/**
 * The account.
 */
account: string, 
/**
 * The watch, as `watch` returned it.
 */
watch: string, 
/**
 * The new result.
 */
result: LiveResult, } | { "kind": "appearance" } | { "kind": "accountRemoved", 
/**
 * The account.
 */
account: string, 
/**
 * Why: `revoked` when the server revoked this device, `removed` when the user
 * removed the account, `turnedDown` when the org did not approve this device,
 * `withdrawn` when the user took back its request to join, `awayTooLong` when the
 * device stayed away for longer than the org lets one (spec 5.11), and `demoEnded`
 * when the org was a demo and its time came (decision 0198).
 */
reason: string, };

/**
 * Why a command failed.
 */
export type CommandError = { 
/**
 * What kind of failure.
 */
kind: ErrorKind, 
/**
 * What happened, in words, for the user and the log.
 */
message: string, };

/**
 * A comment to post on a document: a new thread on the words marked with `id`, or, with
 * `thread`, a reply in it (decision 0114).
 */
export type CommentInput = { 
/**
 * The document.
 */
document: string, 
/**
 * The comment's new id; for a new thread, the id its words are marked with.
 */
id: string, 
/**
 * What it says.
 */
text: string, 
/**
 * The words marked, as they are, for a new thread.
 */
quote: string | null, 
/**
 * The thread it replies in.
 */
thread: string | null, 
/**
 * The people it mentions, by id, who are told.
 */
mentions: Array<string>, };

/**
 * Mail the user is writing, as the UI hands it to the core.
 */
export type Composed = { 
/**
 * The mailbox to send from: by default, the user's own.
 */
from: string | null, 
/**
 * Its subject.
 */
subject: string, 
/**
 * Its body, as rich text.
 */
body: Record<string, unknown> | null, 
/**
 * People, groups and mailboxes, by principal.
 */
to: Array<string>, 
/**
 * Cc.
 */
cc: Array<string>, 
/**
 * Bcc.
 */
bcc: Array<string>, 
/**
 * The item it answers.
 */
replyTo: string | null, 
/**
 * The item it forwards.
 */
forwarded: string | null, 
/**
 * `low`, `normal` or `high`.
 */
importance: string | null, 
/**
 * When a response is asked for by, an RFC 3339 time.
 */
respondBy: string | null, 
/**
 * Whether it asks its recipients to approve or decline it.
 */
approval: boolean, 
/**
 * Whether it is an internal note in a ticket, to the ticket's mailbox alone
 * (decision 0103).
 */
note: boolean, 
/**
 * The files it attaches, by id: from `attachFile`, or the forwarded item's, which the
 * user may pass on (decisions 0076, 0077). Images in the body are attached too.
 */
attachments: Array<string>, };

/**
 * How the account's connection is doing.
 */
export type ConnectionView = { "kind": "connecting" } | { "kind": "catchingUp" } | { "kind": "live" } | { "kind": "offline", 
/**
 * Why the last attempt failed.
 */
reason: string, 
/**
 * When the next attempt is.
 */
retryInSeconds: number, } | { "kind": "orgKeyMismatch" } | { "kind": "waitingForApproval" } | { "kind": "signInRefused", 
/**
 * What the server said.
 */
reason: string, };

/**
 * Someone outside the org, as mail names them.
 */
export type ContactView = { 
/**
 * Their id, as mail names them.
 */
id: string, 
/**
 * Their email address.
 */
address: string, 
/**
 * Their name, if they were given one.
 */
name: string | null, };

/**
 * One conversation in the list.
 */
export type ConversationEntry = { 
/**
 * Its id.
 */
id: string, 
/**
 * `open`, `private` or `announcement` for a channel; `direct` for a direct conversation.
 */
kind: string, 
/**
 * A channel's name; none for a direct conversation, which is named by its people.
 */
name: string | null, 
/**
 * A channel's topic.
 */
topic: string | null, 
/**
 * The space a channel is in.
 */
space: string | null, 
/**
 * That space's name.
 */
spaceName: string | null, 
/**
 * A direct conversation's people other than the user; none when it is the user alone.
 */
participants: Array<string>, 
/**
 * Whether the user is in it: they joined it, or were added to a private channel they do not
 * own (decision 0062); a direct conversation they are in always is.
 */
joined: boolean, 
/**
 * Whether the user starred it.
 */
starred: boolean, 
/**
 * Whether it is archived, and so read-only.
 */
archived: boolean, 
/**
 * Messages from other people the user has not read.
 */
unread: number, 
/**
 * The user's unread notifications about it: mentions, direct messages and replies.
 */
mentions: number, 
/**
 * The message the user has read it through, if they marked one.
 */
readThrough: string | null, 
/**
 * When its newest message was posted.
 */
lastMessageAt: string | null, 
/**
 * Its newest message, as a list of conversations shows it under the name, as Messages
 * does: none when it has none, or the device does not hold it.
 */
last: LastMessage | null, 
/**
 * Whether one of the user's changes to it is not final yet.
 */
pending: boolean, };

/**
 * Chat's list of conversations.
 */
export type ConversationList = { 
/**
 * What the user starred, by name, direct conversations after channels.
 */
starred: Array<ConversationEntry>, 
/**
 * The spaces where the user joined a channel, by name, with their other channels.
 */
spaces: Array<SpaceSection>, 
/**
 * Their other direct conversations, the newest message first.
 */
direct: Array<ConversationEntry>, 
/**
 * Channels they could join, not archived, by space and name.
 */
others: Array<ConversationEntry>, 
/**
 * Direct conversations started here that the people already had (spec 8.2): the id
 * chosen, with the conversation it became, so what showed the first shows the second.
 */
moved: { [key in string]: string }, };

/**
 * A conversation's messages, oldest first, with replies posted to it too.
 */
export type ConversationView = { 
/**
 * The messages.
 */
messages: Array<MessageView>, 
/**
 * Whether the client holds the conversation back to its first message, and all of it
 * is shown. Until then, older messages are shown with a larger window, or read back with
 * `loadOlder`.
 */
atStart: boolean, 
/**
 * Whether the client holds older messages than these: a larger window shows them without
 * asking the server (decision 0089).
 */
olderHeld: boolean, 
/**
 * The user's draft here, if they have one.
 */
draft: DraftView | null, };

/**
 * Someone else's cursor in a watched document (decision 0108): Yjs relative positions,
 * base64-encoded, for the editor to decode with `Y.decodeRelativePosition`.
 */
export type CursorView = { 
/**
 * Whose.
 */
user: string, 
/**
 * Where the selection starts.
 */
anchor: string, 
/**
 * Where it ends, and the caret is.
 */
head: string, };

/**
 * How much is shown at once (spec 9.2).
 */
export type Density = "comfortable" | "compact";

/**
 * A code this device offers for its person's next, with what the new device needs with it.
 */
export type DeviceOfferView = { 
/**
 * The QR code of the link, row by row, `true` dark, without its quiet zone.
 */
modules: Array<Array<boolean>>, 
/**
 * The org's address, for entering by hand.
 */
address: string, 
/**
 * The code, for entering by hand.
 */
code: string, 
/**
 * The org key's fingerprint, in lower-case hex, for comparing by hand.
 */
fingerprint: string, 
/**
 * When the code lapses, as RFC 3339.
 */
expiresAt: string, };

/**
 * One of this person's devices that can sign in.
 */
export type DeviceView = { 
/**
 * Its id.
 */
id: string, 
/**
 * Its name, as it enrolled.
 */
name: string, 
/**
 * Its platform, such as `macos` or `ios`.
 */
platform: string, 
/**
 * Whether it is this device.
 */
current: boolean, 
/**
 * When it last signed in, as RFC 3339, if ever.
 */
lastSeenAt: string | null, };

/**
 * The org's directory (spec 5.6), as the server last sent it.
 */
export type DirectoryView = { 
/**
 * The org.
 */
orgId: string, 
/**
 * Its name.
 */
orgName: string, 
/**
 * The people the user can see.
 */
people: Array<PersonView>, 
/**
 * The groups the user can see. Mailboxes' audiences are not among them: they are in
 * `mailboxes`.
 */
groups: Array<GroupView>, 
/**
 * The org's mailboxes, as addresses (decision 0065). Absent in a directory kept before Mail.
 */
mailboxes: Array<MailboxView>, 
/**
 * The groups the user belongs to, directly or through other groups.
 */
myGroups: Array<string>, 
/**
 * The user's org roles: owner, admin or auditor.
 */
myOrgRoles: Array<string>, 
/**
 * The containers the user can view: spaces, and in later phases channels, folders and
 * mailboxes.
 */
navigation: Array<NavEntryView>, 
/**
 * The org's home space and #home channel, once made (decision 0061). Absent in a
 * directory kept before it was sent.
 */
home: HomeView | null, 
/**
 * After how many days without connecting this device deletes what it holds of the org
 * (spec 5.11, 10.2); none is never, and so is a directory kept before it was sent.
 */
wipeDays: number | null, 
/**
 * When the org's server ends, if it is a demo (decision 0198): this device then deletes
 * what it holds of the org. None is never.
 */
endsAt: string | null, 
/**
 * The org's main address, with no port (decision 0199): this device moves to it if it uses
 * another. None says nothing, as from a server that does not send it.
 */
address: string | null, };

/**
 * Who can reach an item, as its row says it.
 */
export type DocsAccess = { "kind": "space", 
/**
 * The space's name.
 */
name: string, } | { "kind": "mine" } | { "kind": "restricted" } | { "kind": "shared" };

/**
 * A file someone has checked out (decision 0109).
 */
export type DocsCheckOut = { 
/**
 * Who holds it.
 */
by: string, 
/**
 * Since when, in RFC 3339.
 */
at: string, };

/**
 * What kind of container a place in the tree is.
 */
export type DocsFolderKind = "space" | "folder" | "myFiles" | "templates";

/**
 * A space, folder or other container in the browser's tree, with the folders in it.
 */
export type DocsFolderNode = { 
/**
 * Its id.
 */
id: string, 
/**
 * Its name; empty for My files and a space's templates, which the UI names.
 */
name: string, 
/**
 * What it is.
 */
kind: DocsFolderKind, 
/**
 * The folders in it, and a space's templates last, by name.
 */
children: Array<DocsFolderNode>, 
/**
 * Whether some of what is shown is the user's own change, not yet final.
 */
pending: boolean, };

/**
 * What an item in the browser is.
 */
export type DocsItemKind = "folder" | "doc" | "file";

/**
 * A folder, document or file, as the browser lists it.
 */
export type DocsItemView = { 
/**
 * Its id.
 */
id: string, 
/**
 * Its container.
 */
parent: string | null, 
/**
 * Its name: a document's title.
 */
name: string, 
/**
 * What it is.
 */
kind: DocsItemKind, 
/**
 * A file's media type.
 */
mediaType: string | null, 
/**
 * A file's size, in bytes.
 */
size: number | null, 
/**
 * How many items a folder holds, as the device knows them.
 */
items: number | null, 
/**
 * A file's version.
 */
fileVersion: number | null, 
/**
 * Whether a file has a thumbnail.
 */
thumbnail: boolean, 
/**
 * Who owns it.
 */
owner: string, 
/**
 * When it was made, in RFC 3339.
 */
created: string, 
/**
 * When it last changed, in RFC 3339.
 */
modified: string, 
/**
 * Who last changed it.
 */
modifiedBy: string, 
/**
 * Who can reach it.
 */
access: DocsAccess, 
/**
 * Who has a file checked out.
 */
checkOut: DocsCheckOut | null, 
/**
 * Whether the user starred it.
 */
starred: boolean, 
/**
 * Whether some of what is shown is the user's own change, not yet final.
 */
pending: boolean, };

/**
 * What a place holds.
 */
export type DocsListing = { 
/**
 * The place.
 */
place: DocsPlace, 
/**
 * For a container: it, and the containers it is in, outermost first. Empty for a list,
 * and for a container the device does not hold.
 */
path: Array<DocsPathEntry>, 
/**
 * Its items: for a container, folders first and then by name; for Recent, newest first;
 * for the other lists, by name.
 */
items: Array<DocsItemView>, };

/**
 * Docs' navigation: the user's My files, if the device holds it, and the spaces they can
 * see, by name.
 */
export type DocsNavigation = { 
/**
 * My files, with its folders.
 */
myFiles: DocsFolderNode | null, 
/**
 * The spaces, with their folders.
 */
spaces: Array<DocsFolderNode>, };

/**
 * One container above a place, for its path.
 */
export type DocsPathEntry = { 
/**
 * Its id.
 */
id: string, 
/**
 * Its name; empty for My files and a space's templates.
 */
name: string, 
/**
 * What it is.
 */
kind: DocsFolderKind, };

/**
 * Where the browser is: one of Docs' lists, or a container.
 */
export type DocsPlace = { "kind": "recent" } | { "kind": "starred" } | { "kind": "shared" } | { "kind": "folder", 
/**
 * Its id.
 */
id: string, };

/**
 * What the user may do with a document's content, as the server says when a session opens.
 */
export type DocumentAccess = "edit" | "comment" | "view";

/**
 * One comment in a thread.
 */
export type DocumentComment = { 
/**
 * Its id.
 */
id: string, 
/**
 * Who wrote it.
 */
author: string, 
/**
 * What they wrote.
 */
text: string, 
/**
 * When it was last written, RFC 3339.
 */
at: string, };

/**
 * What an open document's channel carries besides updates, as JSON.
 */
export type DocumentMessage = { "kind": "access", 
/**
 * Edit, comment or only view.
 */
access: DocumentAccess, } | { "kind": "ended" };

/**
 * A comment thread on a document, as the panel beside it shows it.
 */
export type DocumentThread = { 
/**
 * Its id: its first comment's, which the mark on its words carries.
 */
id: string, 
/**
 * The words it began on, as they were.
 */
quote: string | null, 
/**
 * The words its mark covers now; none once they are all deleted.
 */
words: string | null, 
/**
 * Whether it is resolved.
 */
resolved: boolean, 
/**
 * Its comments, the first first and then the replies, oldest first.
 */
comments: Array<DocumentComment>, };

/**
 * One of a document's versions.
 */
export type DocumentVersion = { 
/**
 * The document's version number.
 */
version: number, 
/**
 * When it was made, RFC 3339.
 */
at: string, 
/**
 * Who edited the document since the version before.
 */
editors: Array<string>, 
/**
 * Its Yjs snapshot, base64-encoded: for the editor to show or compare it by, and for
 * [`Account::restore_document_version`].
 */
snapshot: string, 
/**
 * Its name, if someone named it.
 */
name: string | null, };

/**
 * The user's draft in a conversation or thread (decision 0056).
 */
export type DraftView = { 
/**
 * What they wrote, as rich text.
 */
body: Record<string, unknown>, 
/**
 * The files it attaches (decision 0076).
 */
attachments: Array<AttachmentView>, 
/**
 * When it is to be sent, if it is scheduled.
 */
sendAt: string | null, 
/**
 * The id of the message it is sent as, if it is scheduled.
 */
sendId: string | null, 
/**
 * Whether the user's last change to it has not reached the server yet.
 */
pending: boolean, };

/**
 * Where a drag of files is.
 */
export type DropPhase = "over" | "left" | "dropped";

/**
 * Enrolling this device in an org with an invitation (spec 5.3).
 */
export type EnrolInput = { 
/**
 * The org address, such as `scribant.example.gov`, with `:port` if not 443.
 */
address: string, 
/**
 * The org key's fingerprint, as the user confirmed it.
 */
fingerprint: string, 
/**
 * The enrolment code from the invitation.
 */
code: string, 
/**
 * What to call this device.
 */
deviceName: string, 
/**
 * Certificate authorities to trust besides the system's, as PEM, for a self-hosted server
 * with its own.
 */
certificates: Array<string>, };

/**
 * What a link gives a new device: read from a scanned code, or a link opened from outside.
 */
export type EnrolmentLinkView = { 
/**
 * The org's address, with `:port` if not 443.
 */
address: string, 
/**
 * The org key's fingerprint, in lower-case hex.
 */
fingerprint: string, 
/**
 * The enrolment code.
 */
code: string, };

/**
 * What kind of failure a command met, for the UI to choose what to say.
 */
export type ErrorKind = "unreachable" | "untrusted" | "orgKeyMismatch" | "refused" | "notAllowed" | "noAccount" | "failed";

/**
 * A file's content on this device, in the encrypted cache (spec 5.11).
 */
export type FileContentView = { 
/**
 * The file.
 */
file: string, 
/**
 * The version.
 */
version: number, 
/**
 * Whether this is the thumbnail rather than the content.
 */
thumbnail: boolean, 
/**
 * The file's name at that version.
 */
name: string, 
/**
 * The media type of the content.
 */
mediaType: string, 
/**
 * Its size in bytes.
 */
size: number, };

/**
 * A copy of a file, opened in its app, was saved there.
 */
export type FileSaved = { 
/**
 * The account.
 */
account: string, 
/**
 * The file.
 */
file: string, 
/**
 * The copy's name.
 */
name: string, };

/**
 * One version of a file (spec 8.4, decision 0109).
 */
export type FileVersionView = { 
/**
 * Its number, from 1.
 */
version: number, 
/**
 * The file's name when it was made.
 */
name: string, 
/**
 * Its media type.
 */
mediaType: string, 
/**
 * Its size in bytes.
 */
size: number, 
/**
 * Who made it, by uploading or restoring.
 */
by: string, 
/**
 * When, in RFC 3339.
 */
at: string, 
/**
 * The version it restored, if it was made that way.
 */
restoredFrom: number | null, 
/**
 * Whether it has a thumbnail.
 */
thumbnail: boolean, };

/**
 * Where a drag of files is, in the window's own coordinates, as the page measures them.
 */
export type FilesDrop = { 
/**
 * `over` while files are dragged over the window, `left` when they leave it, and
 * `dropped` when they are let go.
 */
phase: DropPhase, 
/**
 * For `dropped`, the id to attach them by.
 */
drop: string | null, 
/**
 * How many files, when known.
 */
count: number, 
/**
 * Where, in CSS pixels from the window's top left.
 */
x: number, 
/**
 * Where, down.
 */
y: number, };

/**
 * A file format a document comes in or goes out as.
 */
export type Format = "markdown" | "docx" | "pdf";

/**
 * What a message window asks of the main window.
 */
export type FromWindow = { "kind": "reading", state: ReadingView | null, } | { "kind": "discuss", account: string, people: Array<string>, body: JsonValue, } | { "kind": "open", account: string, object: string, };

/**
 * How far a snapshot has come (decision 0172).
 */
export type Getting = { 
/**
 * Objects received so far.
 */
received: number, 
/**
 * How many the snapshot holds, once the server has said.
 */
total: number | null, };

/**
 * A grant on an object (spec 4.10).
 */
export type GrantView = { 
/**
 * Its id, to revoke it by.
 */
id: string, 
/**
 * The object it is on.
 */
object: string, 
/**
 * The person or group who holds it.
 */
principal: string, 
/**
 * The role, such as `coldline.viewer`.
 */
role: string, 
/**
 * Who granted it.
 */
grantedBy: string, 
/**
 * When, in RFC 3339.
 */
grantedAt: string, 
/**
 * When it lapses, if it does.
 */
expiresAt: string | null, 
/**
 * Why, if the granter said.
 */
reason: string | null, 
/**
 * For an implicit grant, the field it comes from (spec 4.12, decision 0030). It cannot be
 * revoked; changing the field changes it.
 */
field: string | null, 
/**
 * For a grant from an attachment, the object the file is attached to (spec 4.5, decision
 * 0031). It cannot be revoked; it goes with the attachment and follows that object's
 * access.
 */
via: string | null, };

/**
 * A group in the directory.
 */
export type GroupView = { 
/**
 * Its id.
 */
id: string, 
/**
 * Its name.
 */
name: string, 
/**
 * Whether it is All Members, which holds everyone in the org (decision 0061).
 */
everyone: boolean, };

/**
 * Whether a place is on the device.
 */
export type HoldingState = { "kind": "held" } | { "kind": "getting", 
/**
 * Objects received so far.
 */
received: number, 
/**
 * How many there are, once the server has said.
 */
total: number | null, } | { "kind": "missing" } | { "kind": "unavailable" };

/**
 * Whether a place a screen shows is on the device (decision 0184): a channel, folder, list
 * or object, which the device keeps once it has been opened.
 */
export type HoldingView = { 
/**
 * Its name, from the directory or from what the device holds, if either names it.
 */
name: string | null, 
/**
 * Whether it is here.
 */
state: HoldingState, };

/**
 * A document or file the user opened, made or changed lately (decision 0113).
 */
export type HomeDocument = { 
/**
 * The item, as Docs lists it.
 */
item: DocsItemView, 
/**
 * The containers it is in, outermost first.
 */
path: Array<DocsPathEntry>, };

/**
 * An issue assigned to the user (decision 0113).
 */
export type HomeIssue = { 
/**
 * The issue.
 */
issue: IssueSummary, 
/**
 * Its list's name.
 */
listName: string, };

/**
 * A mail conversation that Home lists (decision 0078): one that waits on the user or on others,
 * asks for their decision, or that they starred. Shown by its newest item in the mailbox that
 * makes it theirs.
 */
export type HomeMail = { 
/**
 * The conversation: its first item's id.
 */
conversation: string, 
/**
 * Its newest item in `mailbox`.
 */
item: string, 
/**
 * The mailbox it is in: the user's own, or a role mailbox's they claimed it in.
 */
mailbox: string, 
/**
 * That item's sender: the audience of the mailbox it was sent from.
 */
from: string, 
/**
 * Who wrote it.
 */
author: string, 
/**
 * Its subject.
 */
subject: string, 
/**
 * The start of its text.
 */
snippet: string, 
/**
 * When it was sent.
 */
at: string, 
/**
 * Whether any of its items in `mailbox` is unread.
 */
unread: boolean, 
/**
 * Whether the user starred any of them.
 */
starred: boolean, 
/**
 * When a response from the mailbox is asked for by, while none has been written.
 */
waitingOnMe: string | null, 
/**
 * When a response to the mailbox's mail is asked for by, while nobody has answered.
 */
waitingOnOthers: string | null, 
/**
 * Whether an item asks the user to approve or decline it, and they have not.
 */
awaitingDecision: boolean, 
/**
 * Its ticket, if it is one assigned to the user (decision 0103).
 */
ticket: MailTicket | null, 
/**
 * Whether it holds mail the user is sending that is not sent yet.
 */
pending: boolean, };

/**
 * Why something is in "Needs you", in the order the rules take them.
 */
export type HomeNeed = { "reason": "approval", 
/**
 * The conversation.
 */
mail: HomeMail, } | { "reason": "reply", 
/**
 * The conversation.
 */
mail: HomeMail, } | { "reason": "unread", 
/**
 * The conversation.
 */
conversation: ConversationEntry, };

/**
 * Home for one account.
 */
export type HomeOverview = { 
/**
 * Up to three cards: approvals asked of the user, then mail waiting on them, soonest due
 * first, then direct messages and mentions not yet read, newest first.
 */
needsYou: Array<HomeNeed>, 
/**
 * Conversations the user is in with messages or mentions they have not read, newest
 * first.
 */
unread: Array<ConversationEntry>, 
/**
 * Mail waiting on the user's reply or decision, soonest due first; then any not due by a
 * time, newest first.
 */
waitingOnMe: Array<HomeMail>, 
/**
 * Mail the user sent that waits on others, soonest due first.
 */
waitingOnOthers: Array<HomeMail>, 
/**
 * Tickets assigned to the user and not solved (decision 0103): the most urgent first,
 * those waiting on the customer after the rest, then the newest.
 */
tickets: Array<HomeMail>, 
/**
 * Issues assigned to the user and not done: the most severe first, then the most lately
 * changed.
 */
issues: Array<HomeIssue>, 
/**
 * The documents and files the user opened, made or changed lately, newest first: Docs'
 * Recent, at most [`DOCUMENTS_MOST`].
 */
documents: Array<HomeDocument>, 
/**
 * What the user starred, newest first.
 */
starred: Array<HomeStarred>, };

/**
 * Something the user starred.
 */
export type HomeStarred = { "kind": "conversation", 
/**
 * The conversation.
 */
conversation: ConversationEntry, } | { "kind": "mail", 
/**
 * The conversation.
 */
mail: HomeMail, };

/**
 * The org's home: an open space named for the org, and its #home channel, which every member
 * is in and nobody leaves (decision 0061).
 */
export type HomeView = { 
/**
 * The space.
 */
space: string, 
/**
 * Its #home channel.
 */
channel: string, };

/**
 * One change in an issue's history.
 */
export type IssueChangeView = { 
/**
 * The version it made.
 */
version: number, 
/**
 * When, RFC 3339.
 */
at: string, 
/**
 * Who.
 */
by: string, 
/**
 * `create`, `update`, `transition` and so on.
 */
change: string, 
/**
 * What it changed.
 */
changes: unknown, };

/**
 * A comment on an issue.
 */
export type IssueCommentView = { 
/**
 * Its id.
 */
id: string, 
/**
 * Who wrote it.
 */
author: string, 
/**
 * When, RFC 3339.
 */
createdAt: string, 
/**
 * Whether it was changed since.
 */
edited: boolean, 
/**
 * What it says, as a rich-text document.
 */
body: unknown, 
/**
 * The files it attaches.
 */
attachments: Array<AttachmentView>, 
/**
 * The version the server last sent; 0 if only written here so far.
 */
version: number, 
/**
 * Whether the user's change to it is not yet final.
 */
pending: boolean, };

/**
 * A component of a list, with how many of its issues are not yet fixed or closed.
 */
export type IssueComponentCount = { 
/**
 * Its name.
 */
name: string, 
/**
 * Its issues not yet fixed or closed.
 */
open: number, };

/**
 * How many issues of a list are in each status.
 */
export type IssueCounts = { 
/**
 * Filed and not yet triaged.
 */
triage: number, 
/**
 * Triaged, not started.
 */
open: number, 
/**
 * Being worked on.
 */
progress: number, 
/**
 * Fixed.
 */
fixed: number, 
/**
 * Closed without a fix.
 */
wontfix: number, };

/**
 * Which of a list's issues to show. Every condition given must hold.
 */
export type IssueFilter = { 
/**
 * Only these statuses; none for every status.
 */
statuses?: Array<string>, 
/**
 * Only issues assigned to this person: an id, `me`, or `none` for those unassigned.
 */
assignee?: string, 
/**
 * Only this severity, or `none` for those without one.
 */
severity?: string, 
/**
 * Only this component.
 */
component?: string, 
/**
 * Only this milestone, by id.
 */
milestone?: string, 
/**
 * Only issues whose title or key holds this text, ignoring case.
 */
text?: string, 
/**
 * Fixed issues only if they changed at or after this time (RFC 3339): a board's
 * recent work, beside what is still to do.
 */
fixedSince?: string, };

/**
 * An issue list, as Issues' sidebar shows it.
 */
export type IssueListEntry = { 
/**
 * Its id.
 */
id: string, 
/**
 * The space it is in.
 */
space: string, 
/**
 * The space's name, if the device holds it.
 */
spaceName: string | null, 
/**
 * Its name.
 */
name: string, 
/**
 * Its key, such as `BUG`, which its issues' keys start with.
 */
key: string, 
/**
 * What it is for, in Markdown.
 */
description: string | null, 
/**
 * Its components, in order.
 */
components: Array<string>, 
/**
 * Its milestones: open ones first, by due date, then closed ones.
 */
milestones: Array<IssueMilestone>, 
/**
 * How many of its issues are in each status.
 */
counts: IssueCounts, 
/**
 * Its issues assigned to the user that are not yet fixed or closed.
 */
assignedToMe: number, 
/**
 * Its issues assigned to nobody that are not yet fixed or closed.
 */
unassigned: number, 
/**
 * Each of its components, in order, with how many of its issues are not yet done.
 */
componentCounts: Array<IssueComponentCount>, 
/**
 * The version the server last sent; 0 if only made here so far.
 */
version: number, 
/**
 * Whether the user's change to it is not yet final.
 */
pending: boolean, };

/**
 * A list's issues, as a filter chooses them.
 */
export type IssueListView = { 
/**
 * The list, if the device holds it.
 */
list: IssueListEntry | null, 
/**
 * Its issues the filter chooses, newest first.
 */
issues: Array<IssueSummary>, };

/**
 * A milestone of a list.
 */
export type IssueMilestone = { 
/**
 * Its id.
 */
id: string, 
/**
 * Its name, such as `Release 0.3`.
 */
name: string, 
/**
 * When it is due, as a date (`2026-12-04`), if it has one.
 */
due: string | null, 
/**
 * Whether it is closed.
 */
closed: boolean, 
/**
 * Its issues not yet fixed or closed.
 */
open: number, 
/**
 * Its issues fixed or closed.
 */
done: number, 
/**
 * The version the server last sent; 0 if only made here so far.
 */
version: number, 
/**
 * Whether the user's change to it is not yet final.
 */
pending: boolean, };

/**
 * A ticket that reports an issue, as the issue shows it.
 */
export type IssueReport = { 
/**
 * The ticket's number, such as `SUPPORT-318`.
 */
ticket: string, 
/**
 * `new`, `open`, `waiting` (on the customer) or `solved`.
 */
status: string, 
/**
 * The support mailbox.
 */
mailbox: string, 
/**
 * The conversation, by its first item, if the device holds it.
 */
conversation: string | null, 
/**
 * The customer who wrote it, if the device holds the mail.
 */
customer: string | null, };

/**
 * A space an issue list can be made in.
 */
export type IssueSpace = { 
/**
 * Its id.
 */
id: string, 
/**
 * Its name.
 */
name: string, };

/**
 * An issue as a list shows it.
 */
export type IssueSummary = { 
/**
 * Its id.
 */
id: string, 
/**
 * The list it is in.
 */
list: string, 
/**
 * Its key, such as `BUG-142`; for one not yet numbered, the list's key alone.
 */
key: string, 
/**
 * Its number in its list, once the server has given it one.
 */
number: number | null, 
/**
 * Its title.
 */
title: string, 
/**
 * `triage`, `open`, `progress`, `fixed` or `wontfix`.
 */
status: string, 
/**
 * `low`, `medium`, `high` or `critical`, once triaged.
 */
severity: string | null, 
/**
 * Who it is assigned to.
 */
assignee: string | null, 
/**
 * Who filed it.
 */
reporter: string, 
/**
 * Its list's component it is in.
 */
component: string | null, 
/**
 * Its milestone's id.
 */
milestone: string | null, 
/**
 * When it was filed, RFC 3339.
 */
createdAt: string, 
/**
 * When it last changed, RFC 3339.
 */
modifiedAt: string, 
/**
 * How many comments it has.
 */
comments: number, 
/**
 * How many files it attaches.
 */
attachments: number, 
/**
 * The version the server last sent; 0 if only filed here so far.
 */
version: number, 
/**
 * Whether the user's change to it is not yet final.
 */
pending: boolean, 
/**
 * Why the server refused filing it, when it did: the user may file it again or discard it.
 */
refused: Refusal | null, };

/**
 * One issue, with what it says and its comments.
 */
export type IssueView = { 
/**
 * The issue as a list shows it.
 */
issue: IssueSummary, 
/**
 * What it says, as a rich-text document.
 */
description: unknown, 
/**
 * The files it attaches.
 */
attachments: Array<AttachmentView>, 
/**
 * Its comments, oldest first.
 */
comments: Array<IssueCommentView>, 
/**
 * Its list.
 */
list: IssueListEntry | null, 
/**
 * The support tickets that report it (decision 0106).
 */
reports: Array<IssueReport>, 
/**
 * How many customers wait on it: its reports whose tickets are not solved.
 */
waiting: number, };

/**
 * Issues' navigation: the lists the user can see, and the spaces they are in.
 */
export type IssuesNavigation = { 
/**
 * The lists, by space name and then by name.
 */
lists: Array<IssueListEntry>, 
/**
 * The spaces the user can see, by name: where a new list may go, if they may contribute
 * there.
 */
spaces: Array<IssueSpace>, };

export type JsonValue = number | string | boolean | Array<JsonValue> | { [key in string]: JsonValue } | null;

/**
 * What the person chose when asked about a draft they were closing.
 */
export type KeepChoice = "save" | "delete" | "cancel";

/**
 * The words of the question, in the person's language (decision 0045).
 */
export type KeepQuestion = { title: string, message: string, save: string, delete: string, cancel: string, };

/**
 * A message the user keeps for later, with where it is: what Chat's Saved lists, and a
 * conversation's pins (decision 0056).
 */
export type KeptMessage = { 
/**
 * The message, as a conversation shows it.
 */
message: MessageView, 
/**
 * The conversation it is in.
 */
conversation: string, 
/**
 * For a reply, the message whose thread it is in.
 */
thread: string | null, };

/**
 * A conversation's newest message, in brief: enough to show who said what last, and to mark
 * the conversation read through it.
 */
export type LastMessage = { 
/**
 * Its id.
 */
id: string, 
/**
 * Who wrote it, or for a notice, who made it happen.
 */
author: string, 
/**
 * The start of its words, on one line; empty for a notice, or a message of files alone.
 */
words: string, 
/**
 * How many files it attaches.
 */
files: number, 
/**
 * For a system notice, what happened: `joined`, `renamed`, and so on.
 */
notice: string | null, 
/**
 * For a notice, the person or group it is about.
 */
noticeSubject: string | null, 
/**
 * For a notice, its text, such as a new name.
 */
noticeText: string | null, };

/**
 * A link's preview.
 */
export type LinkPreviewView = { "kind": "object", 
/**
 * The object, with the user's changes not yet final shown.
 */
object: ObjectView, 
/**
 * The nearest place in the user's navigation it is in, such as its channel or space.
 */
place: NavEntryView | null, } | { "kind": "unavailable" } | { "kind": "external", 
/**
 * The page's address, after redirects.
 */
url: string, 
/**
 * The site's name.
 */
siteName: string | null, 
/**
 * The page's title.
 */
title: string, 
/**
 * Its description.
 */
description: string | null, 
/**
 * Its image, if it has one.
 */
image: PreviewImage | null, } | { "kind": "nothing" } | { "kind": "off" };

/**
 * What the UI can watch.
 */
export type LiveQuery = { "kind": "account" } | { "kind": "directory" } | { "kind": "children", 
/**
 * The container.
 */
parent: string, 
/**
 * Whether to include objects in the trash.
 */
includeTrashed: boolean, } | { "kind": "object", 
/**
 * Its id.
 */
id: string, } | { "kind": "annotations", 
/**
 * The object.
 */
object: string, } | { "kind": "outbox" } | { "kind": "uploads" } | { "kind": "notifications" } | { "kind": "conversation", 
/**
 * The channel or direct conversation.
 */
conversation: string, 
/**
 * Shows at most this many of the newest messages, so that a long conversation is as
 * quick to show as a short one; without it, every message held (decision 0089).
 */
newest?: number, 
/**
 * Shows back to this message too, when it is held: one being landed on.
 */
through?: string, } | { "kind": "thread", 
/**
 * The message.
 */
message: string, } | { "kind": "conversations" } | { "kind": "saved" } | { "kind": "pins", 
/**
 * The channel or direct conversation.
 */
conversation: string, } | { "kind": "home" } | { "kind": "mailNavigation" } | { "kind": "mailList", 
/**
 * The mailbox.
 */
mailbox: string, 
/**
 * Which list.
 */
folder: MailFolder, } | { "kind": "mailQuarantine" } | { "kind": "mailConversation", 
/**
 * The conversation: its first item's id.
 */
conversation: string, } | { "kind": "mailDrafts" } | { "kind": "mailSettings" } | { "kind": "savedSearches" } | { "kind": "recentSearches" } | { "kind": "notificationSettings" } | { "kind": "notificationLevel", 
/**
 * The container.
 */
container: string, } | { "kind": "issuesNavigation" } | { "kind": "issueList", 
/**
 * The list.
 */
list?: string, 
/**
 * Which of its issues.
 */
filter?: IssueFilter, } | { "kind": "issue", 
/**
 * The issue.
 */
issue: string, } | { "kind": "docsNavigation" } | { "kind": "docsListing", 
/**
 * The place.
 */
place: DocsPlace, } | { "kind": "holding", 
/**
 * The place.
 */
id: string, };

/**
 * A live query's result.
 */
export type LiveResult = { "kind": "account", "value": AccountView } | { "kind": "holding", "value": HoldingView } | { "kind": "directory", "value": DirectoryView | null } | { "kind": "children", "value": Array<ObjectView> } | { "kind": "object", "value": ObjectView | null } | { "kind": "annotations", "value": Array<AnnotationView> } | { "kind": "outbox", "value": Array<OutboxEntryView> } | { "kind": "uploads", "value": Array<UploadView> } | { "kind": "notifications", "value": Array<NotificationView> } | { "kind": "conversation", "value": ConversationView } | { "kind": "thread", "value": ThreadView } | { "kind": "conversations", "value": ConversationList } | { "kind": "saved", "value": SavedMessages } | { "kind": "pins", "value": Array<KeptMessage> } | { "kind": "home", "value": HomeOverview } | { "kind": "mailNavigation", "value": MailNavigation } | { "kind": "mailList", "value": MailList } | { "kind": "mailConversation", "value": MailConversationView } | { "kind": "mailQuarantine", "value": MailList } | { "kind": "mailDrafts", "value": Array<MailDraftView> } | { "kind": "mailSettings", "value": MailSettings } | { "kind": "savedSearches", "value": Array<SavedSearchView> } | { "kind": "recentSearches", "value": Array<SearchQueryView> } | { "kind": "notificationSettings", "value": NotificationSettingsView } | { "kind": "notificationLevel", "value": NotificationLevelView } | { "kind": "issuesNavigation", "value": IssuesNavigation } | { "kind": "issueList", "value": IssueListView } | { "kind": "issue", "value": IssueView | null } | { "kind": "docsNavigation", "value": DocsNavigation } | { "kind": "docsListing", "value": DocsListing };

/**
 * An address a message from outside asks for its answers to go to.
 */
export type MailAnswerTo = { 
/**
 * The address.
 */
address: string, 
/**
 * The name written with it, if any.
 */
name: string | null, };

/**
 * The user's out-of-office reply.
 */
export type MailAway = { 
/**
 * When it starts, an RFC 3339 time.
 */
starts: string, 
/**
 * When it ends.
 */
ends: string, 
/**
 * The reply's subject.
 */
subject: string, 
/**
 * The reply's body, as rich text.
 */
body: Record<string, unknown> | null, };

/**
 * How a sender fared in the gateway's checks: `pass`, `fail` or `none` for each.
 */
export type MailChecks = { 
/**
 * SPF.
 */
spf: string, 
/**
 * DKIM.
 */
dkim: string, 
/**
 * DMARC.
 */
dmarc: string, 
/**
 * The spam score, of which 5 or more is held.
 */
score: number | null, 
/**
 * Whether the checks could not run.
 */
failed: boolean, 
/**
 * Whether it is a notice the server made from the relay's signed report of a failure,
 * not mail that came through the gateway, so the sender's checks do not apply (decision
 * 0102).
 */
relayed: boolean, };

/**
 * A claim on an item in a role mailbox (decision 0066): the earliest stands.
 */
export type MailClaim = { 
/**
 * The role mailbox.
 */
mailbox: string, 
/**
 * Who claimed it.
 */
by: string, 
/**
 * Whether they marked it done.
 */
done: boolean, 
/**
 * Whether the user's change to it is not final yet.
 */
pending: boolean, };

/**
 * A conversation: its items, oldest first, and the user's drafts answering it.
 */
export type MailConversationView = { 
/**
 * Its items, oldest first.
 */
items: Array<MailItemView>, 
/**
 * The user's drafts replying to or forwarding one of them.
 */
drafts: Array<MailDraftView>, };

/**
 * A recipient's decision on an item that asks for approval.
 */
export type MailDecision = { 
/**
 * Who decided.
 */
by: string, 
/**
 * `approved` or `declined`.
 */
decision: string, 
/**
 * Whether it is the user's, not final yet.
 */
pending: boolean, };

/**
 * What happened to mail sent to someone outside (decision 0099).
 */
export type MailDelivery = { 
/**
 * The contact.
 */
contact: string, 
/**
 * `waiting`, `sent` or `failed`.
 */
status: string, 
/**
 * When it last changed.
 */
at: string, 
/**
 * What their server said, if it said anything.
 */
reply: string | null, 
/**
 * While waiting, when it is tried next.
 */
next: string | null, };

/**
 * One of the user's drafts (decision 0067).
 */
export type MailDraftView = { 
/**
 * Its id, which the item will have when it is sent.
 */
id: string, 
/**
 * What it holds.
 */
mail: Composed, 
/**
 * The files it attaches, as `mail.attachments` names them, with what this device knows
 * of each: name, size, and how far its upload has gone.
 */
files: Array<AttachmentView>, 
/**
 * When it is to be sent, if it is scheduled.
 */
sendAt: string | null, 
/**
 * When it was last saved.
 */
savedAt: string, 
/**
 * Whether the user's last change to it is not final yet.
 */
pending: boolean, };

/**
 * An item filed in one of the user's mailboxes.
 */
export type MailFiling = { 
/**
 * The mailbox.
 */
mailbox: string, 
/**
 * `archive`, or a folder's id.
 */
folder: string, };

/**
 * Which of a mailbox's lists to show.
 */
export type MailFolder = { "kind": "inbox" } | { "kind": "sent" } | { "kind": "archive" } | { "kind": "trash" } | { "kind": "starred" } | { "kind": "folder", 
/**
 * The folder.
 */
id: string, } | { "kind": "label", 
/**
 * The label.
 */
id: string, };

/**
 * What the gateway found in mail from outside (decision 0098).
 */
export type MailFromOutside = { 
/**
 * The sender's checks.
 */
checks: MailChecks, 
/**
 * `spam`, `forged` or `failed`, if it was held in quarantine.
 */
quarantine: string | null, 
/**
 * When it was let through, if it was held.
 */
released: string | null, 
/**
 * Its sanitised HTML, a file, if it had any: `Account::mail_html` reads it.
 */
html: string | null, 
/**
 * The remote images its HTML names, which load only when asked.
 */
remoteImages: Array<string>, 
/**
 * How many attachments it had past those kept as files.
 */
moreAttachments: number, 
/**
 * The message as it came, a file.
 */
original: string | null, 
/**
 * Whether it says it was sent by itself, as lists and bounces are.
 */
automatic: boolean, 
/**
 * Where its sender asks for answers to go (its `Reply-To`), when that is not to the
 * sender: a reply is addressed to these.
 */
answerTo: Array<MailAnswerTo>, };

/**
 * One item, as a conversation shows it.
 */
export type MailItemView = { 
/**
 * Its id.
 */
id: string, 
/**
 * Its conversation.
 */
conversation: string, 
/**
 * Who wrote it.
 */
author: string, 
/**
 * The audience of the mailbox it was sent from.
 */
from: string, 
/**
 * To, Cc and Bcc: the Bcc holds only what the user may see (decision 0030).
 */
to: Array<string>, 
/**
 * Cc.
 */
cc: Array<string>, 
/**
 * Bcc.
 */
bcc: Array<string>, 
/**
 * Its subject.
 */
subject: string, 
/**
 * Its body, as rich text.
 */
body: Record<string, unknown> | null, 
/**
 * The files it attaches, in order (decision 0076).
 */
attachments: Array<AttachmentView>, 
/**
 * When it was sent.
 */
at: string, 
/**
 * The item it answers.
 */
replyTo: string | null, 
/**
 * The item it forwards.
 */
forwarded: string | null, 
/**
 * `away` or `forwarded` for mail Mail sent by itself (decision 0067).
 */
auto: string | null, 
/**
 * `low` or `high`, if not normal.
 */
importance: string | null, 
/**
 * When a response is asked for by.
 */
respondBy: string | null, 
/**
 * Whether it asks its recipients to approve or decline it.
 */
approval: boolean, 
/**
 * The decisions on it.
 */
decisions: Array<MailDecision>, 
/**
 * The standing claim in each role mailbox it reached.
 */
claims: Array<MailClaim>, 
/**
 * For a conversation's first item, its ticket in each support mailbox (decision 0103).
 */
tickets: Array<MailTicket>, 
/**
 * Whether it is an internal note in a ticket, which only the mailbox's people read and
 * which is never sent outside (decision 0103).
 */
note: boolean, 
/**
 * Whether the user has read it; what they wrote is read.
 */
read: boolean, 
/**
 * Whether the user starred it.
 */
starred: boolean, 
/**
 * The user's labels on it.
 */
labels: Array<string>, 
/**
 * Where the user filed it.
 */
filed: Array<MailFiling>, 
/**
 * Who has opened it, if the user sent it.
 */
receipts: Array<MailReceipt>, 
/**
 * Whether it is mail the user is sending that is not sent yet. Their other changes to
 * it, such as reading, starring or filing it, show at once and are not marked.
 */
pending: boolean, 
/**
 * If Mail refused to send it.
 */
refused: RefusedPost | null, 
/**
 * For mail from outside, what the gateway found (decision 0098).
 */
outside: MailFromOutside | null, 
/**
 * For mail sent outside, what happened to each outside recipient (decision 0099), by
 * contact.
 */
delivery: Array<MailDelivery>, };

/**
 * A mailbox's list.
 */
export type MailList = { 
/**
 * Its conversations, newest first.
 */
rows: Array<MailRow>, 
/**
 * Whether the client holds the Mail container back to its first item; until then,
 * older items may be read back.
 */
atStart: boolean, };

/**
 * Mail's navigation: the user's mailboxes, folders and labels.
 */
export type MailNavigation = { 
/**
 * The org's Mail container, once the client holds it: what reading back older mail
 * reads.
 */
container: string | null, 
/**
 * The user's own mailbox first, then those they are a delegate for, then role mailboxes
 * by address. Their own is missing until it is made: opening Mail makes it.
 */
mailboxes: Array<MailboxEntry>, 
/**
 * Their folders, by name.
 */
folders: Array<MailTag>, 
/**
 * Their labels, by name.
 */
labels: Array<MailTag>, 
/**
 * Their drafts, scheduled ones among them.
 */
drafts: number, 
/**
 * How much mail from outside is held in quarantine for their mailboxes (decision 0100).
 */
quarantined: number, 
/**
 * Whether the client holds the Mail container back to its first item.
 */
atStart: boolean, };

/**
 * That a reader opened an item the user sent.
 */
export type MailReceipt = { 
/**
 * Who.
 */
reader: string, 
/**
 * When they first opened it.
 */
at: string, };

/**
 * One conversation in a mailbox's list. Outside Sent it is shown by the conversation's newest
 * item, wherever that is filed, as Mac mail shows a thread; in Sent, by its newest item there.
 * Its marks (unread, starred, labels, claim) are those of its items in the list.
 */
export type MailRow = { 
/**
 * The conversation: its first item's id.
 */
conversation: string, 
/**
 * The item it is shown by.
 */
item: string, 
/**
 * Every item of the conversation the device holds, oldest first: what the list's actions
 * file, mark and delete, as the conversation's own actions do.
 */
items: Array<string>, 
/**
 * The conversation's newest item someone else wrote: what Mark as Unread marks, since
 * what the user wrote is always read. `None` if they wrote it all.
 */
received: string | null, 
/**
 * That item's sender: the audience of the mailbox it was sent from.
 */
from: string, 
/**
 * Who wrote it.
 */
author: string, 
/**
 * Who its newest item in this list is to, for the Sent list.
 */
to: Array<string>, 
/**
 * Its subject.
 */
subject: string, 
/**
 * The start of its text.
 */
snippet: string, 
/**
 * When it was sent.
 */
at: string, 
/**
 * How many items the conversation has, as the device holds them; in Sent, how many of
 * them are there.
 */
count: number, 
/**
 * Whether any of them is unread.
 */
unread: boolean, 
/**
 * Whether any of them is starred.
 */
starred: boolean, 
/**
 * The newest item's importance, if not normal.
 */
importance: string | null, 
/**
 * When a response is asked for by, if it is.
 */
respondBy: string | null, 
/**
 * When a response from this list's mailbox is asked for by, while the conversation has
 * none yet: "Waiting on me" (spec 8.3, decision 0069).
 */
waitingOnMe: string | null, 
/**
 * When a response to mail this list's mailbox sent is asked for by, while nobody has
 * answered: "Waiting on others" (spec 8.3, decision 0069).
 */
waitingOnOthers: string | null, 
/**
 * Whether an item asks the user to approve or decline it, and they have not.
 */
awaitingDecision: boolean, 
/**
 * The claim on it in this list's mailbox, if a role mailbox's; for a ticket, its
 * assignee's.
 */
claim: MailClaim | null, 
/**
 * Its ticket in this list's mailbox, if that is a support mailbox (decision 0103).
 */
ticket: MailTicket | null, 
/**
 * The user's labels on its items.
 */
labels: Array<string>, 
/**
 * Whether any of its items attaches files.
 */
attached: boolean, 
/**
 * Whether it holds mail the user is sending that is not sent yet.
 */
pending: boolean, 
/**
 * The newest item, if Mail refused to send it.
 */
refused: RefusedPost | null, 
/**
 * In the Quarantine, why the gateway held it: `spam`, `forged` or `failed`
 * (decision 0098).
 */
held: string | null, 
/**
 * Whether mail in it that went outside failed to reach someone (decision 0100).
 */
undelivered: boolean, 
/**
 * Whether any of its items came from outside, so the row is marked so whoever wrote the
 * newest (decision 0101).
 */
outside: boolean, };

/**
 * A rule that files the user's incoming mail (decision 0067): every condition given must
 * hold, and then each action given is taken.
 */
export type MailRule = { 
/**
 * Its id; the order rules were made in is the order they run.
 */
id: string, 
/**
 * Sent by any of these people or mailboxes.
 */
from: Array<string>, 
/**
 * Its subject contains this, ignoring case.
 */
subject: string | null, 
/**
 * Addressed to this mailbox of the user's.
 */
mailbox: string | null, 
/**
 * Files it here: `archive` or a folder's id.
 */
folder: string | null, 
/**
 * Puts this label on it.
 */
label: string | null, 
/**
 * Stars it.
 */
star: boolean, 
/**
 * Marks it read.
 */
read: boolean, };

/**
 * What the user has set up for their mail (decision 0067).
 */
export type MailSettings = { 
/**
 * Their signatures, by mailbox.
 */
signatures: Array<MailSignature>, 
/**
 * Their templates, by name.
 */
templates: Array<MailTemplate>, 
/**
 * Their rules, in the order they run.
 */
rules: Array<MailRule>, 
/**
 * Their out-of-office reply.
 */
away: MailAway | null, 
/**
 * Who their mail is forwarded to.
 */
forwarding: Array<string>, 
/**
 * The domains whose remote images load without asking (decision 0100).
 */
images: Array<string>, 
/**
 * Whether one of their changes to these is not final yet.
 */
pending: boolean, };

/**
 * The user's signature in one of their mailboxes.
 */
export type MailSignature = { 
/**
 * The mailbox.
 */
mailbox: string, 
/**
 * The signature, as rich text.
 */
body: Record<string, unknown>, };

/**
 * One of the user's folders or labels.
 */
export type MailTag = { 
/**
 * Its id.
 */
id: string, 
/**
 * Its name.
 */
name: string, 
/**
 * Whether the user's last change to it is not final yet.
 */
pending: boolean, };

/**
 * A folder or a label, as Mail's actions name them.
 */
export type MailTagKind = "folder" | "label";

/**
 * One of the user's templates.
 */
export type MailTemplate = { 
/**
 * Its id.
 */
id: string, 
/**
 * Its name.
 */
name: string, 
/**
 * The subject it fills in.
 */
subject: string | null, 
/**
 * The body it fills in, as rich text.
 */
body: Record<string, unknown> | null, };

/**
 * A ticket: a customer's conversation in a support mailbox (decision 0103), held by the
 * conversation's first item. Its assignee is whoever holds the claim on that item.
 */
export type MailTicket = { 
/**
 * The support mailbox.
 */
mailbox: string, 
/**
 * The key its tickets are numbered after, such as `SUPPORT`.
 */
key: string, 
/**
 * Its number in the mailbox: `SUPPORT-318` is 318.
 */
number: number, 
/**
 * `new`, `open`, `waiting` (on the customer) or `solved`.
 */
status: string, 
/**
 * `low`, `normal`, `high` or `urgent`.
 */
priority: string, 
/**
 * When its status last changed.
 */
at: string, 
/**
 * The issues it reports that the device holds (decision 0106).
 */
issues: Array<TicketIssue>, 
/**
 * Whether the user's change to it is not final yet.
 */
pending: boolean, };

/**
 * One of the user's mailboxes, as Mail's navigation shows it.
 */
export type MailboxEntry = { 
/**
 * The mailbox.
 */
id: string, 
/**
 * Its audience: the principal mail to it is addressed to.
 */
audience: string, 
/**
 * `personal` or `role`.
 */
kind: string, 
/**
 * A personal mailbox's user.
 */
user: string | null, 
/**
 * A role mailbox's address, without the `@`.
 */
address: string | null, 
/**
 * A role mailbox's display name.
 */
name: string | null, 
/**
 * Whether it is the user's own mailbox, rather than one they are a delegate for or a role
 * mailbox's.
 */
own: boolean, 
/**
 * Items in its Inbox the user has not read.
 */
unread: number, 
/**
 * For the user's own mailbox, its delegates; empty for any other (decision 0069).
 */
delegates: Array<string>, 
/**
 * For a support mailbox, the key its tickets are numbered after, such as `SUPPORT`;
 * `None` while support is off (decision 0103).
 */
ticketKey: string | null, };

/**
 * A mailbox, as an address (decision 0065). Mail is addressed to its audience, the group the
 * platform keeps for it.
 */
export type MailboxView = { 
/**
 * Its audience: the principal mail to it is addressed to.
 */
audience: string, 
/**
 * The mailbox object.
 */
id: string, 
/**
 * A personal mailbox's user.
 */
user: string | null, 
/**
 * A role mailbox's address, without the `@`.
 */
address: string | null, 
/**
 * A role mailbox's display name.
 */
name: string | null, 
/**
 * A role mailbox's linked group, whose members read it (decision 0066).
 */
group: string | null, 
/**
 * For the user's own mailbox, its delegates; empty for any other (decision 0069).
 */
delegates: Array<string>, 
/**
 * A support mailbox's ticket key; `None` while support is off (decision 0103).
 */
ticketKey: string | null, };

/**
 * The menu bar: its menus from left to right, the app's own menu first.
 */
export type MenuBar = { menus: Array<TopMenu>, };

/**
 * A menu item chosen, as the `menu` event carries it.
 */
export type MenuChosen = { id: string, 
/**
 * The label of the window in front when it was chosen, if one was: a message window acts
 * on Mail's commands itself.
 */
window: string | null, };

/**
 * An entry in a menu.
 */
export type MenuEntry = { "kind": "item", 
/**
 * What the `menu` event names when it is chosen.
 */
id: string, label: string, 
/**
 * In the `aria-keyshortcuts` form, such as `Meta+Alt+1`.
 */
shortcut: string | null, enabled: boolean, 
/**
 * Given for an item with a check mark, such as the current layout.
 */
checked: boolean | null, } | { "kind": "separator" } | { "kind": "submenu", label: string, entries: Array<MenuEntry>, } | { "kind": "standard", item: StandardItem, label: string, };

/**
 * One message, as a conversation or thread shows it.
 */
export type MessageView = { 
/**
 * Its id.
 */
id: string, 
/**
 * The conversation it is in, or for a reply, the message it answers.
 */
parent: string, 
/**
 * Who wrote it, or for a notice, who made it happen.
 */
author: string, 
/**
 * When it was posted.
 */
createdAt: string, 
/**
 * The version the server last sent; 0 while it is being posted. An edit or delete is
 * based on it.
 */
version: number, 
/**
 * Whether it was changed after it was posted.
 */
edited: boolean, 
/**
 * Its body, as rich text; none for a notice.
 */
body: Record<string, unknown> | null, 
/**
 * The files it attaches, in order (decision 0076).
 */
attachments: Array<AttachmentView>, 
/**
 * For a reply, whether it was also posted to the conversation.
 */
alsoInChannel: boolean, 
/**
 * For a system notice, what happened: `joined`, `renamed`, and so on.
 */
notice: string | null, 
/**
 * For a notice, the person or group it is about, such as who was added.
 */
noticeSubject: string | null, 
/**
 * For a notice, its text, such as a new name.
 */
noticeText: string | null, 
/**
 * How many replies it has.
 */
replies: number, 
/**
 * When the last reply was posted.
 */
lastReplyAt: string | null, 
/**
 * Who has replied, first to reply first.
 */
repliers: Array<string>, 
/**
 * How many of its replies are about the user and unread: their unread notifications on
 * replies after the conversation's read mark, which opening the thread reads.
 */
threadMentions: number, 
/**
 * Its reactions, by emoji, in the order each was first used.
 */
reactions: Array<ReactionView>, 
/**
 * Whether it is pinned in its conversation.
 */
pinned: boolean, 
/**
 * Whether one of the user's actions on it is not final yet.
 */
pending: boolean, 
/**
 * For a message the user posted that Chat refused, why, and the change in the outbox,
 * which the user may discard.
 */
refused: RefusedPost | null, 
/**
 * When the user asked to be reminded of it, if they did.
 */
reminder: string | null, 
/**
 * Whether the user saved it.
 */
saved: boolean, };

/**
 * A container in the navigation tree.
 */
export type NavEntryView = { 
/**
 * Its id.
 */
id: string, 
/**
 * Its parent; none for the org root.
 */
parent: string | null, 
/**
 * Its type, such as `coldline.space`.
 */
typeName: string, 
/**
 * Its name.
 */
name: string, 
/**
 * Its `kind` field, such as a channel's `open`, `private` or `announcement`. Absent in a
 * directory kept before the server sent it (decision 0184).
 */
kind: string | null, 
/**
 * Its lifecycle state, such as `archived`.
 */
lifecycle: string | null, 
/**
 * Its version.
 */
version: number, };

/**
 * The user's notification level on a container (spec 8.6, decisions 0033 and 0078).
 */
export type NotificationLevelView = { 
/**
 * The level set on the container itself: `everything`, `mentions` or `nothing`; none if
 * it follows the containers above it.
 */
level: string | null, 
/**
 * The level it would follow: the nearest set above it, or `mentions` with none.
 */
inherited: string, };

/**
 * A notification the person clicked, as the `notificationOpened` event carries it.
 */
export type NotificationOpened = { 
/**
 * The account it came to.
 */
account: string, 
/**
 * The notification, as the core lists it.
 */
notification: string, };

/**
 * The user's notification settings in the org (spec 8.6, decision 0033).
 */
export type NotificationSettingsView = { 
/**
 * When quiet hours start, as `HH:MM`, or none.
 */
quietFrom: string | null, 
/**
 * When they end.
 */
quietTo: string | null, 
/**
 * The user's time zone for quiet hours, such as `Europe/Oslo`; UTC if none.
 */
timeZone: string | null, 
/**
 * Whether this device is muted: it raises no alerts.
 */
thisDeviceMuted: boolean, };

/**
 * A notification (spec 8.6, decision 0033).
 */
export type NotificationView = { 
/**
 * Its id.
 */
id: string, 
/**
 * The object it is about.
 */
object: string, 
/**
 * What caused it: `mention`, `share` or `app`.
 */
trigger: string, 
/**
 * The app that sent it, for `app`.
 */
app: string | null, 
/**
 * Who caused it.
 */
actor: string | null, 
/**
 * The app's title, for `app`.
 */
title: string | null, 
/**
 * The app's text, for `app`.
 */
text: string | null, 
/**
 * Whether it alerted when it arrived; not during quiet hours.
 */
alert: boolean, 
/**
 * Whether the user has read it.
 */
read: boolean, 
/**
 * When it was made, in RFC 3339.
 */
at: string, 
/**
 * Whether what is shown is the user's own change, not yet final.
 */
pending: boolean, };

/**
 * Where an object is in its lifecycle.
 */
export type ObjectState = "live" | "trashed";

/**
 * An object, with any of the user's changes that are not final yet applied on top
 * (spec 5.7: "shown straight away, marked as pending").
 */
export type ObjectView = { 
/**
 * Its id.
 */
id: string, 
/**
 * Its type, such as `coldline.space`.
 */
typeName: string, 
/**
 * Its container.
 */
parent: string | null, 
/**
 * The version the server last sent; 0 for an object created here and not yet sent.
 */
version: number, 
/**
 * Live or trashed.
 */
state: ObjectState, 
/**
 * Its content.
 */
body: Record<string, unknown>, 
/**
 * When it was created.
 */
createdAt: string, 
/**
 * When it last changed.
 */
modifiedAt: string, 
/**
 * Whether grants flow down from its container; false for a restricted container
 * (spec 4.10).
 */
inherits: boolean, 
/**
 * Whether what it inherits is capped at Commenter, as in an announcement channel
 * (decision 0052).
 */
inheritsCapped: boolean, 
/**
 * Whether some of what is shown is the user's own change, not yet final.
 */
pending: boolean, };

/**
 * A document opened in an editor.
 */
export type OpenedView = { 
/**
 * The editor's number, to edit and close it by.
 */
viewer: number, 
/**
 * What the user may do, as the server last said; none until a session opens.
 */
access: DocumentAccess | null, };

/**
 * An org found at an address, before enrolling (spec 5.2): what the user confirms.
 */
export type OrgPreview = { 
/**
 * The org address.
 */
host: string, 
/**
 * The org's name.
 */
name: string, 
/**
 * The org signing key's fingerprint, which the user compares with the one their admin
 * gave them.
 */
fingerprint: string, };

/**
 * One change in the outbox.
 */
export type OutboxEntryView = { 
/**
 * The mutation's id.
 */
id: string, 
/**
 * The object it changes.
 */
object: string, 
/**
 * What it does: create, update, move, trash, restore, and so on.
 */
operation: string, 
/**
 * Where it is.
 */
status: OutboxStatus, 
/**
 * Why the server refused it, if it did.
 */
refusal: Refusal | null, 
/**
 * The files it names that are still uploading, which it waits for (decision 0076).
 */
waitingFor: Array<string>, 
/**
 * When it was made.
 */
createdAt: string, };

/**
 * Where a change in the outbox is.
 */
export type OutboxStatus = "pending" | "committed" | "refused";

/**
 * A person in the directory.
 */
export type PersonView = { 
/**
 * Their id.
 */
id: string, 
/**
 * Their name.
 */
name: string, 
/**
 * Whether they are active; a disabled person is not.
 */
active: boolean, };

/**
 * What the page is running on, for the one choice it makes by it: whose shell to draw.
 */
export type Platform = "mac" | "ios";

/**
 * Someone online in a watched container (decision 0032).
 */
export type PresenceEntryView = { 
/**
 * The user.
 */
user: string, 
/**
 * Whether they are using a device, rather than all of theirs being idle.
 */
active: boolean, };

/**
 * A watched container's presence (spec 5.8): everyone online who can view it, and everyone
 * typing there, each in id order. In a document, everyone else's cursor.
 */
export type PresenceView = { 
/**
 * The container.
 */
container: string, 
/**
 * Who is online.
 */
online: Array<PresenceEntryView>, 
/**
 * Who is typing.
 */
typing: Array<string>, 
/**
 * In a document, the cursors of everyone else who has it open, in the order of their
 * users' ids (decision 0108).
 */
cursors: Array<CursorView>, };

/**
 * A preview's image, encoded again by the server.
 */
export type PreviewImage = { 
/**
 * What names it to `scribant-blob://`: the hash of the link.
 */
key: string, 
/**
 * The original's width and height, for its shape.
 */
width: number, 
/**
 * Its height.
 */
height: number, };

/**
 * One emoji's reactions on a message.
 */
export type ReactionView = { 
/**
 * The emoji.
 */
emoji: string, 
/**
 * Who reacted with it, first first.
 */
people: Array<string>, 
/**
 * Whether the user is one of them.
 */
mine: boolean, };

/**
 * What the menu bar shows of a message window's conversation.
 */
export type ReadingView = { starred: boolean, 
/**
 * Whether it is read in a mailbox, and so can be filed.
 */
archivable: boolean, };

/**
 * Why the server refused a change (spec 5.7).
 */
export type Refusal = { "kind": "conflict", 
/**
 * The object as it is now, if the user can still view it.
 */
current: ObjectView | null, } | { "kind": "denied", 
/**
 * The verb they lack.
 */
verb: string, } | { "kind": "invalid", 
/**
 * What is wrong.
 */
errors: Array<string>, } | { "kind": "notFound" } | { "kind": "blocked", 
/**
 * That change's id.
 */
by: string, } | { "kind": "refused", 
/**
 * Why, in the app's words.
 */
reason: string, };

/**
 * A message Chat refused to post (decision 0054).
 */
export type RefusedPost = { 
/**
 * The change in the outbox.
 */
change: string, 
/**
 * Why.
 */
refusal: Refusal, };

/**
 * What the user keeps for later across Chat: the messages they set reminders on, soonest
 * first, and those they saved, newest first.
 */
export type SavedMessages = { 
/**
 * The messages with a reminder, soonest first.
 */
reminders: Array<KeptMessage>, 
/**
 * The saved messages, newest first.
 */
saved: Array<KeptMessage>, };

/**
 * A saved search (decision 0035).
 */
export type SavedSearchView = { 
/**
 * Its id.
 */
id: string, 
/**
 * The name the user gave it.
 */
name: string, 
/**
 * What it searches for.
 */
query: SearchQueryView, 
/**
 * Whether a change to it is still on its way to the server.
 */
pending: boolean, };

/**
 * One search result: an object the user can view, as it is now on the server.
 */
export type SearchHitView = { 
/**
 * Its id.
 */
id: string, 
/**
 * Its type, such as `coldline.space`.
 */
typeName: string, 
/**
 * Its container.
 */
parent: string | null, 
/**
 * Its ancestors, from the org root down.
 */
path: Array<string>, 
/**
 * Its title, if it has one.
 */
title: string | null, 
/**
 * Where its text matched; empty if only its title did.
 */
snippet: Array<SnippetSegmentView>, 
/**
 * Live or trashed.
 */
state: ObjectState, 
/**
 * Its lifecycle state, if its type has a lifecycle.
 */
lifecycleState: string | null, 
/**
 * Who created it.
 */
createdBy: string, 
/**
 * When it last changed, in RFC 3339.
 */
modifiedAt: string, 
/**
 * Who last changed it.
 */
modifiedBy: string, };

/**
 * How search results are ordered.
 */
export type SearchOrder = "relevance" | "newest";

/**
 * A page of search results.
 */
export type SearchPageView = { 
/**
 * The results.
 */
hits: Array<SearchHitView>, 
/**
 * Where the next page starts, if there may be more: pass it as `after`.
 */
next: number | null, };

/**
 * A search, without its paging: what the search box and its filters ask (spec 8.6,
 * decision 0035). Saved and recent searches hold the same.
 */
export type SearchQueryView = { 
/**
 * Words, all of which must match a title or text; the last may be the start of a word.
 */
text: string, 
/**
 * Only these types, such as `coldline.space`, if any.
 */
types: Array<string>, 
/**
 * Only objects below this one, such as a space or channel.
 */
within: string | null, 
/**
 * Only objects created by this person.
 */
author: string | null, 
/**
 * Only objects changed at or after this moment, in RFC 3339.
 */
modifiedFrom: string | null, 
/**
 * Only objects changed before this moment, in RFC 3339.
 */
modifiedTo: string | null, 
/**
 * Only objects with attachments.
 */
hasAttachment: boolean, 
/**
 * Only objects in one of these lifecycle states, if any.
 */
states: Array<string>, 
/**
 * Include objects in the trash.
 */
includeTrashed: boolean, 
/**
 * The order.
 */
order: SearchOrder, };

/**
 * The edge the system's bars stand down, on the iPhone Duo closed or opened like a book.
 */
export type ShellBarEdge = "none" | "leading" | "trailing";

/**
 * One item of the navigation bar. It has a symbol and a title both, so the system can show
 * either: the symbol in a bar, the title in a menu and to `VoiceOver`.
 */
export type ShellBarItem = { 
/**
 * It comes back in [`told::ShellEvent::Item`].
 */
id: string, title: string, symbol: ShellSymbol, placement: ShellPlacement, 
/**
 * Items with the same group stand together at their end; an empty group is a group too.
 */
group: string, priority: ShellPriority, 
/**
 * Kept at the bar's end whatever else gives way: Done, say.
 */
pinned: boolean, enabled: boolean, };

/**
 * One command of the menu bar, or with `items` a submenu of them (decision 0134).
 */
export type ShellCommandItem = { 
/**
 * It comes back in [`told::ShellEvent::Command`]. A submenu's is never chosen. Besides an
 * id's letters, digits, `.`, `_` and `-`, it may hold `:`, as the Mac's menu ids do
 * (`app:chat`).
 */
id: string, title: string, 
/**
 * In the `aria-keyshortcuts` form the Mac's menu bar takes (`Shift+Meta+[`), and checked
 * as it is there. Each is given once in the whole menu bar.
 */
shortcut: string | null, 
/**
 * Commands with the same group stand together, with a line between groups.
 */
group: string, enabled: boolean, 
/**
 * Shown with a check mark, as the app in front is.
 */
checked: boolean, 
/**
 * It acts in the list column, as Go To does, opening from the Ask in the list's bar: chosen
 * while the list is put away over what is chosen, the shell brings the list out first.
 */
inList: boolean, 
/**
 * A submenu's commands, which hold none of their own; none for a command.
 */
items: Array<ShellCommandItem>, };

/**
 * [`cover`](COMMANDS)'s arguments: the page is about to show another level in this tab, and
 * asks the system to lay a picture of what it shows now over it first (decision 0127).
 */
export type ShellCover = { tab: string, };

/**
 * What the device is, for naming it to the person ("this iPhone"). Nothing is laid out by
 * it: a layout follows the room there is (decision 0123).
 */
export type ShellDevice = "phone" | "pad";

/**
 * [`detail_drawn`](COMMANDS)'s arguments: the detail column's page has drawn these levels of
 * the tab, its first at the bottom, and the column may show them (decision 0128).
 */
export type ShellDrawn = { tab: string, 
/**
 * The ids of the levels drawn; none while nothing is chosen.
 */
levels: Array<string>, };

/**
 * What the system tells the page, over the channel the page gave [`watch`](COMMANDS).
 */
export type ShellEvent = { "kind": "tab", id: string, } | { "kind": "item", id: string, } | { "kind": "geometry", geometry: ShellGeometry, } | { "kind": "back", tab: string, depth: number, } | { "kind": "peek", tab: string, depth: number | null, } | { "kind": "menu", id: string, } | { "kind": "command", id: string, } | { "kind": "goToText", text: string, } | { "kind": "goToChosen", id: string, } | { "kind": "goToClosed" } | { "kind": "undo" } | { "kind": "redo" };

/**
 * The page's surroundings. The safe areas are also in CSS's `env(safe-area-inset-*)`; the
 * rest the page cannot learn itself.
 */
export type ShellGeometry = { 
/**
 * The page's view, in points.
 */
width: number, height: number, 
/**
 * How far the system's bars and the hardware reach in from each edge.
 */
safeTop: number, safeRight: number, safeBottom: number, safeLeft: number, barEdge: ShellBarEdge, horizontal: ShellSizeClass, vertical: ShellSizeClass, regions: Array<ShellRegion>, device: ShellDevice, 
/**
 * How many columns the room allows: two from 600 points wide and 500 tall, which the
 * whole screen decides and not the page's own column. Upright the list slides over
 * what is chosen, and on its side from 700 wide stands beside it; the page draws both
 * alike (decisions 0128 and 0131).
 */
columns: number, };

/**
 * [`go_to`](COMMANDS)'s arguments: Go To as the system draws it (decision 0135), in its own
 * search field and list, whose field takes the keys at once. The page finds what the words
 * match and gives it again as it changes; the system tells it the words as they are typed,
 * the row chosen, and that Go To was closed. Closed, it is given with `open` false.
 */
export type ShellGoTo = { open: boolean, 
/**
 * The words in the field, as the page holds them. The system shows them as Go To opens;
 * after that the words are the person's, typed in the system's field and told back.
 */
text: string, 
/**
 * The field's name, which the screen reader reads.
 */
label: string, 
/**
 * What the empty field shows.
 */
placeholder: string, sections: Array<ShellGoToSection>, 
/**
 * The row Return opens until the person marks another: the top match.
 */
defaultRow: string, 
/**
 * Whether more matches are on their way: the system shows that it is finding them.
 */
finding: boolean, };

/**
 * One row of Go To: a place, a person or a search to go to (decision 0135).
 */
export type ShellGoToRow = { 
/**
 * It comes back in [`told::ShellEvent::GoToChosen`].
 */
id: string, title: string, 
/**
 * Where it is, as the person knows it ("Design", "#platform-dev"); empty for none.
 */
detail: string, symbol: ShellSymbol, };

/**
 * Rows of Go To that stand together, under a heading or none.
 */
export type ShellGoToSection = { 
/**
 * Empty for none.
 */
title: string, rows: Array<ShellGoToRow>, };

/**
 * [`hold_swipe`](COMMANDS)'s arguments, sent as a touch comes down on the main page: whether it
 * is on a row that swipes, as a mailbox's rows do (decision 0146). While it is, the system's
 * swipe back from the middle of the page waits for the row's swipe, as in Apple's Mail; a swipe
 * from the screen's edge still goes back.
 */
export type ShellHoldSwipe = { held: boolean, };

/**
 * One level of a tab's stack, a screen of the system's with its navigation bar (decision
 * 0127): an app's places, a list, an item.
 */
export type ShellLevel = { 
/**
 * Names the level while it is in the stack: the same id is the same screen. An id that
 * changes is a new screen, pushed in the old one's place.
 */
id: string, 
/**
 * What the screen shows: a channel, a folder, a record. The back button of the screen
 * over it is named after it. May be empty.
 */
title: string, 
/**
 * A line under the title, for a state the screen is in: a document's "Suggesting"
 * (decision 0149). May be empty.
 */
subtitle: string, items: Array<ShellBarItem>, overflow: Array<ShellOverflowItem>, 
/**
 * A screen for a task keeps its items when room is short, and the tab bar gives way, where
 * the system offers that: the iPhone Duo (decision 0125).
 */
task: boolean, };

/**
 * [`main_menu`](COMMANDS)'s arguments: the page's part of the system's menu bar, and so of
 * the commands a keyboard reaches, which holding ⌘ lists (decision 0134). Given again whenever
 * it changes, it replaces what was given before.
 */
export type ShellMainMenu = { parts: Array<ShellMainMenuPart>, };

/**
 * A part of the menu bar: a menu of the page's own, or what it adds to one of the system's.
 */
export type ShellMainMenuPart = { place: ShellMenuPlace, 
/**
 * A menu of its own's name in the bar; empty for one added to the system's.
 */
title: string, items: Array<ShellCommandItem>, };

/**
 * [`menu`](COMMANDS)'s arguments: the context menu for what is under the person's finger,
 * before the system's long press has begun (decision 0133). The system shows it if the press
 * goes on to be a long one within `at`, lifting that part of the page. An empty menu, with no
 * strip and no items, takes it away.
 */
export type ShellMenu = { 
/**
 * Where what it is for stands on the page.
 */
at: ShellRect, strip: Array<ShellStripItem>, items: Array<ShellMenuItem>, };

/**
 * One action of the system's context menu (decision 0133), or with `items` a submenu of them.
 */
export type ShellMenuItem = { 
/**
 * It comes back in [`told::ShellEvent::Menu`]. A submenu's is never chosen.
 */
id: string, title: string, symbol: ShellSymbol | null, 
/**
 * Items with the same group stand together, with a line between groups.
 */
group: string, 
/**
 * An action that deletes, or cannot be undone: the system draws it in red.
 */
danger: boolean, enabled: boolean, 
/**
 * A submenu's items, which hold none of their own; none for an action.
 */
items: Array<ShellMenuItem>, };

/**
 * Where a part of the menu bar goes among the system's own menus (decision 0134). The system
 * keeps its Edit, View and Window menus; the page adds to its app menu and its File menu, and
 * puts menus of its own after View.
 */
export type ShellMenuPlace = "app" | "file" | "own";

/**
 * One item of the bar's "…" menu, which the system draws, or with `items` a submenu of them,
 * as Mail's Move To lists the folders (decision 0146).
 */
export type ShellOverflowItem = { 
/**
 * It comes back in [`told::ShellEvent::Item`]. A submenu's is never chosen.
 */
id: string, title: string, enabled: boolean, 
/**
 * An action that is on, shown with a checkmark: a document's Suggest Changes while
 * suggesting (decision 0149). Never a submenu.
 */
checked: boolean, 
/**
 * A submenu's items, which hold none of their own; none for an action.
 */
items: Array<ShellOverflowItem>, };

/**
 * [`pick_photos`](COMMANDS)'s arguments: the system's photo picker, for photos and videos to
 * attach (decision 0142). It answers with a [`told::ShellPicked`].
 */
export type ShellPickPhotos = { 
/**
 * The most the person may choose: what room is left on the message.
 */
limit: number, };

/**
 * How [`pick_photos`](super::COMMANDS) or [`take_photo`](super::COMMANDS) ended: its
 * answer. The page gives the ids to `attach_picked` or `upload_picked`, never a path.
 */
export type ShellPicked = { "kind": "files", files: Array<ShellPickedFile>, } | { "kind": "closed" } | { "kind": "unavailable" };

/**
 * A photo or video the system's side has written for Rust to attach: its id, which names
 * its folder in [`PICKED_FOLDER`](super::PICKED_FOLDER), and its name.
 */
export type ShellPickedFile = { id: string, name: string, };

/**
 * Which end of the bar an item stands at. Where the system stands the bar down the side, the
 * leading end is its top: for going somewhere, before what acts on the screen.
 */
export type ShellPlacement = "leading" | "trailing";

/**
 * How long an item stays in the bar when room is short: the system moves the lowest into its
 * own "…" menu first.
 */
export type ShellPriority = "low" | "standard" | "high";

/**
 * How [`register_push`](super::COMMANDS) ended: its answer. The page gives the token to
 * each account, or an empty one when the person has said no, so that nothing is pushed.
 */
export type ShellPushRegistered = { "kind": "token", token: string, environment: string, } | { "kind": "denied" } | { "kind": "failed" };

/**
 * A rectangle in the page's own points, from its top left corner.
 */
export type ShellRect = { x: number, y: number, width: number, height: number, };

/**
 * A part of the page's view the hardware takes: the fold, or a camera.
 */
export type ShellRegion = { kind: ShellRegionKind, 
/**
 * Whether it is in force now: the fold is only while the phone is partly folded.
 */
active: boolean, frame: ShellRect, };

/**
 * What a [`ShellRegion`] is.
 */
export type ShellRegionKind = "division" | "occlusion";

/**
 * [`register_push`](COMMANDS)'s arguments: none. The page asks once the first sync is done:
 * iOS asks the person whether Scribant may notify them, and if so registers with Apple's push
 * service (decision 0144). It answers with a [`told::ShellPushRegistered`].
 */
export type ShellRegisterPush = Record<symbol, never>;

/**
 * [`scan`](COMMANDS)'s arguments: the system's camera at the whole screen, reading QR codes until
 * one holds an enrolment link (decision 0136), under the page's words. The camera is asked for
 * only now, as the person chooses to scan. It answers with a [`told::ShellScanned`].
 */
export type ShellScan = { 
/**
 * The screen's title.
 */
title: string, 
/**
 * Where to hold the code, under the camera's picture.
 */
hint: string, 
/**
 * The button that leaves the camera for the details by hand.
 */
byHand: string, };

/**
 * How [`scan`](super::COMMANDS) ended: its answer.
 */
export type ShellScanned = { "kind": "code", text: string, } | { "kind": "byHand" } | { "kind": "closed" } | { "kind": "unavailable" };

/**
 * [`share_file`](COMMANDS)'s and [`detail_share_file`](COMMANDS)'s arguments: the system's
 * share sheet, for the plain copy of a file Rust wrote in [`SHARED_FOLDER`] under `id`, to
 * open in another app or send (decision 0150). On the iPad it points at `at`.
 */
export type ShellShareFile = { 
/**
 * The copy's folder: a UUID, written as Rust writes it, so that it names one folder there
 * and nothing else.
 */
id: string, 
/**
 * Where what was pressed stands on the page.
 */
at: ShellRect, };

/**
 * [`sheet_cover`](COMMANDS)'s arguments: none. The page is about to draw another screen of the
 * sheet, and asks for a picture of what it shows now to be laid over it first.
 */
export type ShellSheetCover = Record<symbol, never>;

/**
 * One screen of the Settings sheet's own stack (decision 0137).
 */
export type ShellSheetLevel = { 
/**
 * The same id is the same screen.
 */
id: string, title: string, };

/**
 * [`sheet_stack`](COMMANDS)'s arguments: the Settings sheet's screens, its list of sections
 * first. The sheet pushes and pops to match, and puts the page in the screen in front.
 */
export type ShellSheetStack = { levels: Array<ShellSheetLevel>, };

/**
 * A size class, as the system gives it.
 */
export type ShellSizeClass = "compact" | "regular";

/**
 * One tab's stack of screens, the first at the bottom: [`set_stack`](COMMANDS)'s arguments.
 * The system pushes and pops to match it, and puts the page in the screen in front.
 */
export type ShellStack = { 
/**
 * The tab whose stack it is. It is that tab's whether or not it is in front, so a
 * description that arrives as the person changes tab cannot land on the wrong one.
 */
tab: string, 
/**
 * At least one.
 */
levels: Array<ShellLevel>, 
/**
 * In two columns, the first of `levels` in the detail column; those before it are the
 * list's. As many as there are levels leaves the detail column with nothing chosen. `null`
 * is one column, the whole stack (decision 0128).
 */
detail: number | null, 
/**
 * What the detail column says while nothing is chosen in it. May be empty.
 */
nothing: string, 
/**
 * How many times the person has chosen something in the list. Where the list lies over
 * what is chosen, a new count puts it away, though what is chosen is what was (decision
 * 0131).
 */
chosen: number, 
/**
 * The name of the button that brings the list over what is chosen, as the screen reader
 * reads it. May be empty.
 */
sidebar: string, };

/**
 * One of the small items across the top of a context menu: a quick reaction, or the emoji
 * picker (decision 0133). It has an emoji or a symbol, never both.
 */
export type ShellStripItem = { 
/**
 * It comes back in [`told::ShellEvent::Menu`].
 */
id: string, 
/**
 * What a screen reader reads: "React with 👍".
 */
title: string, 
/**
 * Empty where there is a symbol.
 */
emoji: string, symbol: ShellSymbol | null, 
/**
 * Whether the person has already chosen it: their own reaction, shown as on.
 */
chosen: boolean, };

/**
 * The SF Symbols the page may name: the whole list. A symbol is added here when a tab or an
 * item first needs it, and nowhere else, so the bridge's type, the check and Swift agree.
 */
export type ShellSymbol = "house.fill" | "bubble.left.and.bubble.right.fill" | "envelope.fill" | "doc.text.fill" | "ladybug.fill" | "square.grid.2x2.fill" | "sparkles" | "person.crop.circle" | "square.and.pencil" | "plus" | "square.and.arrow.up" | "text.bubble" | "clock.arrow.circlepath" | "info.circle" | "xmark" | "person.2" | "star" | "star.fill" | "pencil" | "pin" | "pin.slash" | "bookmark" | "bookmark.slash" | "bell" | "bell.slash" | "envelope.badge" | "envelope.open" | "envelope" | "link" | "trash" | "arrowshape.turn.up.left" | "arrowshape.turn.up.right" | "star.slash" | "tray" | "archivebox" | "face.smiling" | "number" | "square.stack.3d.up" | "bubble.left" | "doc" | "magnifyingglass";

/**
 * One tab: a place, not an open app (decision 0124).
 */
export type ShellTab = { 
/**
 * The app's id. It comes back in [`told::ShellEvent::Tab`].
 */
id: string, 
/**
 * The app's name, as the person reads it.
 */
title: string, symbol: ShellSymbol, 
/**
 * What is unread there, on the tab's badge; `null` or nought for none.
 */
count: number | null, };

/**
 * The tab bar: [`set_tabs`](COMMANDS)'s arguments. With no tabs there is no bar, as before
 * anyone has signed in.
 */
export type ShellTabs = { tabs: Array<ShellTab>, 
/**
 * The tab in front: one of `tabs`. `null` leaves the system's choice alone.
 */
front: string | null, };

/**
 * [`take_photo`](COMMANDS)'s arguments: the system's camera, for a photo to attach (decision
 * 0142). The camera is asked for only now. It answers with a [`told::ShellPicked`].
 */
export type ShellTakePhoto = { 
/**
 * The photo's name, without its extension, in the person's language.
 */
name: string, };

/**
 * The bars' tint: [`set_tint`](COMMANDS)'s arguments. The system's bars take a tint and not
 * a theme, so this is the theme's accent, with the two colours the shell draws itself.
 */
export type ShellTint = { 
/**
 * `#rrggbb`.
 */
accent: string, 
/**
 * The screen's ground, `#rrggbb`: the theme's colour for what is chosen, beside and under
 * the list's panel in two columns (decision 0131).
 */
ground: string, 
/**
 * The list's panel in two columns, `#rrggbb`: the theme's colour that contrasts with the
 * ground.
 */
sidebar: string, 
/**
 * Whether the page is in its dark mode: the bars are drawn light or dark with it, and not
 * by the system's own setting, which the person's theme may differ from.
 */
dark: boolean, };

/**
 * [`set_undo`](COMMANDS)'s and [`detail_set_undo`](COMMANDS)'s arguments: whether the page has
 * something to undo and to redo, as its document editor keeps its own history that
 * `WebKit`'s undo does not see (decision 0149). A shake asks, as the system's own does, and the page is
 * told [`told::ShellEvent::Undo`] or [`told::ShellEvent::Redo`].
 */
export type ShellUndo = { canUndo: boolean, canRedo: boolean, 
/**
 * The words of the question a shake asks, in the page's language: "Undo", "Redo" and
 * "Cancel".
 */
undo: string, redo: string, cancel: string, };

/**
 * Part of a result's snippet.
 */
export type SnippetSegmentView = { 
/**
 * The text.
 */
text: string, 
/**
 * Whether it matched the search.
 */
highlighted: boolean, };

/**
 * A space's channels that the user joined.
 */
export type SpaceSection = { 
/**
 * The space's id.
 */
id: string, 
/**
 * Its name.
 */
name: string, 
/**
 * Its channels, by name.
 */
channels: Array<ConversationEntry>, };

/**
 * The items macOS provides. Close Window is not one: its ⌘W is Scribant's own Close, which
 * closes the focused app first ([`CLOSE_ID`]).
 */
export type StandardItem = "about" | "services" | "hide" | "hideOthers" | "showAll" | "quit" | "undo" | "redo" | "cut" | "copy" | "paste" | "selectAll" | "minimize" | "zoom" | "fullscreen" | "bringAllToFront";

/**
 * One quick switcher entry (spec 8.6).
 */
export type SwitcherItemView = { 
/**
 * What it opens.
 */
kind: SwitcherKind, 
/**
 * The id of the container, person, saved search or object.
 */
id: string, 
/**
 * Its name or title.
 */
name: string, 
/**
 * The object's type, for containers and objects.
 */
typeName: string | null, 
/**
 * The object's container, for containers and objects.
 */
parent: string | null, };

/**
 * What a quick switcher entry opens.
 */
export type SwitcherKind = "container" | "person" | "savedSearch" | "object";

/**
 * A template offered under New from template.
 */
export type TemplateView = { 
/**
 * What [`Account::create_from_template`] takes: a document's id, or `starter:` and the
 * starter's name.
 */
id: string, 
/**
 * The document's title, or the starter's in English; a client names a starter in the
 * user's language by [`Self::starter`].
 */
title: string, 
/**
 * The starter's name, such as `meeting-notes`, for one built in.
 */
starter: string | null, };

/**
 * A text or Markdown file opened for editing as a document (decision 0115).
 */
export type TextFileView = { 
/**
 * The file.
 */
file: string, 
/**
 * The version the edit builds on.
 */
version: number, 
/**
 * Its name.
 */
name: string, 
/**
 * How it is edited and written back.
 */
format: TextFormat, 
/**
 * Its content as Scribant Rich Text.
 */
content: Record<string, unknown>, 
/**
 * Whether it holds Markdown a document cannot keep, which saving loses.
 */
unkept: boolean, };

/**
 * How a text file is edited as a document (decision 0115).
 */
export type TextFormat = "markdown" | "plain";

/**
 * How saving an edited text file went.
 */
export type TextSaved = { 
/**
 * Someone else's newer version, when nothing was saved because of it.
 */
newer: number | null, };

/**
 * Which of a theme's two modes shows (decision 0105).
 */
export type ThemeMode = "auto" | "light" | "dark";

/**
 * A thread: a message and its replies, oldest first.
 */
export type ThreadView = { 
/**
 * The message replied to; none if it is gone or was never seen.
 */
root: MessageView | null, 
/**
 * Its replies.
 */
replies: Array<MessageView>, 
/**
 * The user's draft of a reply, if they have one.
 */
draft: DraftView | null, };

/**
 * An issue a ticket reports, as the ticket shows it.
 */
export type TicketIssue = { 
/**
 * The issue's id.
 */
id: string, 
/**
 * Its key, such as `BUG-142`; empty until the device holds the issue.
 */
key: string, 
/**
 * Its title.
 */
title: string, 
/**
 * `triage`, `open`, `progress`, `fixed` or `wontfix`.
 */
status: string, 
/**
 * How many customers wait on it: its tickets that are not solved.
 */
waiting: number, 
/**
 * Whether the user's link to it, or unlink, is not final yet.
 */
pending: boolean, };

/**
 * One menu in the bar.
 */
export type TopMenu = { label: string, entries: Array<MenuEntry>, 
/**
 * The Window menu, to which macOS adds the list of open windows.
 */
windowMenu: boolean, };

/**
 * A refused change the core undid, and why (decision 0148).
 */
export type UndoneView = { 
/**
 * The change's id.
 */
change: string, 
/**
 * The object it was to.
 */
object: string, 
/**
 * The change: an action's name, or the kind of mutation.
 */
operation: string, 
/**
 * Why the server refused it.
 */
refusal: Refusal, };

/**
 * One account's unread notifications, for the badge: its device, which is how a push names
 * the account, and how many.
 */
export type Unread = { 
/**
 * The account's device on this phone.
 */
device: string, 
/**
 * How many of its notifications are unread.
 */
count: number, };

/**
 * A release channel (spec 9.5). Each takes the releases of the channels before it: Beta takes
 * Stable's too, and Nightly takes both.
 */
export type UpdateChannel = "stable" | "beta" | "nightly";

/**
 * What the updater is doing.
 */
export type UpdateStatus = { "kind": "idle" } | { "kind": "checking" } | { "kind": "upToDate" } | { "kind": "downloading", 
/**
 * Bytes received so far.
 */
received: number, 
/**
 * Bytes in all, once the server has said.
 */
total: number | null, } | { "kind": "preparing" } | { "kind": "ready", 
/**
 * Its version, as people read it.
 */
version: string, } | { "kind": "installing" } | { "kind": "failed" };

/**
 * The updater as the Settings window shows it.
 */
export type UpdatesView = { 
/**
 * Whether this build updates itself: false for one made on a developer's Mac.
 */
available: boolean, 
/**
 * This build's version, such as `0.1.0` or `0.1.0-nightly.57`.
 */
version: string, 
/**
 * This build's number, which only grows from one release to the next.
 */
build: string, 
/**
 * The channel this device takes releases from.
 */
channel: UpdateChannel, 
/**
 * What the updater is doing.
 */
status: UpdateStatus, 
/**
 * When the appcast was last checked, in milliseconds since 1970, if ever.
 */
lastChecked: number | null, };

/**
 * Where an upload is (spec 5.9).
 */
export type UploadStatus = "waiting" | "sending" | "failed";

/**
 * An upload from this device that has not finished (spec 5.9). Uploads resume after the
 * connection drops or the app restarts.
 */
export type UploadView = { 
/**
 * Its id on this device.
 */
id: string, 
/**
 * The file's name.
 */
name: string, 
/**
 * Its media type.
 */
mediaType: string, 
/**
 * Its size in bytes.
 */
size: number, 
/**
 * How many bytes the server has.
 */
sent: number, 
/**
 * The container it goes in, for a new file.
 */
parent: string | null, 
/**
 * The file it is a new version of.
 */
file: string | null, 
/**
 * For a file to attach, the id it will have (decision 0076).
 */
attachment: string | null, 
/**
 * Where it is.
 */
status: UploadStatus, 
/**
 * Why it stopped, when it has.
 */
error: string | null, };

/**
 * The user's verbs on an object, from the server now or as last known.
 */
export type VerbsView = { 
/**
 * Core verbs such as `edit` and `create_child`, and the type's own, by name, sorted.
 */
verbs: Array<string>, 
/**
 * Whether the server gave them now; false when this device is offline and they are as
 * they were when last asked.
 */
current: boolean, };

/**
 * A watch just made: its id, for the changes and for `unwatch`, and its first result.
 */
export type Watched = { 
/**
 * The watch's id.
 */
id: string, 
/**
 * The result now.
 */
result: LiveResult, };

/**
 * A message window's request, as the `mailWindow` event carries it to the main window.
 */
export type WindowMessage = { 
/**
 * The message window's label.
 */
window: string, message: FromWindow, };

/**
 * Every account on this device.
 */
export function accounts(): Promise<Array<AccountView>> {
  return invoke("accounts");
}

/**
 * Looks up the org at `address` before enrolling (spec 5.2), so the user can check its
 * name and key fingerprint against what their admin gave them.
 */
export function preview(address: string, certificates: Array<string>): Promise<OrgPreview> {
  return invoke("preview", { address, certificates });
}

/**
 * Enrols this device with an invitation's code (spec 5.3) and starts the account.
 */
export function enrol(input: EnrolInput): Promise<AccountView> {
  return invoke("enrol", { input });
}

/**
 * How the app looks on this device: theme, density and accent (spec 9.7). A change raises
 * `appearance`.
 */
export function appearance(): Promise<AppearanceView> {
  return invoke("appearance");
}

/**
 * Saves how the app looks on this device.
 */
export function setAppearance(settings: AppearanceView): Promise<null> {
  return invoke("set_appearance", { settings });
}

/**
 * Makes `bar` the Mac menu bar (decision 0047). Only the main window sets it; choosing an
 * item raises `menu`.
 */
export function setMenu(bar: MenuBar): Promise<null> {
  return invoke("set_menu", { bar });
}

/**
 * Shows `entries` as a native menu at the pointer, in place of the web view's own: standard
 * items and separators only, which macOS acts on itself (Cut, Copy, Paste, Select All).
 */
export function contextMenu(entries: Array<MenuEntry>): Promise<null> {
  return invoke("context_menu", { entries });
}

/**
 * Opens Mail's compose window for draft `draft`, titled `title`, or brings it forward
 * (decision 0075). `fresh` says the draft was just made for it.
 */
export function openCompose(account: string, draft: string, fresh: boolean, title: string): Promise<null> {
  return invoke("open_compose", { account, draft, fresh, title });
}

/**
 * Opens Mail's message window for `conversation`, read in `mailbox`, titled `title`, or
 * brings it forward: what a double-click on a conversation does.
 */
export function openMailWindow(account: string, conversation: string, mailbox: string | null, title: string): Promise<null> {
  return invoke("open_mail_window", { account, conversation, mailbox, title });
}

/**
 * Hands what a message window asks to the main window, which raises `mailWindow`.
 */
export function tellMainWindow(message: FromWindow): Promise<null> {
  return invoke("tell_main_window", { message });
}

/**
 * Asks, in a native alert on the compose window that calls it, whether to save its draft,
 * delete it or keep writing.
 */
export function askToKeepDraft(question: KeepQuestion): Promise<KeepChoice> {
  return invoke("ask_to_keep_draft", { question });
}

/**
 * Closes the compose window that calls it, once it has dealt with its draft.
 */
export function finishCompose(): Promise<null> {
  return invoke("finish_compose");
}

/**
 * Opens the Settings window on `section`, such as `updates`, titled `title`; or brings it
 * forward and raises `settingsSection` in it.
 */
export function openSettings(title: string, section: string): Promise<null> {
  return invoke("open_settings", { title, section });
}

/**
 * Shows an OS notification (decision 0048), worded by the UI, for a notification the core
 * raised in `notified`. Clicking it raises `notificationOpened`.
 */
export function notify(account: string, notification: string, title: string, subtitle: string, body: string): Promise<null> {
  return invoke("notify", { account, notification, title, subtitle, body });
}

/**
 * Sets the badge to the count of unread notifications, or clears it at zero. `unread` is
 * each account's, by its device: on iOS the push extension counts them with the one it
 * fetches (decision 0144).
 */
export function setBadge(unread: Array<Unread>): Promise<null> {
  return invoke("set_badge", { unread });
}

/**
 * Gives the account's server this phone's push token and the environment the app is
 * signed for, or an empty token once the person has said no, so that nothing is pushed
 * (decision 0144).
 */
export function registerPush(account: string, token: string, environment: string): Promise<null> {
  return invoke("register_push", { account, token, environment });
}

/**
 * The updater (decision 0050): this build's version, the channel this device takes, and
 * what the updater is doing. A change raises `updates`.
 */
export function updates(): Promise<UpdatesView> {
  return invoke("updates");
}

/**
 * Takes releases from `channel` from now on (spec 9.5), and checks it soon.
 */
export function setUpdateChannel(channel: UpdateChannel): Promise<null> {
  return invoke("set_update_channel", { channel });
}

/**
 * Checks for a newer release now. What it finds raises `updates`.
 */
export function checkForUpdates(): Promise<null> {
  return invoke("check_for_updates");
}

/**
 * Installs the release that is ready, and restarts Scribant.
 */
export function installUpdate(): Promise<null> {
  return invoke("install_update");
}

/**
 * Whether the app was started to take timings for the performance budgets (decision 0089).
 */
export function measuring(): Promise<boolean> {
  return invoke("measuring");
}

/**
 * Logs a timing the page took, when timings are being taken (decision 0089).
 */
export function measured(kind: string, millis: number, detail: string): Promise<null> {
  return invoke("measured", { kind, millis, detail });
}

/**
 * Says the first usable view has been painted: the cold start ends, once (decision 0089).
 */
export function measureUsable(): Promise<null> {
  return invoke("measure_usable");
}

/**
 * What the page is running on, for the one choice it makes by it: whose shell to draw
 * (decision 0126).
 */
export function platform(): Promise<Platform> {
  return invoke("platform");
}

/**
 * Closes the window that calls it: ⌘W in the main window with no app open, which quits.
 */
export function closeWindow(): Promise<null> {
  return invoke("close_window");
}

/**
 * Opens a web or mail link in the system's browser or mail app, as when a link in a
 * message is chosen. Only `http`, `https` and `mailto` links are opened; a `coldline:`
 * link opens in the app, and nothing else leaves it (decision 0060).
 */
export function openLink(url: string): Promise<null> {
  return invoke("open_link", { url });
}

/**
 * A new id for something the user makes through an app, such as a channel or a direct
 * conversation: a `UUIDv7`, the only kind the server takes from a client (decision 0010).
 */
export function newId(): Promise<string> {
  return invoke("new_id");
}

/**
 * Titles the window that calls it: the Settings window names the section it shows.
 */
export function setTitle(title: string): Promise<null> {
  return invoke("set_title", { title });
}

/**
 * Removes an account from this device, with its data and keys (spec 5.11).
 */
export function removeAccount(account: string): Promise<null> {
  return invoke("remove_account", { account });
}

/**
 * This person's devices that can sign in, this one first (spec 5.3, decision 0136).
 */
export function ownDevices(account: string): Promise<Array<DeviceView>> {
  return invoke("own_devices", { account });
}

/**
 * Offers a code for this person's next device: once, for ten minutes, with the QR code of
 * the link it stands for (decision 0136).
 */
export function offerADevice(account: string): Promise<DeviceOfferView> {
  return invoke("offer_a_device", { account });
}

/**
 * Signs one of this person's other devices out for good: it never signs in again (spec 5.3).
 */
export function signOutDevice(account: string, device: string): Promise<null> {
  return invoke("sign_out_device", { account, device });
}

/**
 * Reads what a code scanned on this device holds: an enrolment link, or a refusal.
 */
export function readEnrolmentLink(text: string): Promise<EnrolmentLinkView> {
  return invoke("read_enrolment_link", { text });
}

/**
 * The enrolment link last opened from outside the app, taken, if one is waiting: asked for
 * as the page starts, and again when `enrolmentLink` says one has come.
 */
export function openedLink(): Promise<EnrolmentLinkView | null> {
  return invoke("opened_link");
}

/**
 * The org's directory: people, groups and navigation; `null` until it first arrives.
 */
export function directory(account: string): Promise<DirectoryView | null> {
  return invoke("directory", { account });
}

/**
 * The objects in `parent`, with the user's pending changes shown.
 */
export function children(account: string, parent: string, includeTrashed: boolean): Promise<Array<ObjectView>> {
  return invoke("children", { account, parent, includeTrashed });
}

/**
 * One object, with the user's pending changes shown; `null` if it is not on this device.
 */
export function object(account: string, id: string): Promise<ObjectView | null> {
  return invoke("object", { account, id });
}

/**
 * The changes not yet final, and those the server refused.
 */
export function outbox(account: string): Promise<Array<OutboxEntryView>> {
  return invoke("outbox", { account });
}

/**
 * Starts a live query (spec 9.2): returns its id and its result now. Each later change to
 * the result arrives as a `live` change naming the id, until `unwatch`.
 */
export function watch(account: string, query: LiveQuery): Promise<Watched> {
  return invoke("watch", { account, query });
}

/**
 * Ends a live query.
 */
export function unwatch(account: string, watch: string): Promise<null> {
  return invoke("unwatch", { account, watch });
}

/**
 * Creates a space in the org root. Returns its id. It is shown at once and sent when the
 * device is online (spec 5.7). A restricted space does not inherit grants (spec 4.10).
 */
export function createSpace(account: string, name: string, description: string | null, restricted: boolean): Promise<string> {
  return invoke("create_space", { account, name, description, restricted });
}

/**
 * Grants a person or group a role on an object, such as `coldline.viewer` (spec 4.10).
 */
export function grant(account: string, object: string, principal: string, role: string): Promise<null> {
  return invoke("grant", { account, object, principal, role });
}

/**
 * Removes a grant from an object.
 */
export function revoke(account: string, object: string, grant: string): Promise<null> {
  return invoke("revoke", { account, object, grant });
}

/**
 * The grants made on an object itself, from the server; fails when offline.
 */
export function grants(account: string, object: string): Promise<Array<GrantView>> {
  return invoke("grants", { account, object });
}

/**
 * The user's verbs on an object, so that a screen offers only what they may do: from the
 * server when online, otherwise as last asked (decision 0059).
 */
export function verbs(account: string, object: string): Promise<VerbsView> {
  return invoke("verbs", { account, object });
}

/**
 * Of the principals `ids` names, the external contacts the user may read: kept on this
 * device, or named by the server now (decision 0100).
 */
export function contacts(account: string, ids: Array<string>): Promise<Array<ContactView>> {
  return invoke("contacts", { account, ids });
}

/**
 * Changes fields of an object's body; a `null` value removes a field.
 */
export function update(account: string, object: string, patch: { [key in string]: JsonValue }): Promise<null> {
  return invoke("update", { account, object, patch });
}

/**
 * Moves an object to the trash.
 */
export function trash(account: string, object: string): Promise<null> {
  return invoke("trash", { account, object });
}

/**
 * Brings an object back from the trash.
 */
export function restore(account: string, object: string): Promise<null> {
  return invoke("restore", { account, object });
}

/**
 * Discards a change the server refused.
 */
export function discard(account: string, change: string): Promise<null> {
  return invoke("discard", { account, change });
}

/**
 * Connects again now, without waiting for the back-off.
 */
export function reconnect(account: string): Promise<null> {
  return invoke("reconnect", { account });
}

/**
 * Uploads the file at `path` into the container `parent` (spec 5.9). Returns the upload's
 * id. It is sent while the device is online and resumes after a drop or a restart; the
 * file arrives by sync when it finishes. Without a media type, one is chosen from the
 * file's extension.
 */
export function uploadFile(account: string, parent: string, path: string, mediaType: string | null): Promise<string> {
  return invoke("upload_file", { account, parent, path, mediaType });
}

/**
 * Uploads the file at `path` as a new version of `file`. Returns the upload's id.
 */
export function uploadVersion(account: string, file: string, path: string, mediaType: string | null): Promise<string> {
  return invoke("upload_version", { account, file, path, mediaType });
}

/**
 * The uploads from this device that have not finished.
 */
export function uploads(account: string): Promise<Array<UploadView>> {
  return invoke("uploads", { account });
}

/**
 * Cancels an upload.
 */
export function cancelUpload(account: string, upload: string): Promise<null> {
  return invoke("cancel_upload", { account, upload });
}

/**
 * Tries a stopped upload again, from the start.
 */
export function retryUpload(account: string, upload: string): Promise<null> {
  return invoke("retry_upload", { account, upload });
}

/**
 * Opens a text or Markdown file for editing as a document (decision 0115).
 */
export function openTextFile(account: string, file: string): Promise<TextFileView> {
  return invoke("open_text_file", { account, file });
}

/**
 * Saves an edited text or Markdown file as a new version of it, written as Markdown or
 * text; nothing is saved if someone else's version is newer, which the answer names.
 */
export function saveTextFile(account: string, file: string, content: JsonValue): Promise<TextSaved> {
  return invoke("save_text_file", { account, file, content });
}

/**
 * Shows the Open panel, titled `title`, and attaches each file the person picks
 * (decision 0076): copied, sealed, into the cache, and uploaded to the org's Attachments
 * container. Each upload's `attachment` is the file's id, for a message or mail to name
 * at once. Empty if they cancel.
 */
export function attachChosen(account: string, title: string): Promise<Array<UploadView>> {
  return invoke("attach_chosen", { account, title });
}

/**
 * Attaches the photos and videos iOS's photo picker or camera gave, by the ids the shell
 * answered `shellPickPhotos` or `shellTakePhoto` with (decision 0142).
 */
export function attachPicked(account: string, ids: Array<string>): Promise<Array<UploadView>> {
  return invoke("attach_picked", { account, ids });
}

/**
 * Uploads into `parent` the photos and videos iOS's photo picker or camera gave, by the ids
 * the shell answered `shellPickPhotos` or `shellTakePhoto` with (decision 0150).
 */
export function uploadPicked(account: string, parent: string, ids: Array<string>): Promise<Array<string>> {
  return invoke("upload_picked", { account, parent, ids });
}

/**
 * Attaches the files of a drop on this window, by the id its `filesDrop` event gave.
 */
export function attachDropped(account: string, drop: string): Promise<Array<UploadView>> {
  return invoke("attach_dropped", { account, drop });
}

/**
 * Attaches pasted content, `data` in base64, named `name`.
 */
export function attachPasted(account: string, name: string, mediaType: string, data: string): Promise<UploadView> {
  return invoke("attach_pasted", { account, name, mediaType, data });
}

/**
 * Stops uploading a file the person took out before sending.
 */
export function cancelAttachment(account: string, file: string): Promise<null> {
  return invoke("cancel_attachment", { account, file });
}

/**
 * Opens an attachment in its default app, from a plain copy in the app's own folder.
 */
export function openAttachment(account: string, file: string): Promise<null> {
  return invoke("open_attachment", { account, file });
}

/**
 * Shows the Save panel for an attachment, and saves a plain copy where the person
 * chooses. Whether they saved it.
 */
export function saveAttachment(account: string, file: string): Promise<boolean> {
  return invoke("save_attachment", { account, file });
}

/**
 * Makes a version of a file's content, or its thumbnail, available on this device,
 * downloading it into the encrypted cache if needed (spec 5.11). Without a version, the
 * latest. Its bytes are then shown from `blobUrl`.
 */
export function openFile(account: string, file: string, version: number | null, thumbnail: boolean): Promise<FileContentView> {
  return invoke("open_file", { account, file, version, thumbnail });
}

/**
 * Starts watching a container's presence: who is online who can view it, and who is
 * typing there (spec 5.8). A `presence` change follows each change.
 */
export function watchPresence(account: string, container: string): Promise<null> {
  return invoke("watch_presence", { account, container });
}

/**
 * Stops watching a container's presence.
 */
export function unwatchPresence(account: string, container: string): Promise<null> {
  return invoke("unwatch_presence", { account, container });
}

/**
 * A watched container's presence; none while offline, or not yet known.
 */
export function presence(account: string, container: string): Promise<PresenceView | null> {
  return invoke("presence", { account, container });
}

/**
 * Whether the user is using this device, or it has gone idle (spec 8.6).
 */
export function setActive(account: string, active: boolean): Promise<null> {
  return invoke("set_active", { account, active });
}

/**
 * The user is typing in a watched container. Call it on each keystroke; it is sent at
 * most once every 3 seconds.
 */
export function typing(account: string, container: string): Promise<null> {
  return invoke("typing", { account, container });
}

/**
 * The user has stopped typing in a container, such as when the message is sent.
 */
export function stopTyping(account: string, container: string): Promise<null> {
  return invoke("stop_typing", { account, container });
}

/**
 * The user's notifications, newest first (spec 8.6). A `notified` change says when new
 * ones should alert.
 */
export function notifications(account: string): Promise<Array<NotificationView>> {
  return invoke("notifications", { account });
}

/**
 * Marks a notification read or unread.
 */
export function markNotification(account: string, id: string, read: boolean): Promise<null> {
  return invoke("mark_notification", { account, id, read });
}

/**
 * Marks read the user's notifications on an object and everything under it, as when a
 * thread is open (decision 0088); returns how many.
 */
export function readNotificationsUnder(account: string, object: string): Promise<number> {
  return invoke("read_notifications_under", { account, object });
}

/**
 * Marks read the user's notifications about what they have already seen: messages before
 * their read marks, mail they have read, and what is gone (decision 0145); returns how
 * many.
 */
export function readSeenNotifications(account: string): Promise<number> {
  return invoke("read_seen_notifications", { account });
}

/**
 * Clears a notification.
 */
export function clearNotification(account: string, id: string): Promise<null> {
  return invoke("clear_notification", { account, id });
}

/**
 * The level set on a container itself (`everything`, `mentions` or `nothing`), or none
 * if it follows the container above.
 */
export function notificationLevel(account: string, container: string): Promise<string | null> {
  return invoke("notification_level", { account, container });
}

/**
 * Sets a container's level, or with none lets it follow the container above.
 */
export function setNotificationLevel(account: string, container: string, level: string | null): Promise<null> {
  return invoke("set_notification_level", { account, container, level });
}

/**
 * The user's notification settings: quiet hours, time zone, and whether this device is
 * muted.
 */
export function notificationSettings(account: string): Promise<NotificationSettingsView> {
  return invoke("notification_settings", { account });
}

/**
 * Sets the user's notification settings.
 */
export function setNotificationSettings(account: string, settings: NotificationSettingsView): Promise<null> {
  return invoke("set_notification_settings", { account, settings });
}

/**
 * A page of what matches `query` that the user can view, from the server: up to `limit`
 * results (1 to 50), from `after`, 0 or a previous page's `next`.
 */
export function search(account: string, query: SearchQueryView, after: number, limit: number): Promise<SearchPageView> {
  return invoke("search", { account, query, after, limit });
}

/**
 * The quick switcher's entries for `text`: the user's containers, people and saved
 * searches whose names match, then titles from the server when online.
 */
export function switcher(account: string, text: string): Promise<Array<SwitcherItemView>> {
  return invoke("switcher", { account, text });
}

/**
 * The user's saved searches, by name.
 */
export function savedSearches(account: string): Promise<Array<SavedSearchView>> {
  return invoke("saved_searches", { account });
}

/**
 * Saves a search under `name`, replacing the saved search `id` if given; returns its id.
 */
export function saveSearch(account: string, id: string | null, name: string, query: SearchQueryView): Promise<string> {
  return invoke("save_search", { account, id, name, query });
}

/**
 * Deletes a saved search.
 */
export function deleteSavedSearch(account: string, id: string): Promise<null> {
  return invoke("delete_saved_search", { account, id });
}

/**
 * The user's recent searches, newest first.
 */
export function recentSearches(account: string): Promise<Array<SearchQueryView>> {
  return invoke("recent_searches", { account });
}

/**
 * Records a search the user ran, first among the recent ones.
 */
export function rememberSearch(account: string, query: SearchQueryView): Promise<null> {
  return invoke("remember_search", { account, query });
}

/**
 * Forgets the user's recent searches.
 */
export function clearRecentSearches(account: string): Promise<null> {
  return invoke("clear_recent_searches", { account });
}

/**
 * Posts a message in a conversation, or a reply when `conversation` is a message, with
 * the files it attaches; with `alsoInChannel`, a reply shows in the conversation too.
 * Returns the message's id. It shows as pending until Chat has posted it (decision
 * 0054), and waits for its files to upload (decision 0076).
 */
export function postMessage(account: string, conversation: string, body: JsonValue, attachments: Array<string>, alsoInChannel: boolean): Promise<string> {
  return invoke("post_message", { account, conversation, body, attachments, alsoInChannel });
}

/**
 * Changes the body of the user's own message, and with `attachments`, the files it
 * attaches.
 */
export function editMessage(account: string, message: string, body: JsonValue, attachments: Array<string> | null): Promise<null> {
  return invoke("edit_message", { account, message, body, attachments });
}

/**
 * Moves a message to the trash.
 */
export function deleteMessage(account: string, message: string): Promise<null> {
  return invoke("delete_message", { account, message });
}

/**
 * Sets or clears the user's reaction with an emoji.
 */
export function react(account: string, message: string, emoji: string, on: boolean): Promise<null> {
  return invoke("react", { account, message, emoji, on });
}

/**
 * Pins or unpins a message in its conversation.
 */
export function pin(account: string, message: string, on: boolean): Promise<null> {
  return invoke("pin", { account, message, on });
}

/**
 * Keeps the user's draft in a conversation, or in a thread when `on` is a message, on
 * all their devices (decision 0056). Saving again replaces a save not yet sent.
 */
export function saveDraft(account: string, on: string, body: JsonValue, attachments: Array<string>): Promise<null> {
  return invoke("save_draft", { account, on, body, attachments });
}

/**
 * Schedules the user's draft to be sent by the server at `sendAt`, an RFC 3339 time.
 * Returns the id the message will have.
 */
export function scheduleMessage(account: string, on: string, body: JsonValue, attachments: Array<string>, sendAt: string): Promise<string> {
  return invoke("schedule_message", { account, on, body, attachments, sendAt });
}

/**
 * Drops the user's draft in a conversation or thread, and any message it was scheduled
 * to send.
 */
export function clearDraft(account: string, on: string): Promise<null> {
  return invoke("clear_draft", { account, on });
}

/**
 * Stars a conversation, keeping it at the top of the user's list, or unstars it.
 */
export function star(account: string, conversation: string, on: boolean): Promise<null> {
  return invoke("star", { account, conversation, on });
}

/**
 * Marks a conversation read through `through`, one of its messages; an earlier one marks
 * the rest unread.
 */
export function markRead(account: string, conversation: string, through: string): Promise<null> {
  return invoke("mark_read", { account, conversation, through });
}

/**
 * Saves a message for the user, or unsaves it.
 */
export function saveMessage(account: string, message: string, on: boolean): Promise<null> {
  return invoke("save_message", { account, message, on });
}

/**
 * Reminds the user of a message at `at`, an RFC 3339 time, or with none, no longer.
 */
export function remind(account: string, message: string, at: string | null): Promise<null> {
  return invoke("remind", { account, message, at });
}

/**
 * Asks an app to do something, through the outbox: `about` is the object it concerns,
 * if any. Returns the change's id, whose outcome the outbox shows.
 */
export function act(account: string, app: string, name: string, about: string | null, input: JsonValue): Promise<string> {
  return invoke("act", { account, app, name, about, input });
}

/**
 * Makes the user's own mailbox, if it is new: what opening Mail does (decision 0068).
 */
export function openMailbox(account: string): Promise<null> {
  return invoke("open_mailbox", { account });
}

/**
 * Sends mail, as draft `id` if it was one, which it clears, or as new. Returns the item's
 * id; it shows as pending until Mail has sent it.
 */
export function sendMail(account: string, id: string | null, mail: Composed): Promise<string> {
  return invoke("send_mail", { account, id, mail });
}

/**
 * Keeps a mail draft on all the user's devices, new when `id` is none; with `sendAt`, an
 * RFC 3339 time, the server sends it then. Returns the draft's id.
 */
export function saveMailDraft(account: string, id: string | null, mail: Composed, sendAt: string | null): Promise<string> {
  return invoke("save_mail_draft", { account, id, mail, sendAt });
}

/**
 * Drops a mail draft, and anything it was scheduled to send.
 */
export function clearMailDraft(account: string, id: string): Promise<null> {
  return invoke("clear_mail_draft", { account, id });
}

/**
 * Marks mail items read, which tells their senders once, or unread again.
 */
export function markMailRead(account: string, items: Array<string>, read: boolean): Promise<null> {
  return invoke("mark_mail_read", { account, items, read });
}

/**
 * Stars a mail item for the user, or no longer.
 */
export function starMail(account: string, item: string, on: boolean): Promise<null> {
  return invoke("star_mail", { account, item, on });
}

/**
 * Files mail items in one of the user's mailboxes: `inbox`, `archive` or a folder's id.
 */
export function fileMail(account: string, items: Array<string>, mailbox: string, folder: string): Promise<null> {
  return invoke("file_mail", { account, items, mailbox, folder });
}

/**
 * Puts one of the user's labels on a mail item, or takes it off.
 */
export function labelMail(account: string, item: string, label: string, on: boolean): Promise<null> {
  return invoke("label_mail", { account, item, label, on });
}

/**
 * Makes one of the user's mail folders or labels, new when `id` is none, or renames it.
 * Returns its id.
 */
export function saveMailTag(account: string, kind: MailTagKind, id: string | null, name: string): Promise<string> {
  return invoke("save_mail_tag", { account, kind, id, name });
}

/**
 * Deletes one of the user's mail folders, whose items show in the Archive, or labels.
 */
export function deleteMailTag(account: string, kind: MailTagKind, id: string): Promise<null> {
  return invoke("delete_mail_tag", { account, kind, id });
}

/**
 * Approves or declines a mail item that asks for it. It is final.
 */
export function decideMail(account: string, item: string, approve: boolean): Promise<null> {
  return invoke("decide_mail", { account, item, approve });
}

/**
 * Claims a mail item in a role mailbox, or lets it go.
 */
export function claimMail(account: string, item: string, mailbox: string, on: boolean): Promise<null> {
  return invoke("claim_mail", { account, item, mailbox, on });
}

/**
 * Sets a ticket's status, priority, or both, by its conversation (decision 0103).
 */
export function setTicket(account: string, conversation: string, mailbox: string, status: string | null, priority: string | null): Promise<null> {
  return invoke("set_ticket", { account, conversation, mailbox, status, priority });
}

/**
 * Says a ticket reports an issue, or no longer does, by its conversation (decision 0106).
 */
export function linkTicketIssue(account: string, conversation: string, mailbox: string, issue: string, linked: boolean): Promise<null> {
  return invoke("link_ticket_issue", { account, conversation, mailbox, issue, linked });
}

/**
 * The issues the device holds whose key or title has `text` in it, for a ticket to link
 * to (decision 0106).
 */
export function findIssues(account: string, text: string): Promise<Array<TicketIssue>> {
  return invoke("find_issues", { account, text });
}

/**
 * Makes an issue list in a space, with the key its issues' keys start with (decision
 * 0104). Returns its id.
 */
export function createIssueList(account: string, space: string, name: string, key: string, description: string | null, components: Array<string>): Promise<string> {
  return invoke("create_issue_list", { account, space, name, key, description, components });
}

/**
 * Changes an issue list: any of `name`, `key`, `description` and `components`.
 */
export function updateIssueList(account: string, list: string, changes: JsonValue): Promise<null> {
  return invoke("update_issue_list", { account, list, changes });
}

/**
 * Makes a milestone in an issue list. Returns its id.
 */
export function createMilestone(account: string, list: string, name: string, due: string | null): Promise<string> {
  return invoke("create_milestone", { account, list, name, due });
}

/**
 * Changes a milestone: any of `name`, `due` and `closed`.
 */
export function updateMilestone(account: string, milestone: string, changes: JsonValue): Promise<null> {
  return invoke("update_milestone", { account, milestone, changes });
}

/**
 * Files an issue in a list: its `title`, and any of its other fields. Returns its id.
 */
export function fileIssue(account: string, list: string, fields: JsonValue): Promise<string> {
  return invoke("file_issue", { account, list, fields });
}

/**
 * Changes an issue's fields; a null clears one.
 */
export function updateIssue(account: string, issue: string, changes: JsonValue): Promise<null> {
  return invoke("update_issue", { account, issue, changes });
}

/**
 * Moves an issue to `triage`, `open`, `progress`, `fixed` or `wontfix`.
 */
export function setIssueStatus(account: string, issue: string, status: string): Promise<null> {
  return invoke("set_issue_status", { account, issue, status });
}

/**
 * Comments on an issue. Returns the comment's id.
 */
export function postIssueComment(account: string, issue: string, body: JsonValue, attachments: Array<string>): Promise<string> {
  return invoke("post_issue_comment", { account, issue, body, attachments });
}

/**
 * Changes the user's own comment on an issue, and its files if `attachments` says.
 */
export function editIssueComment(account: string, comment: string, body: JsonValue, attachments: Array<string> | null): Promise<null> {
  return invoke("edit_issue_comment", { account, comment, body, attachments });
}

/**
 * Moves a comment on an issue to the trash.
 */
export function deleteIssueComment(account: string, comment: string): Promise<null> {
  return invoke("delete_issue_comment", { account, comment });
}

/**
 * An issue's history from the server, oldest first: who changed what, and when.
 */
export function issueHistory(account: string, issue: string): Promise<Array<IssueChangeView>> {
  return invoke("issue_history", { account, issue });
}

/**
 * Marks the mail item the user claimed in a role mailbox done, or not.
 */
export function mailDone(account: string, item: string, mailbox: string, done: boolean): Promise<null> {
  return invoke("mail_done", { account, item, mailbox, done });
}

/**
 * Adds a delegate to the user's mailbox, or removes one.
 */
export function setMailDelegate(account: string, mailbox: string, delegate: string, on: boolean): Promise<null> {
  return invoke("set_mail_delegate", { account, mailbox, delegate, on });
}

/**
 * Sets the user's signature in one of their mailboxes, or with none, clears it.
 */
export function setMailSignature(account: string, mailbox: string, body: JsonValue | null): Promise<null> {
  return invoke("set_mail_signature", { account, mailbox, body });
}

/**
 * Makes one of the user's mail templates, new when `id` is none, or changes it. Returns
 * its id.
 */
export function saveMailTemplate(account: string, id: string | null, name: string, subject: string | null, body: JsonValue | null): Promise<string> {
  return invoke("save_mail_template", { account, id, name, subject, body });
}

/**
 * Deletes one of the user's mail templates.
 */
export function deleteMailTemplate(account: string, id: string): Promise<null> {
  return invoke("delete_mail_template", { account, id });
}

/**
 * Makes one of the user's filing rules, new when its id is empty, or changes it. Returns
 * its id.
 */
export function saveMailRule(account: string, rule: MailRule): Promise<string> {
  return invoke("save_mail_rule", { account, rule });
}

/**
 * Deletes one of the user's filing rules.
 */
export function deleteMailRule(account: string, id: string): Promise<null> {
  return invoke("delete_mail_rule", { account, id });
}

/**
 * Sets the user's out-of-office reply, or with none, ends it.
 */
export function setMailAway(account: string, away: MailAway | null): Promise<null> {
  return invoke("set_mail_away", { account, away });
}

/**
 * Forwards the user's mail to people, groups and outside addresses, or with none, no
 * longer.
 */
export function setMailForwarding(account: string, to: Array<string>): Promise<null> {
  return invoke("set_mail_forwarding", { account, to });
}

/**
 * Lets mail held in quarantine through, for everyone it reached (decision 0100).
 */
export function releaseHeldMail(account: string, item: string): Promise<null> {
  return invoke("release_held_mail", { account, item });
}

/**
 * Deletes mail held in quarantine, for everyone it reached (decision 0100).
 */
export function deleteHeldMail(account: string, item: string): Promise<null> {
  return invoke("delete_held_mail", { account, item });
}

/**
 * Whether remote images in mail from a domain load without asking (decision 0100).
 */
export function setMailImages(account: string, domain: string, always: boolean): Promise<null> {
  return invoke("set_mail_images", { account, domain, always });
}

/**
 * The sanitised HTML of mail from outside, if it has any (decision 0098).
 */
export function mailHtml(account: string, item: string): Promise<string | null> {
  return invoke("mail_html", { account, item });
}

/**
 * The preview of a link: a `coldline:` link from what the user may see, or an http or https
 * one fetched by the server (decision 0055).
 */
export function linkPreview(account: string, link: string): Promise<LinkPreviewView> {
  return invoke("link_preview", { account, link });
}

/**
 * Reads back the page of a conversation's messages before the oldest held. Returns
 * whether it is now held back to its first message; fails when offline.
 */
export function loadOlder(account: string, conversation: string): Promise<boolean> {
  return invoke("load_older", { account, conversation });
}

/**
 * Makes sure the device holds `object`, reading its conversation, or Mail, back to it if
 * it is older than what is held, so it opens where it is. Returns whether it is held.
 */
export function reveal(account: string, object: string): Promise<boolean> {
  return invoke("reveal", { account, object });
}

/**
 * Makes a folder in a space, My files or another folder. Returns its id; works offline.
 */
export function createFolder(account: string, parent: string, name: string): Promise<string> {
  return invoke("create_folder", { account, parent, name });
}

/**
 * Makes an empty document in a space, My files, a folder or a space's templates. Returns
 * its id; works offline.
 */
export function createDocument(account: string, parent: string, title: string): Promise<string> {
  return invoke("create_document", { account, parent, title });
}

/**
 * The templates New from template offers in a space: its own, then the built-in
 * starters (decision 0111).
 */
export function templates(account: string, space: string): Promise<Array<TemplateView>> {
  return invoke("templates", { account, space });
}

/**
 * A space's templates container, made the first time anyone asks.
 */
export function templatesFolder(account: string, space: string): Promise<string> {
  return invoke("templates_folder", { account, space });
}

/**
 * Makes a document from a template, or from a built-in starter in `locale`. Returns its
 * id.
 */
export function createFromTemplate(account: string, parent: string, title: string, template: string, locale: string): Promise<string> {
  return invoke("create_from_template", { account, parent, title, template, locale });
}

/**
 * The user's My files, made the first time they ask (decision 0109).
 */
export function myFiles(account: string): Promise<string> {
  return invoke("my_files", { account });
}

/**
 * Shows the Open panel for a Markdown or Word file and imports it into `parent`, titled
 * by its name. The new document's id; none if the person cancels.
 */
export function importDocument(account: string, parent: string, title: string): Promise<string | null> {
  return invoke("import_document", { account, parent, title });
}

/**
 * Exports a document as Markdown, Word or PDF, and shows the Save panel for it, named
 * `name`. Whether the person saved it. A PDF needs the device to be online.
 */
export function exportDocument(account: string, document: string, format: Format, name: string): Promise<boolean> {
  return invoke("export_document", { account, document, format, name });
}

/**
 * Shows the Open panel, titled `title`, and uploads each file the person picks into
 * `parent`. The uploads' ids; empty if they cancel.
 */
export function uploadChosen(account: string, parent: string, title: string): Promise<Array<string>> {
  return invoke("upload_chosen", { account, parent, title });
}

/**
 * Uploads the files of a drop on this window into `parent`, by the id its `filesDrop`
 * event gave.
 */
export function uploadDropped(account: string, parent: string, drop: string): Promise<Array<string>> {
  return invoke("upload_dropped", { account, parent, drop });
}

/**
 * Remembers that the person opened a document or file, for Docs' Recent.
 */
export function docsOpened(account: string, object: string): Promise<null> {
  return invoke("docs_opened", { account, object });
}

/**
 * Stars a folder, document or file for the user, or unstars it.
 */
export function starItem(account: string, item: string, starred: boolean): Promise<null> {
  return invoke("star_item", { account, item, starred });
}

/**
 * Moves an object into another container.
 */
export function moveObject(account: string, object: string, parent: string): Promise<null> {
  return invoke("move_object", { account, object, parent });
}

/**
 * Lets a folder inherit its container's access, or stops it, keeping what it had.
 */
export function setInherits(account: string, object: string, inherits: boolean): Promise<null> {
  return invoke("set_inherits", { account, object, inherits });
}

/**
 * Everyone with access to an object through a grant, for the sharing dialog: each
 * grant's `object` is where it comes from. Needs the device to be online.
 */
export function whoHasAccess(account: string, object: string): Promise<Array<AccessView>> {
  return invoke("who_has_access", { account, object });
}

/**
 * A file's versions, newest first. Needs the device to be online.
 */
export function fileVersions(account: string, file: string): Promise<Array<FileVersionView>> {
  return invoke("file_versions", { account, file });
}

/**
 * Makes an earlier version of a file current again, as a new version.
 */
export function restoreFileVersion(account: string, file: string, version: number): Promise<null> {
  return invoke("restore_file_version", { account, file, version });
}

/**
 * Checks a file out to the user, so only they add versions until it is checked in.
 */
export function checkOutFile(account: string, file: string): Promise<null> {
  return invoke("check_out_file", { account, file });
}

/**
 * Checks a file in: the user's own, or anyone's if they may manage it.
 */
export function checkInFile(account: string, file: string): Promise<null> {
  return invoke("check_in_file", { account, file });
}

/**
 * Writes a plain copy of a file for iOS's share sheet, and answers with the id
 * `shellShareFile` shows it by (decision 0150).
 */
export function shareCopy(account: string, file: string): Promise<string> {
  return invoke("share_copy", { account, file });
}

/**
 * Opens a file in its app on this Mac, from a plain copy Scribant watches: when the app
 * saves it, `fileSaved` offers to upload it.
 */
export function openInApp(account: string, file: string): Promise<null> {
  return invoke("open_in_app", { account, file });
}

/**
 * Uploads the saved copy of a file opened in its app as the file's new version. The
 * upload's id.
 */
export function uploadSaved(account: string, file: string): Promise<string> {
  return invoke("upload_saved", { account, file });
}

/**
 * The files opened in their apps, saved there and not yet uploaded.
 */
export function savedCopies(account: string): Promise<Array<FileSaved>> {
  return invoke("saved_copies", { account });
}

/**
 * The name of the app a file named `name` opens in on this Mac, if any.
 */
export function appFor(name: string): Promise<string | null> {
  return invoke("app_for", { name });
}

/**
 * Closes a document in one editor.
 */
export function closeDocument(account: string, document: string, viewer: number): Promise<null> {
  return invoke("close_document", { account, document, viewer });
}

/**
 * Accepts or rejects a suggestion in an open document.
 */
export function resolveSuggestion(account: string, document: string, suggestion: string, accept: boolean): Promise<null> {
  return invoke("resolve_suggestion", { account, document, suggestion, accept });
}

/**
 * Restores a version of an open document, by its snapshot.
 */
export function restoreDocumentVersion(account: string, document: string, snapshot: string): Promise<null> {
  return invoke("restore_document_version", { account, document, snapshot });
}

/**
 * A document's comment threads as the device holds them, oldest first, each with the
 * words its mark covers now.
 */
export function documentThreads(account: string, document: string): Promise<Array<DocumentThread>> {
  return invoke("document_threads", { account, document });
}

/**
 * Starts a comment thread on the words marked with `id`, or replies in `thread`; those
 * in `mentions` are told.
 */
export function postDocumentComment(account: string, comment: CommentInput): Promise<null> {
  return invoke("post_document_comment", { account, comment });
}

/**
 * Changes the user's own comment.
 */
export function editDocumentComment(account: string, document: string, comment: string, text: string): Promise<null> {
  return invoke("edit_document_comment", { account, document, comment, text });
}

/**
 * Deletes a comment: the user's own, or any if they may manage the document.
 */
export function deleteDocumentComment(account: string, document: string, comment: string): Promise<null> {
  return invoke("delete_document_comment", { account, document, comment });
}

/**
 * Resolves a comment thread, or reopens it.
 */
export function resolveDocumentThread(account: string, document: string, thread: string, resolved: boolean): Promise<null> {
  return invoke("resolve_document_thread", { account, document, thread, resolved });
}

/**
 * Names one of a document's versions, or with none, takes its name away.
 */
export function nameDocumentVersion(account: string, document: string, version: number, name: string | null): Promise<null> {
  return invoke("name_document_version", { account, document, version, name });
}

/**
 * A document's versions, newest first, with their snapshots. Needs the device to be
 * online.
 */
export function documentVersions(account: string, document: string): Promise<Array<DocumentVersion>> {
  return invoke("document_versions", { account, document });
}

/**
 * Places the user's cursor in a document others are watching, as two Yjs relative
 * positions; an empty anchor takes it away (decision 0108).
 */
export function setCursor(account: string, document: string, anchor: Array<number>, head: Array<number>): Promise<null> {
  return invoke("set_cursor", { account, document, anchor, head });
}

/**
 * Tells iOS's own tab bar its tabs, what is unread in each, and which is in front.
 * With no tabs there is no bar. Refused on the Mac, whose bar the page draws.
 */
export function shellSetTabs(tabs: ShellTabs): Promise<null> {
  return invoke("plugin:scribant-shell|set_tabs", tabs);
}

/**
 * Tells iOS's own navigation stack one tab's levels, each a screen with its title,
 * items and menu. The system pushes and pops to match, and puts the page in the
 * screen in front.
 */
export function shellSetStack(stack: ShellStack): Promise<null> {
  return invoke("plugin:scribant-shell|set_stack", stack);
}

/**
 * Asks iOS's shell to lay a picture of what the page shows over it, before the page
 * shows another level of the tab's stack. Answers once the picture is in place.
 */
export function shellCover(cover: ShellCover): Promise<null> {
  return invoke("plugin:scribant-shell|cover", cover);
}

/**
 * Gives iOS's own bars the theme's accent as their tint, and the page's light or
 * dark.
 */
export function shellSetTint(tint: ShellTint): Promise<null> {
  return invoke("plugin:scribant-shell|set_tint", tint);
}

/**
 * Calls `handler` with what iOS's shell tells the page: a tab or an item chosen, and
 * the page's surroundings, at once and whenever they change. One watcher at a
 * time: a later call takes over from an earlier one.
 */
export function shellWatch(handler: (event: ShellEvent) => void): Promise<null> {
  const events = new Channel<ShellEvent>();
  events.onmessage = handler;
  return invoke("plugin:scribant-shell|watch", { events });
}

/**
 * For the detail column's page (decision 0128): calls `handler` with its column's
 * surroundings, at once and whenever they change.
 */
export function shellDetailWatch(handler: (event: ShellEvent) => void): Promise<null> {
  const events = new Channel<ShellEvent>();
  events.onmessage = handler;
  return invoke("plugin:scribant-shell|detail_watch", { events });
}

/**
 * For the detail column's page: asks for a picture of what it shows to be laid over
 * it, before it shows another level. Answers once the picture is in place.
 */
export function shellDetailCover(cover: ShellCover): Promise<null> {
  return invoke("plugin:scribant-shell|detail_cover", cover);
}

/**
 * For the detail column's page: says which of a tab's levels it has drawn, so that
 * the column shows them.
 */
export function shellDetailDrawn(drawn: ShellDrawn): Promise<null> {
  return invoke("plugin:scribant-shell|detail_drawn", drawn);
}

/**
 * Gives iOS's own context menu what is under the person's finger, as the press
 * begins: if it goes on to be a long press there, the system lifts that part of
 * the page and shows the menu, and tells the page what was chosen. An empty menu
 * takes it away (decision 0133).
 */
export function shellMenu(menu: ShellMenu): Promise<null> {
  return invoke("plugin:scribant-shell|menu", menu);
}

/**
 * For the detail column's page: gives iOS's own context menu what is under the
 * person's finger there.
 */
export function shellDetailMenu(menu: ShellMenu): Promise<null> {
  return invoke("plugin:scribant-shell|detail_menu", menu);
}

/**
 * Gives the system's menu bar the page's menus and commands, with their shortcuts,
 * which a keyboard reaches and holding ⌘ lists. Given again whenever they change,
 * it replaces what was given before; the system tells the page what was chosen
 * (decision 0134).
 */
export function shellMainMenu(menu: ShellMainMenu): Promise<null> {
  return invoke("plugin:scribant-shell|main_menu", menu);
}

/**
 * Shows Go To in the system's own search field and list, whose field takes the keys
 * at once, or closes it. Given again as what the words match changes; the system
 * tells the page the words typed, the row chosen, and that it was closed
 * (decision 0135).
 */
export function shellGoTo(goTo: ShellGoTo): Promise<null> {
  return invoke("plugin:scribant-shell|go_to", goTo);
}

/**
 * Tells the system whether the page has something to undo and to redo, and the
 * words to ask with, so that a shake asks as the system's own does and the page
 * is told the answer (decision 0149).
 */
export function shellSetUndo(undo: ShellUndo): Promise<null> {
  return invoke("plugin:scribant-shell|set_undo", undo);
}

/**
 * For the detail column's page: tells the system whether it has something to undo
 * and to redo.
 */
export function shellDetailSetUndo(undo: ShellUndo): Promise<null> {
  return invoke("plugin:scribant-shell|detail_set_undo", undo);
}

/**
 * Shows the system's share sheet for the plain copy `shareCopy` wrote, to open in
 * another app or send, pointing at `at` on the iPad (decision 0150). The copy
 * is removed once the sheet is closed.
 */
export function shellShareFile(share: ShellShareFile): Promise<null> {
  return invoke("plugin:scribant-shell|share_file", share);
}

/**
 * For the detail column's page: shows the system's share sheet for a plain copy.
 */
export function shellDetailShareFile(share: ShellShareFile): Promise<null> {
  return invoke("plugin:scribant-shell|detail_share_file", share);
}

/**
 * Says, as a touch comes down, whether it is on a row that swipes: while it is, the
 * system's swipe back from the middle of the page waits for the row's own swipe
 * (decision 0146).
 */
export function shellHoldSwipe(hold: ShellHoldSwipe): Promise<null> {
  return invoke("plugin:scribant-shell|hold_swipe", hold);
}

/**
 * For the Settings sheet's page (decision 0137): calls `handler` when the person goes
 * back a screen in the sheet, by its back button or the edge swipe.
 */
export function shellSheetWatch(handler: (event: ShellEvent) => void): Promise<null> {
  const events = new Channel<ShellEvent>();
  events.onmessage = handler;
  return invoke("plugin:scribant-shell|sheet_watch", { events });
}

/**
 * Tells the Settings sheet its screens, its list of sections first: the system pushes
 * and pops to match, and puts the page in the screen in front.
 */
export function shellSheetStack(stack: ShellSheetStack): Promise<null> {
  return invoke("plugin:scribant-shell|sheet_stack", stack);
}

/**
 * Asks the Settings sheet to lay a picture of what its page shows over it, before the
 * page draws another screen. Answers once the picture is in place.
 */
export function shellSheetCover(cover: ShellSheetCover): Promise<null> {
  return invoke("plugin:scribant-shell|sheet_cover", cover);
}

/**
 * Asks iOS whether Scribant may notify the person, the first time, and registers
 * with Apple's push service: answers with the token and the environment the
 * app is signed for, or how it ended (decision 0144).
 */
export function shellRegisterPush(register: ShellRegisterPush): Promise<ShellPushRegistered> {
  return invoke("plugin:scribant-shell|register_push", register);
}

/**
 * Shows the system's camera at the whole screen, reading QR codes, and answers with
 * the first that starts as an enrolment link, or how the person left it. The
 * camera is asked for only now (decision 0136).
 */
export function shellScan(scan: ShellScan): Promise<ShellScanned> {
  return invoke("plugin:scribant-shell|scan", scan);
}

/**
 * Shows the system's photo picker, and answers with the photos and videos the
 * person chose, written for `attach_picked`, or how they left it (decision 0142).
 */
export function shellPickPhotos(pick: ShellPickPhotos): Promise<ShellPicked> {
  return invoke("plugin:scribant-shell|pick_photos", pick);
}

/**
 * Shows the system's camera, and answers with the photo taken, written for
 * `attach_picked`, or how the person left it. The camera is asked for only
 * now (decision 0142).
 */
export function shellTakePhoto(photo: ShellTakePhoto): Promise<ShellPicked> {
  return invoke("plugin:scribant-shell|take_photo", photo);
}

/**
 * Calls `handler` whenever something the UI shows has changed: a live query's new
 * result, or a change to read again. Returns the function that stops listening.
 */
export function onChange(handler: (event: Change) => void): Promise<UnlistenFn> {
  return listen<Change>("change", (event) => handler(event.payload));
}

/**
 * Calls `handler` in the main window when an enrolment link has been opened from
 * outside the app, to take with `openedLink`. Returns the function that stops
 * listening.
 */
export function onEnrolmentLink(handler: (event: null) => void): Promise<UnlistenFn> {
  return listen<null>("enrolmentLink", (event) => handler(event.payload));
}

/**
 * Calls `handler` when a menu item the UI described is chosen. Returns the function
 * that stops listening.
 */
export function onMenu(handler: (event: MenuChosen) => void): Promise<UnlistenFn> {
  return listen<MenuChosen>("menu", (event) => handler(event.payload));
}

/**
 * Calls `handler` with the section an open Settings window should show. Returns the
 * function that stops listening.
 */
export function onSettingsSection(handler: (event: string) => void): Promise<UnlistenFn> {
  return listen<string>("settingsSection", (event) => handler(event.payload));
}

/**
 * Calls `handler` in the main window when a file opened in its app is saved there,
 * to offer uploading it. Returns the function that stops listening.
 */
export function onFileSaved(handler: (event: FileSaved) => void): Promise<UnlistenFn> {
  return listen<FileSaved>("fileSaved", (event) => handler(event.payload));
}

/**
 * Calls `handler` when files are dragged over this window, leave it, or are dropped
 * on it; a drop's id attaches them. Returns the function that stops listening.
 */
export function onFilesDrop(handler: (event: FilesDrop) => void): Promise<UnlistenFn> {
  return listen<FilesDrop>("filesDrop", (event) => handler(event.payload));
}

/**
 * Calls `handler` in a compose window when someone asks to close it, which it then
 * does itself. Returns the function that stops listening.
 */
export function onComposeClose(handler: (event: null) => void): Promise<UnlistenFn> {
  return listen<null>("composeClose", (event) => handler(event.payload));
}

/**
 * Calls `handler` in the main window when a message window asks something of it.
 * Returns the function that stops listening.
 */
export function onMailWindow(handler: (event: WindowMessage) => void): Promise<UnlistenFn> {
  return listen<WindowMessage>("mailWindow", (event) => handler(event.payload));
}

/**
 * Calls `handler` in the main window with the label of the window that has just come
 * to the front. Returns the function that stops listening.
 */
export function onWindowFocused(handler: (event: string) => void): Promise<UnlistenFn> {
  return listen<string>("windowFocused", (event) => handler(event.payload));
}

/**
 * Calls `handler` whenever the updater's state changes. Returns the function that
 * stops listening.
 */
export function onUpdates(handler: (event: UpdatesView) => void): Promise<UnlistenFn> {
  return listen<UpdatesView>("updates", (event) => handler(event.payload));
}

/**
 * Calls `handler` when the person clicks an OS notification. Returns the function
 * that stops listening.
 */
export function onNotificationOpened(handler: (event: NotificationOpened) => void): Promise<UnlistenFn> {
  return listen<NotificationOpened>("notificationOpened", (event) => handler(event.payload));
}
