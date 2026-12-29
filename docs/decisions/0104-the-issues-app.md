# 0104: The Issues app

- **Date:** 2026-11-22
- **Status:** Decided by Claude, delegated by Aaron. The views follow the approved mockups `phase-2-issues.png`, `phase-2-issues-triage.png` and `phase-2-issues-board.png`.
- **Spec sections:** 4.4, 4.9, 8.6, 8.11
- **Follows:** [0091](0091-phase-2-documents-and-support.md), [0093](0093-phase-2-scope.md), [0029](0029-native-sdk.md), [0053](0053-chat-app-and-messaging.md)

## Question

Phase 2 step 9 builds the Issues app (spec 8.11). The spec leaves "its types, fields, statuses and views" to the Phase 2 plan. The plan asks how issues are numbered and where milestones are kept. It also asks how an assignee changes the status of their own issue when their role in the space would not let them.

## Decision

### Its types

The app is `coldline.issues`, a crate on the SDK alone, like Chat and Mail. Its types are built in (`coldline_model::builtin`), and the store writes them only while the app acts.

- **An issue list** (`coldline.issues.list`) sits in a space and inherits its access. It has:
  - a name;
  - a key of 2 to 10 capital letters and digits, starting with a letter, such as `BUG`;
  - a description;
  - its components: up to 50 names, such as "Mail gateway".
- **A milestone** (`coldline.issues.milestone`) sits in an issue list. It has a name, an optional due date, and two states: `open` and `closed`.
- **An issue** (`coldline.issues.issue`) sits in an issue list. It has:
  - a number;
  - a title;
  - a rich-text description;
  - a severity: `low`, `medium`, `high` or `critical`, none until it is triaged;
  - an assignee;
  - a component, one of its list's;
  - a milestone, one of its list's;
  - up to 20 attachments.

  Its history is kept, every edit and status change.
- **An issue's status is its lifecycle state:** `triage`, `open`, `progress` (in progress), `fixed` or `wontfix`. It starts in `triage`, and any state can follow any other. This lets an issue that was fixed be opened again.
- **A comment** (`coldline.issues.comment`) is a child of its issue, with a rich-text body and up to 20 attachments. Its edits are kept.

### Numbers

- **The store numbers an issue as it makes it.** A type may now declare `numbered = "<field>"`. The store then fills that field, a system field, with one more than the highest number among the object's siblings of its type. It does so under a lock on the parent, so two people filing at once never get the same number, as Mail numbers its tickets (decision 0103). Trashed issues keep their numbers, so a number is never used twice.
- **An issue's key is its list's key and its number:** `BUG-142`. The key is read from the list, so changing a list's key changes the key of every issue in it. The number never changes.

### Who does what

- **Contributors file and comment.** Filing makes an issue in the list, which needs `create_child`. Commenting needs `comment` on the issue. A reporter keeps `edit` on their own issue, as an author does (spec 4.9).
- **Editors change anyone's issue:** its fields and its status.
- **The assignee field grants `coldline.issues.assignee`:** view, comment and edit, on that issue alone. So an assignee can always change their own issue's status, whatever their role in the space. Setting the assignee needs `edit`. It also needs the right to give that role, so nobody grants more than they hold (spec 4.12).
- **An issue leaves triage by itself** once it has both a severity and an assignee. It then becomes `open`, as the triage mockup says.
- **Making an issue list** needs `create_child` on the space. Changing a list, and making or changing its milestones, needs `edit` on the list.

### Its actions

| Action | Input | Does |
| --- | --- | --- |
| `list.create` | `id`, `space`, `name`, `key`, `description`, `components` | Makes an issue list in a space |
| `list.update` | `list`, `base`, `name`, `key`, `description`, `components` | Changes it |
| `milestone.create` | `id`, `list`, `name`, `due` | Makes a milestone |
| `milestone.update` | `milestone`, `base`, `name`, `due`, `closed` | Changes it, or closes or reopens it |
| `issue.file` | `id`, `list`, `title`, `description`, `severity`, `component`, `milestone`, `assignee`, `attachments` | Files an issue, in triage |
| `issue.update` | `issue`, `base`, and any of the fields | Changes it |
| `issue.status` | `issue`, `status` | Moves it to another status |
| `comment.post` | `id`, `issue`, `body`, `attachments` | Comments on it |
| `comment.edit` | `comment`, `base`, `body`, `attachments` | Changes the author's own comment |
| `comment.delete` | `comment`, `base` | Moves a comment to the trash |

