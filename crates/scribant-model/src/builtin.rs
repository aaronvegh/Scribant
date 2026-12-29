//! The built-in types: the org root and spaces from Phase 0 step 2, files (spec 8.8, decisions
//! 0007 and 0031), Chat's (decision 0052), Mail's (decision 0065) and Issues' (decision 0104). Each app adds its own types
//! when it is built.

use crate::manifest::Manifest;
use crate::names::TypeName;
use crate::schema::DeclError;

/// The declarations, in the manifest format plugins use (spec 4.4).
const DECLARATIONS: &str = r#"
# The root of every org (spec 4.2). Created once, with the org; never moved or trashed.
[type."coldline.org"]
version = 1
capabilities = { container = ["coldline.space", "coldline.direct", "coldline.mail", "coldline.attachments", "coldline.files.my_files"] }

[type."coldline.org".fields]
name = { kind = "text", required = true, min = 1, max = 200, searchable = true }

# A team, department or project (spec 4.3). Archived, it and everything in it is read-only
# until it is brought back (spec 10.1).
[type."coldline.space"]
version = 1
lifecycle = { states = ["active", "archived"], initial = "active" }
capabilities = { container = [], versioned = "edits" }

[type."coldline.space".fields]
name        = { kind = "text", required = true, min = 1, max = 200, searchable = true, column = true }
description = { kind = "markdown", max = 4000, searchable = true }

# The org's Direct container (spec 8.2, decision 0052): one per org, made with it. It holds
# direct conversations, and has no grants of its own: each conversation's access comes from its
# participants.
[type."coldline.direct"]
version = 1
capabilities = { container = ["coldline.chat.direct"], author_grant = false }

# A channel in a space (spec 8.2). Its kind is fixed when it is made: an open channel inherits
# the space's grants, a private one stops inheritance, and an announcement channel caps what it
# inherits at Commenter (decision 0052). Archiving makes it read-only.
[type."coldline.chat.channel"]
version = 1
app = "coldline.chat"
parents = ["coldline.space"]
verbs = ["chat.mention_all"]
lifecycle = { states = ["active", "archived"], initial = "active" }
capabilities = { container = ["coldline.chat.message"], versioned = "edits", window = 200 }

[type."coldline.chat.channel".fields]
name        = { kind = "text", required = true, min = 1, max = 80, searchable = true, column = true }
topic       = { kind = "text", max = 250, searchable = true }
description = { kind = "markdown", max = 4000, searchable = true }
kind        = { kind = "enum", options = ["open", "private", "announcement"], required = true, column = true }
mention_all = { kind = "boolean", default = false }

# A direct conversation of one to fifty people (spec 8.2). Its participants are fixed when it is
# made, and each holds Contributor through the field (spec 4.12).
[type."coldline.chat.direct"]
version = 1
app = "coldline.chat"
capabilities = { container = ["coldline.chat.message"], versioned = "edits", author_grant = false, window = 200 }

[type."coldline.chat.direct".fields]
participants = { kind = "list", of = { kind = "principal" }, min = 1, max = 50, required = true, grants = "coldline.contributor" }

# A message (spec 8.1, 8.2). A reply is a child of the message it answers, and needs `comment`
# on it (decision 0052). A system notice has a notice in place of a body.
[type."coldline.chat.message"]
version = 1
app = "coldline.chat"
capabilities = { container = ["coldline.chat.message"], create = { "coldline.chat.message" = "comment" }, versioned = "edits", navigation = false }

[type."coldline.chat.message".fields]
body            = { kind = "rich_text", searchable = true }
attachments     = { kind = "list", of = { kind = "file" }, max = 20 }
also_in_channel = { kind = "boolean", default = false }
notice          = { kind = "enum", options = ["created", "joined", "left", "added", "removed", "renamed", "topic", "archived", "unarchived"], column = true }
notice_subject  = { kind = "principal" }
notice_text     = { kind = "text", max = 250 }

# Named posters in announcement channels (spec 8.8): Contributor's verbs, on channels and
# messages only.
[role."coldline.chat.poster"]
verbs = ["view", "comment", "create_child"]
types = ["coldline.chat.channel", "coldline.chat.message"]

# A reaction (spec 8.1): shared, one per person and emoji. Commenters may react.
[annotation."coldline.chat.reaction"]
app = "coldline.chat"
shared = true
keyed = true
on = ["coldline.chat.message"]
verb = "comment"

# A pinned message (spec 8.2): shared, one per message, set by anyone who may post.
[annotation."coldline.chat.pin"]
app = "coldline.chat"
shared = true
per = "object"
on = ["coldline.chat.message"]
verb = "create_child"

# Joining a channel (spec 8.2): it is in the holder's list and notifies them. No permission
# changes. Shared, so that a channel's members can be listed and told of `@channel` (decision
# 0053); anyone who can view the channel may join it.
[annotation."coldline.chat.membership"]
app = "coldline.chat"
shared = true
on = ["coldline.chat.channel"]
verb = "view"

# A conversation the holder starred, to keep it at the top of their list (decision 0053).
[annotation."coldline.chat.starred"]
app = "coldline.chat"
shared = false
on = ["coldline.chat.channel", "coldline.chat.direct"]

# How far the holder has read a conversation (spec 8.1).
[annotation."coldline.chat.read"]
app = "coldline.chat"
shared = false
on = ["coldline.chat.channel", "coldline.chat.direct"]

[annotation."coldline.chat.read".fields]
through = { kind = "ref", required = true }
at      = { kind = "datetime", required = true }

# A saved message (spec 8.1).
[annotation."coldline.chat.saved"]
app = "coldline.chat"
shared = false
on = ["coldline.chat.message"]

# A reminder on a message (spec 8.2). At `at`, Chat reminds its holder and clears it (decision
# 0056).
[annotation."coldline.chat.reminder"]
app = "coldline.chat"
shared = false
on = ["coldline.chat.message"]
due = "at"

[annotation."coldline.chat.reminder".fields]
at = { kind = "datetime", required = true }

# A draft that follows its writer across devices (spec 8.2). With `send_at`, Chat posts it then,
# as the message `send_id` that the client chose (decision 0056).
[annotation."coldline.chat.draft"]
app = "coldline.chat"
shared = false
on = ["coldline.chat.channel", "coldline.chat.direct", "coldline.chat.message"]
due = "send_at"

[annotation."coldline.chat.draft".fields]
body        = { kind = "rich_text", required = true }
attachments = { kind = "list", of = { kind = "file" }, max = 20 }
send_at = { kind = "datetime" }
send_id = { kind = "text", pattern = "[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}" }

