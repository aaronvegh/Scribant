# The component library's strings (spec 9.4, decision 0045). The app's are in apps/client/locales.
# English is the source; every other language follows these ids.

## The app bar (spec 9.6)

bar-layout = Layout
bar-focus = Focus
bar-split = Split
bar-ask = Ask or jump…
bar-apps = Apps
bar-open-apps = Open apps
bar-open-an-app = Open an app
# The » button, for tabs that do not fit the bar.
bar-more-apps =
    { $count ->
        [one] 1 more app
       *[other] { $count } more apps
    }
bar-more-apps-menu = More apps
bar-assistant = Assistant
bar-no-apps = No apps are installed yet.

## What assistive technology hears after a tab's name, in brackets: "Docs (column 2, focused)"

tab-on-screen = on screen
tab-on-screen-focused = on screen, focused
tab-column = column { $column }
tab-column-focused = column { $column }, focused
tab-open = open
tab-pinned = pinned

## The workspace

# The item of iOS's own navigation bar that opens the Ask box.
system-ask = Ask
# The button that brings an app's list over what is chosen in it, where the list lies over it.
system-show-sidebar = Show Sidebar
workspace-no-apps = No apps are installed yet.
workspace-none-open = No apps are open. Open one from the bar.
column-close = Close { $app }
stack-back = Back
stack-back-to = Back to { $place }
column-navigation = { $app } navigation
# Over a column opened from another app: "from Chat".
column-from = from { $app }

## The org switcher (spec 9.4)

switcher-organisations = Organisations
switcher-who = { $org } · { $status }
switcher-connect-now = Connect now
switcher-add = Add organisation…
switcher-settings = Settings…
switcher-remove =
    Remove { $org } from this { $device ->
        [ipad] iPad
        [iphone] iPhone
       *[mac] Mac
    }…

## Components

sheet-close = Close
banner-dismiss = Dismiss

## Appearance (spec 9.7)

appearance-theme = Theme
# Whether the theme shows its light mode, its dark mode, or the one the system is showing.
appearance-mode = Mode
appearance-mode-auto = Auto
appearance-mode-light = Light
appearance-mode-dark = Dark
appearance-density = Density
appearance-comfortable = Comfortable
appearance-compact = Compact
appearance-accent = Accent
# The swatch of the accent the theme shown already has: "Terracotta, the theme’s own".
appearance-own-accent = { $accent }, the theme’s own

theme-fjord = Fjord
theme-fjord-description = Crisp and cold. Space Grotesk headings, deep navy, sea-glass accent.
theme-paper = Paper
theme-paper-description = Warm and editorial. Newsreader serif throughout, cream paper, terracotta accent.
theme-plasma = Plasma
theme-plasma-description = Focused and electric. Monospace headings, a black bar, signal-lime accent.
theme-mac = Mac
theme-mac-description = At home on the Mac. The system font, soft greys, the familiar blue.
theme-classic = Classic
theme-classic-description = System 7, more or less. Chicago headings, black outlines, a hint of lavender.

accent-terracotta = Terracotta
accent-teal = Teal
accent-blue = Blue
accent-violet = Violet
accent-lime = Lime

## The Settings window (decision 0047)

# The sidebar, for assistive technology.
settings-sections = Settings sections

## The Updates settings (decision 0050)

updates-version = Version
# "0.1.0 (build 57)".
updates-version-build = { $version } (build { $build })
updates-unavailable = This build was made on a developer’s Mac, so it doesn’t update itself.
updates-channel = Release channel
updates-stable = Stable
updates-stable-description = Monthly releases, matching your organisation’s server.
updates-beta = Beta
updates-beta-description = Releases being tried before they become Stable.
updates-nightly = Nightly
updates-nightly-description = Each change as it’s made. Expect rough edges.
updates-automatic = Scribant checks for updates every few hours and installs them when you quit.
updates-last-checked = Last checked { DATETIME($when, dateStyle: "medium", timeStyle: "short") }
updates-checking = Checking for updates…
updates-up-to-date = Scribant is up to date.
updates-downloading = Downloading the update
updates-preparing = Preparing the update
updates-ready = Scribant { $version } is ready.
updates-ready-on-quit = It installs when you quit Scribant, or now if you restart.
updates-installing = Installing the update
updates-failed = Scribant couldn’t check for updates. It will try again later.
updates-check = Check Now
updates-restart = Restart to Update

## The composer (decision 0049)

composer-send = Send
# The "Aa" toggle, and the bar it shows, for assistive technology.
composer-formatting = Formatting
composer-show-formatting = Show formatting
composer-hide-formatting = Hide formatting
composer-bold = Bold
composer-italic = Italic
composer-underline = Underline
composer-strike = Strikethrough
composer-code = Code
composer-link = Link
composer-heading = Heading
composer-bullet-list = Bulleted list
composer-numbered-list = Numbered list
composer-quote = Quote
composer-code-block = Code block
composer-table = Table
composer-link-address = Link address
composer-link-example = https://example.com
composer-link-not-allowed = A link goes to a web address beginning https:// or http://, or to an email address beginning mailto:.
composer-link-remove = Remove link
composer-link-cancel = Cancel
composer-link-apply = Apply
# The list of people and groups offered after "@".
composer-mentions = People and groups
# Near the cap: "39,100 of 40,000".
composer-count = { NUMBER($count) } of { NUMBER($max) }
# Past the cap: "120 characters too long".
composer-too-long = { $over ->
    [one] { NUMBER($over) } character too long
   *[other] { NUMBER($over) } characters too long
}

## A date and time field

date-choose = Choose a date
date-calendar = Calendar
date-previous = Previous month
date-next = Next month

## Attachments (decision 0076)

attachments-label = Attachments
attachment-attach = Attach files
attachment-attach-shortcut = Attach files (⇧⌘A)
# Under touch on iOS, the composer's "+" attaches from these three, as iOS's own menus do.
attachment-photo-library = Photo Library
attachment-take-photo = Take Photo
attachment-choose-file = Choose File
attachment-open = Open
attachment-save = Save As…
attachment-more = More for { $name }
attachment-remove = Remove { $name }
attachment-show = Show { $name }
# Between a file's name and its size, as assistive technology reads them: "plan.pdf, 1.2 MB".
attachment-detail-separator = ,
attachment-restricted = Restricted file
attachment-waiting = Waiting to upload
attachment-uploading = Uploading, { $percent }%
attachment-uploading-name = Uploading { $name }
attachment-stopped = Stopped uploading
attachment-try-again = Try Again

## Times for sending later and reminders

when-label = Date and time
when-cancel = Cancel
when-custom = Custom…
# Shown when the chosen time is past, or more than a year away.
when-within-a-year = Choose a time from now to a year ahead.
when-in-minutes = In { NUMBER($minutes) } minutes
when-in-an-hour = In an hour
when-tomorrow-at = Tomorrow at { $time }
when-next-week = Next week

## The emoji picker

emoji-search = Search emoji
emoji-list = Emoji
emoji-groups = Emoji groups
emoji-loading = Loading emoji…
emoji-none = No emoji found
emoji-group-recent = Recent
emoji-group-smileys = Smileys and emotion
emoji-group-people = People and body
emoji-group-nature = Animals and nature
emoji-group-food = Food and drink
emoji-group-travel = Travel and places
emoji-group-activities = Activities
emoji-group-objects = Objects
emoji-group-symbols = Symbols
emoji-group-flags = Flags

## Chat: times

# A message from yesterday: "Yesterday 17:40".
chat-yesterday-at = Yesterday { $time }
chat-day-today = Today
chat-day-yesterday = Yesterday
# When something will happen. $day is today, tomorrow, yesterday or other; $date is like "Mon 23 Nov".
chat-when = { $day ->
    [today] today at { $time }
    [tomorrow] tomorrow at { $time }
    [yesterday] yesterday at { $time }
   *[other] { $date } at { $time }
}

## Chat: messages

