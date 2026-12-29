# Design references

These are the Phase 0 screen mockups, rendered as images. They show the shell and the apps described in spec 9.6 (the shell) and 9.7 (themes). They are references, not pixel specifications: when a mockup and the spec disagree, the spec wins, and the values in `packages/tokens` win over colours sampled from an image.

The mockups were drawn when there were three themes. Night shift is now Plasma's dark mode, and every theme has a light and a dark mode; Mac and Classic have no mockups ([0105](../decisions/0105-five-themes-light-and-dark.md)). `mockups/appearance-settings.png` shows the settings as they were, with a light and a dark theme paired.

| Image | Shows | Theme |
| --- | --- | --- |
| `mockups/split-fjord.png` | Split with Chat, Docs and Bug triage; tabs joined to the workspace | Fjord |
| `mockups/split-paper.png` | The same screen | Paper |
| `mockups/split-night-shift.png` | The same screen | Night shift |
| `mockups/focus-home.png` | Home in Focus: greeting, "Needs you", today, activity | Fjord |
| `mockups/appearance-settings.png` | Appearance sheet: theme cards, density, system light/dark, accent | Paper |
| `mockups/split-chat-docs-bugs-narrow-navigation.png` | Navigation in ⅓ columns: Chat's channel switcher open over its column, Docs in browse mode, a bug list | Paper |
| `mockups/focus-chat.png` | Chat in Focus: channel pane, conversation, thread pane | Fjord |
| `mockups/focus-docs-file-manager.png` | Docs in Focus: folder tree, file list, details pane | Night shift |
| `mockups/split-mail-projects-bugs.png` | Mail, Projects (board as a grouped list) and a bug in ⅓ columns | Fjord |
| `mockups/focus-mail.png` | Mail in Focus: mailboxes, list, reading pane with the outside-sender banner | Paper |
| `mockups/focus-projects.png` | Projects in Focus: project list and board | Fjord |
| `mockups/focus-bug-triage.png` | A team-built SDK app in Focus, following the theme | Night shift |
| `mockups/split-home-calls-docs.png` | Home, a live call and the agenda in ⅓ columns | Night shift |
| `mockups/focus-calls.png` | Calls in Focus: call list, stage, transcript and assistant actions | Paper |
| `mockups/iphone-home.png` | iPhone Home; app tabs at the bottom, hanging from the content | Fjord |
| `mockups/iphone-chat.png` | iPhone Chat with the title as navigator | Paper |
| `mockups/iphone-docs.png` | iPhone Docs browse | Night shift |
| `mockups/iphone-call.png` | iPhone call | Paper |

The data in the mockups (people, channels, bugs) is invented for illustration.

## Phase 2

Phase 2's mockups are Storybook stories, under **Mockups** (`pnpm --filter @coldline/ui storybook`). Each is the whole window, put together from the real shell and components, with the screen's new parts as first drafts of real components ([0093](../decisions/0093-phase-2-scope.md)). The images here are their screenshots, once Aaron has approved them.