# The org's Mail container (spec 8.3, decision 0065): one per org, made on first use. Like the
# Direct container it has no grants: each item's access comes from its addressing, and each
# mailbox's from its audience.
[type."coldline.mail"]
version = 1
capabilities = { container = ["coldline.mail.mailbox", "coldline.mail.item"], author_grant = false, window = 1000 }

# A mailbox (spec 8.3, decision 0065): a person's own, or a role mailbox linked to a group. Its
# audience is a group the platform keeps, holding the person and their delegates, or the linked
# group; it is Manager here, and what mail is addressed to. The platform makes it, and the Mail
# app alone may change it. `mail.send_external` sends from it to outside addresses (decision
# 0099); its audience holds it, as Manager.
[type."coldline.mail.mailbox"]
version = 1
app = "coldline.mail"
verbs = ["mail.send_external"]
capabilities = { versioned = "edits", author_grant = false }

[type."coldline.mail.mailbox".fields]
kind     = { kind = "enum", options = ["personal", "role"], required = true, column = true }
audience = { kind = "principal", required = true, grants = "coldline.manager" }
user     = { kind = "principal" }
group    = { kind = "principal" }
address  = { kind = "text", min = 1, max = 64, pattern = "[a-z0-9][a-z0-9._-]*", column = true }
name     = { kind = "text", min = 1, max = 200, searchable = true }
# A role mailbox with support on (spec 8.3, decision 0103): each customer's conversation in it is
# a ticket, numbered after its key, such as SUPPORT-318.
support    = { kind = "boolean", default = false }
ticket_key = { kind = "text", min = 2, max = 10, pattern = "[A-Z][A-Z0-9]*" }

# A mail item (spec 8.3, decision 0065): stored once, in the Mail container, and shown in every
# mailbox it is addressed to or sent from. Each addressing field grants Commenter (spec 4.12);
# Bcc is hidden (decision 0030). `conversation` is the first item of the conversation, absent on
# that first item.
# A forward carries the files of the item it forwards, which its writer may pass on without
# `share` (decision 0077). Its addressing fields, and a draft's, may name external contacts
# (spec 4.8), which they grant nothing.
# Mail from outside (decision 0098) is written by the platform, from the sender's contact, and
# sets the system fields: `external`; its `message_id`; its sanitised `html` and its `original`,
# both files; the `remote_images` its HTML names, which the server fetches only for these; the
# `checks` it passed and failed; `quarantine`, if it is held; `more_attachments`, how many past
# the first 20 are kept only in the original; `automatic`, if it was sent by itself, which
# out-of-office never answers (decision 0099); and `answer_to`, the addresses its `Reply-To`
# asks for answers at, which a reply is addressed to (decision 0194). A subject may be empty,
# as mail's may.
[type."coldline.mail.item"]
version = 1
app = "coldline.mail"
capabilities = { versioned = "edits" }

[type."coldline.mail.item".fields]
subject      = { kind = "text", required = true, min = 0, max = 500, searchable = true }
body         = { kind = "rich_text", searchable = true }
attachments  = { kind = "list", of = { kind = "file" }, max = 20 }
from         = { kind = "principal", required = true, grants = "coldline.commenter", contacts = true }
to           = { kind = "list", of = { kind = "principal" }, max = 500, grants = "coldline.commenter", contacts = true }
cc           = { kind = "list", of = { kind = "principal" }, max = 500, grants = "coldline.commenter", contacts = true }
bcc          = { kind = "list", of = { kind = "principal" }, max = 500, grants = "coldline.commenter", hidden = true, contacts = true }
reply_to     = { kind = "ref" }
conversation = { kind = "ref", column = true }
importance   = { kind = "enum", options = ["low", "normal", "high"], default = "normal" }
respond_by   = { kind = "datetime" }
approval     = { kind = "boolean", default = false }
auto         = { kind = "enum", options = ["away", "forwarded"], column = true }
forwarded    = { kind = "ref", passes_attachments = true }
external     = { kind = "boolean", system = true, column = true }
message_id   = { kind = "text", system = true, min = 1, max = 998, column = true }
html         = { kind = "file", system = true }
original     = { kind = "file", system = true }
remote_images = { kind = "list", of = { kind = "text", min = 1, max = 2048 }, max = 200, system = true }
checks       = { kind = "text", system = true, max = 4000 }
quarantine   = { kind = "enum", options = ["spam", "forged", "failed"], system = true, column = true }
more_attachments = { kind = "integer", system = true, min = 1 }
automatic    = { kind = "boolean", system = true }
answer_to    = { kind = "list", of = { kind = "record", fields = { address = { kind = "text", required = true, min = 3, max = 254 }, name = { kind = "text", min = 1, max = 200 } } }, max = 5, system = true }
# An internal note in a ticket (decision 0103): written to the support mailbox alone, for its
# people, and never sent outside.
note         = { kind = "boolean", default = false }

# Mail's annotations (spec 8.1, 8.3, decision 0066). Read state, stars, filing and labels are the
# holder's own. Folders and labels are the holder's, across their mailboxes, kept on the Mail
# container; filing is per mailbox, keyed by the mailbox's id.
[annotation."coldline.mail.read"]
app = "coldline.mail"
shared = false
on = ["coldline.mail.item"]

[annotation."coldline.mail.read".fields]
at = { kind = "datetime", required = true }

[annotation."coldline.mail.flag"]
app = "coldline.mail"
shared = false
on = ["coldline.mail.item"]

# Where the holder filed an item in one mailbox: `archive`, or one of their folders' ids. None
# means the Inbox, or Sent in the mailbox it was sent from.
[annotation."coldline.mail.filed"]
app = "coldline.mail"
shared = false
keyed = true
on = ["coldline.mail.item"]

[annotation."coldline.mail.filed".fields]
folder = { kind = "text", required = true, min = 1, max = 64 }

# A label the holder put on an item, keyed by the label's id.
[annotation."coldline.mail.labelled"]
app = "coldline.mail"
shared = false
keyed = true
on = ["coldline.mail.item"]

[annotation."coldline.mail.folder"]
app = "coldline.mail"
shared = false
keyed = true
on = ["coldline.mail"]

[annotation."coldline.mail.folder".fields]
name = { kind = "text", required = true, min = 1, max = 100 }

[annotation."coldline.mail.label"]
app = "coldline.mail"
shared = false
keyed = true
on = ["coldline.mail"]

[annotation."coldline.mail.label".fields]
name = { kind = "text", required = true, min = 1, max = 100 }

# A read receipt (spec 8.3): held by the item's sender, keyed by the reader, set by the store
# when the reader first opens it. So only the sender sees it.
[annotation."coldline.mail.receipt"]
app = "coldline.mail"
shared = false
keyed = true
on = ["coldline.mail.item"]

