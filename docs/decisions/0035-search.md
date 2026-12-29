# 0035: Search: an index per org that narrows, and the store that decides

- **Date:** 2026-11-14
- **Status:** Decided. Aaron left the technical choices to Claude.
- **Spec sections:** 4.15, 6.1, 6.4, 8.1, 8.6

## Question

Phase 1 step 9 adds search: `coldline-search` on Tantivy, one index per org, an indexer that follows the event log from its own cursor, and every query filtered by the user's readable boundaries and implicit readers (4.15, 6.4). It also adds filters, saved and recent searches, and the data for the quick switcher (8.6). The test: property tests show that no result is ever returned to someone who cannot view it, including just after a grant is removed, and the index rebuilds from PostgreSQL. The spec does not say:

- where the cursor is kept, and what happens when the index and the log disagree;
- how changes that move access, such as moves, grants and inheritance switches, reach the index;
- what an index that is behind may show;
- how words are split and matched, and what the filters and limits are;
- where saved and recent searches live;
- what the quick switcher matches, and whether it works offline.

## Decision

**The index lives on the server's disk, one directory per org.** Each org's index is in `<search_dir>/<org id>/`, made readable only by the server's user, because it holds content in the clear. `search_dir` is a required setting, like `files_dir`. Each server node keeps its own indexes. The dedicated search nodes of 6.4 come with the hosted service.

**The cursor is committed with the documents.** Each Tantivy commit carries the schema version and the last event sequence number the documents reflect. After a crash the index resumes where its last commit left it. The index is removed and built again from PostgreSQL in these cases:

- its schema version is not the current one;
- it cannot be read;
- the events after its cursor have been dropped.

A build reads the log's head first, then every object page by page in one repeatable-read transaction, and commits at that head. What changed during the build is indexed again from the events.

**The indexer follows the log.** It is woken by the same `NOTIFY` as event fan-out, and it polls every 30 seconds in case a notification was lost or an org was added. For each batch of up to 1,000 events, it reads each object the events name as it is now. An object that is gone is removed. An event marked as possibly changing access in a subtree (decision 0009) has its whole subtree read again. This covers moves, grants, inheritance switches and attachments, which change the boundary and path of objects that have no events of their own.

**Each document holds** the object's:

- id, type, `acl_root`, owner and path;
- whether it is the org root;
- author (its creator) and modified time, to the microsecond;
- whether it is live, its lifecycle state, and whether it has attachments;
- title, and searchable text.

The title is the searchable plain-text field named `name` or `title`. The text is every other field the type marks `searchable`, read from records and lists of records too. Rich text is read as its plain text.

Implicit readers need no field of their own. A field's grants are stored grants (decision 0030), and an attachment's readers are entries at the attached object's boundary (decision 0031). So both appear in a person's boundaries, as any other grant does.

**A query runs in two steps, and only the second decides.**

1. The index narrows. It returns documents that match the words and filters and that meet one of these conditions:
   - their `acl_root` is a boundary where the person holds a live entry;
   - they are owned by the person;
   - they are the org root.

   The boundaries are read from PostgreSQL at query time. So a grant removed a moment ago narrows at once, and a grant change touches no index entries (4.15).
2. The store decides. Of the candidates, it keeps the objects the person can view now, as `coldline-authz` decides, as they read now. Each of those is then checked against the whole request again: its words (split by the index's own analyser), its state, its place and every filter. Snippets are cut from the text as it is now, never from the index.

An index that is behind can miss a result. It cannot show a wrong one: not something the person cannot view, not something in the trash, and not something whose matching words were removed.

**Words** are split at anything that is not a letter or digit, lowercased and stripped of accents. Words longer than 40 bytes are dropped. There is no stemming and there are no stop words, so search behaves the same in every language a team writes in.

**Matching and order:**

- Every word must match the title or the text.
- The last word may also match the start of a word, so results come as the person types.
- A title match weighs three times a text match.
- Results come best match first, or newest first.

**Filters:** type, within an object (a space or channel), author, modified from and before, has attachments, lifecycle state, and whether to include the trash. Titles only, for the switcher.

**Limits:** at most 500 characters and 32 words, 32 types or states, and 50 results a page. A page's `next` is a position in the index's order. If the index changes between pages, a result may move across a page boundary.

**The protocol:** `Session.search(request) -> (hits, next, more)`. Each hit carries the object without its body, its title, and its snippet as plain and highlighted segments.

**Saved and recent searches are private annotations on the org root** (8.1):

- `coldline.saved_search` is keyed by an id the client chooses. It holds a name and the query without its paging.
- `coldline.recent_searches` is one per person. It holds at most 20 queries, newest first; the client removes repeats.

They sync to the person's devices and to nobody else. A query's `within` is a reference, so saving a search within something the person cannot view is refused (decision 0027).

**The quick switcher** first matches what the device holds:

- the person's containers from the directory's navigation;
- active people;
- saved searches by name.

It matches each word whole and the last word as the start of a word, splitting and folding words as the index does. The folding is `coldline_model::search::words`, shared by client and server for Latin letters. When online, it adds titles the server finds, up to 20 entries in all. Offline, it shows what the device holds, and search says the server is needed.

## What waits, and for what

- Text extracted from PDF and Office files waits for the sandboxed converter in Phase 2. Until then, files are found by name.
- Messages and mail are searched once Chat and Mail declare their searchable fields. Document snapshot text comes with documents.
- The search box, filters and the switcher in the client are step 17.
- Asking questions from the switcher (8.6's Ask bar) comes later, with the AI gateway.

## Why

- **Access stays in one place.** The index narrows by boundary, as 4.15 asks, but it never decides. Every result passes the same `coldline-authz` check as every read. A bug in the index, or an index behind the log, can then only lose results, never leak them.
- **Checking each hit again costs little.** The store already reads each candidate for its title and snippet. Matching its current words and fields again is cheap. It is what makes "a stale index cannot show a wrong result" true for content as well as access.
- **The cursor in the commit** makes the documents and the cursor one atomic write. A separate cursor file or table could disagree with the index after a crash.
- **Re-reading subtrees** handles moves and access changes, which change many documents at once, with the same code as a rebuild. The events say which subtrees need it (decision 0009).
- **No stemming or stop words:** stemming is language-specific and surprising across languages, and prefix matching on the last word covers most of what it would give.

## Consequences

- Each org's index uses disk on the server. It is not backed up, because it can be built again. Building a large org's index takes time, and searches wait for the first build.
- Search needs the server. The device holds only what its scopes sync, so it cannot search the whole org.
- The tests check every query against PostgreSQL in Docker:
  - The examples cover words, filters, paging, snippets, the trash, a restricted space, a grant removed a moment ago, a disabled user, the background indexer and a rebuild.
  - A property test runs random histories: creating, editing, granting and revoking, inheritance switches, moves, trash and restore, attachments and group changes, with the index catching up only at random points. After every step, every result for every person must be something the store lets them view, live. When caught up, the results must be exactly what the store shows them. At the end, a rebuilt index must answer as the incrementally built one did.
  - Server and client tests cover the RPC, saved and recent searches, the switcher, and working offline.
  - The fuzz seed session calls `Session.search` (decision 0034).