# A message's name for assistive technology: "Jonas Weber, 9:02".
chat-message-label = { $who }, { $time }
chat-edited = (edited)
chat-pinned = Pinned
chat-saved = Saved
chat-reminder-at = Reminder { $when }
chat-replies = { $count ->
    [one] { NUMBER($count) } reply
   *[other] { NUMBER($count) } replies
}
chat-last-reply = last { $time }
# Beside a thread's replies: how many are about the user and unread.
chat-thread-mentions = { $count ->
    [one] { NUMBER($count) } mention
   *[other] { NUMBER($count) } mentions
}
# Under a message Chat refused to post.
chat-not-sent = Not sent: { $reason }
chat-file-stopped = Not sent: “{ $name }” stopped uploading.
chat-discard = Discard
# A reaction's tooltip: "Jonas Weber and Maya Chen reacted with 👍".
chat-reacted = { $who } reacted with { $emoji }
chat-reaction-label = { $emoji } { $count ->
    [one] { NUMBER($count) } person
   *[other] { NUMBER($count) } people
}
chat-mention-here = here
chat-mention-channel = channel
# A system notice. $who made it happen; $subject is the person it is about; $text a new name or topic.
chat-notice = { $notice ->
    [joined] { $who } joined
    [left] { $who } left
    [added] { $who } added { $subject }
    [removed] { $who } removed { $subject }
    [created] { $who } made this channel
    [renamed] { $who } renamed the channel to { $text }
    [topic] { $who } changed the topic: { $text }
    [archived] { $who } archived the channel
    [unarchived] { $who } unarchived the channel
   *[other] { $who } changed the channel
}
chat-new-messages = New
chat-loading-older = Loading earlier messages

## Chat: a message's actions

chat-message-actions = Message actions
chat-react-with = React with { $emoji }
chat-unreact-with = Take back { $emoji }
chat-add-reaction = Add a reaction
chat-reply-in-thread = Reply in thread
chat-more-actions = More actions
chat-long-press = Long press for more actions
chat-edit = Edit
chat-pin = Pin to the conversation
chat-unpin = Unpin
chat-save = Save for later
chat-unsave = Remove from saved
chat-remind-me = Remind me
chat-remind-confirm = Remind me
chat-remove-reminder = Remove the reminder
chat-mark-unread = Mark unread from here
chat-copy-link = Copy link
chat-delete = Delete
chat-delete-title = Delete this message?
chat-delete-body = It moves to the trash, and nobody here sees it any more.
chat-delete-cancel = Keep it
chat-delete-confirm = Delete

## Chat: the composer

chat-send-options = More ways to send
chat-send-tomorrow-at = Send tomorrow at { $time }
chat-send-monday-at = Send Monday at { $time }
chat-send-custom = Send later…
# Under touch, the round button before the words, with attaching and sending later (decision 0132).
chat-composer-more = Attach or send later
chat-send-later = Send later
chat-schedule-confirm = Schedule
chat-sends-at = Sends { $when }
chat-schedule-change = Change
chat-schedule-cancel = Cancel
chat-send-now = Send now
# Under a reply in a thread: "Also send to #platform-dev".
chat-also-send-to = Also send to { $channel }

## Chat: a conversation

chat-archived = Archived
chat-people = { $count ->
    [one] { NUMBER($count) } person
   *[other] { NUMBER($count) } people
}
chat-star = Star
chat-unstar = Unstar
chat-starred = Starred
chat-details = Details
chat-thread = Thread
chat-thread-close = Close the thread
chat-thread-back = Back to the conversation
chat-thread-gone = This message is gone.
chat-just-you = Just you

## Chat: its navigation

chat-nav = Chat
chat-nav-jump = Jump to a channel or person
chat-nav-filter = Show
chat-nav-all = All
chat-nav-unread = Unread { NUMBER($count) }
chat-nav-mentions = Mentions { NUMBER($count) }
chat-nav-conversations = Conversations
chat-nav-starred = Starred
chat-nav-direct = Direct messages
chat-nav-found = Conversations
chat-nav-join = Channels to join
chat-nav-people = People
chat-nav-nothing-found = Nothing matches.
chat-nav-no-conversations = No conversations yet. Make a channel, or message someone.
chat-nav-all-read = All caught up.
# A conversation in the list, for assistive technology: "platform-dev, 2 unread, 1 about you".
chat-nav-row = { $name }{ $unread ->
    [0] {""}
   *[other] , { NUMBER($unread) } unread
}{ $mentions ->
    [0] {""}
   *[other] , { NUMBER($mentions) } about you
}
chat-new-channel = New channel
chat-new-message = New message
chat-new-channel-in = New channel in { $space }

## Chat: sheets

chat-cancel = Cancel
chat-create = Create
chat-no-spaces = There is no space you can make a channel in.
chat-no-spaces-yet = There is no space you can make a channel in yet. Make one first: a space is the area for a team or project, holding its channels.
chat-new-space = New space…
chat-new-space-title = New space
chat-space-name = Name
chat-space-description = Description
chat-space-access = Who can see it
chat-space-open = Open: everyone in the org can see it, join its channels and post
chat-space-restricted = Restricted: only people added to it
chat-create-space = Create space
chat-back = Back
chat-home-about = Everyone in the org is in this channel, so it can’t be left or archived.
chat-channel-space = Space
chat-channel-name = Name
chat-channel-kind = Who can join
chat-channel-kind-fixed = This can’t be changed once the channel is made.
chat-kind-open = Open: anyone in the space
chat-kind-private = Private: only people added
chat-kind-announcement = Announcements: everyone reads and replies, chosen people post
chat-channel-topic = Topic
chat-channel-description = Description
chat-mention-all-allowed = Anyone can use @channel and @here
chat-save-changes = Save changes
chat-details-close = Close details
chat-you = { $name } (you)
chat-remove-person = Remove { $name }
chat-add-person = Add someone
chat-leave = Leave
chat-leave-private-title = Leave this private channel?
chat-leave-private-body = You’ll lose access to it. Someone who manages it can add you back.
chat-leave-private-cancel = Stay
chat-archive = Archive
chat-unarchive = Unarchive
chat-find-people = Find people
chat-people-list = People
chat-nobody-found = Nobody matches.
chat-people-chosen = { $count ->
    [one] { NUMBER($count) } person chosen
   *[other] { NUMBER($count) } people chosen
}
chat-too-many-people = A conversation holds at most { NUMBER($most) } people besides you.
chat-open-conversation = Open conversation
# Over the composer: "Jonas Weber is typing…", "Jonas Weber and Maya Chen are typing…".
chat-typing = { $count ->
    [one] { $who } is typing…
   *[other] { $who } are typing…
}
# In an announcement channel's details: who was named to post.
chat-posters = { $count ->
    [0] Posters
    [one] { NUMBER($count) } poster
   *[other] { NUMBER($count) } posters
}
chat-posters-about = Everyone here reads, reacts and replies. Posters can also post.
chat-add-poster = Name a poster
chat-remove-poster = Stop { $name } posting

## Mail (spec 8.3, decision 0069)

mail-nav-title = Mail
mail-write = New
mail-settings = Mail settings
mail-nav = Mail
mail-nav-mailboxes = Mailboxes
mail-nav-mine = Your mail
mail-nav-folders = Folders
mail-nav-labels = Labels
mail-nav-shared = Shared inboxes
mail-nav-delegated = Delegated to you
mail-nav-opening = Setting up your mailbox…
mail-nav-row = { $name }, { $count } unread
mail-inbox = Inbox
mail-starred = Starred
mail-attached = Has attachments
mail-sent = Sent
mail-drafts = Drafts
mail-archive = Archive
mail-trash = Trash
mail-someone = Someone

## Mail: the list