[annotation."coldline.mail.receipt".fields]
at = { kind = "datetime", required = true }

# A recipient's decision on an item that asks for approval (spec 8.3): shared, final, and
# recorded with its value in the audit log.
[annotation."coldline.mail.approval"]
app = "coldline.mail"
shared = true
on = ["coldline.mail.item"]
verb = "comment"
audit = true

[annotation."coldline.mail.approval".fields]
decision = { kind = "enum", options = ["approved", "declined"], required = true }

# A claim on an item in a role mailbox (spec 8.3), keyed by the mailbox's id: its holder handles
# it, and marks it done.
[annotation."coldline.mail.claim"]
app = "coldline.mail"
shared = true
keyed = true
on = ["coldline.mail.item"]
verb = "comment"

[annotation."coldline.mail.claim".fields]
done = { kind = "boolean", default = false }

# A ticket: a customer's conversation in a support mailbox (spec 8.3, decision 0103), kept on
# the conversation's first item and keyed by the mailbox's id. Scribant makes it when the
# customer's first mail arrives, numbered in order in the mailbox, and reopens it when the
# customer writes again; a reply to the customer sets it waiting; the mailbox's people set its
# status and priority, and the issues it reports, which they must be able to view (decision
# 0106). Its assignee is its claim.
[annotation."coldline.mail.ticket"]
app = "coldline.mail"
shared = true
per = "object"
keyed = true
on = ["coldline.mail.item"]
verb = "comment"

[annotation."coldline.mail.ticket".fields]
key      = { kind = "text", min = 2, max = 10, pattern = "[A-Z][A-Z0-9]*", required = true }
number   = { kind = "integer", min = 1, required = true }
status   = { kind = "enum", options = ["new", "open", "waiting", "solved"], required = true }
priority = { kind = "enum", options = ["low", "normal", "high", "urgent"], default = "normal" }
at       = { kind = "datetime", required = true }
issues   = { kind = "list", of = { kind = "ref", to = "coldline.issues.issue" }, max = 20 }

# A ticket that reports an issue, on the issue (decision 0106): keyed by the ticket's mailbox and
# first item, `<mailbox>:<item>`, with the ticket's number and status. Scribant keeps it as the
# ticket's issues and status change, so everyone who can view the issue sees how many customers
# wait on it; only those who can view the mail see whose. Nobody sets or clears it.
[annotation."coldline.mail.report"]
app = "coldline.mail"
shared = true
per = "object"
keyed = true
on = ["coldline.issues.issue"]

[annotation."coldline.mail.report".fields]
item    = { kind = "ref", to = "coldline.mail.item", required = true }
mailbox = { kind = "ref", to = "coldline.mail.mailbox", required = true }
ticket  = { kind = "text", min = 4, max = 24, required = true }
status  = { kind = "enum", options = ["new", "open", "waiting", "solved"], required = true }

# A quarantined item let through by someone who can read it (decision 0098): shared, so it is
# delivered for everyone it is addressed to, and audited.
[annotation."coldline.mail.released"]
app = "coldline.mail"
shared = true
on = ["coldline.mail.item"]
verb = "comment"
audit = true

[annotation."coldline.mail.released".fields]
at = { kind = "datetime", required = true }

# A quarantined item deleted by someone who can read it (decision 0100): shared, audited, and
# the item goes to the trash at once, for everyone it reached.
[annotation."coldline.mail.discarded"]
app = "coldline.mail"
shared = true
on = ["coldline.mail.item"]
verb = "comment"
audit = true

[annotation."coldline.mail.discarded".fields]
at = { kind = "datetime", required = true }

# Remote images the holder loads in mail from a domain without asking, keyed by the domain
# (decision 0100).
[annotation."coldline.mail.images"]
app = "coldline.mail"
shared = false
keyed = true
on = ["coldline.mail"]

# What happened to mail sent outside, for each outside recipient, keyed by its contact
# (decision 0099): waiting, sent or failed, when, the server's reply, and while waiting, when it
# is tried next (decision 0100). Scribant records it; nobody sets or clears it.
[annotation."coldline.mail.outgoing"]
app = "coldline.mail"
shared = true
keyed = true
on = ["coldline.mail.item"]

[annotation."coldline.mail.outgoing".fields]
status   = { kind = "enum", options = ["waiting", "sent", "failed"], required = true }
at       = { kind = "datetime", required = true }
attempts = { kind = "integer", min = 0 }
reply    = { kind = "text", max = 1100 }
next     = { kind = "datetime" }

# The holder's drafts, keyed by the id the item will have when sent (decision 0067). With
# `send_at`, Mail sends it then, as the holder.
[annotation."coldline.mail.draft"]
app = "coldline.mail"
shared = false
keyed = true
on = ["coldline.mail"]
due = "send_at"

[annotation."coldline.mail.draft".fields]
from       = { kind = "ref" }
subject    = { kind = "text", max = 500 }
body        = { kind = "rich_text" }
attachments = { kind = "list", of = { kind = "file" }, max = 20 }
to         = { kind = "list", of = { kind = "principal" }, max = 500, contacts = true }
cc         = { kind = "list", of = { kind = "principal" }, max = 500, contacts = true }
bcc        = { kind = "list", of = { kind = "principal" }, max = 500, contacts = true }
reply_to   = { kind = "ref" }
forwarded  = { kind = "ref" }
importance = { kind = "enum", options = ["low", "normal", "high"] }
respond_by = { kind = "datetime" }
approval   = { kind = "boolean" }
note       = { kind = "boolean" }
send_at    = { kind = "datetime" }

# The holder's signature in one mailbox, keyed by the mailbox's id (decision 0067).
[annotation."coldline.mail.signature"]
app = "coldline.mail"
shared = false
keyed = true
on = ["coldline.mail"]

[annotation."coldline.mail.signature".fields]
body = { kind = "rich_text", required = true }

[annotation."coldline.mail.template"]
app = "coldline.mail"
shared = false
keyed = true
on = ["coldline.mail"]

[annotation."coldline.mail.template".fields]
name    = { kind = "text", required = true, min = 1, max = 100 }
subject = { kind = "text", max = 500 }
body    = { kind = "rich_text" }

# A rule that files the holder's incoming mail (decision 0067): every condition given must hold,
# and then each action given is taken. Its senders may be outside addresses' contacts (0099).
[annotation."coldline.mail.rule"]
app = "coldline.mail"
shared = false
keyed = true
on = ["coldline.mail"]