| Image | Shows | Story | Theme |
| --- | --- | --- | --- |
| `mockups/phase-2-support-ticket.png` | A support ticket in Mail: its status, priority, assignee and linked issue over the conversation; the customer's mail marked Outside; an internal note; the reply box set to reply | Mockups/Support ticket, Assigned to me | Paper |
| `mockups/phase-2-support-note.png` | The same ticket with the reply box set to an internal note | Mockups/Support ticket, Writing a note | Paper |
| `mockups/phase-2-external-mail.png` | Mail from a customer: marked Outside, the gateway's banner saying the sender checked out, remote images held back | Mockups/External mail, From outside | Paper |
| `mockups/phase-2-mixed-recipients.png` | The compose window with a teammate and a customer in To: the customer in amber, and the warning above the words | Mockups/External mail, Mixed recipients | Paper |
| `mockups/phase-2-quarantine.png` | Quarantine: each held mail's reason in the list; one open, with the checks, its words as plain text and its file blocked | Mockups/External mail, Quarantine | Paper |
| `mockups/phase-2-issues.png` | Issues: views, milestones and components; the open issues as a table; BUG-142 chosen, with the customers waiting on it through their tickets | Mockups/Issues, All open | Paper |
| `mockups/phase-2-issues-board.png` | Release 0.3 as a board by status, with how far the milestone has come; a card's count of customers waiting | Mockups/Issues, Milestone board | Paper |
| `mockups/phase-2-issues-triage.png` | Needs triage: an issue just filed, waiting for a severity and an assignee | Mockups/Issues, Triage | Paper |
| `mockups/phase-2-doc-editing.png` | A document open beside Docs' navigator, chosen among its folder's documents and files, with others in it: Maya's selection and Jonas's caret with their names, who is here, Editing or Suggesting, the formatting bar, and comments beside the page with one chosen | Mockups/Docs editor, Editing together | Paper |
| `mockups/phase-2-doc-suggesting.png` | Suggesting, with the navigator hidden to write: added words underlined in green and removed ones struck through, each waiting beside the page to be accepted or rejected, among the comments | Mockups/Docs editor, Suggesting | Paper |
| `mockups/phase-2-doc-versions.png` | Versions, named and kept as people edit; "Sent to the team" compared with now, ready to restore | Mockups/Docs editor, Versions | Paper |
| `mockups/phase-2-doc-file-menu.png` | The document's file menu after its title: rename, move, duplicate, star, download as PDF, Word or Markdown, show in its folder, move to the trash | Mockups/Docs editor, File menu | Paper |
| `mockups/phase-2-files.png` | The Docs browser after `focus-docs-file-manager.png`, as a list: spaces and folders; Releases with Scribant docs beside Word, PNG, video, PowerPoint, PDF and spreadsheet files, each with its date, size, kind, owner and access; the plan chosen | Mockups/Docs files, Folder | Paper |
| `mockups/phase-2-files-icons.png` | The same folder as icons: each item's thumbnail from the preview converter, a video's play mark and a lock on what is checked out | Mockups/Docs files, Icons | Paper |
| `mockups/phase-2-files-columns.png` | As columns, as in the Finder: Platform, then Releases, then the chosen image with its preview and details | Mockups/Docs files, Columns | Paper |
| `mockups/phase-2-files-viewer.png` | A Word document in the viewer: its pages as the converter made them, Download, Share and Open in Microsoft Word, with its versions and access beside | Mockups/Docs files, Viewer | Paper |
| `mockups/phase-2-files-checked-out.png` | A design file checked out by Sam and just saved in Affinity Designer, with the offer to upload it as version 5, and its versions to restore | Mockups/Docs files, Checked out | Paper |
| `mockups/phase-2-files-sharing.png` | The sharing sheet: add people or groups with a role; everyone with access and where it comes from (owner, space, folder, shared, with an end date); inheriting from the folder | Mockups/Docs files, Sharing | Paper |
| `mockups/phase-2-home.png` | Home with Your issues beside Your tickets (each issue's key, status, severity and list) and Recent documents (what was opened in Docs lately, with where it is) | Home/Page, Today | Paper |

## Phase 3: iOS under the touch idiom

From 2026-11-27 the mockups of iOS are drawn under the touch idiom, inside a stand-in for the system's own bars, made from what the shell tells the system ([0132](../decisions/0132-the-touch-idiom.md)). They are the stories under **Mockups/iOS Chat**, **iOS Mail**, **iOS Docs**, **iOS Issues**, **iOS Home, search and Settings** and **Adding a device**, approved by Aaron in step 2 and since built. Each replaced its app's old Phone mockup story, which are gone. The images here are their screenshots in Paper's light mode, on the iPhone unless they say otherwise. Each story also has the other sizes and themes, under `packages/ui/src/mockups/__screenshots__/`.

Where an app was changed after its mockup, the decision says so. A document's Versions and Details, for one, are in the iPhone's "…" menu, not its bar ([0156](../decisions/0156-a-narrow-documents-bar.md)).

| Image | Shows | Story |
| --- | --- | --- |
| `mockups/phase-3-chat-conversations.png` | Chat's first screen: jump to a channel or person, All, Unread and Mentions, the starred and each section's conversations, the system's tab bar | Mockups/iOS Chat, Conversations |
| `mockups/phase-3-chat-conversation.png` | A conversation over the list: the day's dividers, New, a thread's replies, pinned, saved and a reminder, the composer and who is typing | Mockups/iOS Chat, Conversation |
| `mockups/phase-3-chat-attach.png` | The composer's + as the system's menu: Photo Library, Take Photo, Choose File, and sending later | Mockups/iOS Chat, Attach or send later |
| `mockups/phase-3-chat-message-actions.png` | A long press on a message: reactions above, the system's context menu below | Mockups/iOS Chat, Message actions |
| `mockups/phase-3-chat-thread.png` | A thread over its conversation, with Also send to the channel | Mockups/iOS Chat, Thread |
| `mockups/phase-3-chat-duo-closed.png` | The iPhone Duo closed: the same conversation, larger | Mockups/iOS Chat, Duo closed conversation |
| `mockups/phase-3-chat-duo-open.png` | The iPhone Duo open: the conversations beside the one chosen, the bar's sidebar button | Mockups/iOS Chat, Duo open |
| `mockups/phase-3-chat-duo-sideways.png` | The iPhone Duo sideways: the list and the conversation, the tab bar at the side | Mockups/iOS Chat, Duo sideways |
| `mockups/phase-3-chat-ipad-landscape.png` | The iPad on its side: the tabs across the top, the list beside the conversation | Mockups/iOS Chat, iPad landscape |
| `mockups/phase-3-mail-mailboxes.png` | Mail's first screen: the mailboxes, folders and labels, Mail settings | Mockups/iOS Mail, Mailboxes |
| `mockups/phase-3-mail-inbox.png` | The inbox: search this list, All, Unread and Needs reply, each mail's flags | Mockups/iOS Mail, Inbox |
| `mockups/phase-3-mail-conversation.png` | A conversation: asked to approve or decline, the earlier messages folded, the reply box | Mockups/iOS Mail, Conversation |
| `mockups/phase-3-mail-ticket.png` | A support ticket: status, priority and assignee as the touch forms, an internal note, Reply to customer or Internal note | Mockups/iOS Mail, A ticket |
| `mockups/phase-3-mail-writing.png` | Writing in the system's sheet: To, Cc and Bcc, Subject, From, with Cancel | Mockups/iOS Mail, Writing |
| `mockups/phase-3-mail-duo-open.png` | The iPhone Duo open: the inbox beside the conversation | Mockups/iOS Mail, Duo open |
| `mockups/phase-3-mail-ipad-landscape.png` | The iPad on its side: a ticket beside the support@ list | Mockups/iOS Mail, iPad landscape |
| `mockups/phase-3-docs-places.png` | Docs' first screen: Recent, Starred, Shared with me and My files, then the spaces, New | Mockups/iOS Docs, Places |
| `mockups/phase-3-docs-folder.png` | A folder: its documents and files with who is editing, what is checked out and sizes | Mockups/iOS Docs, Folder |
| `mockups/phase-3-docs-file.png` | A Word file in the viewer: Download, Share and Open in Microsoft Word | Mockups/iOS Docs, A file |
| `mockups/phase-3-docs-editing.png` | Writing with the keyboard up: the formatting bar over it, Undo and Redo first | Mockups/iOS Docs, Editing with the keyboard |
| `mockups/phase-3-docs-suggesting.png` | Suggesting: the subtitle says so, added words underlined and removed ones struck through | Mockups/iOS Docs, Suggesting |
| `mockups/phase-3-docs-comments.png` | The comments over the page, one open to reply or resolve | Mockups/iOS Docs, Comments |
| `mockups/phase-3-docs-versions.png` | Versions: one compared with now, ready to restore, and naming this version | Mockups/iOS Docs, Versions |
| `mockups/phase-3-docs-duo-sideways.png` | The iPhone Duo sideways: the folder, the page and its comments | Mockups/iOS Docs, Duo sideways |
| `mockups/phase-3-docs-ipad-landscape.png` | The iPad on its side: the folder, the page and its comments | Mockups/iOS Docs, iPad landscape |
| `mockups/phase-3-issues-places.png` | Issues' first screen: the views, milestones and components with their counts | Mockups/iOS Issues, Places |
| `mockups/phase-3-issues-open.png` | A view's issues as iOS's list, with List or Board and the filters | Mockups/iOS Issues, Open issues |
| `mockups/phase-3-issues-issue.png` | An issue: assignee, status, severity, component and milestone as the touch forms, its description and the customers waiting | Mockups/iOS Issues, An issue |
| `mockups/phase-3-issues-board.png` | A milestone's board as a list grouped by status, with how far it has come | Mockups/iOS Issues, Milestone board |
| `mockups/phase-3-issues-ipad-landscape.png` | The iPad on its side: the list beside the issue | Mockups/iOS Issues, iPad landscape |
| `mockups/phase-3-home.png` | Home on the iPhone: the greeting and Needs you, each with its way in | Mockups/iOS Home, search and Settings, Home |
| `mockups/phase-3-home-ipad.png` | Home on the iPad: Needs you, Unread, Waiting on me, your tickets and issues, waiting on others and recent documents | Mockups/iOS Home, search and Settings, Home iPad |
| `mockups/phase-3-search.png` | Search's first screen: the search, its filters and saved searches | Mockups/iOS Home, search and Settings, Search for |
| `mockups/phase-3-search-results.png` | The results pushed over it: Best match or Newest, the words found marked | Mockups/iOS Home, search and Settings, Search |
| `mockups/phase-3-settings-appearance.png` | Settings, Appearance: the five themes as choices | Mockups/iOS Home, search and Settings, Settings appearance |
| `mockups/phase-3-settings-notifications.png` | Settings, Notifications: what to be told of, quiet hours, muting on this iPhone | Mockups/iOS Home, search and Settings, Settings notifications |
| `mockups/phase-3-device-showing-the-code.png` | Adding a device on the Mac: Settings, Devices, the code to scan and its details | Mockups/Adding a device, Showing the code |
| `mockups/phase-3-device-scanning.png` | The new iPhone scanning the code, or entering the details by hand | Mockups/Adding a device, Scanning on the phone |
| `mockups/phase-3-device-joining.png` | Joining from the code: the org's key checked against it, the device's name | Mockups/Adding a device, Joining from a code |
| `mockups/phase-3-device-list.png` | Settings, Devices on the iPhone: each device, signing one out, Add a device | Mockups/Adding a device, Devices on the phone |

## Phase 4: the admin console, setting up a server and the website

Phase 4's step 2 drew three things, which Aaron approved on 2026-12-04: the admin console ([spec 10.1](../spec.md)), setting up a new server from its first command to its first Owner, and the website at scribant.app ([0161](../decisions/0161-an-earlier-name.md), [0162](../decisions/0162-phase-4-plan-approved.md)). They are the stories under **Mockups/Console** and **Mockups/Server setup**; the website's went when the website was built. The images here are their screenshots in Paper's light mode, on the Mac unless they say otherwise. Those of setting up a server and of Health were taken again in Fjord on 2026-12-27, with the product's name.

| File | What it shows | Story |
| --- | --- | --- |
| `mockups/phase-4-console-people.png` | The console as an app of its own, Admin, for Owners, Admins and Auditors: its areas, People, and the person chosen with their role, groups, devices and account | Mockups/Console, People |
| `mockups/phase-4-console-devices.png` | Every device grouped by person, a new iPhone waiting for approval | Mockups/Console, Devices |
| `mockups/phase-4-console-spaces.png` | The spaces with their Managers, size and activity; a space's metadata, never its content | Mockups/Console, Spaces |
| `mockups/phase-4-console-policies.png` | The policies of features that exist, one less safe than its default, and who changed each | Mockups/Console, Policies |
| `mockups/phase-4-console-mail-domains.png` | A new domain's DNS records as DNS gave them, its DKIM key, addresses and quarantine counted | Mockups/Console, Mail domains |
| `mockups/phase-4-console-audit.png` | The audit log, its hash chain checked, a read under emergency access chosen | Mockups/Console, Audit |
| `mockups/phase-4-console-emergency-access.png` | A request waiting for a second approver, one open now, and the history | Mockups/Console, Emergency access |
| `mockups/phase-4-console-health.png` | Health: an upgrade waiting and a stopped job first, then backups, the index, storage and the TestFlight build | Mockups/Console, Health |
| `mockups/phase-4-console-ipad.png` | The iPad on its side: People's three panes | Mockups/Console, People on iPad |
| `mockups/phase-4-console-iphone-device.png` | The iPhone: a device waiting for approval, as the third screen | Mockups/Console, Device on iPhone |
| `mockups/phase-4-setup-install.png` | The installer, one command, asking its five questions | Mockups/Server setup, Install |
| `mockups/phase-4-setup-ready.png` | The server running, and the first Owner's code as a QR code and a `scribant://enrol` link | Mockups/Server setup, Ready |
| `mockups/phase-4-setup-join.png` | The iPhone joining as the first Owner, the org's key checked | Mockups/Server setup, Join as owner |
| `mockups/phase-4-setup-getting-started.png` | The console's Getting started: what a new org's first Owner does next | Mockups/Server setup, Getting started on Mac |
