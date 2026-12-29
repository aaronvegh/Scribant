# The app's strings (spec 9.4, decision 0045). The component library's are in packages/ui/locales.
# English is the source; every other language follows these ids.

## How an org's connection is doing, in the switcher

status-connecting = Connecting
status-catching-up = Catching up
status-up-to-date = Up to date
status-offline = Offline, trying again in { $seconds } s
status-key-changed = The server's key has changed: not connecting
status-sign-in-refused = Sign-in refused
# A new device that waits for an Owner or Admin of the org to approve it (spec 5.3, 10.2).
status-waiting-for-approval = Waiting for approval
status-waiting = { $count } waiting to send

## First run, and adding an org (spec 5.2, 5.3)

first-run-title = Join your organisation
add-org-title = Add an organisation
enrol-lead = Use the invitation your admin sent you: the organisation's address, its key fingerprint and your code.
enrol-address = Organisation address
enrol-address-example = scribant.example.org
enrol-own-authority = My organisation runs its own certificate authority
enrol-certificate = Its certificate (PEM)
enrol-cancel = Cancel
enrol-find = Find it
# The org found at the address: "<strong>Northwind Labs</strong> at chat.northwind.example".
enrol-found = <strong>{ $org }</strong> at { $host }
enrol-fingerprint-is = Its key fingerprint is:
enrol-fingerprint-matches = This matches the fingerprint my admin gave me
enrol-code = Enrolment code
enrol-device-name = Name for this device
enrol-device-example = Work MacBook
enrol-back = Back
enrol-join = Join { $org }
enrol-code-refused = The server didn't accept this code. It may be mistyped, already used, replaced by a newer code, or more than 72 hours old. Ask your admin for a new one.

## Joining from a code: scanned, typed, or an invitation's link (decision 0136)

join-device-iphone = iPhone
join-device-ipad = iPad
join-device-mac = Mac
join-key-mismatch = The server at this address doesn't hold the key in the code, so it isn't the organisation you were sent to. Nothing was joined. Check the address with whoever gave you the code.
join-not-a-code = That code isn't one for joining Scribant. Scan the code another of your devices shows in Settings, Devices.
join-camera-unavailable = Scribant can't use the camera. Allow it in Settings, Privacy & Security, Camera, or enter the details by hand.
join-code-refused = The server didn't accept this code. It may be mistyped or already used, or it may have run out: a code from another of your devices lasts ten minutes, and an invitation's 72 hours. Ask for a new one.

## Removing an org from this device (spec 9.4, 5.11)

# $device is "mac", "ipad" or "iphone".
remove-title =
    Remove { $org } from this { $device ->
        [ipad] iPad
        [iphone] iPhone
       *[mac] Mac
    }?
remove-body =
    { $device ->
        [ipad] Its data and key on this iPad are deleted. The iPad stays in your list of devices until you or an admin revoke it.
        [iphone] Its data and key on this iPhone are deleted. The iPhone stays in your list of devices until you or an admin revoke it.
       *[mac] Its data and key on this Mac are deleted. The Mac stays in your list of devices until you or an admin revoke it.
    } To use the organisation here again, ask your admin for a new enrolment code.
remove-cancel = Cancel
remove-confirm = Remove
signed-out-by-admin = This device was signed out of an organisation by its admin. Its data here has been deleted.

## Why the server refused what the person wrote, shown where it is (decision 0148)

refused-conflict = Someone else changed this first.
refused-denied = You no longer have permission ({ $verb }).
refused-invalid = Not valid: { $errors }
refused-not-found = It no longer exists, or you can no longer see it.
refused-blocked = An earlier change it depends on was refused.
refused-by-app = Not done: { $reason }

# What to call an object with no name, or one no longer here.
object-untitled = Untitled
object-gone = something no longer here

## Errors from commands

error-unreachable = The server could not be reached. { $detail }
error-untrusted = The server's certificate is not trusted. If your organisation runs its own certificate authority, add its certificate.
error-key-mismatch = This server does not hold the organisation key you confirmed. Do not continue; tell your admin.
error-refused = The server refused: { $detail }
error-not-allowed = That can't be done: { $detail }
error-no-account = That account is no longer on this device.
error-failed = Something went wrong on this device: { $detail }

## Appearance (decision 0046)

appearance-not-saved = The appearance could not be saved.

## The Mac menu bar (decision 0047), in Apple's title case