[annotation."coldline.mail.rule".fields]
from    = { kind = "list", of = { kind = "principal" }, max = 50, contacts = true }
subject = { kind = "text", max = 200 }
mailbox = { kind = "ref" }
folder  = { kind = "text", min = 1, max = 64 }
label   = { kind = "text", min = 1, max = 64 }
star    = { kind = "boolean" }
read    = { kind = "boolean" }

# The holder's out-of-office reply (decision 0067).
[annotation."coldline.mail.away"]
app = "coldline.mail"
shared = false
on = ["coldline.mail"]

[annotation."coldline.mail.away".fields]
starts  = { kind = "datetime", required = true }
ends    = { kind = "datetime", required = true }
subject = { kind = "text", required = true, min = 1, max = 500 }
body    = { kind = "rich_text" }

# Where the holder's mail is sent on to (decision 0067): people, groups, or outside addresses'
# contacts (decision 0099).
[annotation."coldline.mail.forwarding"]
app = "coldline.mail"
shared = false
on = ["coldline.mail"]

[annotation."coldline.mail.forwarding".fields]
to = { kind = "list", of = { kind = "principal" }, min = 1, max = 10, required = true, contacts = true }

# When the holder's out-of-office reply last went to a sender, keyed by the sender's audience.
[annotation."coldline.mail.answered"]
app = "coldline.mail"
shared = false
keyed = true
on = ["coldline.mail"]

[annotation."coldline.mail.answered".fields]
at = { kind = "datetime", required = true }

# Mail that reached the holder, who asked to be acted for (decision 0067). Set by the store with
# the post, due at once: Mail then applies the holder's rules, out-of-office and forwarding.
[annotation."coldline.mail.delivery"]
app = "coldline.mail"
shared = false
on = ["coldline.mail.item"]
due = "at"

[annotation."coldline.mail.delivery".fields]
at = { kind = "datetime", required = true }

# The org's Attachments container (spec 4.5, decision 0076): one per org, made on first use.
# Like the Direct and Mail containers it has no grants: a file in it is its uploader's alone,
# until attaching it to a message gives that message's readers Viewer.
[type."coldline.attachments"]
version = 1
capabilities = { container = ["coldline.files.file"], author_grant = false, navigation = false }

# A member's own place for files and documents, My files (spec 8.4, decision 0109): one per
# user, made by the store the first time they ask for it, owned by them and inheriting nothing,
# so that only they see it until they share something in it. Its `user` is a system field, so
# nobody makes one through a create.
[type."coldline.files.my_files"]
version = 1
capabilities = { container = [], versioned = "edits" }

[type."coldline.files.my_files".fields]
user = { kind = "principal", required = true, system = true }

# A folder (spec 8.4, decision 0109): in a space, My files or another folder, holding folders,
# files and documents. Its access comes from where it is, unless a manager stops that.
[type."coldline.files.folder"]
version = 1
parents = ["coldline.space", "coldline.files.my_files", "coldline.files.folder"]
capabilities = { container = [], versioned = "edits" }

[type."coldline.files.folder".fields]
name = { kind = "text", required = true, min = 1, max = 255, searchable = true, column = true }

# A space's templates (spec 8.4, decision 0111): one per space, made by the store the first time
# someone asks for it, holding the documents offered under New from template and the files
# they show. Its access is the space's, but adding to it takes `edit` on it, so only those who
# may change the space add templates; its `space` is a system field, so nobody makes one
# through a create, and it is never moved or trashed on its own.
[type."coldline.docs.templates"]
version = 1
parents = ["coldline.space"]
capabilities = { container = ["coldline.docs.document", "coldline.files.file"], create = { "coldline.docs.document" = "edit", "coldline.files.file" = "edit" }, author_grant = false, versioned = "edits" }

[type."coldline.docs.templates".fields]
space = { kind = "ref", to = "coldline.space", required = true, system = true }

# A stored file (spec 8.4), made only by finishing an upload (spec 5.9, decision 0031). Its
# content, size and hash are the platform's to write; people may rename it. It sits in a space,
# My files or a folder (decision 0109); files to attach live in the Attachments container
# (decision 0076). While someone has it checked out, `checked_out_by` names them, and nobody
# else adds a version (decision 0109).
[type."coldline.files.file"]
version = 1
parents = ["coldline.space", "coldline.attachments", "coldline.files.my_files", "coldline.files.folder", "coldline.docs.templates"]
capabilities = { versioned = "full" }

[type."coldline.files.file".fields]
name         = { kind = "text", required = true, min = 1, max = 255, searchable = true, column = true }
media_type   = { kind = "text", required = true, system = true, min = 1, max = 255, pattern = "[a-z0-9!#$&^_.+-]+/[a-z0-9!#$&^_.+-]+" }
size         = { kind = "integer", required = true, system = true, min = 0, column = true }
sha256       = { kind = "text", required = true, system = true, pattern = "[0-9a-f]{64}" }
file_version = { kind = "integer", required = true, system = true, min = 1 }
width        = { kind = "integer", system = true, min = 1 }
height       = { kind = "integer", system = true, min = 1 }
thumbnail    = { kind = "boolean", system = true }
checked_out_by = { kind = "principal", system = true }
checked_out_at = { kind = "datetime", system = true }

# A document (spec 8.4, 5.8, decision 0107): Scribant Rich Text edited live by everyone with
# `edit`. Its content is a collaborative document the store keeps beside the body, as Yjs
# updates and a snapshot; the body holds only its title. It sits in a space, My files or a
# folder (decision 0109), or in a space's templates (decision 0111).
[type."coldline.docs.document"]
version = 1
parents = ["coldline.space", "coldline.files.my_files", "coldline.files.folder", "coldline.docs.templates"]
capabilities = { collaborative = true, versioned = "edits" }

[type."coldline.docs.document".fields]
title = { kind = "text", required = true, min = 1, max = 255, searchable = true, column = true }

# A comment on a document (spec 5.8, decision 0108): shared, held by its author and keyed by its
# id. The words it is about carry a `comment` mark with that id, in the document's text. A reply
# names the thread's first comment as its `thread`; the first names itself. `quote` is the words
# the thread began on, kept for when they are deleted.
[annotation."coldline.docs.comment"]
app = "coldline.docs"
shared = true
keyed = true
on = ["coldline.docs.document"]
verb = "comment"

[annotation."coldline.docs.comment".fields]
thread = { kind = "text", min = 1, max = 64, required = true }
text   = { kind = "text", min = 1, max = 10000, required = true, searchable = true }
quote  = { kind = "text", max = 1000 }
# The people its text @mentions, who are told (decision 0114).
mentions = { kind = "list", of = { kind = "principal" }, max = 20 }

