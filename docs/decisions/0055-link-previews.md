# 0055: Link previews

- **Date:** 2026-11-16
- **Status:** Decided by Claude; Aaron left the technical choices of Phase 1 to Claude. Phase 1 step 13, piece 4.
- **Spec sections:** 8.1, 10.2

## Question

Spec 8.1 says links to Coldline objects show a preview built from what the viewer may see, and that external links are previewed by the server, never the client, so that recipients' addresses are not exposed. Org policy can turn external previews off (10.2, on by default). The plan's open question for step 13 was whether the server fetches pages itself, limited to public addresses with size and time limits, or in a separate sandboxed process. Piece 4 must settle:

- where an internal preview comes from, and who it is built for;
- how the server fetches a page without becoming a way into its own network;
- how a page and its image are read, since both come from anywhere;
- what is kept, for how long, and by whom;
- how the client shows a preview's image without fetching it.

## Decision

### Links to Coldline objects

- **A `coldline:<id>` link (0027) is previewed on the reader's device.** The preview uses the copy the device holds, with the reader's pending changes shown. Otherwise it uses the server's answer to `objects.get` for the reader, which refuses what they may not view.
- **A link to something the reader may not view is "unavailable"**, the same as one to nothing. It tells them nothing about the object.
- **The preview names the nearest place in the reader's navigation that holds the object**, such as its channel or space.
- **Nothing is kept beyond the object's own copy.** A preview never outlives the reader's access, and it is built for each reader, never stored in the message.

### External links: the fetcher

- **The server fetches the page in its own process.** The fetcher reaches only public addresses:
  - `http` and `https` only, on ports 80 and 443 only;
  - no user name or password in the address;
  - no host that is not public: a bare name, `localhost`, or names ending in `.local`, `.internal`, `.lan` and similar;
  - every address a name resolves to must be public, or the name is refused. The check runs in the resolver the connection uses, so it also covers redirects and names that change what they resolve to.
- **"Public"** excludes, for IPv4:
  - loopback, private, shared and link-local ranges, including cloud metadata;
  - the protocol, documentation and benchmarking ranges;
  - multicast and reserved ranges.

  For IPv6 it excludes:
  - unspecified, loopback and multicast;
  - unique-local, link-local and site-local;
  - Teredo, documentation, ORCHID and discard;
  - anything outside global unicast;
  - an IPv4 address that is not public, carried inside IPv6 by mapping, NAT64 or 6to4.
- **Limits:**
  - at most 3 redirects;
  - at most 512 KiB of a page, whose head is near its start;
  - at most 4 MiB of an image;
  - 3 seconds to connect, and 8 seconds for the whole fetch, page and image together;
  - 16 fetches at once across the server; others wait their turn.
- **The request says little.** It sends no cookies or credentials, names no org and no version (the user agent is `Coldline link preview`), and asks for no compression.
- **A page is read by a small scanner of its head, not an HTML parser.**
  - It reads tags in order, skips comments, scripts and styles, and stops at the body.
  - It takes the title, description, site name and image from Open Graph, then Twitter, then the page's own `title` and `description`.
  - It decodes character references, collapses white space, drops control characters and characters that reorder or hide text, and caps each field: title 300 characters, description 1,000, site name 100.
  - It never fails. A page with no title has nothing to show.
  - It is fuzzed (`preview_head`).
- **A page is read as UTF-8**, or as Latin-1 when its media type says so.
- **An image is decoded within limits and encoded again** by the file service's thumbnailer (0031), at most 512 pixels on its longer side, as PNG or JPEG. No byte of the site's image reaches a client.
- **Why in-process:** a separate sandboxed process was the alternative. The fetcher's risky parts are already confined:
  - the network check is made on every address before connecting;
  - the scanner is small and fuzzed;
  - images are decoded by the thumbnailer the file service already runs, with the same limits, on input anyone in the org can upload.

  A separate process would add deployment and supervision for little further gain. Spec 6.4's sandboxed converter, in Phase 2, is the place for formats that need native code.

### What is kept

- **The server keeps what it fetched for the org's members**, by address without its fragment, so one address is fetched once for everyone.
  - A preview is used for a day, and an address with nothing to show is tried again after an hour.
  - Rows are pruned after seven days by the daily job that prunes mutation results.
  - Only public web content is kept, never who asked.
- **The client keeps what the server gave in its encrypted database**, for the same times, so previews show offline and redraws ask nothing.
- **The policy:**
  - `orgs.external_previews` is on by default. Only an Owner or Admin changes it, and the change is audited.
  - Turning it off forgets every preview the server kept, and the server answers `off`.
  - A device forgets its own kept previews when it next hears `off`. Until then, for at most a day, it may still show one it kept.
  - Like the space-creation policy, it has no protocol call yet: the admin console sets it.

### The protocol

- **`Session.previews` gives `Previews`, with one method, `external(url)`.** It answers:
  - `found`: the address after redirects, the site name, title and description, and the image, re-encoded, with its media type and its original size, for its shape;
  - `none`;
  - or `off`.
- **A request that is not an `http` or `https` address of at most 2,048 bytes fails the call.** An address the fetcher may not reach answers `none`, so a probe learns nothing.

### The client

- **One call, `link_preview(link)`, for both kinds of link.** It answers `object` (with its place), `unavailable`, `external`, `nothing` or `off`.
- **Offline, it answers from what the device kept**, and otherwise fails as offline.
- **A preview's image is served by the app's `coldline-blob://` scheme**, at `/<account>/link-preview/<key>`, where the key is the SHA-256 of the link. The web view's content security policy stays as it is: no `data:` images and no outside hosts. `previewImageUrl` in `@coldline/bridge` makes these URLs.

## Why

- **Building internal previews on the reader's device** is the only way they show exactly what the reader may see. The server already refuses what they may not.
- **Checking in the resolver** rather than on the address as written stops a name that resolves to a private address, and a redirect to one. Refusing a name when any of its addresses is private leaves no choice for the connection to make.
- **Keeping previews for the org** means a link posted in a busy channel is fetched once. The site sees the server's address once, not every reader's address.
- **Re-encoding images** means a client never decodes bytes from an outside site, only from the server's thumbnailer.

## Consequences

- **Spec:** 8.1 gains how previews are built, fetched and kept. 10.2's policy row points here.
- **Store:** `external_previews` and `set_external_previews`, and `cached_preview` and `keep_preview` over a new `link_previews` table, pruned daily.
- **Server:** a `previews` module, with the address rules, the head scanner and the fetcher, and the `Previews` RPC. A fuzz target, `preview_head`, is added to the weekly run.
- **Proto, additive:** `Session.previews`, `Previews.external`, and the `LinkPreview` and `ExternalPreview` structs.
- **Client:** `link_preview` and `preview_image`, the local store's sixth migration, the Tauri command, the `coldline-blob://` route, and `previewImageUrl`.
- **Tests:**
  - the address rules, the scanner, and fetching from a local site through redirects, charsets and size limits, with a fetcher allowed loopback for the test only, and the real fetcher refusing it;
  - the policy and the cache, on PostgreSQL;
  - the RPC on a real server;
  - the client against a real server: internal previews held, fetched and refused; external ones kept with their image and shown offline; and the policy turned off.