The app checks the following:
- a component is one of its list's;
- a milestone is in the same list;
- the assignee is an active person.

### Notifications and search

- **When someone else assigns an issue to a person, that person is told:** "BUG-142: Sync stalls after the Mac wakes", with "Assigned to you".
- **When an issue's status changes, its reporter and its assignee are told**, unless they made the change. The text is the new status, such as "Fixed".
- **Mentions in a description or a comment** notify the people mentioned, as in Chat.
- **Titles, descriptions and comments are searchable,** through the index every type uses (spec 4.15).

### History

- **An object's history now says who made each change and when.** The store kept both already. The `history` call returns them, so an issue's history can read "Maya moved it to Fixed".

### The client and Claude's tools

- **The client core gives the Issues app three live queries:**
  - its navigation: each issue list the person can see, with its milestones, components and counts by status, how many are assigned to them, and the spaces a new list can go in;
  - a list's issues, or every list's, filtered by status, assignee (a person, `me` or `none`), severity, component, milestone and words in the title or key;
  - one issue, with its comments.

  Its history comes from the server when asked, since the device does not keep old versions.
- **The person's changes show before the server has them,** as in Chat and Mail. An issue filed offline shows without a number until the server gives it one. A change to an issue's fields made while an earlier one still waits is folded into it, so that the two never conflict. A second status change replaces the first.
- **The views follow the mockups:**
  - Needs triage, All open, Assigned to me and Unassigned, and Closed, so that a fixed issue can be found again;
  - a list and a board by status;
  - an issue's fields, description, history and comments.

  The ticket's "Reported by customers" part comes with step 10, which ties tickets to issues.
- **How the views work** (decided by Claude, delegated by Aaron, in the second change):
  - The sidebar shows one list at a time. With more than one, a chooser at its top switches between them. Its menu makes a list, and changes this one, for those who may.
  - It shows the open milestones, each with how many of its issues are not yet done, and the components, each the same. A closed milestone can still be chosen in the Milestone filter.
  - Under the list's title, chips filter by severity, component and milestone, each opening a menu of its choices. The search field matches words in the title or the key.
  - A milestone shows all its issues, done ones too, with how far it has come and when it is due.
  - The board has Open, In progress and Fixed columns, as the mockup does. A column for Triage or Won't fix appears only when the issues shown have that status. Cards are not dragged between columns: the status is changed in the issue, or with Mark Fixed.
  - The issue's fields can be changed in place by those with `edit`. Anyone else sees them, but cannot change them. Edit changes the title, the description and the files.
  - Comments show who wrote them and when. Their authors can edit and delete them. Files can be attached to a comment and to an issue from the Open panel, by pasting or, on the issue, by dropping.
  - Its history is read from the server when the issue opens and whenever it changes. Offline, it says it shows when online.
  - Discuss in Chat opens a conversation with the reporter and the assignee, its composer holding a link to the issue.
  - The File menu gains New Issue (⌘N) and New Issue List…, and an Issue menu after View holds Assign to Me (⇧⌘A), Mark Fixed (⇧⌘F), Discuss in Chat (⇧⌘D), Edit Issue… (⌘E), Show as Board or List (⇧⌘B) and Edit List…. A link to an issue, its comment, its list or its milestone opens in Issues.
  - A list's key is suggested from its name until it is typed: its words' first letters, or a single word's first four.
- **`coldline mcp` gains tools:** `issue_lists`, `create_issue_list`, `list_issues`, `read_issue`, `search_issues`, `file_issue`, `update_issue` and `comment_issue`. They name issues by key, such as `BUG-142`, and lists by key. `notifications` names an issue, not a message, when a notification is about one.
- **The fixture org has an issue list** (plan step 16). One person manages the space and triages. Bugs are filed by support, engineering and the others, and are triaged into the milestone due next. Some are worked on and fixed over the following days, and the newest still wait. The milestone already past is closed.
- **The views come in a second change,** after the app, the store and the client core, as with tickets.

## Consequences

- `numbered` is a general capability, so another type can use it later, such as a document's revision number.
- An issue list in a private space is private, since it inherits. Moving one between spaces is not offered in Phase 2.
- An assignee who is taken off an issue loses the role it granted, and keeps only what the space gives them.
- Linking tickets to issues, and showing waiting customers, is step 10.