mail-search = Search this list
mail-filter = Show
mail-filter-all = All
mail-filter-unread = Unread { $count }
mail-filter-reply = Needs reply { $count }
mail-filter-waiting = Waiting on others { $count }
mail-list-choose = List
mail-list-label = Conversations in { $list }
mail-loading = Loading…
mail-load-older = Show older mail
mail-loading-older = Loading older mail…
mail-nothing-found = Nothing here matches.
mail-list-empty = Nothing here.
mail-list-all-done = Nothing here: you're all caught up.
mail-no-subject = (no subject)
# Beside the pointer while dragging several conversations onto a list.
mail-dragging = { $count ->
    [one] 1 conversation
   *[other] { $count } conversations
}
mail-unread = Unread
mail-to = To { $who }
mail-cc = Cc { $who }
mail-bcc = Bcc { $who }
mail-no-recipients = No recipients yet
mail-important = Important
mail-low-importance = Low importance
mail-awaiting-decision = Awaiting your decision
mail-respond-by = Respond by { $date }
mail-waiting-by = Reply asked for by { $date }
mail-claimed-by = Claimed by { $who }
mail-claim-done = Done by { $who }
mail-not-sent = Not sent
mail-not-sent-because = Not sent: { $reason }
mail-file-stopped = Not sent: “{ $name }” stopped uploading.
mail-draft = Draft
mail-scheduled = Scheduled
mail-sends-at = Sends { $when }
# A draft chosen in Drafts, shown in the reading pane.
mail-draft-edit = Edit
mail-draft-is = Draft, saved { $when }
mail-draft-scheduled = Scheduled to send { $when }
mail-draft-hint = Edit it to keep writing, or double-click it in the list.
mail-draft-label = Draft: { $subject }
mail-no-drafts = No drafts.

## Mail: reading

mail-actions = Conversation
mail-back = Back to the list
mail-reply = Reply
mail-reply-all = Reply all
mail-forward = Forward
mail-archive-action = Archive
mail-move-to-inbox = Move to Inbox
mail-more = More
mail-star = Star
mail-unstar = Unstar
mail-mark-unread = Mark unread
mail-mark-read = Mark read
# A swipe's button on a mail list's row, under touch: short, as Apple's Mail has them.
mail-swipe-read = Read
mail-swipe-unread = Unread
mail-delete = Delete
mail-delete-forever-action = Delete permanently
mail-move-to = Move to
mail-labels = Labels
mail-label-add = Add { $label }
mail-label-remove = Remove { $label }
mail-discuss = Discuss in Chat
mail-earlier = { $count ->
    [one] 1 earlier message
   *[other] { $count } earlier messages
}
mail-item-label = From { $who }, { $time }
mail-sent-by = sent by { $who }
mail-you = you
mail-approval-asked = { $who } asks you to approve or decline this.
mail-approval-final = Your answer is final.
mail-approve = Approve
mail-decline = Decline
mail-approved-by = Approved by { $who }
mail-declined-by = Declined by { $who }
mail-read-by = Opened by { $who }
mail-auto-away = Automatic reply
mail-auto-forwarded = Forwarded automatically
mail-forwarded = Forwarded
mail-discard = Discard
mail-unclaimed = Nobody has claimed this yet.
mail-claim = Claim
mail-claim-mine = You claimed this.
mail-claim-mine-done = You marked this done.
mail-mark-done = Mark done
mail-not-done = Not done
mail-release = Let go

## Mail: writing

mail-from = From
mail-field-to = To
mail-field-cc = Cc
mail-field-bcc = Bcc
mail-field-subject = Subject
mail-row-label = { $field }:
mail-add-copies = Cc and Bcc
mail-body-placeholder = Write your message
mail-recipients-placeholder = Type a name
mail-recipients-add = Add to { $field }
mail-recipients-chosen = { $field } recipients
mail-recipient-remove = Remove { $name }
mail-recipients-full = At most { $most } recipients.
mail-kind-person = Person
mail-kind-group = Group
mail-kind-mailbox = Mailbox
mail-kind-outside = Outside your team, by email
mail-options = Options
mail-importance = Importance
mail-importance-high = High
mail-importance-normal = Normal
mail-importance-low = Low
mail-respond-by-label = Respond by
mail-respond-by-clear = Clear
mail-ask-approval = Ask recipients to approve or decline
mail-send = Send
mail-send-now = Send now
mail-send-options = More ways to send
mail-send-later = Send later
mail-use-template = Use a template

## Mail: settings

mail-settings-title = Mail settings
mail-settings-signatures = Signatures
mail-settings-templates = Templates
mail-settings-rules = Rules
mail-settings-away = Out of office
mail-settings-forwarding = Forwarding
mail-settings-tags = Folders and labels
mail-settings-delegates = Delegates
mail-save = Save
mail-cancel = Cancel
mail-edit = Edit
mail-add = Add
mail-delete-named = Delete { $name }
mail-rename-named = Rename { $name }
mail-signature-note = Added to the end of new mail you write from this mailbox.
mail-signature-for = Mailbox
mail-signature-placeholder = Your signature
mail-signature-remove = Remove signature
mail-templates-note = Start mail from a saved subject and message.
mail-templates-none = No templates yet.
mail-template-new = New template
mail-template-name = Name
mail-rules-note = Rules act on mail as it arrives, in the order they were made.
mail-rules-none = No rules yet.
mail-rule-new = New rule
mail-rule-delete = Delete rule
mail-rule-when = When mail arrives
mail-rule-then = Then
mail-rule-from-label = From any of
mail-rule-subject-label = Subject contains
mail-rule-mailbox-label = To mailbox
mail-rule-any-mailbox = Any mailbox
mail-rule-file = File it in
mail-rule-leave = Leave it in the Inbox
mail-rule-label-label = Label it
mail-rule-no-label = No label
mail-rule-star = Star it
mail-rule-read = Mark it read
mail-rule-from = from { $who }
mail-rule-subject = with “{ $text }” in the subject
mail-rule-mailbox = to { $mailbox }
mail-rule-archive = archive it
mail-rule-move = move it to { $folder }
mail-rule-label = label it { $label }
mail-rule-does-star = star it
mail-rule-does-read = mark it read
mail-rule-summary = When mail arrives { $when }: { $then }.
mail-away-note = While you're away, Scribant replies once to each person who writes to you.
mail-away-on = Reply while I'm away
mail-away-starts = From
mail-away-ends = Until
mail-away-ends-after = Choose a time after it starts.
mail-away-subject-default = Out of office
mail-away-placeholder = Your reply
mail-away-held = The reply now set:
mail-away-incomplete = Choose when you're away and give a subject, then save.
mail-forwarding-note = Copies of mail that arrives for you go to these people too.
mail-forwarding-to = Forward to
mail-folders-none = No folders yet.
mail-labels-none = No labels yet.
mail-folder-new = New folder
mail-label-new = New label
mail-delegates-note = Delegates read and send your mail. They are not notified of it.
mail-delegates = Delegates

## Search (decision 0078)

search-title = Search
search-side = Search and filters
search-words = Search for
search-words-placeholder = Search everything
search-filters = Filters
search-filters-clear = Clear
search-kind = Kind
search-kind-everything = Everything
search-kind-messages = Messages
search-kind-mail = Mail
search-kind-channels = Channels
search-kind-documents = Documents
search-kind-files = Files
search-kind-issues = Issues
search-kind-spaces = Spaces
search-state = State
search-state-any = Any
search-state-active = Active
search-state-archived = Archived
search-within = In
search-within-anywhere = Anywhere
search-author = From
search-author-anyone = Anyone
search-changed = Changed
search-changed-any = Any time
search-changed-day = Today
search-changed-week = In the past week
search-changed-month = In the past month
search-changed-year = In the past year
search-changed-custom = Between dates
search-changed-from = After
search-changed-to = Before
search-has-attachments = Has attachments
search-include-trash = Include the trash
search-saved = Saved searches
search-saved-none = Searches you save appear here.
# On a saved search's delete button: "Delete Kickoff notes".
search-saved-delete = Delete { $name }
search-recent = Recent
# A recent search in a few words: "harbour · in #design", "from Maya Chen".
search-recent-in = in { $place }
search-recent-from = from { $person }
search-recent-filters = Filtered search
search-place-unknown = a place you can't see
search-save = Save search…
search-save-title = Save search
search-save-name = Name
search-save-name-long = Use 100 characters or fewer.
search-save-confirm = Save
search-cancel = Cancel
search-results = Results
search-order = Order
search-order-relevance = Best match
search-order-newest = Newest
search-ask = Type words to search for, or choose filters.
search-searching = Searching
search-nothing = Nothing found.
# How many results are shown; $more is "yes" when there are more to show.
search-count =
    { $more ->
        [yes] { $count } results so far
       *[no] { $count ->
            [one] 1 result
           *[other] { $count } results
        }
    }