# Whether a comment thread is resolved (decision 0108): one per thread, keyed by the thread's
# first comment, which anyone who may comment sets or clears.
[annotation."coldline.docs.thread"]
app = "coldline.docs"
shared = true
per = "object"
keyed = true
on = ["coldline.docs.document"]
verb = "comment"

[annotation."coldline.docs.thread".fields]
resolved = { kind = "boolean", required = true }

# A version's name, such as "Sent to the team" (spec 8.4, decision 0108): one per version, keyed
# by the document's version number, which those who may edit it set or clear.
[annotation."coldline.docs.version"]
app = "coldline.docs"
shared = true
per = "object"
keyed = true
on = ["coldline.docs.document"]
verb = "edit"

[annotation."coldline.docs.version".fields]
name = { kind = "text", min = 1, max = 100, required = true }

# Something in Docs the holder starred, to find it under Starred (spec 8.4, decision 0112).
[annotation."coldline.docs.starred"]
app = "coldline.docs"
shared = false
on = ["coldline.files.folder", "coldline.files.file", "coldline.docs.document"]

# A notification (spec 8.6, decision 0033): a private annotation on what it is about, held by
# the person notified, one per notification. The store writes them when something notifies;
# their holder marks them read or clears them. Its actor is an external contact when mail from
# outside notifies (decision 0158).
[annotation."coldline.notification"]
shared = false
keyed = true

[annotation."coldline.notification".fields]
trigger = { kind = "enum", options = ["mention", "share", "app", "message", "reply", "activity", "reminder", "not_sent", "mail", "device_waiting", "emergency_access", "emergency_request"], required = true }
app     = { kind = "text", max = 64, pattern = "[a-z][a-z0-9_]*(\\.[a-z][a-z0-9_]*)*" }
actor   = { kind = "principal", contacts = true }
title   = { kind = "text", max = 200 }
text    = { kind = "text", max = 1000 }
alert   = { kind = "boolean", required = true }
read    = { kind = "boolean", default = false }

# How much a person hears from a container and everything in it (spec 8.6): everything, only
# what mentions them, or nothing. The nearest container that has one decides.
[annotation."coldline.notification_level"]
shared = false

[annotation."coldline.notification_level".fields]
level = { kind = "enum", options = ["everything", "mentions", "nothing"], required = true }

# A person's notification settings, on the org root (spec 8.6): quiet hours in their time zone,
# and the devices that never alert.
[annotation."coldline.notification_settings"]
shared = false
on = ["coldline.org"]

[annotation."coldline.notification_settings".fields]
quiet_from    = { kind = "text", pattern = "([01][0-9]|2[0-3]):[0-5][0-9]" }
quiet_to      = { kind = "text", pattern = "([01][0-9]|2[0-3]):[0-5][0-9]" }
time_zone     = { kind = "text", min = 1, max = 64 }
muted_devices = { kind = "list", max = 64, of = { kind = "text", pattern = "[0-9a-f-]{36}" } }

# A saved search (spec 8.6, decision 0035): a private annotation on the org root, one per
# search, keyed by an id the client chooses. The query is what a search request asks, without
# its paging.
[annotation."coldline.saved_search"]
shared = false
keyed = true
on = ["coldline.org"]

[annotation."coldline.saved_search".fields]
name = { kind = "text", required = true, min = 1, max = 100 }

[annotation."coldline.saved_search".fields.query]
kind = "record"
required = true

[annotation."coldline.saved_search".fields.query.fields]
text            = { kind = "text", max = 500 }
types           = { kind = "list", max = 32, of = { kind = "text", max = 200 } }
within          = { kind = "ref" }
author          = { kind = "principal" }
modified_from   = { kind = "datetime" }
modified_to     = { kind = "datetime" }
has_attachment  = { kind = "boolean" }
states          = { kind = "list", max = 32, of = { kind = "text", max = 64 } }
include_trashed = { kind = "boolean" }
order           = { kind = "enum", options = ["relevance", "newest"] }

# A person's recent searches, newest first, on the org root (spec 8.6, decision 0035). The
# client keeps the list short and without repeats.
[annotation."coldline.recent_searches"]
shared = false
on = ["coldline.org"]

[annotation."coldline.recent_searches".fields.searches]
kind = "list"
max = 20
required = true

[annotation."coldline.recent_searches".fields.searches.of]
kind = "record"

[annotation."coldline.recent_searches".fields.searches.of.fields]
text            = { kind = "text", max = 500 }
types           = { kind = "list", max = 32, of = { kind = "text", max = 200 } }
within          = { kind = "ref" }
author          = { kind = "principal" }
modified_from   = { kind = "datetime" }
modified_to     = { kind = "datetime" }
has_attachment  = { kind = "boolean" }
states          = { kind = "list", max = 32, of = { kind = "text", max = 64 } }
include_trashed = { kind = "boolean" }
order           = { kind = "enum", options = ["relevance", "newest"] }

# An issue list in a space (spec 8.11, decision 0104), which inherits the space's access. Its key
# names its issues: BUG-142. Its components are the parts of the product its issues are in.
[type."coldline.issues.list"]
version = 1
app = "coldline.issues"
parents = ["coldline.space"]
capabilities = { container = ["coldline.issues.issue", "coldline.issues.milestone"], versioned = "edits" }

[type."coldline.issues.list".fields]
name        = { kind = "text", required = true, min = 1, max = 80, searchable = true, column = true }
key         = { kind = "text", required = true, pattern = "[A-Z][A-Z0-9]{1,9}", column = true }
description = { kind = "markdown", max = 4000, searchable = true }
components  = { kind = "list", of = { kind = "text", min = 1, max = 80 }, max = 50 }

# A milestone in an issue list, such as "Release 0.3" (decision 0104).
[type."coldline.issues.milestone"]
version = 1
app = "coldline.issues"
lifecycle = { states = ["open", "closed"], initial = "open" }
capabilities = { versioned = "edits" }

[type."coldline.issues.milestone".fields]
name = { kind = "text", required = true, min = 1, max = 80, searchable = true, column = true }
due  = { kind = "date" }

# An issue (spec 8.11, decision 0104). The store numbers it among its list's issues. Its status
# is its lifecycle state; its assignee holds the assignee role on it, so they can always change
# their own issue's status. Comments are its children, made with `comment`.
[type."coldline.issues.issue"]
version = 1
app = "coldline.issues"
lifecycle = { states = ["triage", "open", "progress", "fixed", "wontfix"], initial = "triage" }
capabilities = { container = ["coldline.issues.comment"], create = { "coldline.issues.comment" = "comment" }, versioned = "edits", navigation = false, numbered = "number" }

