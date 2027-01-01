# 0201: Public documents

- **Date:** 2027-01-01
- **Status:** Decided by Aaron, who approved the Mac's screens and the public page as drawn (`spikes/6-native-mac/evidence`: `document-*`, `admin-*-public-pages`, `web-public-page*`). The technical choices are Claude's, under Aaron's standing delegation.
- **Spec sections:** 2.4, 4.8, 8.4, 10.2
- **Changes:** spec 2.4, which put world-readable publishing off and expected it to be a grant to a public principal.

## Question

Some documents are meant for people outside the org. How can anyone read one at a web address, without opening a way into the workspace?

## Decision

- **Publishing makes a copy.** It holds the document's text and images as they are at that moment, and nothing else. The public page is made from the copy. The document gets no new grant, and there is no public principal.
- **The copy stays as it was published** until someone presses Update. Docs says when the document has changed since.
- **The person publishing sees the page first,** as its readers will. Comments, suggestions not yet accepted, versions and cursors are never in it. A link to something in the org becomes plain text, and a mention becomes the name as plain text. The preview points out each of these.
- **The address cannot be guessed,** and search engines are asked not to list the page. Unpublishing removes the page and its copy; so does putting the document in the trash. Published again, it has a new address.
- **Nobody may publish until an Owner turns it on** for the org (10.2). Then anyone who holds `manage` on a document may publish it. Publishing, updating and unpublishing are audited, and Admin lists every public page.
- **Everyone who can see the document sees that it is public,** in a bar over it.
- **The page names the org and the date** it was published, not its author, and says that it was published with Scribant.
- **Public pages have a host name of their own,** on the usual web port. They share no origin with the server's own address.

## Why

- A grant to the public would reach the live object, with half-made edits, comments and history behind one check. A copy leaves a stranger nothing else to ask for.
- Port 8443, which our own server uses, is blocked on some office networks.

## Consequences

- The server answers people with no device for the first time. Those requests are limited in rate, run no script, and reach only published copies. What reads them is fuzzed.
- Unpublishing cannot take back a copy that someone has already made. The app says so.