search-more = Show more results
search-loading-more = Loading more…
search-untitled = Untitled
search-in-trash = In the trash
search-archived = Archived

## The quick switcher (decision 0078)

switcher = Go to
switcher-field = Go to or search
switcher-placeholder = Go to a conversation, person or search
switcher-matches = Matches
switcher-recent = Recent searches
# The last row: Search everything for "harbour".
switcher-search-all = Search everything for “{ $text }”
switcher-open-search = Open Search
switcher-finding = Finding more

## Notification settings (decision 0078)

notifications-org = Org
notifications-level = Notify me about
notifications-level-note = Wherever you haven't chosen otherwise. A channel can have its own, in its details.
notifications-level-everything = Everything
notifications-level-everything-description = Every new message in the channels you've joined, and all of the below.
notifications-level-mentions = Mentions and direct messages
notifications-level-mentions-description = Messages and mail to you, mentions of you or your groups, @channel and @here, and replies in threads you're in.
notifications-level-nothing = Nothing
notifications-level-nothing-description = Only reminders you set, and when something is shared with you.
notifications-quiet = Quiet hours
notifications-quiet-note = During quiet hours, notifications are still kept and listed, but don't alert.
notifications-quiet-from = From
notifications-quiet-to = To
notifications-time-zone = Time zone
notifications-mute =
    { $device ->
        [ipad] Mute notifications on this iPad
        [iphone] Mute notifications on this iPhone
       *[mac] Mute notifications on this Mac
    }
notifications-mute-note = Notifications still arrive and are listed. Your other devices keep alerting.

## Chat: a conversation's notifications (decision 0078)

chat-notifications = Notifications
chat-notifications-level = Notify me about
# Following the level above: "As set above: Mentions and direct messages".
chat-notifications-follow = As set above: { $level }
chat-notifications-everything = Everything
chat-notifications-mentions = Mentions and direct messages
chat-notifications-nothing = Nothing

## Mail: acting on the list's rows, and the Trash (decision 0080)

mail-row-actions = { $count ->
    [one] Actions for this conversation
   *[other] Actions for { $count } conversations
}
mail-delete-forever-title = { $count ->
    [one] Delete this conversation permanently?
   *[other] Delete { $count } conversations permanently?
}
mail-delete-forever-body = { $count ->
    [one] You won't see it again. Anyone else who has it keeps their copy.
   *[other] You won't see them again. Anyone else who has them keeps their copy.
}
mail-delete-forever = Delete
mail-delete-cancel = Cancel
mail-empty-trash = Empty Trash
mail-empty-trash-title = Empty the Trash?
# Drafts chosen in the list: their right-click menu, and what Delete asks. A draft is in no Trash.
mail-draft-actions = { $count ->
    [one] Actions for this draft
   *[other] Actions for { $count } drafts
}
mail-draft-delete-title = { $count ->
    [one] Delete this draft?
   *[other] Delete { $count } drafts?
}
mail-draft-delete-body = { $count ->
    [one] It is deleted on all your devices and can't be brought back. If it was scheduled, it won't be sent.
   *[other] They are deleted on all your devices and can't be brought back. Any that were scheduled won't be sent.
}

## Home (spec 8.6, decision 0078)

home-morning = Good morning.
home-afternoon = Good afternoon.
home-evening = Good evening.
home-morning-name = Good morning, { $name }.
home-afternoon-name = Good afternoon, { $name }.
home-evening-name = Good evening, { $name }.
home-loading = Loading what needs you…
home-caught-up = Nothing needs you right now.
home-summary =
    { $count ->
        [0] Nothing needs you right now.
        [one] One thing needs you. Here’s where to start.
       *[other] { $count } things need you. Here’s where to start.
    }
home-every-org = Every org
home-needs-you = Needs you
home-unread = Unread
home-waiting-on-me = Waiting on me
home-tickets = Your tickets
home-issues = Your issues
home-documents = Recent documents
home-waiting-on-others = Waiting on others
home-starred = Starred
# A card's button: "Open Mail".
home-open = Open { $app }
# What assistive technology hears for a card's button, starting with what it shows: "Open Mail: Q4 hosting budget".
home-open-item = Open { $app }: { $item }
home-mentions =
    { $count ->
        [one] You were mentioned
       *[other] { $count } mentions of you
    }
home-new-messages =
    { $count ->
        [one] One new message
       *[other] { $count } new messages
    }
home-approve = { $from } asks you to approve this
home-approve-by = { $from } asks you to approve this by { $date }
home-reply = { $from } waits on your reply
home-reply-by = { $from } asks for your reply by { $date }
home-others = Waiting on a reply
home-others-by = Reply asked for by { $date }
home-from = From { $from }
home-ticket = { $ticket } · { $status } · { $priority } · From { $from }
home-issue = { $issue } · { $status } · { $list }
home-issue-severity = { $issue } · { $status } · { $severity } · { $list }
# An item's line when Home shows every org: "Acme · From Maya Chen".
home-in-org = { $org } · { $detail }

## Support tickets in Mail (Phase 2 step 8; a draft for the mockup)

# A ticket's number, as it is written: "SUPPORT-318".
ticket-number = { $prefix }-{ $number }
ticket-fields = Ticket
ticket-status = Status
ticket-status-new = New
ticket-status-open = Open
ticket-status-waiting = Waiting on customer
ticket-status-solved = Solved
ticket-priority = Priority
ticket-priority-low = Low
ticket-priority-normal = Normal
ticket-priority-high = High
ticket-priority-urgent = Urgent
ticket-assignee = Assignee
ticket-unassigned = Nobody yet
ticket-take = Take it
ticket-issues = Reports
ticket-link-issue = Link an issue
ticket-issue-waiting = { $count ->
    [one] 1 customer waiting
   *[other] { $count } customers waiting
}
# Beside an issue the ticket reports, once the issue is fixed or closed (decision 0106).
ticket-issue-done = Let the customer know
# A list row's mark for a reported issue that is fixed: "BUG-142 fixed".
ticket-issue-fixed = { $key } fixed
ticket-unlink-issue = Unlink { $key }
ticket-find-issue = Find an issue
ticket-find-issue-placeholder = Key or words in its title
ticket-issue-choices = Issues
ticket-no-issues = No issues you can see match
ticket-views = Tickets to show
ticket-view-all = All tickets
ticket-view-mine = Assigned to me
ticket-view-new = New
ticket-view-open = Open
ticket-view-waiting = Waiting on customer
ticket-view-solved = Solved
# A view and how many tickets it holds: "Assigned to me · 2".
ticket-view-count = { $view } · { $count }
ticket-note-label = Internal note · never sent
ticket-note-who = Only the people in { $mailbox } see this
ticket-note-item = Internal note from { $who }, { $time }
ticket-note-mailbox = this mailbox
ticket-reply-kind = Reply or note
ticket-reply = Reply to customer
ticket-note-write = Internal note
ticket-reply-to = To { $who } · goes outside your team, from { $mailbox }
ticket-note-to = Seen only by the people in { $mailbox }; never sent
ticket-reply-placeholder = Write a reply…
ticket-note-placeholder = Write a note for the team…
mail-outside = Outside

## External mail through the gateway (Phase 2 step 6; a draft for the mockup)