[type."coldline.issues.issue".fields]
number      = { kind = "integer", min = 1, system = true, column = true }
title       = { kind = "text", required = true, min = 1, max = 200, searchable = true, column = true }
description = { kind = "rich_text", searchable = true }
severity    = { kind = "enum", options = ["low", "medium", "high", "critical"], column = true }
assignee    = { kind = "principal", column = true, grants = "coldline.issues.assignee" }
component   = { kind = "text", min = 1, max = 80, column = true }
milestone   = { kind = "ref", to = "coldline.issues.milestone" }
attachments = { kind = "list", of = { kind = "file" }, max = 20 }

# A comment on an issue (decision 0104).
[type."coldline.issues.comment"]
version = 1
app = "coldline.issues"
capabilities = { versioned = "edits" }

[type."coldline.issues.comment".fields]
body        = { kind = "rich_text", required = true, searchable = true }
attachments = { kind = "list", of = { kind = "file" }, max = 20 }

# Whoever an issue is assigned to: they work on it, so they may change it, its status included,
# whatever their role in the space (decision 0104).
[role."coldline.issues.assignee"]
verbs = ["view", "comment", "edit"]
types = ["coldline.issues.issue"]
"#;

/// The org root type, `coldline.org`.
#[must_use]
pub fn org() -> TypeName {
    TypeName::from_static("coldline.org")
}

/// The file type, `coldline.files.file` (decision 0031).
#[must_use]
pub fn file() -> TypeName {
    TypeName::from_static("coldline.files.file")
}

/// A member's My files, `coldline.files.my_files` (decision 0109).
#[must_use]
pub fn my_files() -> TypeName {
    TypeName::from_static("coldline.files.my_files")
}

/// The folder type, `coldline.files.folder` (decision 0109).
#[must_use]
pub fn folder() -> TypeName {
    TypeName::from_static("coldline.files.folder")
}

/// The document type, `coldline.docs.document` (decision 0107).
#[must_use]
pub fn document() -> TypeName {
    TypeName::from_static("coldline.docs.document")
}

/// A space's templates, `coldline.docs.templates` (decision 0111).
#[must_use]
pub fn templates() -> TypeName {
    TypeName::from_static("coldline.docs.templates")
}

/// A comment on a document, `coldline.docs.comment` (decision 0108).
#[must_use]
pub fn document_comment() -> TypeName {
    TypeName::from_static("coldline.docs.comment")
}

/// Whether a document's comment thread is resolved, `coldline.docs.thread` (decision 0108).
#[must_use]
pub fn document_thread() -> TypeName {
    TypeName::from_static("coldline.docs.thread")
}

/// A document version's name, `coldline.docs.version` (decision 0108).
#[must_use]
pub fn document_version() -> TypeName {
    TypeName::from_static("coldline.docs.version")
}

/// The notification kind, `coldline.notification` (decision 0033).
#[must_use]
pub fn notification() -> TypeName {
    TypeName::from_static("coldline.notification")
}

/// The notification level kind, `coldline.notification_level` (decision 0033).
#[must_use]
pub fn notification_level() -> TypeName {
    TypeName::from_static("coldline.notification_level")
}

/// The notification settings kind, `coldline.notification_settings` (decision 0033).
#[must_use]
pub fn notification_settings() -> TypeName {
    TypeName::from_static("coldline.notification_settings")
}

/// The saved search kind, `coldline.saved_search` (decision 0035).
#[must_use]
pub fn saved_search() -> TypeName {
    TypeName::from_static("coldline.saved_search")
}

/// The recent searches kind, `coldline.recent_searches` (decision 0035).
#[must_use]
pub fn recent_searches() -> TypeName {
    TypeName::from_static("coldline.recent_searches")
}

/// The space type, `coldline.space`.
#[must_use]
pub fn space() -> TypeName {
    TypeName::from_static("coldline.space")
}

/// The Attachments container type, `coldline.attachments` (decision 0076).
#[must_use]
pub fn attachments_container() -> TypeName {
    TypeName::from_static("coldline.attachments")
}

/// The Direct container type, `coldline.direct` (decision 0052).
#[must_use]
pub fn direct_container() -> TypeName {
    TypeName::from_static("coldline.direct")
}

/// The channel type, `coldline.chat.channel`.
#[must_use]
pub fn chat_channel() -> TypeName {
    TypeName::from_static("coldline.chat.channel")
}

/// The direct conversation type, `coldline.chat.direct`.
#[must_use]
pub fn chat_direct() -> TypeName {
    TypeName::from_static("coldline.chat.direct")
}

/// The message type, `coldline.chat.message`.
#[must_use]
pub fn chat_message() -> TypeName {
    TypeName::from_static("coldline.chat.message")
}

/// A reaction on a message (spec 8.1): shared, one per person and emoji.
#[must_use]
pub fn chat_reaction() -> TypeName {
    TypeName::from_static("coldline.chat.reaction")
}

/// A pinned message (spec 8.2): one per message.
#[must_use]
pub fn chat_pin() -> TypeName {
    TypeName::from_static("coldline.chat.pin")
}

/// The user's draft in a conversation or thread (spec 8.2, decision 0056).
#[must_use]
pub fn chat_draft() -> TypeName {
    TypeName::from_static("coldline.chat.draft")
}

/// The user's reminder on a message (spec 8.2, decision 0056).
#[must_use]
pub fn chat_reminder() -> TypeName {
    TypeName::from_static("coldline.chat.reminder")
}

/// Something in Docs the user starred (decision 0112).
#[must_use]
pub fn docs_starred() -> TypeName {
    TypeName::from_static("coldline.docs.starred")
}

/// A conversation the user starred (decision 0053).
#[must_use]
pub fn chat_starred() -> TypeName {
    TypeName::from_static("coldline.chat.starred")
}

/// How far the user has read a conversation (spec 8.1).
#[must_use]
pub fn chat_read() -> TypeName {
    TypeName::from_static("coldline.chat.read")
}

/// A message the user saved (spec 8.1).
#[must_use]
pub fn chat_saved() -> TypeName {
    TypeName::from_static("coldline.chat.saved")
}

/// Whether the user joined a channel (decision 0053).
#[must_use]
pub fn chat_membership() -> TypeName {
    TypeName::from_static("coldline.chat.membership")
}

/// The Mail container type, `coldline.mail` (decision 0065).
#[must_use]
pub fn mail_container() -> TypeName {
    TypeName::from_static("coldline.mail")
}

/// The mailbox type, `coldline.mail.mailbox` (decision 0065).
#[must_use]
pub fn mail_mailbox() -> TypeName {
    TypeName::from_static("coldline.mail.mailbox")
}