# The app's own menu, named as the app is.
menu-app = Scribant
menu-about = About Scribant
menu-check-updates = Check for Updates…
menu-settings = Settings…
menu-services = Services
menu-hide = Hide Scribant
menu-hide-others = Hide Others
menu-show-all = Show All
menu-quit = Quit Scribant
menu-file = File
menu-add-org = Add Organisation…
menu-orgs = Organisations
# ⌘W with an app open: "Close Chat".
menu-close-app = Close { $app }
menu-close-window = Close Window
menu-edit = Edit
menu-undo = Undo
menu-redo = Redo
menu-cut = Cut
menu-copy = Copy
menu-paste = Paste
menu-select-all = Select All
menu-view = View
menu-focus = Focus
menu-split = Split
menu-full-screen = Enter Full Screen
menu-apps = Apps
menu-go-to = Go To…
menu-no-apps = No Apps Installed
menu-previous-app = Previous App
menu-next-app = Next App
menu-window = Window
menu-minimize = Minimize
menu-zoom = Zoom
menu-bring-all-to-front = Bring All to Front

## The focused app's commands in the menu bar (decision 0074)

chat-command-new-message = New Message…
chat-command-new-channel = New Channel…
mail-command-new = New Message
mail-menu-message = Message
mail-command-reply = Reply
mail-command-reply-all = Reply All
mail-command-forward = Forward
mail-command-archive = Archive
mail-command-mark-unread = Mark as Unread
mail-command-star = Star
mail-command-unstar = Unstar
# An open conversation's commands in iOS's bar and its "…" menu (decision 0146).
mail-command-move-to-inbox = Move to Inbox
mail-command-delete = Delete
mail-command-delete-forever = Delete Permanently
mail-command-move-to = Move To
mail-command-labels = Labels
mail-command-label-add = Add { $label }
mail-command-label-remove = Remove { $label }
mail-command-discuss = Discuss in Chat

## The Settings window (decision 0047)

# Its sections, which also title the window.
settings-appearance = Appearance
settings-updates = Updates
settings-title = Settings
settings-devices = Devices
settings-devices-add = Add a device
settings-devices-last-used = Last used { DATETIME($when, dateStyle: "medium", timeStyle: "short") }
settings-devices-never-used = Not used yet
settings-devices-no-org = Join an org first, then its devices show here.
settings-devices-not-loaded = Your devices couldn't be shown. Try again in a moment.
settings-devices-sign-out-title = Sign out { $device }?
settings-devices-sign-out-body = It can never connect to this org again, and what it holds of the org is no longer kept up to date. To use it again, add it as a new device.
settings-devices-keep = Keep It
settings-devices-sign-out = Sign Out
settings-notifications = Notifications
notifications-not-loaded = Your orgs could not be listed.
notifications-not-saved = The notification settings could not be changed.
notifications-no-org = Join an org to choose its notifications.

## OS notifications (decision 0048)

notify-mention = { $actor } mentioned you
notify-mention-someone = You were mentioned
notify-in = in { $object }
notify-share = { $actor } shared something with you
notify-share-someone = Something was shared with you
notify-app = An app notified you
# A message to them, a reply in a thread they are in, and a new message where they hear of
# everything (decision 0053).
notify-message = { $actor } sent you a message
notify-message-someone = You have a new message
notify-reply = { $actor } replied in a thread
notify-reply-someone = New reply in a thread
notify-activity = { $actor } posted
notify-activity-someone = New message
# New mail addressed to them (decision 0066). The body is the mail's subject.
notify-mail = { $actor } sent you mail
notify-mail-someone = You have new mail
notify-other = New notification
# A push to a phone whose alert could not be fetched in time names only the org; with no org,
# or before the phone's extension runs at all (iOS's PUSH_NEW_ACTIVITY), only this
# (decision 0144).
notify-new-activity-in = New activity in { $org }
notify-new-activity = New activity
# A reminder the person set on a message (decision 0056). The body is the message's words.
notify-reminder = Reminder
# A message the person scheduled could not be sent when its time came; it is kept as a draft.
notify-not-sent = Your scheduled message wasn't sent
notify-not-sent-kept = It's still a draft in { $object }
# … in a direct conversation, which has no name to give.
notify-not-sent-kept-direct = It's still a draft
# For those who run the org (spec 4.11, 10.1): a new device of someone's waits for one of them
# to approve it; someone took emergency access, which whoever manages what was opened is told
# too, with its name as the body; and someone's request for it waits for a second approver.
notify-device-waiting = { $actor }'s new device is waiting for approval
notify-device-waiting-someone = A new device is waiting for approval
notify-device-waiting-where = Approve it or turn it down in Admin, under Devices.
notify-emergency-access = { $actor } took emergency access
notify-emergency-access-someone = Someone took emergency access
notify-emergency-request = { $actor } asks for emergency access
notify-emergency-request-someone = Someone asks for emergency access
notify-emergency-request-where = Approve or refuse it in Admin, under Emergency Access.
# A burst that arrived together, as one alert.
notify-several =
    { $count ->
        [one] 1 new notification
       *[other] { $count } new notifications
    }