gateway-from-outside = From outside your team.
gateway-verified = { $address } came in through the mail gateway. The sender checks out ({ $checks }). Replies leave Scribant as email.
gateway-unverified = { $address } came in through the mail gateway, but its sender could not be checked. Take care with links and attachments.
gateway-images-held = Remote images are held back.
gateway-images-why = Loading them tells the sender when you read this.
gateway-images-load = Load images
gateway-images-always = Always for { $domain }
gateway-mixed = Some of these people are outside your team.
gateway-mixed-who = { $who } will get this as email, outside Scribant. Check that nothing below is only for the team.
gateway-recipient-outside = { $name }, outside your team
mail-quarantine = Quarantine
gateway-quarantined = Held in quarantine.
gateway-quarantine-why = Scribant held this mail back because { $reason }. Its links and attachments are turned off until it is released.
gateway-reason-dmarc = it claims to be from { $domain } but failed that domain's checks
gateway-reason-failed = its sender could not be checked
gateway-reason-spam = it scored as likely spam
gateway-mark-dmarc = Failed DMARC
gateway-mark-failed = Not checked
gateway-mark-spam = Likely spam
gateway-release = Release to Inbox
gateway-delete = Delete
gateway-checks = Checks
gateway-check-pass = { $check }: passed
gateway-check-fail = { $check }: failed
gateway-check-none = { $check }: none
gateway-spam-score = Spam score { $score } of { $most }
gateway-attachment-blocked = { $file } · blocked
gateway-undelivered = Not delivered to { $address }.
gateway-undelivered-reply = Their server said: { $reply }
gateway-undelivered-stopped = Mail to this address bounced again and again, so Scribant did not send it.
gateway-sending = Still sending to { $address }.
gateway-sending-until = Still sending to { $address }; trying again at { $time }.
gateway-html-label = The message as its sender wrote it
mail-mark-undelivered = Not delivered

## Issues (spec 8.11, decision 0104)

issues-title = Issues
issues-file = File an issue
issues-nav = Issues
# The list chooser, when there is more than one list.
issues-nav-list = Issue list
# Names the list of views, milestones and components for assistive technology.
issues-nav-places = { $list }: views, milestones and components
issues-nav-views = Views
issues-nav-milestones = Milestones
issues-nav-components = Components
# A view's or a milestone's count of issues, for assistive technology.
issues-nav-count = { $count ->
    [one] 1 issue
   *[other] { $count } issues
}
issues-list-actions = List actions
issues-edit-list = Edit List…
issues-new-list = New Issue List…
issues-view-triage = Needs triage
issues-view-open = All open
issues-view-mine = Assigned to me
issues-view-unassigned = Unassigned
issues-view-closed = Closed
issues-layout = Show as
issues-layout-list = List
issues-layout-board = Board
issues-filter = Filter issues
issues-filter-any = Any
issues-filter-severity-any = Severity: any
issues-filter-severity = Severity: { $severity }
issues-filter-component-any = Component: any
issues-filter-component = Component: { $component }
issues-filter-milestone-any = Milestone: any
issues-filter-milestone = Milestone: { $milestone }
issues-column-key = Number
issues-column-title = Title
issues-column-status = Status
issues-column-severity = Severity
issues-column-assignee = Assignee
issues-status-triage = Triage
issues-status-open = Open
issues-status-progress = In progress
issues-status-fixed = Fixed
issues-status-wontfix = Won't fix
issues-severity-none = Not set
issues-severity-low = Low
issues-severity-medium = Medium
issues-severity-high = High
issues-severity-critical = Critical
issues-unassigned = Nobody yet
issues-you = { $name } (you)
issues-no-milestone = None
issues-no-component = None
# A milestone that was named but is no longer known.
issues-milestone-gone = A milestone
issues-field-title = Title
issues-field-assignee = Assignee
issues-field-severity = Severity
issues-field-status = Status
issues-field-component = Component
issues-field-milestone = Milestone
issues-milestone-progress = { $done } of { $total } done
issues-milestone-due = Due { $date }
issues-milestone-no-due = No due date
issues-milestone-closed = Closed
issues-triage-title = Needs triage.
issues-triage-body = Give it a severity and an assignee, and it joins the open issues.
issues-back = Back to the list
# An issue or change this device has not yet sent to the server.
issues-pending = Not sent yet
issues-refused-title = This issue wasn't filed.
issues-refused-discard = Discard
issues-description = Description
issues-no-description = No description.
issues-comments = { $count ->
    [one] 1 comment
   *[other] { $count } comments
}
# On a board's card, beside a speech bubble.
issues-comments-count = { $count }
issues-comment-edited = (edited)
issues-comment-actions = Comment actions
issues-comment-edit = Edit
issues-comment-delete = Delete
issues-history = History
issues-history-loading = Loading its history…
issues-history-offline = Its history shows when you're online.
# The support tickets that report an issue (decision 0106).
issues-reports = Reported by customers
issues-reports-waiting = { $count ->
    [one] 1 customer is waiting on this
   *[other] { $count } customers are waiting on this
}
issues-reports-count = { $count ->
    [one] 1 customer reported this
   *[other] { $count } customers reported this
}
# A customer whose mail the user cannot read.
issues-report-customer = A customer
# Opens the ticket's conversation in Mail, named by the customer shown on it: "Dana Whitfield:
# open SUPPORT-318 in Mail".
issues-report-open = { $customer }: open { $ticket } in Mail
issues-event-filed = { $who } filed it
issues-event-status = { $who } moved it to { $status }
issues-event-assigned = { $who } assigned it to { $to }
issues-event-took = { $who } took it
issues-event-unassigned = { $who } unassigned it
issues-event-severity = { $who } set its severity to { $severity }
issues-event-component = { $who } put it in { $component }
issues-event-no-component = { $who } took it out of its component
issues-event-milestone = { $who } put it in { $milestone }
issues-event-no-milestone = { $who } took it out of its milestone
issues-event-title = { $who } retitled it “{ $title }”
issues-event-description = { $who } changed its description
issues-comment-placeholder = Comment, or @mention someone…
issues-take = Assign to me
issues-discuss = Discuss in Chat
issues-edit = Edit
issues-mark-fixed = Mark fixed
issues-reopen = Reopen
issues-board-empty = Nothing here.
issues-empty = No issues here.
issues-empty-triage = Nothing needs triage.
issues-empty-mine = Nothing is assigned to you.
issues-empty-search = No issues match.
issues-start-title = Track bugs and work to be done
issues-start-body = Make an issue list for a product or a project. Its issues are numbered from its key, and the people in its space file, triage and work them.
issues-start-wait = No issue lists yet. Someone who can make one in a space will set one up.
issues-start-make = Make an Issue List
issues-cancel = Cancel
issues-save = Save
issues-create = Create
issues-file-title = File an issue in { $list }
issues-file-submit = File
issues-edit-title = Edit Issue
issues-description-placeholder = What happened, and what you expected…
issues-new-list-title = New Issue List
issues-edit-list-title = Edit { $list }
issues-no-spaces = There's no space you can make an issue list in. Ask a Manager of a space to make one, or to let you.
issues-list-space = Space
issues-list-space-about = Everyone in the space can see its issues and file them.
issues-list-name = Name
issues-list-key = Key
issues-list-key-about = Its issues are numbered from it: { $example }.
issues-list-key-invalid = A capital letter, then one to nine capital letters or digits.
issues-list-description = Description
issues-list-components-about = The parts of the product its issues are in.
issues-component-name = Component { $n }
issues-component-remove = Remove { $name }
issues-component-add = Add Component
issues-milestone-name = Name
issues-milestone-due-label = Due
issues-milestone-closed-label = Closed
issues-milestone-remove = Remove this milestone
issues-milestone-add = Add Milestone

## Documents in Docs (Phase 2 step 14; a draft for the mockup)