/// The mail item type, `coldline.mail.item` (decision 0065).
#[must_use]
pub fn mail_item() -> TypeName {
    TypeName::from_static("coldline.mail.item")
}

/// A recipient's approval or decline of a mail item (decision 0066).
#[must_use]
pub fn mail_approval() -> TypeName {
    TypeName::from_static("coldline.mail.approval")
}

/// A read receipt, held by a mail item's sender (decision 0066).
#[must_use]
pub fn mail_receipt() -> TypeName {
    TypeName::from_static("coldline.mail.receipt")
}

/// A quarantined mail item let through (decision 0098).
#[must_use]
pub fn mail_released() -> TypeName {
    TypeName::from_static("coldline.mail.released")
}

/// A quarantined mail item deleted from the quarantine (decision 0100).
#[must_use]
pub fn mail_discarded() -> TypeName {
    TypeName::from_static("coldline.mail.discarded")
}

/// The holder's domains whose remote images load without asking (decision 0100).
#[must_use]
pub fn mail_images() -> TypeName {
    TypeName::from_static("coldline.mail.images")
}

/// What happened to mail sent outside (decision 0099).
#[must_use]
pub fn mail_outgoing() -> TypeName {
    TypeName::from_static("coldline.mail.outgoing")
}

/// The claim kind, `coldline.mail.claim` (spec 8.3): its holder handles an item in a role
/// mailbox, which keys it.
#[must_use]
pub fn mail_claim() -> TypeName {
    TypeName::from_static("coldline.mail.claim")
}

/// `coldline.mail.ticket`: a ticket in a support mailbox (decision 0103).
#[must_use]
pub fn mail_ticket() -> TypeName {
    TypeName::from_static("coldline.mail.ticket")
}

/// `coldline.mail.report`: a ticket that reports an issue, kept on the issue (decision 0106).
#[must_use]
pub fn mail_report() -> TypeName {
    TypeName::from_static("coldline.mail.report")
}

/// The verb that sends mail from a mailbox to outside addresses (decision 0099).
pub const SEND_EXTERNAL: &str = "mail.send_external";

/// Mail that reached a person who asked to be acted for (decision 0067).
#[must_use]
pub fn mail_delivery() -> TypeName {
    TypeName::from_static("coldline.mail.delivery")
}

/// The kinds a person holds on the Mail container to be acted for when mail reaches them:
/// rules, out-of-office and forwarding (decision 0067).
#[must_use]
pub fn mail_acting_kinds() -> [TypeName; 3] {
    [
        TypeName::from_static("coldline.mail.rule"),
        TypeName::from_static("coldline.mail.away"),
        TypeName::from_static("coldline.mail.forwarding"),
    ]
}

/// An issue list, `coldline.issues.list` (decision 0104).
#[must_use]
pub fn issue_list() -> TypeName {
    TypeName::from_static("coldline.issues.list")
}

/// A milestone in an issue list, `coldline.issues.milestone` (decision 0104).
#[must_use]
pub fn issue_milestone() -> TypeName {
    TypeName::from_static("coldline.issues.milestone")
}

/// An issue, `coldline.issues.issue` (decision 0104).
#[must_use]
pub fn issue() -> TypeName {
    TypeName::from_static("coldline.issues.issue")
}

/// A comment on an issue, `coldline.issues.comment` (decision 0104).
#[must_use]
pub fn issue_comment() -> TypeName {
    TypeName::from_static("coldline.issues.comment")
}

/// The app that owns the Issues app's types (decision 0104).
pub const ISSUES_APP: &str = "coldline.issues";

/// The app that owns Mail's types and kinds (decision 0065).
pub const MAIL_APP: &str = "coldline.mail";

/// The app that owns the document annotation kinds (decision 0108).
pub const DOCS_APP: &str = "coldline.docs";

/// The app that owns Chat's types and kinds (decision 0052).
pub const CHAT_APP: &str = "coldline.chat";