## Chat (spec 8.1, 8.2; decisions 0058, 0059). Its components' strings are in packages/ui.

chat-app-name = Chat
# On iOS, the item of a conversation's bar that shows who is in it.
chat-app-people = People
chat-app-star = Star
chat-app-unstar = Remove Star
chat-app-details = Details
# A thread's screen in Chat's stack on iOS (decision 0127).
chat-app-thread = Thread
# Someone the directory does not name: a person who has left, before it has loaded.
chat-app-someone = Someone
chat-app-attach-title = Attach Files
chat-app-pasted-name = Pasted Image
# Attaching from iOS's photo library and camera (decision 0142).
attach-photo-name = Photo
attach-camera-unavailable = The camera isn’t available. To take photos, let Scribant use the camera in Settings.
attach-too-many = A message attaches at most { $most } files.
# An attached file in the viewer on iOS, titled so until its name is read (decision 0151).
attachment-viewer-title = Attachment
chat-app-loading = Loading…
chat-app-choose = Choose a conversation, or start one.
chat-app-failed = This conversation couldn’t be shown: { $detail }
chat-app-list-failed = Your conversations couldn’t be shown: { $detail }
# $name is "#platform-dev", or a direct conversation's people.
chat-app-messages-in = Messages in { $name }
chat-app-start = This is the start of { $name }.
chat-app-message-to = Message { $name }
chat-app-reply = Reply…
chat-app-reading = You’re reading { $name }. Join to post here and be told of new messages.
chat-app-join = Join
chat-app-archived = This channel is archived. Nothing more can be posted.
chat-app-read-only = Only named posters post here. You can react, and reply in threads.
chat-app-edit-placeholder = Edit the message
chat-app-edit-save = Save
chat-app-edit-cancel = Cancel

## Mail (spec 8.3, decision 0069)

mail-app-name = Mail
# The first screen of Mail's stack on iOS, and the way back to it (decision 0127).
mail-app-mailboxes = Mailboxes
home-app-name = Home
mail-app-attach-title = Attach Files
mail-app-pasted-name = Pasted Image
mail-app-inbox = Inbox
mail-app-starred = Starred
mail-app-sent = Sent
mail-app-drafts = Drafts
mail-app-archive = Archive
mail-app-trash = Trash
mail-app-quarantine = Quarantine
mail-app-forward = Forward
mail-app-someone = Someone
mail-app-loading = Loading…
mail-app-no-subject = (no subject)
# A list of a mailbox not the user's own: "Sent in support@".
mail-app-list-of = { $list } in { $mailbox }
mail-app-list-failed = This list can't be shown: { $detail }
mail-app-choose = Choose a conversation to read it.
mail-app-selected = { $count } conversations chosen
mail-app-drafts-selected = { $count } drafts chosen
mail-app-choose-draft = Choose a draft to see it, or double-click one to keep writing it.
mail-app-failed = This conversation can't be shown: { $detail }
mail-app-gone = This conversation is no longer here.
mail-app-file = A file
mail-app-new = New Message
mail-app-draft = Draft
mail-app-reply = Reply
mail-app-reply-to = Reply to { $name }
mail-app-re-prefix = Re:
mail-app-re = Re: { $subject }
mail-app-fwd-prefix = Fwd:
mail-app-fwd = Fwd: { $subject }

## A compose window (decision 0075)

compose-keep-title = Do you want to save this message as a draft?
compose-keep-message = If you delete it, what you wrote is lost.
compose-keep-save = Save Draft
compose-keep-delete = Delete
compose-keep-cancel = Cancel
compose-gone = This draft is no longer here. It may have been sent or deleted on another device.
compose-failed = This draft can't be shown: { $detail }
# A message window: a conversation opened in a window of its own.
message-gone = This conversation is no longer here.

## Search (spec 8.6, decision 0078). Its components' strings are in packages/ui.

search-app-name = Search
# Where a mail result is.
search-app-place-mail = Mail
search-app-offline = Search needs a connection to the server. It searches again when you're back online.
search-app-open-gone = That's no longer there, or you can no longer see it.
search-app-open-offline = That needs a connection to the server to open. Try again when you're back online.
# On iOS, the title of the results pushed over the search: the words searched for (decision 0139).
search-app-results-for = “{ $words }”
# … and when the search is only filters, with no words.
search-app-results = Results
# Beside the search in two columns, before anything is searched for.
search-app-nothing = Type what to look for, or choose a search.