# The folders a document is in, over its title.
doc-path = Where it is
text-file-markdown = Markdown
# The button at the start of an open text file's header: back to its folder.
text-file-close = Close File
text-file-plain = Plain Text
text-file-saving = Saving…
text-file-saved = Saved
text-file-waiting = Saved on this Mac; it uploads when you’re online
text-file-newer = Someone saved a newer version.
text-file-newer-more = Your latest changes aren’t saved. Reload to see theirs, then make your changes again.
text-file-reload = Reload
text-file-failed = Couldn’t save.
text-file-unkept = Saving changes some of this Markdown.
text-file-unkept-more = It has things a Scribant document can’t hold, such as raw HTML or footnotes. If you edit it here, they’re saved as plain text or left out.
text-file-edit-anyway = Edit Anyway
# Who else has the document open, for assistive technology.
doc-presence = { $count ->
    [one] 1 other person here
   *[other] { $count } other people here
}
doc-mode = How you change it
doc-mode-editing = Editing
doc-mode-suggesting = Suggesting
doc-comments = Comments
doc-comments-count = { $count ->
    [0] Comments
    [one] Comments, 1 open
   *[other] Comments, { $count } open
}
doc-versions = Versions
doc-share = Share
# Shows or hides Docs' navigator beside the document.
# The button at the start of an open document's header: back to its folder.
doc-close = Close Document
doc-sidebar = Sidebar
# The document's file menu, after its title.
doc-file-menu = Document
doc-rename = Rename…
doc-move = Move to…
doc-duplicate = Duplicate
doc-star = Star
doc-unstar = Remove star
doc-download = Download as
doc-download-pdf = PDF
doc-download-docx = Word document
doc-download-markdown = Markdown
# Shows the document in its folder, in the file browser: "Show in Releases".
doc-show-in = Show in { $folder }
doc-trash = Move to Trash
# The paragraph style menu, and its styles.
doc-style = Paragraph style
doc-style-body = Body
# Under touch, the button that opens the styles, with the paragraph's own.
doc-style-now = Paragraph style: { $style }
doc-style-title = Title
doc-style-heading = Heading
doc-style-subheading = Subheading
doc-image = Image
doc-comment-add = Add a comment
# Undoing in a document, by the bar's buttons or a shake (decision 0149).
doc-undo = Undo
doc-redo = Redo
doc-undo-cancel = Cancel
doc-comment-new = Comment
doc-comment-post = Comment
doc-comment-cancel = Cancel
doc-comment-reopen = Reopen
# Deleting one comment in a thread, named for who wrote it.
doc-comment-delete = Delete { $name }’s comment
doc-comments-none = No comments or suggestions.
doc-comments-show-resolved = { $count ->
    [one] Show 1 resolved comment
   *[other] Show { $count } resolved comments
}
doc-comments-hide-resolved = Hide resolved comments
doc-versions-unknown = Versions show when you’re online.
# A new document, before its first version is kept, half a minute after its first change.
doc-versions-none = The first version is kept shortly after the first change.
# Said in place of Editing and Suggesting, for someone who can't edit.
doc-access-comment = You can suggest and comment
doc-access-view = You can read this
# The formatting bar while suggesting, when only words can change.
doc-suggesting-note = Suggesting: what you type and delete is marked for someone to accept.
doc-panel-close = Close
# A comment, named by the words it is on.
doc-comment-on = Comment on “{ $quote }”
doc-comment-reply = Reply
doc-comment-resolve = Resolve
doc-suggestion-by = Suggestion by { $name }
doc-suggestion-add = Add “{ $text }”
doc-suggestion-delete = Delete “{ $text }”
doc-suggestion-replace = Replace “{ $deleted }” with “{ $inserted }”
doc-suggestion-accept = Accept
doc-suggestion-reject = Reject
doc-version-name = Name this version…
doc-version-current = Current version
# When a version was kept: "Mon, Nov 16, 4:10 PM".
doc-version-when = { $date }, { $time }
doc-compare-title = Comparing “{ $version }” with now.
doc-compare-key = Words added since are underlined in green; words taken out are struck through in red.
doc-compare-stop = Stop comparing
doc-restore = Restore this version

## The Docs file browser (Phase 2 step 14; a draft for the mockup)

files-title = Docs
files-nav = Docs
files-new = New
files-lists = Lists
files-recent = Recent
files-starred = Starred
files-shared = Shared with me
files-mine = My files
files-spaces = Spaces
# The search field, named for the folder: "Search in Releases".
files-search = Search in { $folder }
files-upload = Upload…
files-uploading-named = Uploading { $name }
files-upload-failed = Couldn’t upload
files-upload-retry = Try Again
files-upload-retry-named = Try Again to upload { $name }
files-new-document = Document
files-new-from-template = From a Template…
files-new-folder = Folder
files-import = Import Markdown or Word…
files-templates = Templates
# The folders above the one shown, as links back to them.
files-path = Where it is
# The right-click menu over an item, named for it.
files-item-actions = Actions for { $name }
files-starred-item = Starred
# On iOS, a row's second line: when it changed, and whose it is or how big.
files-row-owned = { $when } · { $owner }
files-row-sized = { $when } · { $size }
files-stack-empty = No documents or files
files-details-of = Details for { $name }
files-no-preview = There’s no preview of this file.
files-no-preview-app = There’s no preview of this file. Open it in { $app } to see it.
files-open-in-app = Open in App
files-preview = Quick Look
# Ending someone else's check-out, for someone who manages the file.
files-check-in-theirs = Check In for Them
files-versions-unknown = Versions show when you’re online.
files-who-unknown = Who has access shows when you’re online.
files-filter-all = Docs and files
files-filter-mine = Owned by me
files-filter-week = Changed this week
files-items-label = Documents and files
files-column-name = Name
files-column-owner = Owner
files-column-modified = Modified
files-column-access = Access
files-column-size = Size
files-column-kind = Kind
# How the browser shows a folder, as the Finder does.
files-view = View
files-view-list = as List
files-view-icons = as Icons
files-view-columns = as Columns
files-items = { $count ->
    [one] 1 item
   *[other] { $count } items
}
files-editing = { $name } is editing
files-checked-out-by = Checked out by { $name }
files-checked-out-by-you = Checked out by you
files-access-mine = Only you
files-access-restricted = Some people
files-access-shared = Shared with you
files-kind-doc = Scribant doc
files-kind-folder = Folder
files-kind-file = Document
files-kind-png = PNG image
files-kind-image = Image
files-kind-video = Video
files-kind-pdf = PDF document
files-kind-word = Word document
files-kind-sheet = Spreadsheet
files-kind-slides = Presentation
files-kind-affinity = Affinity Designer file
# A file's kind and size: "Word document · 86 kB".
files-kind-size = { $kind } · { $size }
files-download = Download
# The details beside the viewer: "About Issues board.png".
files-about = About { $name }
# The viewer's pages, which scroll.
files-pages = Pages
# A page of a file in the viewer, for assistive technology.
files-page = Page { $number } of { $count }
# Under an item's name: "Doc · Platform › Releases", "48.2 MB · Platform › Releases".
files-kind-where = { $kind } · { $where }
files-open = Open
# A file's button, naming the Mac app it opens in: "Open in Affinity Designer".
files-open-in = Open in { $app }
files-open-beside = Open beside
files-copy-link = Copy link
files-check-out = Check out
files-check-out-note = While you have it checked out, only you can upload a new version.
files-check-in = Check in
files-checked-out-you = You checked this out at { $time }.
files-checked-out-you-note = Nobody else can upload a new version until you check it in.
files-checked-out-other = { $name } has this checked out since { $time }.
files-checked-out-other-note = You can open and download it, but not upload a new version, until they check it in.
# Offered when a file opened from Scribant is saved in its app.
files-saved-title = You saved { $name } in { $app }.
files-saved-body = Upload it as version { $number }?
files-saved-upload = Upload
files-saved-later = Not now
files-created = Created
files-versions = Versions
files-version = Version { $number }
files-version-current = Version { $number } · current
# A version's line: "Priya Nair · 10:40 AM · 48.2 MB".
files-version-line = { $name } · { $when } · { $size }
files-restore = Restore
files-who = Who has access
files-share = Share…
files-group = Everyone in { $name }
files-group-members = { $count ->
    [one] 1 person
   *[other] { $count } people
}
files-role-viewer = Can view
files-role-commenter = Can comment
files-role-contributor = Can add
files-role-editor = Can edit
files-role-manager = Can manage
files-role-owner = Owner
# Where someone's access comes from (spec 4.10, 4.12).
files-from-owner = Owns it
files-from-author = Made it
files-from-space = From the space { $name }
files-from-folder = From the folder { $name }
files-from-direct = Shared by { $name }
files-from-direct-until = Shared by { $name }, until { $date }
files-share-title = Share “{ $name }”
files-share-add = Add people or groups
files-share-role = Role
files-share-add-button = Add
files-share-role-for = Role for { $name }
files-share-remove = Remove { $name }
files-inherit = Get access from { $name }
files-inherit-on = Everyone with access to the folder has it here too. Turn this off to choose exactly who has access; everyone keeps their access until you remove them.
files-inherit-off = Only the people and groups listed have access.
files-done = Done