pub(crate) fn manifest() -> Result<Manifest, DeclError> {
    Manifest::parse(DECLARATIONS)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::names::{FieldName, Namespace};
    use crate::schema::CreateVerb;

    #[test]
    fn declarations_are_valid() {
        let parsed = manifest().unwrap();
        assert_eq!(parsed.annotations.len(), 40);
        let platform = |k: &&crate::AnnotationKind| k.app.is_none();
        assert!(
            parsed
                .annotations
                .iter()
                .filter(platform)
                .all(|k| !k.shared)
        );
        assert_eq!(parsed.roles.len(), 2);
        let decls = parsed.types;
        assert_eq!(decls.len(), 19);
        assert!(decls.iter().all(|d| d.type_ref.name.is_builtin()));
        let doc = decls
            .iter()
            .find(|d| d.type_ref.name == document())
            .unwrap();
        assert!(doc.capabilities.collaborative && !doc.is_container());
        let kept = decls
            .iter()
            .find(|d| d.type_ref.name == templates())
            .unwrap();
        assert_eq!(kept.create_verb(&document()), crate::CreateVerb::Edit);
        assert_eq!(kept.create_verb(&file()), crate::CreateVerb::Edit);
        let file = decls.iter().find(|d| d.type_ref.name == file()).unwrap();
        assert!(!file.is_container());
        let body = serde_json::json!({ "name": "a", "size": 1 });
        assert_eq!(
            file.system_field_in(body.as_object().unwrap())
                .map(FieldName::as_str),
            Some("size")
        );
    }

    #[test]
    fn issues_are_numbered_with_a_status_and_their_assignee_may_change_them() {
        let parsed = manifest().unwrap();
        let app: Namespace = ISSUES_APP.parse().unwrap();
        let find = |name: TypeName| {
            parsed
                .types
                .iter()
                .find(|d| d.type_ref.name == name)
                .unwrap()
        };
        for name in [issue_list(), issue_milestone(), issue(), issue_comment()] {
            assert_eq!(find(name.clone()).app.as_ref(), Some(&app), "{name}");
        }
        let issue_decl = find(issue());
        assert_eq!(
            issue_decl
                .capabilities
                .numbered
                .as_ref()
                .map(FieldName::as_str),
            Some("number")
        );
        assert_eq!(
            issue_decl.create_verb(&issue_comment()),
            CreateVerb::Comment
        );
        assert!(!issue_decl.capabilities.navigation);
        let lifecycle = issue_decl.lifecycle.as_ref().unwrap();
        assert_eq!(lifecycle.initial.as_str(), "triage");
        assert_eq!(lifecycle.states.len(), 5);
        assert!(find(issue_list()).parents.contains(&space()));
        let assignee = parsed
            .roles
            .iter()
            .find(|r| r.name.as_str() == "coldline.issues.assignee")
            .unwrap();
        assert_eq!(
            assignee
                .verbs
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>(),
            ["comment", "edit", "view"]
        );
    }

    #[test]
    fn chat_belongs_to_the_chat_app() {
        let parsed = manifest().unwrap();
        let chat: Namespace = CHAT_APP.parse().unwrap();
        for name in [chat_channel(), chat_direct(), chat_message()] {
            let decl = parsed
                .types
                .iter()
                .find(|d| d.type_ref.name == name)
                .unwrap();
            assert_eq!(decl.app.as_ref(), Some(&chat), "{name}");
        }
        let container = parsed
            .types
            .iter()
            .find(|d| d.type_ref.name == direct_container())
            .unwrap();
        assert!(container.app.is_none());
        assert!(!container.capabilities.author_grant);
        let chat_kinds = parsed
            .annotations
            .iter()
            .filter(|k| k.name.as_str().starts_with("coldline.chat."));
        assert_eq!(chat_kinds.clone().count(), 8);
        assert!(
            chat_kinds
                .into_iter()
                .all(|k| k.app.as_ref() == Some(&chat))
        );
    }

    #[test]
    fn mails_kinds_belong_to_the_mail_app_and_only_approvals_and_quarantine_are_audited() {
        let parsed = manifest().unwrap();
        let mail: Namespace = MAIL_APP.parse().unwrap();
        let kinds: Vec<_> = parsed
            .annotations
            .iter()
            .filter(|k| k.name.as_str().starts_with("coldline.mail."))
            .collect();
        assert_eq!(kinds.len(), 23);
        assert!(kinds.iter().all(|k| k.app.as_ref() == Some(&mail)));
        let audited: Vec<_> = parsed.annotations.iter().filter(|k| k.audit).collect();
        let audited: Vec<_> = audited.iter().map(|k| k.name.clone()).collect();
        assert_eq!(
            audited,
            [mail_approval(), mail_discarded(), mail_released()]
        );
        let receipt = kinds.iter().find(|k| k.name == mail_receipt()).unwrap();
        assert!(!receipt.shared && receipt.keyed);
    }

    #[test]
    fn conversations_are_windowed_and_messages_are_not_navigation() {
        let parsed = manifest().unwrap();
        let find = |n: TypeName| parsed.types.iter().find(|d| d.type_ref.name == n).unwrap();
        assert_eq!(find(chat_channel()).capabilities.window, Some(200));
        assert_eq!(find(chat_direct()).capabilities.window, Some(200));
        assert!(find(chat_channel()).capabilities.navigation);
        assert!(find(direct_container()).capabilities.navigation);
        let message = find(chat_message());
        assert!(!message.capabilities.navigation);
        assert_eq!(message.capabilities.window, None);
        // Each person syncs their own newest mail (decision 0068).
        assert_eq!(find(mail_container()).capabilities.window, Some(1000));
    }

    #[test]
    fn replies_need_comment_and_other_children_create_child() {
        let parsed = manifest().unwrap();
        let find = |n: TypeName| parsed.types.iter().find(|d| d.type_ref.name == n).unwrap();
        let message = find(chat_message());
        assert_eq!(message.create_verb(&chat_message()), CreateVerb::Comment);
        let channel = find(chat_channel());
        assert_eq!(
            channel.create_verb(&chat_message()),
            CreateVerb::CreateChild
        );
        let direct = find(chat_direct());
        let granting: Vec<_> = direct
            .granting_fields()
            .map(|(f, _, g)| (f.as_str(), g))
            .collect();
        assert_eq!(granting.len(), 1);
        assert_eq!(granting[0].0, "participants");
    }

    #[test]
    fn folders_hold_files_and_documents_in_spaces_and_my_files() {
        let parsed = manifest().unwrap();
        let find = |n: TypeName| parsed.types.iter().find(|d| d.type_ref.name == n).unwrap();
        for held in [folder(), file(), document()] {
            let parents = &find(held.clone()).parents;
            assert!(parents.contains(&space()), "{held}");
            assert!(parents.contains(&my_files()), "{held}");
            assert!(parents.contains(&folder()), "{held}");
        }
        let mine = find(my_files());
        assert!(
            mine.fields.values().all(|f| f.system),
            "nobody makes one by a create"
        );
        let file = find(file());
        for field in ["checked_out_by", "checked_out_at"] {
            assert!(
                file.fields
                    .iter()
                    .any(|(n, f)| n.as_str() == field && f.system)
            );
        }
    }

    #[test]
    fn the_root_holds_spaces_and_the_fixed_containers() {
        let parsed = manifest().unwrap();
        let root = parsed
            .types
            .iter()
            .find(|d| d.type_ref.name == org())
            .unwrap();
        let held = root.capabilities.container.as_ref().unwrap();
        assert!(held.contains(&space()) && held.contains(&direct_container()));
        assert!(held.contains(&mail_container()) && held.contains(&attachments_container()));
        assert!(held.contains(&my_files()));
        assert_eq!(held.len(), 5);
    }

    #[test]
    fn mail_addressing_grants_commenter_and_hides_bcc() {
        let parsed = manifest().unwrap();
        let find = |n: TypeName| parsed.types.iter().find(|d| d.type_ref.name == n).unwrap();
        let mail: Namespace = MAIL_APP.parse().unwrap();
        let item = find(mail_item());
        assert_eq!(item.app.as_ref(), Some(&mail));
        let granting: Vec<_> = item
            .granting_fields()
            .map(|(f, _, g)| (f.as_str().to_owned(), g.role.as_str().to_owned(), g.hidden))
            .collect();
        let commenter =
            |f: &str, hidden: bool| (f.to_owned(), "coldline.commenter".to_owned(), hidden);
        assert_eq!(
            granting,
            vec![
                commenter("bcc", true),
                commenter("cc", false),
                commenter("from", false),
                commenter("to", false),
            ]
        );
        let mailbox = find(mail_mailbox());
        assert_eq!(mailbox.app.as_ref(), Some(&mail));
        assert!(!mailbox.is_container());
        let manager: Vec<_> = mailbox
            .granting_fields()
            .map(|(f, _, g)| (f.as_str().to_owned(), g.role.as_str().to_owned()))
            .collect();
        assert_eq!(
            manager,
            vec![("audience".to_owned(), "coldline.manager".to_owned())]
        );
        let container = find(mail_container());
        assert!(container.app.is_none());
        assert!(!container.capabilities.author_grant);
        let held = container.capabilities.container.as_ref().unwrap();
        assert_eq!(held, &[mail_mailbox(), mail_item()].into_iter().collect());
    }
}
