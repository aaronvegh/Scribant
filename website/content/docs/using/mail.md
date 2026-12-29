---
title: Mail and tickets
lead: Mail is your team's email. Mail to your teammates stays on your server. Mail to other people leaves as ordinary email. A shared mailbox can work as a list of tickets.
---

## Your mailboxes

The sidebar of Mail has these parts:

- **Mailboxes:** your own **Inbox**, **Starred**, **Sent**, **Drafts**, **Archive** and **Trash**.
- **Folders** and **Labels:** yours only. A conversation is in one folder, and can have many labels.
- **Shared:** the shared mailboxes that you read, such as `support@`.

Above the list, choose **All**, **Unread** or **Needs reply**. Type in **Filter Mail** to narrow the list.

![Mail on the iPad. The sidebar lists the mailboxes, the folders and the labels. The Inbox is beside it, and a conversation is open.](ipad-mail.png "Mail on the iPad: the mailboxes, the Inbox and a conversation")

## Read mail

Open a conversation to read it. Mail that you read before is folded together.

**Mail from outside your team** has an **Outside** mark. A note under it says if the sender was checked.

- "The sender checks out" means that the mail passed the checks of its domain (SPF, DKIM and DMARC).
- "Its sender could not be checked" means that it did not. Take care with links and attachments in such mail.

**Pictures from the internet are held back.** When a mail loads a picture from a web server, the sender learns that you read it. Click **Load Images** to load them one time, or **Always for** the domain.

**Attachments** open in Quick Look. On the Mac, the menu of an attachment also has **Open** and **Save As…**.

![The Inbox on the iPhone. One mail asks for a reply by a date.](iphone-mail.png "The Inbox on the iPhone")

## Quarantine

The server holds mail that looks like spam, or that fails the checks of its sender. **Quarantine** shows in the sidebar only while mail is held.

Links in held mail do not work, and attachments are blocked.

- **Release to Inbox** delivers the mail.
- **Delete…** deletes the mail for everyone on your team that it was sent to. You cannot undo this.

## Write mail

- **On the Mac:** press <kbd>⌘N</kbd> in Mail, or click **New Message**.
- **On the iPhone or the iPad:** tap **New Message**.

Type a teammate's name, a group, a shared mailbox, or any email address. Choose the mailbox that the mail comes from at **From**.

When some recipients are outside your team, Mail tells you. Those people get the mail as ordinary email.

**Attach a file:** on the Mac, click **Attach** or drop a file on the window. On the iPhone and the iPad, tap **Attach**, then **Photos**, **Camera** or **File**.

**Options** has **Importance**, **Ask for a Response By…** and **Ask for Approval**.

**Send later:** click the arrow beside **Send**, and choose a time.

Mail saves a draft while you type, on all your devices.

## Reply and forward

Under a conversation is a box for a short reply. On the Mac, send it with <kbd>⌘</kbd> and <kbd>Return</kbd>.

| To do this | On the Mac | On the iPhone and the iPad |
| --- | --- | --- |
| Reply | <kbd>⌘R</kbd> | The reply box |
| Reply to everyone | <kbd>⇧⌘R</kbd> | **More**, then **Reply All** |
| Forward | <kbd>⇧⌘F</kbd> | **More**, then **Forward** |

A forward takes the attachments of the mail with it.

Some mail from outside asks for its answers at another address, as a form on a website does. The line under the sender's name then says **replies go to** that address, and your reply is addressed to it.

## If mail to the outside is not delivered

Mail shows what happened to a mail that you sent outside.

- "Still sending" means that the other server did not answer yet. Your server tries again.
- "Not delivered" shows the answer of the other server, such as an address that does not exist.

## Keep your mail in order

| To do this | On the Mac | On the iPhone and the iPad |
| --- | --- | --- |
| Archive | <kbd>⌃⌘A</kbd> | Swipe left, then **Archive** |
| Delete | <kbd>Delete</kbd> | Swipe left, then **Delete** |
| Mark as read or unread | <kbd>⇧⌘U</kbd> | Swipe right |
| Star | <kbd>⇧⌘L</kbd> | Touch and hold, then **Star** |
| Move to a folder, add a label | **More**, or drag to the sidebar | Touch and hold |

To make a folder or a label on the Mac, right-click the sidebar and choose **New Folder…** or **New Label…**. On the iPhone and the iPad, use the **More** menu of the mailboxes.

## Mail settings

On the Mac, click **Mail Settings** at the foot of Mail's sidebar. On the iPhone and the iPad, open **Settings**, then **Mail**.

The settings are: **Signatures**, **Templates**, **Rules**, **Out of Office**, **Forwarding**, **Folders & Labels**, **Delegates** and **Remote Images**.

## Shared mailboxes

A shared mailbox belongs to a group. Everyone in the group reads its mail and can reply from its address.

To show your teammates that you answer a mail, click **Claim**. When you are done, click **Mark Done**. Click **Let Go** to give the mail back.

## Tickets

A shared mailbox can work as a list of tickets. An Owner or an Admin turns tickets on for the mailbox. See [Shared mailboxes](/docs/administering/people-and-devices/#shared-mailboxes).

When a customer writes to the mailbox, the server makes a ticket with a number, such as SUPPORT-318. The customer sees ordinary email only.

**The states of a ticket:**

| State | What it means |
| --- | --- |
| **New** | A customer wrote, and nobody answered yet |
| **Open** | Someone works on it |
| **Waiting** | Your team answered, and waits for the customer |
| **Solved** | The work is done |

A reply to the customer sets the ticket to **Waiting**. When the customer writes again, the ticket opens again.

Above the list, the **Tickets** filter shows **All**, **Mine**, **New**, **Open**, **Waiting** or **Solved**.

**Work a ticket:**

1. Open the ticket, and click **Assign to Me**.
2. Set its **Priority**: Low, Normal, High or Urgent.
3. Reply to the customer in the box under the conversation.
4. When the work is done, set **Status** to **Solved**.

**Write a note for your team.** Above the reply box, change **Reply** to **Internal Note**. Only the people of the mailbox read a note. A note is never sent to the customer.

**Link a ticket to an issue.** Under **Reports**, click **Link an Issue…**, and find the issue by its key or its title. The issue then shows the customers who wait for it. See [Issues](/docs/using/issues/#customers-who-reported-an-issue).

## Discuss a mail with your team

Choose **Discuss in Chat**. Chat opens a conversation with the teammates on the mail, with a link to it.