## Docs' sheets (decision 0112)

docs-sheet-cancel = Cancel
# Moving an item: "Move “Release plan”".
docs-move-title = Move “{ $name }”
docs-move = Move
docs-move-where = Folders
docs-template-title = New from Template
docs-template-create = Create
docs-template-loading = Finding templates…
# A template that comes with Scribant, not one of the space's own.
docs-template-built-in = Built in

## Devices: a person's devices, and adding one from another (spec 5.3)

devices-yours = Your devices
devices-org = Org
devices-this = This device
devices-sign-out = Sign out
devices-add = Add a device…
devices-note = Sign out a device you no longer have, and it can never connect again.
devices-add-title = Add a device
devices-add-lead = On the new device, open Scribant and choose Scan a code, then point its camera at this code.
devices-add-expires = { $minutes ->
        [one] The code works once, for the next minute, and only for you.
       *[other] The code works once, for the next { $minutes } minutes, and only for you.
    }
devices-add-words = Or type these on the new device
devices-add-address = Address
devices-add-code = Code
devices-add-fingerprint = Key fingerprint
devices-add-done = Done
devices-code-label = A code for your new device to scan

## Joining: a new iPhone or iPad's first screens (spec 5.3, 10.3)

join-title = Join your team
join-lead = This device joins Scribant as one of yours. It needs a code, from one of these:
join-way-device = Another of your devices: in Scribant there, open Settings, then Devices, and choose Add a device.
join-way-invitation = An invitation from your team. Opening its link on this device fills everything in.
join-scan = Scan a code
scan-title = Scan a code
scan-lead = Point the camera at the code your other device shows in Settings, Devices.
scan-camera = The camera
scan-by-hand = Enter the details by hand
details-title = Enter the details
details-lead = Type the address and the code you were given.
details-address-placeholder = scribant.example.com
# The shape of an enrolment code: four groups of five letters and digits.
details-code-placeholder = XXXXX-XXXXX-XXXXX-XXXXX
details-continue = Continue
details-own-authority = My organisation runs its own certificate authority
details-certificate = Its certificate (PEM)
details-scan = Scan a code instead
join-org-title = Join { $org }
join-key-verified = The org's key matches the one in the code.
join-key-compare = Check that this is the key fingerprint you were given:
join-key-matches = It matches
join-device-name = This device's name
join-device-name-help = It shows in your list of devices.
join-org = Join { $org }
join-back = Back

## The admin console (spec 10.1)

