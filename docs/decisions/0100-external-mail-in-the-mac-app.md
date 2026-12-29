# 0100: External mail in the Mac app

- **Date:** 2026-11-21
- **Status:** Decided by Claude, delegated by Aaron; how delivery is shown decided by Aaron.
- **Spec sections:** 4.8, 6.8, 8.3
- **Plan:** Phase 2 step 6

## Question

Step 6 shows mail from and to outside in the Mac app, after the approved mockups (`phase-2-external-mail.png`, `phase-2-mixed-recipients.png`, `phase-2-quarantine.png`). Steps 4 and 5 keep everything the gateway finds on the server. These questions are left:

- How does the client name an external contact, which is not in the directory?
- How do a mailbox's people release or delete held mail, and how does the app list it?
- How is sanitised HTML shown in the app without letting it run or load anything?
- When do remote images load, and can a person trust a sender's domain?
- How much of each recipient's delivery does the conversation show?
- How does a person address someone outside?

## Decision

### Contacts reach the client

- **A new call, `Objects.contacts(ids)`,** returns each contact's id, address and name, for at most 1500 ids at once. The store answers it as it already did for the server: a member reads a contact they found by its address, or one named on an object they can view. Any other id is left out, as if it did not exist.
- **The client core keeps them** in a `contacts` table in the device's encrypted database (migration 12), since a contact's address and name never change. `Account::contacts` answers from it, and asks the server only for ids it does not hold. An id the server leaves out is asked again next time, since the person may come to read it.
- **The app asks for them together.** Mail's environment names every principal on screen. When the directory does not know an id, it asks for it, and all the ids asked for while a screen is drawn go in one call. Until the answer comes, the name is "Someone". A contact is shown by its name, or its address when it has none, and is marked outside.

### Held mail in the app

- **Held mail has its own list,** the Quarantine, in the mailboxes after Trash. It is shown while something is held, and while it is chosen. A held item is in no mail list (decision 0098), so the core keeps the items apart and lists them with `mail_quarantine`, one row per item, each row marked with why it was held: Failed DMARC, Likely spam, or Not checked.
- **It is read as plain text,** in the reading pane only, with why it was held, its checks and spam score, and its files' names, which do not open. Its links are not links. It does not open in a message window.
- **Released** is the existing `coldline.mail.released`, now set through Mail's action `held.release`.
- **Deleted** is a new shared, audited annotation, `coldline.mail.discarded`, set through `held.delete`. The store moves the item to the trash at once, as it does to mail left in quarantine for 30 days, so it is gone for every one of the mailbox's people. Both actions refuse an item that is not held, or that was released, and mail the person sent. A discarded mark cannot be cleared.
- **Malware is never held.** The gateway refuses it in the session (decision 0098), so the mockup's malware case is not built. The three reasons are those the gateway holds for: the sender failed the checks of the domain it claims (`forged`), it scored as spam, or the checks could not run (`failed`).

### HTML, shown safely

- **The HTML is the server's sanitised copy** (decision 0098), read through `Account::mail_html`, at most 8 MiB.
- **The app does not trust it again blindly.** It parses the HTML with `DOMParser`, where nothing in it runs or loads, and copies it node by node into a shadow root of its own. The copy drops what can run, load or submit: scripts, styles, frames, objects, forms and their controls, SVG and MathML, media, `link`, `meta` and `base`, and every `on…` attribute. It keeps links only to `https`, `http` and `mailto`.
- **Inline styles are applied one property at a time** through the CSS object model. The app's content security policy refuses `style` attributes and inline styles, and keeps doing so. An `iframe` with `srcdoc` would inherit that policy and lose the sender's styles, and loosening the policy for the whole app to show mail is worse.
- **The shadow root** keeps the sender's styles and the app's apart. It inherits the reading pane's font and colour.
- **A link opens outside the app,** through the environment's `openLink`, as a link in Chat does.
- **An inline image** (`coldline-attachment:N`) shows from the item's Nth attachment, through the blob scheme.

### Remote images

- **They are held back** until the person asks, with the mockup's banner: Load images, or Always for the sender's domain.
- **Loaded,** each image comes through `coldline-blob://localhost/<account>/mail-image/<item>/<hex url>`. The app's handler asks the server's `Previews.mailImage`, which fetches only the `https` images the item names, never from a private address (decision 0098). Nothing is kept on the device.
- **Always for a domain** is the person's own annotation, `coldline.mail.images`, on the Mail container, keyed by the domain and set through `images.always` and `images.ask`. It is private, as Mail's other settings are. Mail's settings list the domains as `images`.

### Delivery: shown only when it is wrong

- **Decided by Aaron:** as in Apple Mail, nothing shows once mail is delivered.
- **While a recipient is being tried again,** a quiet line under the item says "Still sending to X; trying again at HH:MM". `coldline.mail.outgoing` gains `next`, the time of the next try, which the platform writes for each recipient still waiting.
- **When a recipient fails,** a red banner names the address and gives the other server's reply. For an address that bounced again and again, which is not tried (decision 0099), the banner says so.
- **The row in the list** of a conversation with mail that failed to reach someone shows a "Not delivered" mark.
- **Bounces** are already items in the conversation (decision 0099), from the reporting server's contact, and show as any mail from outside does.

### Addressing someone outside

- **An email address can be typed** in To, Cc and Bcc, in forwarding, and in a rule's senders. The field offers it first, marked "Outside your team, by email", unless someone in the directory has that name. A chosen address is an amber Outside chip. Delegates are members only, so their field takes no addresses.
- **The core takes an address** wherever it takes a principal for mail, normalises it, and finds or makes its contact (decision 0096).
- **The mixed-recipients warning** shows in the compose window while mail goes both to the team and outside, naming who is outside (spec 8.3).

## Why

- **A call for contacts** keeps them out of the directory (decision 0096), which every member holds in full, while still letting the client name the ones it sees.
- **Copying into a shadow root** keeps the strict content policy, and checks the HTML again on the device, so a fault in the server's sanitiser is not enough to run anything.
- **Deleting held mail at once,** for everyone, matches what the 30-day expiry does already. Mail that one person decides is junk is junk for the mailbox.
- **Showing delivery only when it is wrong** is what Mac users know from Apple Mail, and keeps the conversation quiet.

## Consequences

- The fixture org (step 16) plays mail from outside, held mail and a bounce.
- The admin console's quarantine view (spec 10.1) lists every mailbox's held mail; until then, each mailbox's people decide.
- iPhone and iPad (Phase 3) reuse the same components.