## Issues (spec 8.11, decision 0104)

issues-app-name = Issues
issues-app-choose = Choose an issue to see it.
issues-app-menu = Issue
issues-app-command-new = New Issue
issues-app-command-new-list = New Issue List…
issues-app-command-take = Assign to Me
issues-app-command-fixed = Mark Fixed
issues-app-command-discuss = Discuss in Chat
issues-app-command-edit = Edit Issue…
# In the "…" of an issue that is done, on iOS (decision 0139).
issues-app-command-reopen = Reopen
issues-app-command-as-list = Show as List
issues-app-command-as-board = Show as Board
issues-app-command-edit-list = Edit List…
# The title of the panel files are chosen in.
issues-app-attach-title = Attach Files
# A pasted image the clipboard gave no name.
issues-app-pasted-name = Pasted Image

## Docs (spec 8.4, decision 0112)

docs-app-name = Docs
docs-app-choose = Choose a document or file to open it.
docs-app-menu = Document
docs-app-recent = Recent
docs-app-starred = Starred
docs-app-shared = Shared with me
docs-app-mine = My files
docs-app-templates = Templates
# A container named nowhere this device can see.
docs-app-a-folder = A folder
docs-app-untitled = Untitled
docs-app-untitled-folder = Untitled folder
# A document duplicated: "Release plan copy".
docs-app-copy-of = { $name } copy
docs-app-open = Open
docs-app-upload-retry = Try Uploading Again
docs-app-upload-cancel = Stop Uploading
docs-app-open-in = Open in { $app }
docs-app-open-in-app = Open in App
docs-app-rename-item = Rename…
docs-app-move = Move to…
docs-app-star = Star
docs-app-unstar = Remove Star
docs-app-share = Share…
docs-app-copy-link = Copy Link
docs-app-trash = Move to Trash
docs-app-new-folder = New Folder
docs-app-name-label = Name
docs-app-title-label = Title
docs-app-create = Create
# Renaming: "Rename “Release plan”".
docs-app-rename = Rename “{ $name }”
docs-app-rename-button = Rename
docs-app-name-version = Name This Version
docs-app-version-name = Name
docs-app-save = Save
# A version with no name, by when it was made.
docs-app-version-at = The version of { $at }
# The titles of the Open panels.
docs-app-upload-title = Upload to Docs
docs-app-import-title = Import Markdown or Word
docs-app-image-title = Add Images
# A copy saved in its app, when the app's name is not known.
docs-app-its-app = its app
docs-app-saved-elsewhere = You saved { $name }. Upload it as a new version?
docs-app-saved-show = Show
docs-app-drop = Drop to upload to { $folder }.
docs-app-offline = You’re offline. Changes you make are kept and sent when you’re back.
docs-app-text-refused = This file can’t be edited in Docs.
docs-app-not-here = This document isn’t on this device yet. It opens when you’re online.
docs-app-ended = You can no longer see this document.
docs-app-command-new = New Document
docs-app-command-new-folder = New Folder…
docs-app-command-import = Import Markdown or Word…
docs-app-command-upload = Upload Files…
docs-app-command-comment = Add Comment
docs-app-command-suggest = Suggest Changes
# On iOS, a folder's "…" menu: how its items are shown, as in the Files app.
docs-app-view-icons = Icons
docs-app-view-list = List
# On iOS, a folder's "…" menu: where to upload from, in the order of Chat's "+".
docs-app-upload-menu = Upload
docs-app-upload-photos = Photo Library
docs-app-upload-camera = Take Photo
docs-app-upload-file = Choose File
docs-app-command-edit-directly = Edit Directly
# Under an open document's title in iOS's bar: how it is being changed, if not directly.
docs-app-subtitle-suggesting = Suggesting
docs-app-subtitle-read-only = Read Only
docs-app-command-comments = Show Comments
docs-app-command-versions = Show Versions
docs-app-command-show-sidebar = Show Sidebar
docs-app-command-hide-sidebar = Hide Sidebar
docs-app-command-close = Close Document
# On iOS, the open document's details, from the system's bar, and its menu's commands.
docs-app-info = Details
docs-app-duplicate = Duplicate
docs-app-download-pdf = Download as PDF
docs-app-download-docx = Download as Word Document
docs-app-download-markdown = Download as Markdown
# The built-in templates (decision 0111).
docs-starter-meeting-notes = Meeting notes
docs-starter-project-brief = Project brief
docs-starter-spec = Specification