console-nav = Admin
console-nav-org = Organisation
console-nav-oversight = Oversight
console-you-owner = You are an Owner
console-you-admin = You are an Admin
console-you-auditor = You are an Auditor
console-waiting = { $count ->
    [one] 1 waiting
   *[other] { $count } waiting
}
console-area-people = People
console-area-devices = Devices
console-area-spaces = Spaces
console-area-policies = Policies
console-area-mail-domains = Mail domains
console-area-audit = Audit
console-area-emergency = Emergency access
console-area-health = Health
console-never = Never
console-none = None
console-change = Change
console-role-owner = Owner
console-role-admin = Admin
console-role-auditor = Auditor
console-role-member = Member
console-column-name = Name
console-column-role = Role
console-column-groups = Groups
console-column-seen = Last seen
console-column-invited = Invited
console-invite = Invite
console-people-shown = Who is shown
console-people-active = People ({ $count })
console-people-invited = Invited ({ $count })
console-people-left = Left ({ $count })
console-people-search = Find someone
console-people-none = No one here.
console-person-active = Active
console-person-invited = Invited
console-person-disabled = Left
console-person-mailboxes = Mailboxes they answer
console-person-joined = Joined
console-person-devices = { $count ->
    [one] 1 device
   *[other] { $count } devices
}
console-person-actions = Their account
console-person-recover = Help them recover
console-person-mail = Hand over a mailbox
console-person-disable = Disable
console-person-offboard = Offboard…
console-person-disable-note = Disabling signs out every device at once. Their work stays. Offboarding also hands their documents, issues and mailboxes to someone else.
console-platform-mac = Mac
console-platform-iphone = iPhone
console-platform-ipad = iPad
console-platform-cli = Command line
console-key-hardware = Secure Enclave key
console-key-software = Software key
console-key-hardware-long = In the Secure Enclave: it cannot leave the device
console-key-software-long = In software: a copy of the device could use it
console-device-waiting = Waiting for approval
console-device-revoked = Revoked
console-device-seen = Seen { $when }
console-devices-shown = Which devices are shown
console-devices-all = In use
console-devices-waiting = Waiting ({ $count })
console-devices-revoked = Revoked
console-devices-none = No devices here.
console-device-of = { $name }’s device
console-device-revoke-named = Revoke { $name }
console-device-approve-title = This device is waiting for approval.
console-device-approve-body = { $name } enrolled it with an invitation. Approve it only if you know it is theirs.
console-device-platform = Kind
console-device-key = Its key
console-device-app = App version
console-device-enrolled = Enrolled
console-device-last = Last connected
console-device-approve = Approve
console-device-refuse = Refuse
console-device-revoke = Revoke
console-device-wipe = Revoke and wipe
console-device-wipe-note = Revoking stops the device connecting at once. Wiping also deletes what it holds of the org the next time it starts.
console-health-good = Good
console-health-warning = Look at this
console-health-bad = Needs you
console-health-all-good = Everything is working.
console-health-needing = { $count ->
    [one] 1 thing needs looking at.
   *[other] { $count } things need looking at.
}
console-health-version = Server version
console-health-current = Version { $version }, the newest.
console-health-upgrade = Version { $version }. Version { $next } is ready to install.
console-health-upgrade-how = How to upgrade
console-health-backups = Backups
console-health-backups-none = No backup has been made. Set where backups go, then back up now.
console-health-backups-last = The last good backup was { $when }.
console-health-back-up = Back up now
console-health-backup-settings = Backup settings
console-health-backups-schedule = When
console-health-backups-target = Where
console-health-backups-kept = Kept
console-health-backups-kept-count = { $count ->
    [one] 1 backup, { $size }
   *[other] { $count } backups, { $size }
}
console-health-jobs = Jobs
console-health-jobs-summary = { $waiting } waiting, { $stopped ->
    [0] none stopped.
    [one] 1 stopped after failing.
   *[other] { $stopped } stopped after failing.
}
console-health-job-failed = Failed { $count } times, since { $when }
console-health-run-again = Run again
console-health-index = Search index
console-health-index-lag = { $seconds ->
    [0] Up to date.
    [one] 1 second behind.
   *[other] { $seconds } seconds behind.
}
console-health-storage = Storage
console-health-storage-used = { $used } of { $total } used.
console-health-storage-percent = { $percent }%
console-storage-files = Files and documents
console-storage-mail = Mail
console-storage-messages = Chat
console-storage-search = Search index
console-storage-backups = Backups on this disk
console-health-testflight = iPhone app for other teams
console-health-testflight-expires = { $days ->
    [one] Build { $build } expires tomorrow, { $date }.
   *[other] Build { $build } expires in { $days } days, on { $date }.
}
console-days = { $count ->
    [one] 1 day
   *[other] { $count } days
}
console-column-managers = Managers
console-column-size = Size
console-column-active = Last active
console-column-when = When
console-column-who = Who
console-column-what = What
console-column-on = On
console-space-new = New space
console-spaces-shown = Which spaces are shown
console-spaces-open = Open ({ $count })
console-spaces-archived = Archived ({ $count })
console-spaces-none = No spaces here.
console-space-counts = { $members ->
    [one] 1 member
   *[other] { $members } members
}, { $items ->
    [one] 1 item
   *[other] { $items } items
}
console-space-created = Created { $date }
console-space-archived = Archived
console-space-managers = { $count ->
    [one] Manager
   *[other] Managers
}
console-space-audience = Who can see it
console-space-members = Members
console-space-items = Items
console-space-activity = Last 30 days
console-space-activity-count = { $count ->
    [one] 1 change
   *[other] { $count } changes
}
console-space-metadata = You see a space’s names, sizes and activity, not what is in it.
console-space-rename = Rename
console-space-archive = Archive
console-space-restore = Restore
console-space-archive-note = Archiving makes the space read-only and hides it from lists. Nothing in it is deleted.
console-policies-audited = Every change is recorded in the audit log.
console-policies-devices = Devices
console-policies-sharing = Sharing and mail
console-policies-keeping = Keeping and access
console-policies-apps = Apps and phones
console-policy-weaker = Less safe than the default.
console-policy-changed = Changed by { $name } on { $date }
console-policy-device-approval = Approve new devices
console-policy-device-approval-about = An Owner or Admin approves each device before it can connect. Off, an invitation is enough.
console-policy-software-keys = Allow software keys
console-policy-software-keys-about = Devices without a Secure Enclave, such as the command line, keep their key in software. They are labelled.
console-policy-wipe-after = Wipe a device not seen for
console-policy-wipe-after-about = A device that has not connected for this long deletes what it holds of the org.
console-policy-max-devices = Devices per person
console-policy-max-devices-about = The most devices one person may enrol.
console-policy-create-spaces = Who can create spaces
console-policy-create-spaces-about = Whoever creates a space manages it.
console-policy-send-external = Who can send mail outside the org
console-policy-send-external-about = From a mailbox with an address on a verified domain.
console-policy-link-previews = Link previews
console-policy-link-previews-about = The server fetches a preview of links from outside the org. Turning it off forgets those kept.
console-policy-read-receipts = Read receipts on mail inside the org
console-policy-read-receipts-about = Senders see when their mail was read.
console-policy-trash-period = Keep the trash for
console-policy-trash-period-about = After this, what is in the trash is deleted for good.
console-policy-emergency-second = Emergency access needs a second approver
console-policy-emergency-second-about = Another Owner or Admin approves each request first. Recommended for teams over 20.
console-policy-push-relay = Notifications on phones
console-policy-push-relay-about = Sent through Scribant’s relay, which sees only that something arrived, never what.
console-policy-update-delay = Wait before apps update
console-policy-update-delay-about = Apps install a new version only after this long.
console-choice-members = All members
console-choice-admins = Owners and Admins
console-choice-mailboxes = Each mailbox’s people
console-choice-role-mailboxes = Role mailboxes only
console-choice-nobody = Nobody
console-choice-no-limit = No limit
console-choice-no-delay = None
console-choice-never = Never
console-domain-add = Add a domain
console-domain-checked = Checked { $when }
console-domain-verified = Verified
console-domain-failing = { $count ->
    [one] 1 record wrong
   *[other] { $count } records wrong
}
console-domain-check = Check again
console-domain-unverified-title = Mail cannot be sent from this domain yet.
console-domain-unverified-body = Set the records marked below with your DNS provider, then check again. Changes can take an hour to appear.
console-domain-records = DNS records
console-record-passing = Set correctly
console-record-failing = Set wrongly
console-record-missing = Not set
console-record-copy = Copy the { $kind } record
console-record-not-found = DNS has no such record.
console-record-found = DNS has: { $found }
console-domain-dkim = DKIM key
console-domain-rotate = Rotate
console-domain-dkim-about = Mail is signed with selector { $selector }. Rotating makes a new key; set its record before the old one is retired.
console-domain-addresses = { $count ->
    [0] No addresses yet
    [one] 1 address
   *[other] { $count } addresses
}
console-domain-quarantine = { $count ->
    [0] Quarantine is empty
    [one] 1 message in quarantine
   *[other] { $count } messages in quarantine
}
console-domain-held = { $count } held
console-domain-quarantine-note = Only a mailbox’s people can read and release what it holds, in Mail. Held mail is deleted after 30 days.
console-domain-undeliverable = Addresses that keep bouncing
console-domain-undeliverable-until = Not sent to until { $date }
console-domain-clear = Clear
console-domain-remove = Remove domain
console-audit-export = Export
console-audit-check = Check now
console-audit-chain-whole = Unbroken: { $rows } rows, checked { $when }.
console-audit-chain-broken = Broken at row { $row }. Rows from there on may have been changed.
console-audit-search = Search the log
console-audit-none = Nothing found.
console-audit-server = The server
console-audit-emergency = Emergency access
console-audit-device = Device
console-audit-detail = Details
console-audit-request = Request
console-audit-action = Action
console-audit-hash = Hash
console-audit-row-note = This row is part of the checked chain. It cannot be changed or deleted.
console-audit-device-enrol = Enrolled a device
console-audit-device-approve = Approved a device
console-audit-device-revoke = Revoked a device
console-audit-person-invite = Invited someone
console-audit-person-disable = Disabled someone
console-audit-person-role = Changed a role
console-audit-policy-change = Changed a policy
console-audit-space-create = Created a space
console-audit-space-managers = Changed a space’s Managers
console-audit-domain-check = Checked a domain
console-audit-emergency-request = Asked for emergency access
console-audit-emergency-read = Read under emergency access
console-audit-export-event = Exported the audit log
console-audit-job-stopped = A job stopped after failing
console-request-waiting = Waiting
console-request-granted = Open now
console-request-refused = Refused
console-request-ended = Ended
console-request-new = Request access
console-requests-now = Now
console-requests-past = History
console-requests-none = No requests are waiting or open.
console-request-line = { $name }: { $target }
console-request-asked = Asked by { $name }, { $when }
console-request-second-title = This request needs a second approver.
console-request-second-body = Your org asks another Owner or Admin to approve before { $name } sees anything.
console-request-reason = Their reason
console-request-access = Access
console-request-viewer = { $hours ->
    [one] Viewer for 1 hour
   *[other] Viewer for { $hours } hours
}
console-request-approver = Approved by
console-request-ends = Ends
console-request-ended-at = Ended
console-request-actions = Done under it
console-request-action-count = { $count ->
    [0] Nothing yet
    [one] 1 action
   *[other] { $count } actions
}
console-request-see-audit = See in the audit log
console-request-approve = Approve
console-request-refuse = Refuse
console-request-end = End access now
console-request-note = Those who manage what it asks for, and every Owner and Admin, were told of this request. Everything done under it is in the audit log.
console-area-start = Getting started
console-start-title = Welcome to { $org }
console-start-lead = Your server is running and you are its first Owner. A few things are worth doing now; each takes a few minutes.
console-start-progress = Getting started
console-start-done = { $done } of { $total } done
console-start-step-done = Done
console-start-step-todo = Not done yet
console-start-server = Your server is running
console-start-server-about = { $address }, version { $version }.
console-start-joined = You joined as its first Owner
console-start-joined-about = This device holds your key. Nobody else can sign in as you.
console-start-backups = Choose where backups go
console-start-backups-about = A folder or an S3 bucket away from this machine. Without a backup, a failed disk loses everything.
console-start-backups-action = Set up backups
console-start-phone = Add your phone
console-start-phone-about = Get the iPhone app, then scan a code from here. Each device has its own key.
console-start-phone-action = Show a code
console-start-invite = Invite your team
console-start-invite-about = Each person gets a link that joins their first device.
console-start-invite-action = Invite people
console-start-mail = Send and receive mail outside the org
console-start-mail-about = Optional. Add your domain and set the DNS records it shows you.
console-start-mail-action = Add a domain
console-start-policies = Look over the policies
console-start-policies-about = The defaults are safe for most teams. Change what yours needs.
console-start-policies-action = See the policies
console-start-hide = Hide this list

## How far a device has got in getting an org (decision 0172).
org-progress = Getting { $org }…
org-progress-count = { NUMBER($received) } of { NUMBER($total) }
