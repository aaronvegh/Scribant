# Scribant Platform Specification

Aaron Vegh · exported from the Claude doc on 2026-11-12. This file is now the master copy: change the spec here, in the same pull request as the code it affects.

## About this document

This is the master specification for Scribant: the decisions made so far, and an outline of what each part of the system must define. It is a working draft. Every section is now written in full. Proposals not yet confirmed are described as proposed, and remaining questions are listed in section 12.

- **Status:** full draft. Decisions Aaron has confirmed are marked **Decided**; everything else is a proposal until confirmed.
- **Organization:** product first, then security, then architecture from the core outward (object model, protocol, server, SDK, applications, clients), then operations and roadmap.
- **Conventions:** "org" means one Scribant organization (one tenant). "Instance" means one running Scribant server deployment, which may host one or many orgs. "Device" means one installed client with its own key pair.
- **Decision log:** open questions and settled decisions are tracked in the last section.
- **The name:** **Decided (2026-12-27, Aaron):** the product is Scribant: Latin for “let them write”, with an ant in it ([0195](decisions/0195-the-name-scribant.md)). It was first called Coldline. The code has the name too, in crates, commands, images and settings; the identifiers stored data depends on say `coldline` and never change ([0164](decisions/0164-renaming-the-code.md), [0196](decisions/0196-one-name-everywhere.md)). Its site is scribant.app.

## 1. Product overview

Scribant is a secure, self-contained workspace for small software teams, where the team can also build its own applications. Chat, mail, files, documents, calls and the team's custom apps share one identity, one permission system and one audit trail, inside a closed perimeter. An integrated assistant helps people find things, get work done and build new apps by describing them. Scribant ships as native apps for Apple platforms first, and can be hosted by us or self-hosted with Docker.

### 1.1 Vision

- **A platform for the team's own applications.** The SDK (section 7) lets a team build the tools it needs (trackers, request forms, runbooks, CRMs, dashboards) inside the same secure workspace, with the same permissions, search and audit as everything else. 
- **An assistant built into the workspace.** An integrated LLM answers questions across everything the person can see, summarises and drafts, carries out tasks, and builds and deploys new applications from a description, always within the person's own permissions (7.10, 8.9).
- **Security a team of two gets by default,** with nobody to configure it: device keys instead of passwords, a closed perimeter, and admins who can't read private conversations.
- **One coherent workspace** instead of five subscriptions glued together (chat, docs, video, a ticket tool, a spreadsheet pretending to be a database).
- **Native apps that look and behave beautifully** on each platform, with a design language and component library treated as a first-class part of the product (9.2).
- **Built for developers:** git and CI in the conversation, an SDK for the team's own tools, and open source code they can read and run.

### 1.2 Who it is for

- **Decided:** small software teams first, from 2 people, growing with them to a few hundred.
- **Decided:** the server is built to be solid at 50 people and is tested to 200 ([0173](decisions/0173-stabilisation-and-a-lighter-process.md)). A load test holds it there (`crates/scribant-server/tests/load`). The real server and a real PostgreSQL serve 200 people, each enrolled on a device of their own, all connected at once: 40 run the client core, and the rest are light devices that sign in, sync the same scopes and act through the same calls but keep nothing. For three minutes each acts every 10 seconds on average. They post in their team's channel, in #home and in #random, write directly, mark read, send and read mail, file, move and comment on issues, edit their team's document, search, and now and then restart or reconnect. It fails on any error or refusal, on the server waiting for a database connection, on a presence watch never answered, and when, at the 95th percentile, a change takes over 3 seconds to be answered, a message over 3 seconds to reach another member's device, or a presence watch over 3 seconds, or over 30 seconds at the moment every device watches at once, as after a restart. CI runs it on `main` after a change to the server and every night, on a build optimised as the release is, since a debug server's times are not the server's, and with its CI machine to itself, since a job beside it is timed too.
- Typical first customers: startups, agencies and consultancies, studios, and internal development teams who want their own space outside the company's main tools.
- Early adopters are developers who like to self-host; the paying majority will use the hosted service.
- **Decided:** government and public-sector customers are not a target for now. Features that only they need (freedom-of-information cases, records declaration, regulatory reporting) have been removed from the first version.

### 1.3 How it is offered

- **Decided:** hosted by us, or self-hosted with Docker (6.9).
- **Decided:** open source under the AGPL. Revenue comes from the hosted service and paid support (10.5). **Decided:** no outside contributions for now: anyone may read and fork the code, but outside pull requests are not merged. A Developer Certificate of Origin, with an App Store permission added to the licence, is the planned next step ([0024](decisions/0024-contribution-terms.md)). **Decided (2026-12-04, Aaron):** the repository goes public in Phase 4, once 0024's conditions are met and the code is renamed ([0162](decisions/0162-phase-4-plan-approved.md)). **Decided (2026-12-28, Aaron):** the public repository is a fresh one. Work goes on in a private one, and each release's source is published from it, without what is internal ([0197](decisions/0197-a-public-copy-of-the-source.md)).
- **Decided:** native apps only, with no web client (9.1). **Apple platforms first:** macOS, iOS and iPadOS. Windows, Linux and Android follow later.
- **Decided:** the assistant uses a pluggable model provider. The hosted service uses a frontier model through an API; self-hosted teams can choose any provider or a local model (6.13).
- A team can start hosted and move to self-hosting later, or the other way round, using the org export (6.11).

### 1.4 Positioning

| Alternative a small team uses today | Where Scribant wins | Where it has to catch up |
| --- | --- | --- |
| Basecamp | Real-time chat, mail and calls in one place; custom apps through the SDK and the assistant; a built-in assistant; native apps; open source and self-hostable; developer integrations | Basecamp's opinionated project structure (to-dos, card tables, schedules, check-ins) works out of the box; matched by the first-party Projects app (8.10); simple flat pricing; a long track record |
| Slack, Microsoft Teams, Google Chat | One workspace for chat, mail, docs and custom apps; device keys and a closed perimeter by default; open source; self-hostable | Integrations ecosystem, polish, brand familiarity |
| Discord (used by many small teams) | Built for work: permissions, audit, mail, documents, retention | Free, familiar, great voice |
| Zulip, Mattermost, Rocket.Chat | One coherent model across every app, not chat with add-ons; native apps; the assistant and app building | Maturity, existing communities, platform coverage beyond Apple |
| Element and Matrix | Simpler to run; integrated documents, mail, SDK and assistant | Federation between organizations; end-to-end encryption |
| Notion, Airtable, simple ticket tools | Apps live inside the same secure workspace, with the same permissions and search, and can be built by describing them | Breadth of templates and views |

**The pitch:** your team's whole working day, and the tools you build for it, in one fast, native, secure app with an assistant that knows your work. Host it yourself if you like.

To do: verify competitors' current features and prices before using this table externally.

### 1.5 Components

- Chat (8.2) and internal mail (8.3), with an SMTP gateway for mail with the outside world (6.8)
- Files and collaborative documents (8.4)
- Calls and meetings (8.5)
- The plugin SDK, for the team's own applications (section 7)
- The assistant, in the workspace and as an app builder (7.10, 8.9)
- Developer integrations: git hosting, CI and incident notifications, code-aware messages (8.7)

### 1.6 Product principles

- **Secure by default:** every setting starts safe, and anything that weakens security is labelled and audited (10.2).
- **One model:** every app, built-in or custom, is objects, roles and events on the same platform. Nothing has a private side door (4.1, 7.8).
- **The assistant is a user, not a superuser:** it sees and does only what the person it works for could, and every action it takes is audited (8.9).
- **Look and feel is a feature:** a design language, a component library and performance budgets are settled early and enforced (9.2, 9.4).
- **The server enforces; clients render:** clients hold no security logic (9.1).
- **Works offline:** whatever is cached stays readable, and anything typed is kept until it can be sent (5.7, 5.11).
- **Five-minute start:** hosted sign-up, or `docker compose up` for self-hosting (6.9).
- **Open:** AGPL code, a documented export, no lock-in (6.11).

## 2. Security model

The server is trusted. Scribant's security comes from six mechanisms working together: a closed perimeter, device-bound keys, one permission system, admins kept away from content, complete auditing, and control over where data lives. This section summarises each one. The detail is in the sections referenced.

### 2.1 Trust model

- **Decided:** the server can read org data, which makes search, server-side plugins, compliance and account recovery possible. There is no end-to-end encryption.
- The trust boundary is the org's own instance (self-hosted) or our operations (hosted). Hosted orgs are protected from us by per-org keys, audit and, later, customer-managed keys (6.5).

### 2.2 Identity and accounts

- **Decided:** a separate account per org. Admins invite users by email or invite link (10.3).
- **Decided:** instances don't federate. Mail to and from other organizations goes through the SMTP gateway (6.8).

### 2.3 Device keys instead of passwords

- **Decided:** one key pair per device, per org: ECDSA P-256 in secure hardware where available. It can be used once the device has been unlocked after starting up; Scribant has no lock of its own and relies on the device's lock screen (5.3). A person can have any number of devices (for example a Mac, an iPhone and an iPad), and each device has its own key. Admins see every person's devices (name, platform, key type, last seen) and can revoke any single device without affecting the others. People can revoke their own devices too. Org policy can cap the number of devices per person (10.2).
- Each connection signs a fresh server challenge. There are no passwords or long-lived tokens to steal (5.3).
- Enrolment needs a single-use code or approval from an existing device. Org policy can also require an admin's approval and hardware keys (10.2).
- **Decided:** account recovery is done by an admin, who enrols a new device key after verifying who the user is. Old keys are revoked, and the action is audited.

### 2.4 The perimeter

- Only enrolled devices of the org's users can connect. Most people outside the org reach the team by email (6.8).
- **Decided (2027-01-01, Aaron), not yet built:** an **external user** is a person outside the org whom an Owner or Admin has invited to shared channels (8.2). They enrol a device as everyone does, are marked as external everywhere, and reach those channels and their own direct conversations, and nothing else ([0202](decisions/0202-external-users.md)).
- Mail from outside always carries an External label that can't be imitated (6.8, 8.3).
- **Decided (2027-01-01, Aaron), not yet built:** a document can be published for anyone to read at a web address (8.4). The public page is made from a copy of the document. The document itself is never opened to anyone outside, and no grant is ever made to the public ([0201](decisions/0201-public-documents.md)).

### 2.5 Encryption

- In transit: TLS 1.3, with the org's key pinned at enrolment (5.2).
- At rest: encrypted storage everywhere, plus per-org keys for files, documents and recordings, with a master key held in a KMS or HSM (6.5).
- On devices: an encrypted local database and cache (5.11). Push payloads carry no content (5.10).

### 2.6 Authorization

- Role-based grants on a single containment tree, with no deny rules. One check, `can()`, in one place (section 4).
- Org admins cannot read content without an audited emergency grant (4.11). Plugins are capped by scopes (4.13).

### 2.7 Audit

- Every write, every permission change, every admin action, every plugin action and every sensitive read is recorded.
- The log is append-only, hash-chained, retained by policy, and can be streamed to a SIEM (6.12).

### 2.8 Threat model

| Threat | Mitigations | What remains |
| --- | --- | --- |
| Phishing and impersonation by mail | Closed perimeter. Internal senders are verified devices. External mail is labelled and checked for SPF, DKIM and DMARC (6.8) | External mail can still deceive a careless reader; the label makes it obvious |
| Stolen password or token | There are none: device keys and per-connection challenges (5.3) | — |
| Lost or stolen device | Key in secure hardware, unusable until the device is unlocked after starting up; the device's lock screen; encrypted local store; remote revocation and wipe; wipe after 30 days without connecting (5.11) | Anyone holding the device while it is unlocked can use Scribant as its owner until the device is revoked; data already on the device before revocation |
| Malicious or careless insider | Least-privilege grants, no escalation through sharing, audit of sensitive reads, classification labels | An insider can still copy what they are allowed to see |
| Rogue administrator | No content access by default; emergency access is audited and notifies container Managers (a second approver is optional); audit is hash-chained and insert-only (4.11, 6.12) | An admin acting alone where no second approver is required; database-level access on self-hosted servers |
| Malicious or buggy plugin | Signed packages, approved scopes, WebAssembly sandbox, resource limits, every action audited (6.6, 7.6) | Misuse of the scopes an admin approved |
| Hostile file or message content | Parsers and converters sandboxed and fuzzed; HTML sanitised; remote images proxied; malware scanning (6.4, 6.8) | Zero-day exploits in third-party parsers |
| Server breach | Per-org isolation, encryption at rest, master key outside the server, no content in logs (6.5) | An attacker with full control of a running server can read data it holds; this is the trusted-server trade-off |
| Us, as the hosting operator | Per-org keys, audit visible to the customer, customer-managed keys later, and the option to self-host, AGPL source and reproducible builds (9.5) | Trust in our operations, backed by contracts and certifications (10.5) |
| Push services (Apple, Google) | Payloads carry no content; the device fetches content itself (5.10) | Metadata: that a device was notified, and when |
| Supply chain | Dependency audits, SBOMs, signed releases, reproducible builds (10.5) | Compromise of an upstream dependency before it is detected |
| Prompt injection through the assistant | The assistant only has the person's own access; external content is marked untrusted; writes need confirmation; it cannot change permissions or install plugins (8.9) | A person confirming a harmful action without reading it |
| Content sent to a model provider | Only per-request context, filtered by permissions; excluded spaces never sent; no-training terms on hosted; local models possible on self-hosted (6.13) | Trust in the chosen provider's handling of request data |

## 3. Architecture overview

Scribant is a client-server system built in layers. Thin clients share one Rust core. A single server hosts every application on a core platform: objects, permissions, events, search and audit. Media, push and internet mail are handled by companion services at the edge.

![Scribant architecture · clients, server layers, storage, companion services](images/architecture.png)

Each layer talks only to the one beneath it. Built-in apps and org plugins use the same SDK, and nothing reaches storage except through the core platform, which is where permissions and audit are enforced.

### 3.1 Layers

1. **Clients:** UI plus the shared Rust core (section 9).
2. **Edge services in the server:** sync gateway, identity and devices, media signalling (section 5).
3. **Applications:** built-in apps, org plugins, the assistant and its AI gateway, SMTP gateway (sections 6.13, 7 and 8).
4. **SDK:** the only interface applications use (section 7).
5. **Core platform:** object model, permissions, event log, search, audit (section 4).
6. **Storage:** PostgreSQL, object storage, search index (section 6).

### 3.2 Companion services

- LiveKit SFU for call media.
- Apple and Google push, reached through our push relay, sending content-free wake-ups only (5.10).
- Internet mail, reached only through the SMTP gateway. LLM providers (an external API or a local model), reached only through the AI gateway (6.13).

### 3.3 Architectural rules

- One permission check, in the core platform, for every read and write.
- Every change goes through the event log, which drives sync, plugins and audit.
- No application, including the built-in ones, has privileged access around the SDK.

## 4. Core object model and permissions

Every piece of org data is an object of a registered type. It sits in exactly one place in a containment tree, and it is protected by role-based grants that inherit down that tree. Chat, mail, documents and plugin records all follow the same rules: there is one model, one permission check and one audit trail.

### 4.1 Design principles

- **Decided:** every object has exactly one parent, so the org is a tree. Other relationships are links, and a link never grants access.
- **Decided:** permissions are role-based. A grant only ever adds access. There are no deny rules. Access is restricted by stopping inheritance at a container.
- **Decided:** org administrators cannot read content by default. Reading content requires a grant, or an audited emergency-access action.
- The server is the only place where permissions are enforced. Clients only display what they have been sent.
- Every permission change is an audited event.
- Built-in apps get no special treatment: they register types and roles through the same SDK as plugins.

### 4.2 Objects

An object is an envelope with a fixed set of fields that the platform manages, plus a body whose shape is defined by the object's type.

**Identity**

- Object ids are UUIDv7, ordered by creation time, which suits indexes and sync. **Decided:** the client generates the id of an object it creates, so that offline creates work (5.7). Ids are unique within their org; the server refuses an id that is not a UUIDv7 or is already used in the org, and objects are keyed by (org, id), so a collision with another org neither fails nor reveals anything ([0010](decisions/0010-protocol-and-sign-in.md)).
- Type names are namespaced and versioned: `coldline.chat.message@1`, `coldline.docs.document@2`, `acme.helpdesk.ticket@3`.
- The `coldline.` namespace is reserved for built-in types. Each plugin gets its own namespace from its signed manifest.

**Envelope fields**

| Field | Type | Set by | Meaning |
| --- | --- | --- | --- |
| id | UUIDv7 | Client, checked by the server | Permanent identity |
| type | Type name and version | Creator | Selects the schema, capabilities and verbs |
| parent | Object id | Creator; changed by a move | The one container this object lives in |
| version | Integer | Server | Goes up by 1 on every committed change |
| created\_at / created\_by | Timestamp / principal | Server | Who created the object, and when |
| modified\_at / modified\_by | Timestamp / principal | Server | Who last changed it, and when |
| owner | Principal | Creator; transferable | Accountable person; holds the Owner role. **Decided:** the creator, unless they name another active user ([0008](decisions/0008-access-rules.md)) |
| inherits | Boolean | Manager | Whether grants flow down from the parent (default true; containers only) |
| retention\_class | Reference | Inherited or set | Which retention policy applies |
| classification | Label, optional | Manager | For example Internal or Confidential (policy hooks come later) |
| state | Live, trashed or purged | Server | Lifecycle state (4.7) |
| legal\_hold | Boolean | Owner or Admin | Blocks purging |
| body | Typed fields | Writers | Content, validated against the type's schema |

The root of every org is a single object of type `coldline.org`.

### 4.3 The containment tree

Every object except the org root has exactly one parent. The tree decides inherited permissions, default retention, what happens on deletion, and where an object appears in the client.

**Typical shape**

- Org
  - Space (a team, department or project)
    - Channel → messages → thread replies
    - Folder → subfolders, files, documents
    - Plugin containers (for example a help desk queue → tickets)
  - Mail container → mailboxes and mail items (8.3)
  - Direct conversations → messages

**Rules**

- Each type declares which types it can contain. **Decided:** a type can also declare the containers it can live in (`parents`), naming built-in types or types in its own namespace; the registry merges both sides. This is how a plugin type is placed in a space ([0007](decisions/0007-skeleton-sequencing.md)). The server rejects any other parent.
- Moving an object changes its parent. **Decided:** the mover needs `delete` on the object and `create_child` on the new parent ([0008](decisions/0008-access-rules.md)). Inherited permissions are recomputed. Direct grants on the object stay.
- Deleting a container moves its whole subtree to the trash together (4.7).
- To show an object somewhere else, use a link (4.5), not a second parent.
- Tree depth is limited (for example to 32 levels) so that permission checks have a known maximum cost.

### 4.4 Types and schemas

A type is a declaration registered with the server, by the platform or by a plugin. It defines the body's fields, what the object can do, and any permission verbs the type adds. Types are declared in the plugin manifest and loaded at runtime. Cap'n Proto describes the wire format, not object types.

**Field kinds**

- Scalar: text, number (integer or decimal), boolean, date, datetime, duration.
- Rich: rich text (stored as a structured document), markdown. **Decided by Spike 3:** rich text is stored as a Tiptap (ProseMirror) document in a CRDT, so its structure follows Tiptap's schema ([0013](decisions/0013-collaborative-editing.md)). **Decided:** a `rich_text` field holds a Scribant Rich Text document (8.1), checked node by node by `scribant_model::rich_text`, with an optional `max` up to 40,000 characters; it can be searchable but not a column ([0027](decisions/0027-coldline-rich-text.md)).
- Choice: enum (a fixed set of options) and tags.
- References: to another object (the target type can be restricted), to a principal, or to a file.
- Compound: a list of any of these; an embedded record (a group of fields).
- Per field: required, default value, validation (length, range, pattern), searchable, and "stored as a database column" (indexed and sortable).
- **Decided:** a top-level principal field, or a list of them, may declare `grants = "<role>"`, giving each principal in it that role on the object (4.12). The role must apply to the type and be a `coldline.*` role or the namespace's own, never Owner; such a field has no default and names each principal once. `hidden = true` hides a granting field (Bcc); it cannot be a column or belong to a container type ([0030](decisions/0030-implicit-grants.md)).
- **Decided:** a top-level `ref` field may declare `passes_attachments = true`: the writer may attach the files the object it names attaches without `share` on them, while they can view it, as a forward carries what it forwards (4.5, [0077](decisions/0077-a-forward-carries-its-attachments.md)).
- **Decided:** a built-in type may declare a top-level field `system = true`, with no default and no grant. Only the platform writes it, never a create or update; a file's size, hash and version are system fields, written by the store when an upload finishes ([0031](decisions/0031-files.md)).

**Capabilities**

- `container`: which types it may hold.
- `versioned`: `full` keeps every version, `edits` keeps an edit log, `none` keeps neither.
- `collaborative`: the body is CRDT state edited live (documents). **Decided:** the content is a collaborative document kept beside the object, whose body holds its other fields. Only Scribant's own types may declare it, and such a type is not a container ([0107](decisions/0107-document-sessions-and-storage.md)).
- `commentable`: can hold comment threads.
- `lifecycle`: an optional set of named states and allowed transitions, such as open → in progress → closed.

**Custom verbs and roles**

- A type can add verbs, such as `ticket.assign` or `mail.send_external`, and supply roles that include them (4.9). **Decided:** a manifest declares a role as `[role."acme.helpdesk.agent"]` with `verbs` and optional `types`, in the plugin's own namespace ([0008](decisions/0008-access-rules.md)).
- A type can turn off the author grant (4.12) with `capabilities = { author_grant = false }` ([0008](decisions/0008-access-rules.md)).
- A type can be numbered with `capabilities = { numbered = "<field>" }`, naming a system integer field. The store fills it as it makes each object: one more than the highest among the object's siblings of its type, under a lock on the parent, so numbers are never shared or reused. Issues are numbered this way ([0104](decisions/0104-the-issues-app.md)).

**Annotation kinds**

- **Decided:** a manifest declares kinds of annotation (8.1) beside its types, as `[annotation."acme.reaction"]`, in its own namespace. `shared` is required; `per` is `person` (the default) or `object`; `keyed` allows several per holder; `on` lists the types it may annotate (any type if left out); a shared kind names the `verb` it needs, `comment` by default, and a custom verb needs `on` types that declare it. `fields` describe the value, checked like a body, at most 256 KiB. A kind is registered once; a changed kind needs a new name ([0028](decisions/0028-annotations.md)).
- **Decided:** a kind that belongs to an app and is held by each person may name one of its datetime fields as `due`. Setting an annotation with that field queues a call to the app's `on-due` export for then, acting for its holder; a later version queues its own, and a changed or cleared annotation is not called for ([0056](decisions/0056-drafts-scheduling-and-reminders.md)).

**Example declaration**

```toml
[type."acme.helpdesk.ticket"]
version = 3
capabilities = { commentable = true, versioned = "edits" }
lifecycle = { states = ["open", "in_progress", "resolved"], initial = "open" }
verbs = ["ticket.assign", "ticket.resolve"]

[type."acme.helpdesk.ticket".fields]
title    = { kind = "text", required = true, max = 200, searchable = true, column = true }
detail   = { kind = "rich_text", searchable = true }
priority = { kind = "enum", options = ["low", "normal", "high", "urgent"], default = "normal", column = true }
assignee = { kind = "principal", column = true }
thread   = { kind = "ref", to = "coldline.chat.message" }
```

**Schema evolution**

- Every change to a type gets a new version number. Adding an optional field needs no migration.
- Any other change ships with a migration function (WebAssembly) that the server runs in the background. Objects carry the type version they were written with until they are migrated.
- Clients render using the schema version the server reports. Older clients ignore fields they don't know.

### 4.5 Links

Links are typed, directed edges between any two objects in the same org. They carry relationships, never access.

- A link records: source, target, link type (`references`, `attachment`, `reply_to`, `relates_to`, `duplicate_of`, or a type a plugin defines), who created it, and when.
- To create a link you need `edit` on the source and `view` on the target. **Decided:** the same holds for every reference in a body (a `ref` or `file` field, a link or image in rich text). One the writer cannot see is refused as if it did not exist; references already in a body need only still exist when it is edited ([0027](decisions/0027-coldline-rich-text.md)).
- A reader sees a link only if they can `view` the target. Otherwise it appears as "restricted item", or not at all, depending on the link type.
- Backlinks ("what links here") are filtered the same way.
- **Decided:** links are rows keyed by (source, target, link type), deleted with either end, never from an object to itself. Linking again changes nothing. A link to something the reader cannot view keeps its place with no target for `attachment` and `reply_to`, and is left out for the other types. The five types above are the only ones until plugins can define types in Phase 5, apart from those a built-in app declares, such as the Issues app's (8.11) ([0029](decisions/0029-native-sdk.md), [0091](decisions/0091-phase-2-documents-and-support.md)).
- Attaching a file to a message or mail is a link. Recipients get a scoped grant to view the file only when the sender has `share` on it. Otherwise the attachment is blocked and the sender is told.
- **Decided:** the grant is Viewer, named by its source (`via`), and held by everyone who can view the source and its owner while the source is live. It is rewritten whenever the source's access changes, stays hidden when it comes through a hidden field (Bcc), cannot be revoked by itself, and goes with the attachment. Something attached holds nothing, so grants never chain ([0031](decisions/0031-files.md)).
- **Decided:** every file an object's body names, in a `file` field or as an image in rich text, is attached to it by the store, in the same transaction: an edit attaches what it adds and unattaches what it drops. A file the writer may not share refuses the whole write, naming the file. Files to attach are uploaded to the org's Attachments container, a fixed container beside the spaces that no grant reaches, where each file is its uploader's alone until attached ([0076](decisions/0076-attachments.md)).
- **Decided:** a file may also be attached without `share` when it is passed on: a field declared `passes_attachments`, such as a mail item's `forwarded`, lets the writer attach what the object it names attaches, while they can view it. So a forward carries its files ([0077](decisions/0077-a-forward-carries-its-attachments.md)).

### 4.6 Storage and versioning

- **Envelope** in real PostgreSQL columns; **body** in JSONB; fields marked `column` are copied into indexed columns in a per-type table.
- **Collaborative bodies** (documents) are stored as CRDT updates (`yrs`, the Rust version of Yjs) with periodic compacted snapshots. Searchable text is extracted from each snapshot.
  **Decided:** each document has a snapshot and the updates since, numbered in order, which go with it when it is purged. The first update after a snapshot queues a job that, 30 seconds later, merges the updates into the next snapshot and makes the document's next version, modified by its last editor. An update `yrs` cannot apply is left out and logged ([0107](decisions/0107-document-sessions-and-storage.md)).
- **Files** are stored by their content hash in object storage. The file object holds the metadata and the hash.
- **Versions:** every commit increases `version`, and a write must state the version it was based on (optimistic concurrency). A mismatch is rejected, except for collaborative bodies, which merge.
- **History** follows the type's `versioned` capability. Each history entry records who, when and what changed.
- Every commit appends an event to the org's event log in the same database transaction (4.16).

### 4.7 Lifecycle: trash, retention, legal hold

An object moves through three states: **live**, then **trashed**, then **purged**. Retention policies and legal holds decide when the last step is allowed.

1. **Live:** normal state.
2. **Trashed:** someone with `delete` removed it. It is hidden from normal views, and its subtree goes with it. Anyone with `delete` can restore it to its original parent during the trash period (default 30 days, set per org).
3. **Purged:** the body and files are destroyed. A tombstone remains: id, type, parent, dates, who deleted it, and the reason. Purging happens automatically at the end of the trash period if retention allows.

**Decided (2026-12-24, Aaron):** the trash is emptied by an hourly job for each org, of what has been in it for longer than the org's trash period: 7, 30 or 90 days, 30 unless an Owner or Admin says otherwise (10.2). What went to the trash together is purged together. Aaron approved what a purge destroys before it was built:

- the body, and every earlier version kept as history;
- a file's versions, the text read from them, and the bytes no other file holds, since identical content is kept once;
- a document's contents and every edit to it;
- every annotation on it: comments, reactions, marks, reminders and notifications;
- its links, and the copies of its fields kept for queries;
- a file a message or a mail item carried, once nothing that is not purged still carries it.

The tombstone is the object's row: its id, type, place and dates, who trashed it, and when it was purged. A numbered type keeps its number, so that a number is never given twice. Its grants stay with the tombstone, as they hold no content: through them each device that held the object is sent the tombstone, and deletes its copy with whatever it had cached of a file's bytes. A legal hold on anything trashed together keeps all of it; nothing sets a hold until Phase 8, and retention rules come then too, so until then the trash period alone decides. Each purge is audited, with the reason. The file service deletes the bytes from where they are kept once the store has deleted each blob's row and key, without which they cannot be read. Mail moved to Mail's own Trash is a mark each person sets, not this trash, and is not purged. A backup made before a purge still holds what was purged, until it ages out (6.11). What a refused change recorded of an object's body may outlive the purge by up to seven days (5.7).

**Retention**

- A retention policy says: keep for at least *X* (purging is blocked until then), and optionally delete after *Y* (automatic disposal, for records schedules).
- Policies attach to types, containers or classifications. An object takes the most specific policy. If several apply, the longest minimum wins.
- Only an Owner or Admin can create or change policies. Changes are audited.

**Legal hold**

- A hold applies to a set of objects, defined by a container, custodians (people), a date range or a search query. Held objects cannot be purged, and edits keep full history while the hold lasts.
- Users are not told about holds, unless the org chooses to tell them.

### 4.8 Principals

A principal is anything that can hold a grant. Devices are not principals: a device session always acts as its user.

| Principal | What it is | Can hold grants |
| --- | --- | --- |
| User | A person with an account in this org | Yes |
| External user | A person outside the org, invited to shared channels (2.4, 8.2) | Only on shared channels |
| Group | A named set of users and other groups. Nesting is allowed, up to 8 levels. Membership can be manual or synced from a directory | Yes |
| Plugin | The service identity of an installed plugin | Yes, capped by its scopes (4.13) |
| External contact | An outside address known through the SMTP gateway | No. Only receives mail it is addressed in |

- **Decided:** any active member may see a group's direct members and whether someone belongs to it, directly or through nested groups, as they see the groups themselves ([0029](decisions/0029-native-sdk.md)).
- **Decided:** every org has an **All Members** group, whose members are every user of the org, kept so by the platform. Nobody adds to it or removes from it; a disabled user stays in it and can do nothing. It holds Contributor on every open space (8.2) ([0061](decisions/0061-all-members-and-home.md)).
- **Decided:** every mailbox has an **audience**, a group the platform keeps: a personal mailbox's user and their delegates, or the group a role mailbox is linked to. It changes only with its mailbox, never through the group commands, and group lists leave it out. A group's name cannot start or end with `@`, which audiences' names do (8.3, [0065](decisions/0065-mail-types-and-access.md)).
- **Decided:** an external contact is a principal of kind `contact`, one for each normalised address in the org, found or made by any member who writes to it. The database refuses it in grants and groups. In a granting field it is kept in `field_contacts`, with its place and hiddenness, not in `grants`, so a Bcc to it stays hidden and it gains nothing. Only a field that declares `contacts = true` may name one: a mail item's From, To, Cc and Bcc, and a draft's. Contacts are not in the directory ([0096](decisions/0096-mail-domains-and-external-contacts.md)). (Changed 2026-12-04: a notification's actor may also name one, since mail from outside notifies from its sender's contact, and its holder could not otherwise mark it read ([0158](decisions/0158-a-notification-may-name-a-contact.md)).)
- **Decided:** a client asks for the contacts it meets with `Objects.contacts`, up to 1500 at once, and is given those the member may read: found by their address, or named on an object they can view. The client keeps them on the device ([0100](decisions/0100-external-mail-in-the-mac-app.md)).

### 4.9 Verbs and roles

A verb is one permitted action. A role is a named set of verbs. Grants always assign roles, never single verbs, which keeps access readable in the admin console and the audit log.

**Core verbs** (every type has these)

| Verb | Allows |
| --- | --- |
| `view` | See the object, its body, its history and the list of its children |
| `comment` | Add comments and reactions |
| `edit` | Change the body; add links from it; move it between lifecycle states |
| `create_child` | Create objects inside it (post in a channel, upload into a folder) |
| `share` | Add or remove grants on it, limited to roles the sharer holds |
| `delete` | Move it to the trash, and restore it |
| `manage` | Change inheritance, classification and retention class |

**Built-in roles**

| Role | view | comment | edit | create\_child | share | delete | manage |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Viewer | Yes | No | No | No | No | No | No |
| Commenter | Yes | Yes | No | No | No | No | No |
| Contributor | Yes | Yes | No | Yes | No | No | No |
| Editor | Yes | Yes | Yes | Yes | No | No | No |
| Manager | Yes | Yes | Yes | Yes | Yes | Yes | Yes |
| Owner | Yes | Yes | Yes | Yes | Yes | Yes | Yes |

Owner differs from Manager in one way: only an Owner can transfer ownership, and an Owner's grant cannot be removed by a Manager. **Decided:** only an Owner can grant the Owner role, and on an object whose type adds verbs, Manager and Owner hold those verbs too ([0008](decisions/0008-access-rules.md)). **Decided:** anyone who can view an object may give up a grant they hold on it themselves, not through a group, without `share`; an Owner's grant passes only by transfer ([0062](decisions/0062-private-channel-membership.md)).

**Decided:** role names are namespaced ([0008](decisions/0008-access-rules.md)). The built-in roles are `coldline.viewer`, `coldline.commenter`, `coldline.contributor`, `coldline.editor`, `coldline.manager` and `coldline.owner`. Plugin roles live in the plugin's namespace. Roles an org defines are `coldline.custom.<name>`.

**Rules for roles**

- Contributor fits channels and drop folders: people can add things but not change other people's.
- Authors always keep `edit` and `delete` on what they created (an implicit author grant), unless a type turns this off.
- Types and plugins can add roles that include their own verbs, for example Help desk agent = Editor + `ticket.assign` + `ticket.resolve`. A role can apply to every type or only to some.
- Orgs can define custom roles from any verbs. Built-in roles cannot be edited.
- **No escalation:** you can only grant a role whose verbs you already hold on that object.

### 4.10 Grants and inheritance

A grant gives one principal one role on one object. A principal's access to an object is the combination of every grant on that object and on its ancestors, stopping at the first container where inheritance is switched off.

![Permission inheritance · one space, an inherited channel and a restricted folder](images/permission-inheritance.png)

The Planning group can edit everything in #permits but cannot see Personnel. The HR group manages Personnel and everything inside it. J. Smith can view only the one review document.

**What a grant records**

- Principal, role, the object it applies to, who granted it and when, an optional expiry, and an optional reason.
- Grants with an expiry lapse automatically, and the lapse is audited. **Decided:** a grant counts for nothing from the moment it expires; a background job removes lapsed grants and audits the lapse ([0008](decisions/0008-access-rules.md)). **Decided:** each grant with an expiry queues its lapse for that moment; the job removes the grant and records a `grant_lapsed` event and audit row with no actor ([0026](decisions/0026-job-queue.md)).

**Inheritance**

- An object's effective grants = its own grants + the grants on each ancestor, walking up until (and including) the first container with `inherits = false`.
- Stopping inheritance requires `manage`. By default the client copies the grants currently inherited onto the container as its own grants, so nobody loses access by surprise. The manager then removes what shouldn't be there.
- Turning inheritance back on keeps the container's own grants and adds the inherited ones again.
- **Decided:** a container can instead cap what it inherits at Commenter, as an announcement channel does (8.2). Inherited grants then give at most `view` and `comment`, and hold no role; the container's own grants count in full. Capping needs `manage`, like stopping. A capped container that stops inheriting copies what the cap gave, never more ([0052](decisions/0052-chat-types-and-access.md)).
- A change to group membership takes effect on the next check (4.14). There is no per-object cleanup.

**Effective access** for a user = the union of the roles granted to the user, to every group they belong to (directly or through nested groups), and through implicit grants (4.12). There are no deny rules, so the order in which grants are evaluated never matters.

### 4.11 Org roles and administrator access

Org roles govern how the org is run. They are separate from content roles and grant no access to content. An admin can see metadata (names of spaces and containers, who is a member, sizes, activity counts) but not bodies, unless they have a content grant like anyone else.

| Org role | Can | Cannot |
| --- | --- | --- |
| Owner | Everything an Admin can, plus billing (hosted), appointing Admins, exporting or deleting the org | Read content without a grant |
| Admin | Manage people, invitations, devices, policies, spaces, plugins and mail domains; recover accounts; request emergency access | Read content; grant themselves content roles |
| Auditor (optional) | Read and export the audit log | Change anything |
| Member | Use Scribant; create spaces if org policy allows | Change org settings |

- Every org has at least one Owner. In a team of two, both people are usually Owners.
- **Decided:** only Owners appoint Owners, Admins and Auditors, and only an Owner disables an Owner. A disabled user can do nothing ([0008](decisions/0008-access-rules.md)).
- **Decided:** the org root is special. Every active member may view it; its owner field confers nothing; it takes no grants; only spaces are created in it, by whoever the "Who can create spaces" policy allows. Admin metadata (names, sizes, activity) arrives with the admin console ([0008](decisions/0008-access-rules.md)).
- A grant whose principal is the person creating it is refused if their only route to the object is an org role. This stops an admin from granting themselves access.
- **Decided (2026-12-24, Aaron):** an Owner or Admin appoints a space's Managers, and removes them, without holding anything on the space: only the Manager role, only on a space, and never for themselves or for a group they are in. It gives them no sight of the space. Each is audited as the grant or its removal, marked as made this way (`Admin.appointManager`, `Admin.dismissManager`, `scribant admin space appoint` and `dismiss`). Someone who may share the space appoints as any sharing.
- **Decided (2026-12-24, Aaron):** archiving a space works as archiving a channel does. An Owner or Admin of the org, or a Manager or Owner of the space, archives it and brings it back (`Admin.archiveSpace`, `scribant admin space archive` and `restore`); the org's home is never archived. While it is archived, everyone who could read it and what is in it still can, search finds it, and nobody changes anything in it: no edit, no new message or file, no sharing, no move, no trash, for its Managers and Owners too. `scribant-authz` decides it: in an archived space only `view` is left of what anyone holds, and the roles they hold stay theirs, which is how a Manager brings it back. What is someone's alone, as a read mark or a star, is still theirs to set. The apps leave an archived space out of their sidebars: its channels read as archived channels do, and its folders and issue lists are reached by search. It is a state of the space's lifecycle, so it is in its history and the audit log.

**Emergency access**

1. An Owner or Admin requests access to a specific object or container and gives a reason.
2. By default, access is granted at once, and the container's Managers and every other Owner and Admin are notified. An org can require a second Owner or Admin to approve first (10.2).
3. The requester receives a time-limited Viewer grant (default 24 hours, at most 7 days).
4. Every action during the grant is audited and tagged with the request.

- **Decided (2026-12-24):** a request names one object, a reason of at most 500 characters, and how long, 24 hours unless said and 168 at most. The org root, its fixed containers, a mailbox and My files take no grants and so no emergency access. Access is a Viewer grant like any other, with the reason, so it shows where the object is shared, and it lapses by itself. It opens at once, unless the org asks for a second approver (10.2) and there is another Owner or Admin to be one: then it waits, the others who run the org are told, and any of them but the requester approves or refuses it. A lone Owner is never locked out by the policy. When it opens, whoever holds Manager or Owner on the object is told there, and every other Owner and Admin on the org's root; the requester is not. The requester takes a waiting request back, and they or any Owner or Admin end open access early. The request, its refusal, its opening and its end are each audited, and whatever the requester changes under it is audited with the request's id. What they read under it is not recorded row by row: no read is yet (2.7), and that comes with the audit work of Phase 8. `Admin.requestEmergency`, `decideEmergency`, `endEmergency` and `emergencyRequests`; `scribant admin emergency`.

### 4.12 Implicit grants

Some access follows from the object itself rather than from a stored grant record. The server computes it from the object's fields. It still appears in "who has access" and in the audit log.

| Source | Who | Role |
| --- | --- | --- |
| Owner field | The owner | Owner |
| Author | The creator of an object | `edit` and `delete` on that object (unless the type turns this off with `author_grant = false`) |
| Mail addressing | Sender, To, Cc and Bcc recipients (Bcc is hidden from others) | Commenter on that mail item |
| Mailbox | The mailbox's audience: its user and their delegates; for role mailboxes, the linked group (**Decided**, [0065](decisions/0065-mail-types-and-access.md)) | Manager on the mailbox |
| Direct conversation | Its participants | Contributor |

- Adding someone to a direct conversation lets them see its history. To keep history private, start a new conversation.
- Removing a recipient is not possible once mail is sent, just as with email. Retention and legal hold apply as normal.
- **Decided:** each row above but the owner and author is a field that declares the role it grants (4.4). Its principals' grants are stored beside explicit ones, naming the field, and rewritten from the body in the same transaction, so boundaries, inheritance, listing and sync treat them as grants. Changing such a field is sharing: adding someone needs what granting needs, removing someone what revoking needs (4.9, 4.10). A field's grant is never revoked directly. A role mailbox names its group, which reaches every member through the principal set ([0030](decisions/0030-implicit-grants.md)).
- **Decided:** mail is addressed to principals, and a mailbox is addressed through its audience (4.8), so everyone in a mailbox's audience is a Commenter on what is addressed to it or sent from it. A delegate reads their principal's whole mailbox while they are a delegate ([0065](decisions/0065-mail-types-and-access.md)).
- **Decided:** a hidden field (Bcc) is never kept in the stored body or its history. The object's creator and owner see it whole; anyone else sees only the entries naming them or their groups, and only those who see it whole may change it. "Who has access" follows the same rule. The audit log records every field grant added and removed; events name only the field ([0030](decisions/0030-implicit-grants.md)).

### 4.13 Plugin access

A plugin's declared scopes are the most it can ever do. Actual access is the overlap between those scopes and the grants that apply.

- **Scopes** name types (read, write, or custom verbs on them) and, optionally, specific containers. An admin approves them at install time. Asking for wider scopes needs another approval.
- **As itself (service identity):** effective access = the plugin's grants ∩ its scopes. An admin or Manager grants the plugin a role on the containers it works in. On install, the plugin automatically gets Manager on its own container.
- **On behalf of a user** (handling an action that user started): effective access = that user's access ∩ the plugin's scopes. A plugin can never do more than the user could.
- Every plugin action is audited with both the plugin and, where present, the user it acted for. The assistant follows the same rule: it always acts on behalf of a person, never as itself (8.9).

### 4.14 Permission evaluation

The server precomputes effective grants at **access boundaries**, so that a permission check is a lookup rather than a walk up the tree.

**Access boundaries**

- A boundary is the org root, any container with `inherits = false` or with inheritance capped, or any object with grants of its own.
- Each boundary stores its full effective grant list: its own grants plus everything inherited, as (principal, role) pairs. **Decided:** a pair inherited through a capped container is marked capped, and gives only the verbs its role shares with Commenter ([0052](decisions/0052-chat-types-and-access.md)).
- Every object stores `acl_root`, the id of its nearest boundary, at or above itself.
- **Decided:** an action that is not allowed is reported as "not found" to someone who cannot see the object, so ids reveal nothing, and as "forbidden" otherwise ([0008](decisions/0008-access-rules.md)).
- A grant change, a move or an inheritance switch rewrites the affected boundaries in the same transaction. Ordinary objects are never touched, so most changes rewrite only a handful of rows.

**Checking `can(user, verb, object)`**

1. Get the user's principal set: the user plus all their groups, including nested ones. This is cached per session and dropped when membership changes.
2. Read the object's `acl_root` entries and keep those whose principal is in that set. Turn their roles into verbs.
3. Add implicit grants (4.12) worked out from the object's fields. **Decided:** only the owner and author grants are worked out here; field grants are stored at the boundaries in step 2 like any other ([0030](decisions/0030-implicit-grants.md)).
4. If a plugin is acting, intersect with its scopes (4.13).
5. Allow if the verb is in the result. Log the decision to the audit log when the type or verb requires it.

**Enforcement and performance**

- All data access goes through one storage layer, which requires a permission context. There is no path to the database that skips the check. PostgreSQL row-level security is a second line of defence, enforcing org isolation.
- Target: under 1 ms at the 99th percentile for a check served from cache. Listing a container filters in SQL by joining on `acl_root`.

### 4.15 Search

- Each indexed item carries its `acl_root` and its implicit readers (for example, mail recipients).
- A query is filtered by the set of boundaries where the user holds `view`, worked out from the principal set, plus items where the user is an implicit reader.
- A grant change updates boundary data, not the index entries, so even large permission changes take effect immediately.
- **Decided:** the index narrows and the store decides. A query finds documents whose `acl_root` is a boundary where the user holds a live entry, read from PostgreSQL at query time, or that the user owns, or the org root. Of those, it keeps what `scribant-authz` lets the user view now, and checks each against the request again as it is now: its words, its state and every filter. An index that is behind can miss a result, never show a wrong one. Implicit readers need nothing of their own: field grants are stored grants (0030), and attachments give entries at the boundary (0031). Snippets come from the current text. `Session.search` returns objects without their bodies ([0035](decisions/0035-search.md)).

### 4.16 Events

- Every commit adds an event to the org's ordered log: sequence number, object id, type, kind of change, actor, new version, and `acl_root`.
- A client receives an event only if it can `view` the object at that moment.
- When a permission change gives a user access or takes it away, the user receives an access-gained or access-lost event. On access-lost, the client removes the affected objects from its local cache.
- Plugins subscribe to events by type, within their scopes.
- Events record writes. The audit log is separate and also records sensitive reads and every permission decision that types mark for auditing.
- **Decided:** an event row holds only the sequence number, time, kind, actor, object id, type, version, `acl_root`, path, the principal changed (for directory events) and whether the change may alter access. The envelope and body are read when it is delivered, so filtering uses current access and the log holds no content. A commit that changes several objects, such as trashing a subtree, adds one event per object ([0009](decisions/0009-events-and-audit.md)).
- **Decided:** every write is audited from Phase 0 step 4, with one audit row per event and the same sequence number. Sign-in adds an audit row with no event, so the two sequences can differ ([0010](decisions/0010-protocol-and-sign-in.md)). Audit details hold ids, roles, field names and policy values, never content. Sensitive reads and audited permission decisions arrive with the plugin SDK, where types gain the mark ([0009](decisions/0009-events-and-audit.md)).

### 4.17 Not in the first version

- Permissions on individual fields (all of an object's body is visible to anyone who can view it).
- Deny rules (decided against, 4.1).
- Policies based on classification, such as "Restricted documents can't be attached to external mail". The `classification` field is already reserved so these can be added later.
- The public principal (2.4).

## 5. Client-server model and protocol

Each client account holds one WebSocket connection to its org. Cap'n Proto RPC carries all structured traffic over it, and plain HTTPS carries file bytes. The client keeps a local copy of the data it needs, filtered by permissions. It catches up from a cursor into the org's event log and sends its own changes through an outbox, so it keeps working offline.

### 5.1 Principles

- **Decided:** Cap'n Proto over WebSocket for everything except file bytes, which use HTTPS.
- **Decided:** devices authenticate with their device key. No password or long-lived bearer token is ever sent.
- Networking lives in the shared Rust core, not in the web view, so every platform has the same protocol code.
- The server sends only what the user may see at that moment (4.14). The client never filters for security.
- Every write is idempotent and carries the version it was based on. Retrying a write is always safe.
- **Decided:** each client release supports servers up to 12 months older (5.12).

### 5.2 Endpoints and discovery

- An org is reached at an **org address**, for example `scribant.example.gov` or `example.scribant.cloud` for hosted orgs. A self-hosted instance can serve several orgs, each under its own host name.
- `GET https://<org address>/.well-known/coldline` returns the org id, name, supported protocol versions, the WebSocket URL, the file service URL, and the public key fingerprint of the org's signing key.
- Clients pin the org signing key at enrolment. If it ever changes unexpectedly, the client refuses to connect and alerts the user. Key rotation is announced in advance by a message signed with the old key.
- **Decided:** an org may have several host names, kept in lower case. The WebSocket is at `/rpc`; its host name selects the org, and an unknown host gets HTTP 404 before any RPC. `/healthz` and `/readyz` serve health checks. The signing key and `/.well-known/coldline` arrive with enrolment (Phase 0 step 6) ([0010](decisions/0010-protocol-and-sign-in.md)).
- **Decided:** the file service URL is `files_url`, `https://<host>/files` ([0031](decisions/0031-files.md)).
- **Decided:** the server proves it holds the org key on every connection. The client sends a nonce of its own with `challenge`, and the server answers with the org's public key and its signature over the client's nonce, the server's nonce and the TLS exporter. A client whose pinned key does not match, or whose check fails, does not connect. `/.well-known/coldline` gives the key's SHA-256 fingerprint; the file service URL arrives with files. Rotation comes later; each org has one key until then ([0011](decisions/0011-enrolment-and-revocation.md)).
- **Decided (2026-12-30, Aaron):** an org can move to a new address, and its devices follow by themselves. One of its host names is its main address, which every device is told with its directory. A device that uses another signs in at the main one, where the server proves that it holds the pinned org key, and only then keeps it; until that works it stays where it is and tries again. The port does not change. The address left behind answers until it is removed on the server's machine, which is refused while a device still uses it. Mail domains' records name the main address, and one that names another is right for as long as that answers ([0199](decisions/0199-addresses-under-scribant-app.md)).

### 5.3 Device enrolment and authentication

A device is enrolled once, using a one-time code. It then proves itself on every connection by signing a fresh challenge from the server with its device key.

**Key type**

- ECDSA P-256. This is the curve that every platform's secure hardware supports: Secure Enclave, TPM 2.0, Android StrongBox and Keystore.
- The key is generated on the device and cannot be exported.
- **Decided:** the key can be used once the device has been unlocked after starting up (on Apple platforms, `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`), with no biometric or PIN check of its own. Scribant has no app lock and relies on the device's lock screen. This lets the Notification Service Extension sign while the device is locked (5.10), and the same rule applies on every platform ([0004](decisions/0004-device-key-unlock.md)).
- Where no secure hardware exists (some Linux machines), the key is a software key protected by the OS keyring. The device is marked as having a software key, and org policy can refuse such devices. **Decided:** the `scribant` CLI enrols as a device of its own with a software key, kept as SSH keeps keys: in files of mode `0600`, in a directory of mode `0700`. A command-line binary has neither the app's keychain entitlement nor, on a server, a keyring that survives a restart ([0042](decisions/0042-admin-cli.md)).

**Enrolment**

1. An admin creates the user (or directory sync does), and the server issues an **enrolment code**. It is single-use, valid for 72 hours, and delivered outside Scribant: printed, by external mail, or shown to the admin.
2. Further devices can instead be enrolled from a device the user already has. The new device shows a QR code, and the existing device scans it and approves. **Decided:** either device may show the code and the other scan it, so that a phone is added by scanning what a Mac shows ([0120](decisions/0120-phase-3-scope.md)). **Decided:** the device the person has asks the server for the code (`Devices.offer`), with no Owner or Admin. It works once and for ten minutes, enrols a device for its own user only, and is withdrawn if the device that offered it is revoked. It is shown with the org's address and key fingerprint as one link, `coldline://enrol?address=…&fingerprint=…&code=…`, as a QR code to scan or words to type ([0136](decisions/0136-adding-a-device.md)). (Changed 2026-12-04 by Aaron: the link's scheme is `scribant`, the product's name, so that the first thing a new team reads carries it; links beginning `coldline://enrol?` are still read and opened ([0161](decisions/0161-an-earlier-name.md)).) **Decided:** Settings, Devices lists the person's devices, signs another out once they confirm, and shows the code as the next device's camera reads it. On an iPhone or iPad the first screen is Join, which scans with the system's camera, asked for only then, or takes the details by hand. A link opened from outside shows its org to join. On iOS, Settings is a sheet with screens of its own ([0137](decisions/0137-adding-a-device-in-the-app.md)).
3. The client fetches `/.well-known/coldline` and shows the org's name and key fingerprint for the user to confirm.
4. The client generates the device key and sends `enrol(code, public key, device name, platform, attestation)`, signed with the new key. Attestation (Apple App Attest, Android key attestation, TPM) is sent where the platform offers it.
5. The server checks the code and the org's device policy. It then creates the device record, or holds it as **pending** until an Owner or Admin approves it.
6. The client stores the device id, the user id, and the pinned org signing key.

- **Decided:** a code is 20 symbols of Crockford base 32 (100 random bits), shown as `XXXXX-XXXXX-XXXXX-XXXXX`; reading ignores case, hyphens and spaces. The server keeps only a hash. Issuing a new code for a user withdraws their unused one. Before the code is sent, the client checks that the server holds the key whose fingerprint the user confirmed ([0011](decisions/0011-enrolment-and-revocation.md)).
- **Decided:** the new device signs the context `coldline-enrol-v1`, the org id, the challenge nonce and the TLS exporter, which proves it holds the key. Every failure says only "refused" and counts towards closing the connection. A key enrols once per org. Attestation is not yet sent or checked, so the key kind is the client's word. A key kind counts as verified only when an attestation is stored, and until then anything that shows it says it is claimed. Checking attestation arrives with the "hardware keys only" policy (10.2). Until policies exist, the defaults in 10.2 apply: no approval, no device limit ([0011](decisions/0011-enrolment-and-revocation.md)).
- **Decided (2026-12-24, Aaron):** the device policies of 10.2 are checked when a device enrols. A device with a software key is refused where the org refuses them, and one that would take its person past the most devices each may have is refused; both are audited with the policy that refused, and the device is told only "refused". Where the org approves each new device, the device is recorded as **pending**: it holds a place among the person's devices and may not sign in. Two cases need no approval, so that an org cannot lock itself out: when no Owner or Admin has a device that may sign in, and when an Owner or Admin adds a device of their own from one they have, which is their approval. A pending device asks how it stands (`Gate.waiting`) and may take its request back (`Gate.withdraw`); each call proves the device's key over a fresh challenge, as enrolling does, and tells nothing to anyone else. An Owner or Admin approves it (`Admin.approveDevice`, `scribant admin approve`) or turns it down by revoking it, and each is audited: approved, turned down, withdrawn. The client waits on a page that says so, asking every few seconds and then every half minute, goes on by itself once approved, and removes the account when it is turned down or withdrawn. The person is welcomed to the org's home channel when their first device may sign in, not while it waits. When a device starts to wait, every Owner and Admin is notified, as from its person, on the org's root: a notification like any other (8.6), which alerts and is pushed, and which the waiting device's person does not get.
- **Decided:** the setup CLI creates the first Owner with a code (6.9). If no Owner can sign in, `scribant owner-code` on the server's machine issues an Owner a new code, audited as done there ([0011](decisions/0011-enrolment-and-revocation.md)).

**Each connection**

1. The client opens a WebSocket over TLS 1.3, checking the server's certificate as normal and the pinned org key.
2. The server sends a challenge: a 32-byte nonce, the server time, and the org id.
3. The client signs the nonce, org id and device id, plus the TLS exporter value when TLS ends at the Scribant server. This ties the signature to this connection.
4. The server verifies the signature against the device record and checks that the device and user are both active. It then returns the session's root interface (5.5).

- **Decided:** the signed message is the context `coldline-sign-in-v1` and a zero byte, the org id, the device id, then the nonce and the TLS exporter, each with a 4-byte length. The exporter is 32 bytes with the label `EXPORTER-coldline-sign-in-v1`. The challenge says whether TLS ends at the server (`tlsBinding`). If it does, the server checks against its own exporter value; behind a TLS proxy the exporter part is empty. The signature is ECDSA P-256 in DER form ([0010](decisions/0010-protocol-and-sign-in.md)).
- **Decided:** a nonce is used at most once. Every failure answers only "refused", and three failures close the connection. A connection signs in once. The sign-in is audited, but makes no event ([0010](decisions/0010-protocol-and-sign-in.md)).
- The session lasts as long as the connection. Reconnecting means signing a new challenge. There are no refresh tokens to steal.
- File transfers over HTTPS use tickets issued over RPC, valid for 5 minutes, for one object and one session.

**Revocation**

- Revoking a device ends its live sessions immediately and refuses all future challenges.
- **Decided:** each server node follows its orgs' events. When a device is revoked or a user disabled, the sessions of devices that may no longer sign in refuse further calls, send `deviceRevoked` to their sync listeners and close. This works across nodes, because the event hub listens to PostgreSQL. Disabling a user revokes all their devices and withdraws their codes (10.3) ([0011](decisions/0011-enrolment-and-revocation.md)).
- If the client is online, it receives `deviceRevoked` and wipes that account's local data and key. Recovery is by an admin (2.3).
- **Decided (2026-12-24):** a device revoked while it was away learns of it when it next connects: its sign-in is refused, it asks how it stands with its key (`Gate.waiting`), and on being told it was revoked it wipes that account as one that was online does. A refusal for any other reason wipes nothing.

### 5.4 Connection lifecycle

Every connection goes through the same steps: authenticate with the device key, catch up from the stored cursor, then receive events live until the connection drops.

![Connection lifecycle · authenticate, catch up, live, reconnect](images/connection-lifecycle.png)

A revoked device never reaches a session. A client that has been away longer than the event log keeps history receives a fresh snapshot instead of a replay. Either way it ends up live, with no gap in what it has seen.

### 5.5 RPC interfaces

The protocol is Cap'n Proto RPC between two parties, with each Cap'n Proto message carried in one WebSocket binary frame. Capabilities (object references the server hands out) do the access gating: a client can only call interfaces it has been given, and an admin interface is handed out only to holders of an org role.

**Bootstrap and session**

**Decided:** methods are numbered in the order they are built, and never renumbered. The schema is `crates/scribant-proto/schema/scribant.capnp`; what exists at Phase 0 step 6 is below. Later methods are added after these: `files`, `search`, `presence`, `calls`, `actions` and `assistant` on `Session` ([0010](decisions/0010-protocol-and-sign-in.md), ([0011](decisions/0011-enrolment-and-revocation.md))).

```capnp
interface Gate {                       # the only interface before authentication
  challenge    @0 (clientNonce :Data)
               -> (nonce :Data, serverTime :Int64, orgId :Data, tlsBinding :Bool,
                   orgKey :Data, orgSignature :Data);
  authenticate @1 (deviceId :Data, signature :Data, client :ClientInfo)
               -> (session :Session, server :ServerInfo);
  enrol        @2 (code :Text, publicKey :Data, name :Text, platform :Text, keyKind :Text,
                   signature :Data) -> (deviceId :Data, userId :Data);
}

interface Session {
  sync    @0 (cursor :UInt64, scopes :List(Scope), listener :SyncListener) -> (handle :SyncHandle);
  objects @1 () -> (objects :Objects);
  devices @2 () -> (devices :Devices);
  admin   @3 () -> (admin :Admin);
}

interface Devices {
  list   @0 (user :Data) -> (devices :List(DeviceInfo));
  revoke @1 (device :Data);
}

interface Admin {
  invite    @0 (name :Text) -> (user :Data, code :Text, expiresAt :Int64);
  issueCode @1 (user :Data) -> (code :Text, expiresAt :Int64);
}

interface SyncHandle {
  addScope    @0 (scope :Scope);
  removeScope @1 (scope :Scope);
}

interface SyncListener {
  directory     @0 (seq :UInt64, directory :Directory) -> stream;
  resync        @1 (scope :Scope, seq :UInt64, objects :List(Object), more :Bool) -> stream;
  events        @2 (events :List(Event), upTo :UInt64) -> stream;
  accessChanged @3 (seq :UInt64, gained :List(Data), lost :List(Data)) -> stream;
  caughtUp      @4 (seq :UInt64);
  ended         @5 (reason :Text);
  deviceRevoked @6 ();
}

interface Objects {
  get      @0 (id :Data) -> (object :Object);
  list     @1 (parent :Data, includeTrashed :Bool, after :Data) -> (objects :List(Object), more :Bool);
  mutate   @2 (batch :List(Mutation)) -> (results :List(MutationResult));
  history  @3 (id :Data) -> (versions :List(Version));
  readBody @4 (id :Data, version :UInt64, offset :UInt64) -> (chunk :Data, total :UInt64);
  grants   @5 (id :Data) -> (grants :List(GrantRecord));   # needs view; added at step 8
}
```

**Decided:** `objects.grants` lists the grants made on an object itself, so a client can remove one it did not make ([0018](decisions/0018-gate-scenario.md)).

**Framing and flow control**

- Packed Cap'n Proto encoding, at most 1 MiB per frame. Anything larger goes through the file service.
- Server-to-client event delivery uses Cap'n Proto streaming (`-> stream`), so a slow client applies backpressure instead of piling up memory on the server.
- WebSocket ping every 30 seconds. Two missed pongs mean the connection is dead.
- **Decided:** a session may have 64 calls in flight; more are refused as overloaded. Snapshots and event batches are split to stay under the frame limit ([0010](decisions/0010-protocol-and-sign-in.md)).

**Schema and code generation**

- The `.capnp` files live in one shared crate. Rust code for both the server and the client core is generated from them. **Decided:** the generated code is checked in; `scripts/gen-capnp.sh` regenerates it, and CI fails if it is stale ([0010](decisions/0010-protocol-and-sign-in.md)).
- The UI never speaks the protocol. It calls commands on the Rust core, through `scribant-bridge` in the native apps (0174) and through Tauri in the earlier app, so there is exactly one protocol implementation on the client.

### 5.6 Sync

The client subscribes to **scopes**: the parts of the org it wants kept up to date. It catches up from its cursor in the org's event log, and falls back to a snapshot when the cursor is too old. Everything else is fetched on demand.

**Scopes**

| Scope | Contents | When the client subscribes |
| --- | --- | --- |
| `directory` | Org profile, the users and groups this user can see, their own memberships and org roles, and the navigation tree (names and types of the spaces, channels, folders and mailboxes they can view) | Always |
| `container(id, window)` | Objects inside one container, limited by a window: for example the last 30 days or 500 messages of a channel, or the headers of the last 1,000 mail items | Mail, the user's direct conversations, the channels they have joined, the issue lists they can view, the folders they have starred, and what is open or among the 20 most recently opened |
| `own` | The user's own marks wherever they are, each with the object it is on: notifications, read marks, stars, saved messages, reminders, settings, searches and Chat memberships | Always |
| `object(id)` | One object, including its body; collaborative documents open their own update stream (5.8) | While the object is open |

**Decided:** a `container` scope is the container and everything below it, live or in the trash, cut by any windows below it (see below). **Decided:** the `directory` scope is part of every sync rather than named by the client. In Phase 0 every active member sees every user and group, their own memberships (direct and nested) and org roles, and the navigation tree of every live container they can view; a disabled user sees an empty directory. It is sent first, and again when an event may have changed it and it has changed ([0010](decisions/0010-protocol-and-sign-in.md)). A scope whose object the user cannot see is refused as not found ([0009](decisions/0009-events-and-audit.md)).

Older messages, closed folders and search results are fetched page by page with `objects.list` and cached as normal.

**Decided (2026-12-17, Aaron):** a device no longer subscribes to the org's root. It keeps the scopes in the table above, and a screen shows nothing that is not in one: opening a channel, folder, list or object adds its scope, and it stays while it is among the 20 most recently opened. A place made on the device is asked for once the server has answered the change that makes it. One refused as not there, as when it was opened before the server had made it, is asked for again once the directory names it or the server has made it here. The `own` scope holds the user's own marks, each with its object, wherever it is, so a notification or a star arrives even where the device holds nothing else. "Channels to join" comes from the directory, whose entries carry a channel's kind and whether it is archived, and Docs' Shared with me from the server. Something shown for the first time opens with its name from the directory and fills in with the progress line of 0172. A device that held the root moves over from its cursor, deleting what lies in no scope and giving the space it took back to the disk, and is sent only the `own` scope's snapshot; with a server older than this, it keeps the root ([0184](decisions/0184-syncing-what-a-device-needs.md)).

- **Decided:** in the protocol, `own` is a scope of its own beside `container` and `object`. An event about an annotation records its holder, so a change to one of the user's own reaches them wherever its object is; when one lands on an object the device does not hold, the object is sent as gained, with its annotations. The device lets such an object go when the event clearing the user's last mark on it arrives, and the server sends it as lost when they lose access to it. A directory entry carries the object's `kind` field and its lifecycle state, empty when it has none. `objects.shared` gives Shared with me: the live objects of the types asked for that the user can view and whose container they cannot, by id, 100 at a time ([0184](decisions/0184-syncing-what-a-device-needs.md)).
- **Decided:** on the device, the scopes kept come from the directory and the user's own marks: the Direct and Mail containers, which the directory names for every member; the org's Attachments container, so files attached to messages and mail resolve; each channel the user's own membership mark names, and each private channel the directory names, since being added is being in it (0062); each issue list the directory names; each folder the user starred; and the 20 opened most recently. A screen opens a place by watching it: a conversation, thread, issue, issue list or folder, or `holding`, which says whether the place is held, arriving with how much has come of how much, missing while offline, or unavailable. A space or folder made on the device counts as opened once the server has it, as does the user's My files once the device has asked for it; until the device holds such a place, or it is refused, the change that made it stays in the outbox and shows it, and a document opened in its editor counts with its comments, so its editor hears when the user loses it. A scope the server refuses, or whose own object the user loses, is let go and forgotten among those opened; on a reconnect refused as a whole, the device lets go of each held scope whose object it can no longer see and tries once more. The account is live once the server has caught it up and it holds each scope it keeps. The CLI's MCP tools open a conversation or thread before reading it ([0184](decisions/0184-syncing-what-a-device-needs.md)).
- **Decided:** a container type declares its window as `capabilities.window`, the number of its newest children a snapshot holds, each with everything below it; channels and direct conversations hold 200 messages. Only snapshots and gained objects are windowed: events are not, so what the client read back stays live. A scope below the window is not cut by it, and a message holding one of the user's notifications, one they saved or set a reminder on, and a pinned one stay in their snapshot, so that their inbox, their saved messages and a conversation's pins hold it however old it is. The server keeps, for each subscriber, every viewable object in its scopes with no window, and reports any it loses as lost. `objects.list` reads back with `older` and `before`, brings each child's replies with `deep` in pages of 50, and their annotations with `withAnnotations`. A resync forgets what was read back, and a page fetched while one arrived is not applied. A type may leave the navigation tree with `capabilities.navigation = false`, as messages do ([0054](decisions/0054-message-windows-and-queued-actions.md)).
- **Decided:** a window counts only the children the subscriber can view, so each person holds their own newest. The Mail container's window is 1,000, holding whole items rather than headers ([0068](decisions/0068-mail-in-the-client.md)).

**Cursor and catch-up**

- Each org has one event sequence (a 64-bit number). The client stores the last sequence it has fully applied.
- `sync(cursor, scopes)`: if the cursor is still inside the event log's retention (default 30 days), the server replays later events that match the scopes and the user's current permissions. It then sends a caught-up marker and continues live. **Decided:** with nothing after the cursor, the marker comes before the server works out what the client holds, which only later events need; it works that out from the same moment before it reads any of them.
- If the cursor is 0 or too old, the server sends `resync` for each scope, followed by a snapshot of that scope stamped with its sequence number, followed by the events after it. **Decided:** the server sends the directory before it reads a snapshot. A snapshot sends each object after those it is in, and among objects as deep, the newest first, and each part says how many objects the whole snapshot holds. While one arrives, the app shows a bar under the toolbar with how much has come, and lists fill in underneath ([0172](decisions/0172-a-snapshot-newest-first-with-its-size.md)).
- **Decided:** the server also resyncs when access may have changed since the cursor (an access-changing event or a lapsed grant), because it cannot know what a disconnected client still holds. Every event batch carries the sequence number it runs up to, even when all its events were filtered out, so the cursor always reaches the client's own writes ([0009](decisions/0009-events-and-audit.md)). **Decided (changed):** it resyncs only when access may have changed anywhere since the cursor: a change that reaches the whole org, a lapsed grant of the user's, or more than 1,000 changed objects. A change that names whose grants it changed, when the user is not among them, is replayed like any other. Where access may have changed for the user only at some objects, the server asks the client which objects it holds at or below them (`SyncListener.held`), then replays the events; their access changes say what the client gained and lost there, as for a client that stayed connected. If access changed elsewhere while the client answered, or the client cannot answer, it resyncs. A batch's gains and losses come before its events, so an object an earlier event carries as it is now is still fetched with its annotations ([0183](decisions/0183-reconnecting-without-a-snapshot.md)).
- The client applies events in sequence order, in local database transactions. Events are idempotent by (object id, version), so a replay never applies anything twice. **Decided:** a transaction that writes takes the local database's write lock as it begins, so it waits while another process on the same folder writes, as the CLI's `mcp` and an `admin` command may. If the client cannot keep what the server sent, it ends the session and syncs again from its cursor, which moved only with what was kept; the server sends nothing more on a subscription whose delivery failed.
- Scopes can be added or removed on the open `SyncHandle` without reconnecting.

**What an event carries**

- The object's envelope and, for small types (messages, mail headers, records), the full new body.
- For large or collaborative bodies, only "changed to version *n*". The client fetches the body or the CRDT updates if the object is open or pinned. **Decided:** a body over 64 KiB is sent as omitted; `objects.readBody` returns it in 512 KiB parts at a stated version. `objects.list` returns pages of 200 ([0010](decisions/0010-protocol-and-sign-in.md)).
- Tombstones for trashed and purged objects.
- **Decided:** an event about an annotation (8.1) carries the change, the annotation set or the id of the one cleared, instead of the object. An event about a private annotation is delivered only to its holder. A snapshot carries the annotations the user may see on its objects, each after its object. A gained object is fetched with its annotations, and a lost one is deleted with them ([0028](decisions/0028-annotations.md)).

**Access changes**

- `accessChanged.gained`: the client adds the objects to its navigation tree and fetches them if they fall inside a subscribed scope.
- `accessChanged.lost`: the client immediately deletes the objects, their cached bodies and their cached files from local storage. **Decided:** the server names every object lost, below a lost container too, and the client deletes exactly those. What the user may still view below a lost container, such as a message they wrote and own, stays, as the server holds that they have it ([0062](decisions/0062-private-channel-membership.md)).
- **Decided:** both lists carry object ids. An object that moves out of every scope but is still viewable is not lost: the client receives the move event. A lapsed grant has no event, so the server also rechecks access when the user's next grant lapses ([0009](decisions/0009-events-and-audit.md)).
- **Decided:** a change that may alter access to an object and what is below it, such as a grant, a move or a mail item with its recipients, is worked out again for each subscriber only there, and for what the client holds that was last seen there. A change that may alter access anywhere, such as a group's members, a role or a disabled user, and a lapsed grant, are worked out across every scope. What the client is told is the same either way ([0166](decisions/0166-access-worked-out-where-it-changed.md)).
- **Decided:** a change that alters only the grants some principals hold on its object, through a granting field or an attachment, names them. It is worked out again only for subscribers whose user or group is among them; everyone else can view what they could before ([0168](decisions/0168-each-change-wakes-only-those-it-concerns.md)).

**Consistency**

- A write returns the sequence number it was committed at. The client shows the result as final once its cursor reaches that number, which gives read-your-writes behaviour.
- Each org account has its own connection, cursor and local store (9.4).

### 5.7 Writes and conflicts

Every change is a **mutation** with an id the client generates. The server returns exactly one result per mutation id, however many times the client retries.

**A mutation contains**

- Mutation id (UUIDv7, from the client), target object id (also generated by the client when creating), the base version, and one operation: `create`, `update` (a patch of fields), `move`, `trash`, `restore`, `link`, `unlink`, `grant`, `revoke`, `transition` (a lifecycle state change) or `invoke` (a verb a type defines).
- `objects.mutate(batch)` applies up to 100 mutations atomically: all of them or none.

**Results**

| Result | Meaning | What the client does |
| --- | --- | --- |
| `committed(seq, version)` | Applied | Marks it final once the cursor reaches `seq` |
| `conflict(current)` | Another change got there first (rules below) | Shows both versions and lets the user choose |
| `denied(verb)` | Permission missing | Rolls back the optimistic change and explains why |
| `invalid(errors)` | Failed the schema or lifecycle rules | Rolls back and shows the field errors |
| `notFound` | The object does not exist, or the user cannot see it | Rolls back and drops the object |
| `notApplied(blockedBy)` | Another mutation in the batch was refused, so none was applied | Fixes or drops the refused one, then resends the rest |

The server remembers each mutation id and its result for 7 days, so a resend returns the original result.

- **Decided:** `annotate` and `clearAnnotation` change an annotation (8.1). They name no base version: the last one set wins, and setting the same value again changes nothing. `committed` carries the annotation's id and version, 0 when cleared. In the client's outbox they wait only for earlier annotation changes and for the object's creation, and never rebase a change to the object ([0028](decisions/0028-annotations.md)).
- **Decided:** when a mutation in a batch is refused, nothing is applied. The refused result is kept for 7 days; the others return `notApplied` and are not kept. A conflict's `current` is read after the batch is undone, and left out if the user cannot view the object. `committed` also carries the object id, and the grant id for a grant. A mutation id used by another user is refused as invalid ([0010](decisions/0010-protocol-and-sign-in.md)).

**Conflict rules**

- Creates never conflict.
- **Decided:** the update rule applies to every operation, per property. An update changes the fields it names, a move `parent`, trash and restore `state`, a transition `lifecycle_state`, an ownership transfer `owner` and an inheritance switch `inherits`. A mutation conflicts only if one of its properties changed after its base version, or if the event log no longer reaches back to its base ([0010](decisions/0010-protocol-and-sign-in.md)).
- An update conflicts only if a field it changes has itself changed since the base version. Edits to different fields of the same record merge automatically.
- Messages and mail can only be edited by their author, so the latest edit wins.
- Collaborative documents never conflict: CRDT updates merge (5.8).

**Outbox**

- Mutations are written to the local database first and shown straight away, marked as pending.
- They are sent in order for each object, and resent after reconnecting. A mutation that has been rejected is never resent.
- **Decided:** a later change to an object waits for the earlier one and is rebased on the version it produced; a batch holds at most one change per object. A refused change blocks the changes built on it ([0017](decisions/0017-client-core-and-mac-app.md)). **Decided:** only what the person wrote keeps its refusal, shown where it is as "Not sent" until they send it again or delete it: a message posted, mail sent and an issue filed. Every other refused change, such as a read mark, a star, a move or a rename, is undone with the changes built on it, and the server's version shows again; the core logs what it undid and why, and the person is shown nothing. Refusals an older app kept are undone at the next start ([0148](decisions/0148-refused-changes-are-undone.md)).
- **Decided:** an outbox entry may ask an app to act (7.3), with the mutation's id as the action's. It is ordered by the object it concerns and never rebased. A batch goes in order: runs of mutations in one `mutate`, each action in its own `act`. A done action reports a sequence number at or above all it wrote and is final when the cursor reaches it; an app's refusal in words is a `refused` outcome; a failure of the server leaves it pending ([0054](decisions/0054-message-windows-and-queued-actions.md)).

### 5.8 Collaborative documents and presence

**Documents**

- Opening a document calls `objects.openDoc(id)`. This returns a `DocSession` capability, which exchanges `yrs` state vectors and then streams incremental updates in both directions.
- The server checks `edit` on every incoming update, saves it, and forwards it to other open sessions. Read-only viewers receive updates but cannot send them.
- Edits made offline are kept locally as CRDT updates and merge cleanly on reconnect.
- Comments are anchored to text by a mark, so they stay attached while the text around them changes.
  **Decided by Spike 3:** a comment is a `comment` mark on the text it covers, carrying the comment's id, with the comment itself in the document. Relative positions alone are lost when a paragraph split moves the text, because the editor binding re-creates moved text; the mark moves with it. The server and core read marks from the text's formatting attributes. Text offsets count UTF-16 code units, as Yjs does ([0013](decisions/0013-collaborative-editing.md)).
- **Decided:** `Objects.openDoc(id, stateVector, listener)` needs `view`. It sends the listener what the client lacks, and returns a `DocSession`, the server's state vector and whether the user may edit. Updates cross in parts of at most 512 KiB, with at most 8 MiB in one update, and `scribant-docs` checks each one before it is stored. `edit` on a live document is checked in the transaction that stores each update. Each stored update is announced on one PostgreSQL channel without its content; every node wakes its sessions of that document, which read it through the store as their user. A session is not sent its own updates, is sent the whole document when what it lacks has been compacted, and ends once its user cannot see the document ([0107](decisions/0107-document-sessions-and-storage.md)).
- **Decided:** a comment's text is a shared annotation of the Docs app, `coldline.docs.comment`, keyed by the id its mark carries; a thread's state is `coldline.docs.thread`. Someone with `comment` but not `edit` may send an update that only adds comment marks, and adds or takes back their own suggestions. The store checks this against the document before storing it, and the update must follow on from what the server holds. A suggestion is an `insertion` or `deletion` mark carrying `{id, by, at}`; accepting or rejecting one is an edit. Each version holds the document's Yjs snapshot, so documents keep deleted items (`skip_gc`, and `gc: false` in the editor). `openDoc` also says whether the user may comment ([0108](decisions/0108-document-comments-suggestions-versions-cursors.md)).

**Presence** (online status, typing, document cursors)

- Ephemeral: held in server memory, never written to the event log or database.
- Sent only to users who can `view` the container or document it relates to.
- Rate-limited: for example, at most one typing signal every 3 seconds per user per conversation.
- **Decided:** presence is per container. A client watches the containers it shows (needs `view`) and is told everyone online who can view each, active or idle, and everyone typing there (needs `createChild`); the watch ends when the watcher loses `view`. A session is online from `Session.presence` until its connection ends, so scripts never are, and a restarted server rebuilds presence as clients reconnect. Access is worked out again through the store whenever an event may have changed it or a grant lapses; if the store cannot be read, nothing is sent. Presence reads the hub's event heads (decision 0168): a change is worked out again only for the watched containers at or below its object, and, when it names whom it reaches, only for those people, so that it costs the people it can reach rather than everyone online ([0032](decisions/0032-presence.md)). A typing signal lapses after 6 seconds. Document cursors come with the Docs app ([0032](decisions/0032-presence.md)).
- **Decided:** a document can be watched as a container is. `Presence.cursor` places a session's cursor there as two Yjs relative positions of at most 256 bytes each, at most once every 50 ms; the watcher is told everyone else's cursor. A cursor goes when its session stops watching, leaves or loses `view` ([0108](decisions/0108-document-comments-suggestions-versions-cursors.md)).

### 5.9 Files

- **Upload:** `files.beginUpload(parent, name, size, type, sha256)` returns a ticket. The client then sends 8 MiB chunks with `PUT https://<org>/files/upload/<ticket>/<n>`. Uploads can resume: the client asks which chunks arrived. `files.finishUpload(ticket)` checks the hash, optionally runs a malware scan, and creates the file object (or a new version of it). Previews and thumbnails are generated afterwards.
- **Storage** is by SHA-256 hash. Duplicates are removed only within one org: sharing across orgs would reveal whether another org holds the same file.
- **Download:** `files.download(id, version)` returns a ticket URL, valid for 5 minutes and tied to the session. HTTP range requests are supported for streaming and resuming.
- **Limits:** 5 GiB per file by default, configurable per org.
- **Decided:** tickets are 32 random bytes, stored only as hashes. An upload ticket lasts 24 hours while its device and user are active; a download ticket lasts 5 minutes, ends with its session, and checks `view` on every use. A ticket that does not work gets 404; a client whose download ticket has lapsed asks for a fresh one once before it gives up ([0167](decisions/0167-the-large-fixture-org.md)). `finishUpload` takes the upload's id, so the ticket goes only over HTTPS. Each 8 MiB part is sealed as it arrives, in 64 KiB AES-256-GCM segments, and stored under a random name, never its hash, which is kept only in the database. Duplicates are found when the upload finishes, after its hash is checked. Image thumbnails are made by a job, at most 512 pixels on the long side ([0031](decisions/0031-files.md)).
- **Decided:** `beginUpload` may take `newFile`, the id the client chose for the new file, so a message can name it before it arrives. It must be a v7 id no object has, and only one upload claims it at a time. `Files.attachments` gives the org's Attachments container, made the first time it is asked for ([0076](decisions/0076-attachments.md)).

### 5.10 Push notifications

- **Mobile payloads carry no content.** Apple and Google receive only an account id and a random notification id. They never see a sender, subject or text.
- On iOS, a Notification Service Extension (and on Android, the FCM handler) wakes up, authenticates with the device key, fetches the content with `notifications.fetch(id)`, and builds the notification on the device. If it can't do this within the platform's time limit, it shows a generic "New activity in \<org>".
- The device key sits in a keychain group that the app and its extension share, so the extension can sign without the app running.
- **Push relay:** Apple and Google only accept pushes signed with the app publisher's credentials, so we run a push relay. Self-hosted servers send content-free payloads through it. The relay never sees content. An org that doesn't want to use the relay can turn mobile push off. **Decided (2026-12-30, Aaron):** the relay stays on our instance's machine for the gate trial, and moves to a small host of its own, apart from our instance and its org, once a few outside teams use it; it moves by DNS ([0162](decisions/0162-phase-4-plan-approved.md)).
- The server decides what triggers a notification (mentions, direct messages, mail, plugin alerts) based on each user's preferences.
- Desktop clients keep their connection open and raise notifications locally. They need no push service.
- **Decided:** `notifications.fetch(id)` is `Session.notifications`, and gives the notification with its object only to its holder while they can still view the object; anything else is not found. Notifications are kept 30 days ([0033](decisions/0033-notifications.md)).
- **Decided:** the app's badge on iOS and iPadOS is the count of unread notifications, not of every unread message. Until the hosted service, the relay runs in its own container on our instance ([0120](decisions/0120-phase-3-scope.md)).
- **Decided:** a server signs each request to the relay with an Ed25519 key of its own, registered once, over the path, the time and the body's digest; a push is taken once, within five minutes of the relay's clock. A push names a device's token, its push environment, the account's id and the notification's id, and nothing more; Apple is sent the two ids and the fixed fields that run the service extension. The relay keeps only the registered keys, answers `410 Gone` for a token Apple reports gone, and limits each server, each device and each registering address. It reaches Apple over HTTP/2 with an ES256 provider token, and is reached at `https://push.scribant.app`, behind the machine's web server ([0143](decisions/0143-the-push-relay.md), [0199](decisions/0199-addresses-under-scribant-app.md)).
- **Decided:** every server uses our relay unless `[push]` says otherwise, with a key of its own sealed with the master key and registered on first use; an org turns mobile push off as a policy. A phone registers its own token, which goes when the device is revoked or Apple says it is gone. A notification that alerts queues a push job, which sends only if its holder is using none of their devices, to each of their active phones with a token that they have not muted, naming the phone's device id as the account. The extension signs in as the device through the Rust core linked into it, with what it needs kept in the shared keychain group, and words the notification from the app's Fluent strings ([0144](decisions/0144-push-in-the-app.md)).

### 5.11 Offline storage

- One SQLite database per account, encrypted with SQLCipher. Its random key is kept in the OS keystore, readable once the device has been unlocked after starting up (5.3).
- Cached files are encrypted with the same key hierarchy.
- Org policy can: limit or forbid offline caching (for example on unmanaged devices), and wipe local data after a set time without connecting (default 30 days).
- Signing out, revocation (5.3) and access-lost events (5.6) all delete the data concerned.
- **Decided (2026-12-24):** an org says after how many days without connecting a device deletes what it holds of it: 30, 60 or 90, or never (10.2). It is 30 for a new org, and never for an org made before the setting existed, until someone who runs it says otherwise, so that an upgrade wipes nothing. Every device is told the time with its directory, and notes when it last signed in and, while it stays connected, each hour. A device that finds it has been away longer removes the account as a revoked one does, key and all, before it tries to connect: the person joins again. The server holds to the same time: a device that comes back after longer is revoked as it signs in, which is audited, and so wipes itself whatever it did while away. Forbidding or limiting what a device keeps offline is not built.
- **Decided (2026-12-29, Aaron):** a server that is a demo says when it ends (`[demo] ends_at`), and every device is told with its directory. The app shows the time on Home. At that time a device removes the account, key and all, whether it is connected, offline, or opened again later, and says that the demo has ended. No other server has an end ([0198](decisions/0198-demo-servers.md)).
- **Decided:** SQLCipher 4.20 or later through `rusqlite`, with CommonCrypto on Apple platforms; each account in a folder named by a random local id; the key in the data protection keychain, on this device only ([0017](decisions/0017-client-core-and-mac-app.md)).
- **Decided:** objects are held as the server sent them. When the envelope's fields change, the store's next migration forgets what is held, and the next sign-in takes it again. What is waiting to be sent stays ([0064](decisions/0064-held-objects-change-shape.md)).
- **Decided:** cached files are sealed in 64 KiB AES-256-GCM segments under a random cache key kept in the encrypted database. Downloads resume after whole segments and are checked against the file's SHA-256. The cache holds at most 2 GiB and removes what was used least recently. Uploads wait in the encrypted database and resume after a drop or a restart; one into a folder just made on the device waits until the server has the folder ([0031](decisions/0031-files.md)).
- **Decided:** the client keeps every update of a document it has made or been sent, so a document opens offline, and counts the user's edits and how many the server has stored. On every connection it opens a session for each open document and each with edits not yet stored, and sends what the server lacks. A lost or purged document is deleted from the device with its object ([0107](decisions/0107-document-sessions-and-storage.md)).
- **Decided:** a file being attached is sealed into the cache when it is attached, uploaded from there, and kept there until it is uploaded. Content leaves the cache in the clear only when the person asks: Open writes a plain copy into a folder of the app's own, emptied when Scribant starts and quits, and Save As writes one where they choose ([0076](decisions/0076-attachments.md)).

### 5.12 Versioning and compatibility

- **Schema rules:** add fields and methods only. Never renumber, retype or remove; mark retired fields as deprecated instead.
- `ServerInfo` reports a date-based protocol version (for example `2026.11`) and a set of feature flags. The client hides features the server doesn't offer.
- A breaking change gets a new interface (for example `SessionV2`), offered alongside the old one for at least 12 months.
- A client supports servers up to 12 months older than itself. A server accepts clients up to 12 months older, and tells anything older to update.

### 5.13 Limits and resilience

- Reconnects back off exponentially with random jitter, from 1 second up to a maximum of 60 seconds.
- Each session has rate limits. Going over returns `rateLimited(retryAfter)`.
- At most 100 mutations per batch and 1 MiB per frame. Message bodies are capped (for example 40,000 characters). Anything bigger becomes a file or document.
- The server can ask a client to reconnect elsewhere (`goAway`), for example during a rolling upgrade.
- **Decided:** when the app comes back to the front, as on iOS after a time in the background, each account asks the server something at once. With no answer in five seconds it gives the connection up and makes another, and a wait to try again is cut short: iOS closes a suspended app's sockets without telling it ([0121](decisions/0121-the-ios-app.md)).

## 6. Server implementation

The server is one Rust binary, `scribant-server`, built as a modular monolith. A small org runs it on one machine next to PostgreSQL. The hosted service runs many copies behind a load balancer, with the same code and different settings. Every write is one PostgreSQL transaction that covers the object, the permission data, the event and the audit record together. What happens afterwards (fan-out, indexing, plugins) is driven from the event log.

**Principles**

- PostgreSQL is the single source of truth. Every other store (search index, caches, presence) can be rebuilt from it, or is temporary.
- No step in a write can be lost: if the transaction commits, its event exists, and everything after it can be replayed from that event.
- Server nodes are stateless apart from their WebSocket connections and caches. Any node can serve any org.
- No content in operational logs or metrics. Content goes only into the database, files, the search index and the audit log.
- A self-hosted install is one binary, one PostgreSQL database and one directory or S3 bucket. Nothing else is needed for an org of a few hundred people.

### 6.1 Language and crate layout

- **Decided:** Rust, sharing protocol and model crates with the client core.
- One Cargo workspace. The server binary and the client core share the protocol, model and permission crates (table below).

| Crate | Responsibility | Used by |
| --- | --- | --- |
| `scribant-proto` | `.capnp` schemas and generated code | Server, client core |
| `scribant-model` | Envelope, type registry, schema validation, migrations | Server, client core, SDK |
| `scribant-authz` | Roles, grants, access boundaries, `can()` evaluation (4.14) | Server (the client core only for display hints) |
| `scribant-store` | The only PostgreSQL access layer; every query takes a permission context | Server |
| `scribant-events` | Event log, cursors, fan-out, subscription filtering. **Decided:** also presence, held in memory ([0032](decisions/0032-presence.md)) | Server |
| `scribant-search` | Indexing and permission-filtered queries. **Decided:** Tantivy, the index only narrowing; the store decides ([0035](decisions/0035-search.md)) | Server |
| `scribant-files` | Uploads, downloads, content-addressed storage, previews. **Decided:** also the blob format and the org file keys; the `Range` parser is in `scribant-proto`, shared with the client core ([0031](decisions/0031-files.md)) | Server |
| `scribant-formats` | **Decided:** Scribant Rich Text to and from Markdown and DOCX, for importing and exporting documents and for Chat's and Claude's Markdown; both readers fuzzed ([0111](decisions/0111-import-export-and-templates.md)) | Client core, server |
| `scribant-converter` | **Decided:** the preview converter, a service in a container of its own with no network: PDFs, Office files and videos made into a first page or frame, and Office files into a PDF; and the socket protocol the server sends it files by ([0110](decisions/0110-the-preview-converter.md)) | Server, the converter's container |
| `scribant-docs` | Collaborative document sessions (`yrs`). **Decided:** the Yjs state both sides check and merge: every update and state vector from the network is read here, without panicking, and fuzzed; the sessions themselves are in the server and the client core ([0107](decisions/0107-document-sessions-and-storage.md)). **Decided:** a count that claims more entries than its bytes could hold is refused before `yrs` reserves room for them, and every write transaction is dropped under a guard of its own, because `yrs` can fail a second time committing what a failure left half done. ([0117](decisions/0117-what-fuzzing-documents-found.md)). **Decided:** `yrs` 0.28.2 reads freed memory applying some updates, and can loop for ever reading an array, so until a release has the fixes Scribant builds its own copy in `third_party/yrs`, and a weekly check says when upstream moves ([0118](decisions/0118-a-patched-copy-of-yrs.md)). **Decided:** the copy refuses a subdocument in an update, because `yrs` never frees a document that holds one, and Scribant's documents hold none ([0122](decisions/0122-subdocuments-are-refused.md)) | Server, client core, store |
| `scribant-plugin-host` | WebAssembly runtime and the host side of the SDK. **Decided:** the native host comes first, in Phase 1; the WebAssembly runtime joins it in Phase 5 behind the same surface ([0029](decisions/0029-native-sdk.md), [0091](decisions/0091-phase-2-documents-and-support.md)) | Server |
| `scribant-sdk` | The guest side of the SDK that plugins and the built-in apps compile against | Plugins, built-in apps |
| `scribant-chat`, `scribant-mail`, `scribant-issues`, `scribant-docs-app` | The built-in Chat, Mail, Issues and Docs apps (7.8), on the SDK alone. **Decided:** Docs is `scribant-docs-app`, apart from `scribant-docs`, which reads and checks documents ([0108](decisions/0108-document-comments-suggestions-versions-cursors.md)) | Server |
| `scribant-test-app` | An app that proves the SDK, used only in tests ([0029](decisions/0029-native-sdk.md)) | Tests |
| `scribant-smtp` | SMTP gateway: inbound, outbound, filtering. **Decided:** named for the `smtp` role, apart from the Mail app's `scribant-mail` ([0098](decisions/0098-mail-coming-in.md)) | Server |
| `scribant-media` | LiveKit room and token management | Server |
| `scribant-push` | Push relay client (and the relay service itself) | Server, relay |
| `scribant-server` | The binary: configuration, wiring, HTTP and WebSocket listeners | — |
| `scribant-client-core` | The client's sync engine, local store, outbox and keys (section 9) | Clients |

**Core libraries:** `tokio` (async runtime), `axum` (HTTP and WebSocket), `capnp` and `capnp-rpc`, `sqlx` (PostgreSQL), `tantivy` (search), `wasmtime` (plugins), `yrs` (CRDT; our patched copy, [0118](decisions/0118-a-patched-copy-of-yrs.md)), `rustls` (TLS), `object_store` (S3 or local disk), `tracing` with OpenTelemetry (observability).

### 6.2 Runtime and the write path

The server runs on `tokio`. `axum` serves HTTP and accepts WebSocket upgrades, and each WebSocket hosts one Cap'n Proto RPC session. Every mutation follows the same path: check, validate, then a single transaction. Everything that happens after the commit is driven by the event log.

![Write path · checks, one transaction, then event-driven follow-up](images/write-path.png)

A permission failure, a schema error or a plugin validator can each stop the write before anything is stored. Once the transaction commits, the client gets its sequence number straight away. Fan-out, indexing and plugin handlers each catch up from the event log independently, so a slow indexer never delays a reply.

- **Inside the transaction:** the object row and its indexed fields, the history row, any permission boundary changes (4.14), the event row with the org's next sequence number, the audit row, and the stored mutation result (for idempotency). **Decided:** one event, and one audit row with the same sequence number, for each object the commit changes ([0009](decisions/0009-events-and-audit.md)).
- **Concurrency:** writes to the same org are ordered by the sequence counter. Reads never wait for writes (PostgreSQL MVCC).
- **Back-pressure:** each session has a limited number of RPC calls in flight. Requests beyond that limit queue, and then return `rateLimited`.
- **Decided:** the server holds at most `database_connections` connections to PostgreSQL, shared by its RPC workers, event subscribers and job workers: by default two for each core, at least 16 and at most 80 ([0169](decisions/0169-database-connections-follow-the-cores.md)). They run with PostgreSQL's JIT compiler off: on the large org it spent 275 ms compiling a 306 ms query of what a reconnecting device may see, and the server's queries are short enough that compiling them never pays.
- **Decided:** a connection that sends no request, or sits idle between requests, is closed after `header_timeout_secs` (30 s), and TCP keepalive closes one whose peer vanished. At most `max_connections` (10,000) are open at once; beyond that, new ones wait in the kernel's queue. A failing accept pauses and is logged once a minute. The Compose file rotates each container's logs, at most five files of 10 MB ([0081](decisions/0081-connection-limits-and-bounded-logs.md)).

### 6.3 Database design

There is one PostgreSQL database for each instance. Every table carries `org_id`, and row-level security enforces org isolation as a second line of defence behind `scribant-store`.

| Area | Tables | Notes |
| --- | --- | --- |
| Orgs | `orgs`, `org_hosts`, `org_signing_keys` | Settings, key ids, event sequence counter. **Decided:** host names are in `org_hosts`, readable before sign-in because they are public ([0010](decisions/0010-protocol-and-sign-in.md)). **Decided:** the signing key's private half is stored only sealed with the master key ([0011](decisions/0011-enrolment-and-revocation.md)) |
| People | `principals`, `users`, `group_members`, `principal_closure` | `principal_closure` flattens nested groups into (principal, group) pairs, so a principal set is a single lookup |
| Devices | `devices`, `enrolment_codes` | Public key, platform, key kind (hardware or software), attestation, state (pending, active, revoked), last seen. **Decided:** keyed by (org, id); the key is a P-256 point in uncompressed form ([0010](decisions/0010-protocol-and-sign-in.md)). **Decided:** a key is unique in its org; codes are stored as hashes, with when they were used, by which device, or when they were withdrawn ([0011](decisions/0011-enrolment-and-revocation.md)) |
| Types | `types`, `roles` | Type definitions (JSON) by name and version; built-in and custom roles with their verbs |
| Objects | `objects`, `object_ancestors` | Envelope columns, the ancestor path, plus `body` as JSONB. Indexed on (org, parent), (acl\_root) and (org, type, modified). **Decided:** `object_ancestors` holds a row for each object and each of its ancestors, kept by triggers as objects are made and moved, and every query for what is below an object reads it. Row-level security lets PostgreSQL use an index only for a leakproof operator, which equality is and the path's array operators are not, so a test on the path read every object in the org ([0185](decisions/0185-ancestors-by-equality.md)) |
| Indexed fields | `object_fields` | One row per indexed field value: typed columns for text, number, time and reference. Plugin types need no schema changes (DDL) |
| History | `object_versions`, `doc_updates`, `doc_snapshots` | Versions and edit history; CRDT updates and compacted snapshots for documents |
| Links | `links` | Source, target, link type, creator, time; indexed both ways. **Decided:** keyed by (org, source, target, type), deleted with either end ([0029](decisions/0029-native-sdk.md)) |
| Annotations | `annotation_kinds`, `annotations` | **Decided:** one row per (object, kind, holder, key), with the holder null for a kind with one per object; an id, a version and the value as JSONB; deleted with its object. Events name the annotation in `annotation_id`, and the holder of a private one in `private_to` ([0028](decisions/0028-annotations.md)). **Decided:** notifications are annotations of one kind, found by a partial index on org and time, and removed after 30 days by a daily job ([0033](decisions/0033-notifications.md)) |
| Permissions | `grants`, `access_entries`, `org_role_assignments` | `access_entries` is the stored (boundary, principal, role) set described in 4.14. **Decided:** a grant from a field (4.12) names the field, its place in it and whether it is hidden; one explicit grant per (object, principal, role), and one row per principal in each field ([0030](decisions/0030-implicit-grants.md)) |
| Events | `events` | Partitioned by day; dropping old partitions enforces the 30-day window. **Decided:** the store creates the partitions for yesterday, today and tomorrow before writing; a job drops old ones ([0009](decisions/0009-events-and-audit.md)). **Decided:** the instance's daily job drops each day's partition older than 30 days ([0026](decisions/0026-job-queue.md)) |
| Idempotency | `mutation_results` | Mutation id → result, kept 7 days. **Decided:** keyed by (org, mutation id), with the actor; a job removes old rows ([0010](decisions/0010-protocol-and-sign-in.md)). **Decided:** each org's hourly job removes rows older than 7 days ([0026](decisions/0026-job-queue.md)) |
| Files | `blobs` | Content hash, size, storage key, reference count. Each file object points at a blob. **Decided:** also `org_file_keys`, `uploads`, `upload_parts`, `file_versions` and `download_tickets`; a blob is unique per (org, hash) and holds its wrapped data key; `grants.via` names an attachment's source ([0031](decisions/0031-files.md)) |
| Compliance | `retention_policies`, `legal_holds`, `hold_members`, `exports` |  |
| Admin | `emergency_access`, `plugin_installs`, `plugin_scopes` |  |
| Plugin settings | `plugin_settings` | **Decided:** keyed by (org, plugin, key), holding a JSON value or a secret sealed with the master key, never both; changes audited by key alone ([0029](decisions/0029-native-sdk.md)) |
| Jobs | `jobs` | The background job queue (6.4). **Decided:** a job belongs to an org or to the instance; each org sees only its own, and only the store's worker transactions see every org's; rows hold kinds and ids, never content ([0026](decisions/0026-job-queue.md)) |
| Audit | `audit.log` | A separate schema whose database role can only insert. Rows are hash-chained per org (6.12). **Decided:** the schema belongs to `coldline_audit`, a role that cannot log in, installed by an administrator; the server's role may only call `audit.append`, and the store refuses to start otherwise ([0009](decisions/0009-events-and-audit.md)) |

**Write ordering**

- Each org has one event sequence counter, incremented inside every write transaction. This puts writes for the same org in a single order. Writes for different orgs run in parallel.
- That ordering limits a single org to a few thousand writes per second, which is far more than any org needs and keeps the sync model simple. It can be revisited later if needed.

### 6.4 Event fan-out, search and background jobs

All work that follows a commit reads from the event log, so nothing is lost if a node crashes after it commits.

**Fan-out to clients**

- After a commit, the node that wrote it runs `NOTIFY` with the org id and the new sequence number. Every node that holds sessions for that org reads the new rows from `events` and filters them for each session.
- Each object also stores `path`, the ids of all its ancestors (at most 32). Checking whether an event belongs to a session's subscribed containers then only means checking whether any subscribed id is in the event's path.
- The permission filter uses the session's cached set of readable boundaries, plus implicit readers, as in 4.15.
- **Decided:** each event is marked when it may change who can see what, in one subtree or anywhere in the org. On such an event a subscriber works out again what its user can view in its scopes and sends the difference. In Phase 0 this runs in PostgreSQL for each batch of events; the per-session cache is an optimisation for later. A subscriber also polls every 30 seconds, so a lost notification only delays delivery ([0009](decisions/0009-events-and-audit.md)).
- **Decided:** each node reads each event's head once for the org, keeping the latest few hundred: what a subscriber needs to tell whether the event may concern it. A subscriber reads the events in a transaction of its own only if one may: one that may change its user's access or directory, or one on an object its client holds, below a container its client holds, or owned by its user. Otherwise it only moves its cursor on. It reads its user's directory again only after a change that may alter it ([0168](decisions/0168-each-change-wakes-only-those-it-concerns.md)).
- On a single node this all happens inside one process. PostgreSQL `LISTEN/NOTIFY` is enough for the hosted service too. A message bus (such as NATS) can be added later without changing the design.

**Search indexing**

- One Tantivy index per org, on local disk. The indexer follows the event log from its own stored cursor.
- Each indexed item holds: object id, type, `acl_root`, implicit readers, `path`, modified time, and the searchable text (fields marked searchable, document snapshot text, and text extracted from files).
- Text is extracted from PDF and Office files by a background job running in a sandboxed subprocess, because file parsers are a common attack route.
- The index can always be rebuilt from PostgreSQL and the stored files. In the hosted service, dedicated search nodes hold the indexes, and queries are routed to the node that holds the org's index.
- **Decided:** each org's index is in `search_dir`, readable only by the server's user, and each node keeps its own. The cursor is committed with the documents, as the commit's payload. An index of another schema version, one that cannot be read, or one whose next events have been dropped is built again: from the log's head, reading every object in one snapshot. The indexer is woken by each commit's `NOTIFY` and polls every 30 seconds. It reads each object an event names as it is now, and reads again the whole subtree of an event that may change access below it (moves, grants, inheritance, attachments). Words are split at anything not a letter or digit, lowercased and stripped of accents, with no stemming or stop words. Every word must match, the last also as the start of a word, and titles weigh three times the text. Until the sandboxed converter in Phase 2, files are found by name ([0035](decisions/0035-search.md)). (Changed 2026-11-23: files are found by their text too: see the decision below.)
- **Decided:** a document adds its words to the index, from its snapshot and later updates, read again when it is compacted, and its shared comments. A file adds the text of its current version: plain text is read by the server, and the text of PDFs and Office files by the preview converter, in the job that makes the preview. The text is at most 1 MiB, and is kept in `file_versions.text` so that the index can be rebuilt. An issue adds its key (`BUG-142`), and a ticket's mail item adds the ticket's key (`SUPPORT-318`). Files stored before this were queued for the job again ([0114](decisions/0114-search-text-and-document-notifications.md)).

**Background jobs**

- A job queue kept in PostgreSQL (`jobs`, claimed with `FOR UPDATE SKIP LOCKED`). No separate queue service is needed.
- Jobs run at least once, so every handler must be safe to run twice. Failures retry with backoff. After 10 failures a job is parked and shown in the admin console. **Decided:** an org's are listed and run again with `scribant admin jobs`, and the instance's own with `scribant instance-jobs` on the server's machine ([0042](decisions/0042-admin-cli.md)).
- **Decided:** a worker holds a job by a 5-minute lease and runs it for at most 4 minutes; a claim counts as an attempt, so a job whose workers keep stopping is parked too. Retries wait 10 seconds, doubling up to an hour. Recurring jobs are queued again when they finish. Each node runs `job_workers` workers (default 2), woken by `NOTIFY` or the next job falling due. An org's Owners and Admins see its parked jobs and run them again, audited ([0026](decisions/0026-job-queue.md)).
- **Decided:** a file's preview is one job, `thumbnail`, queued for every file that may have one. An image is decoded in the server; a PDF, Office file or video is sent to the preview converter, which also sends back the text of a PDF's or Office file's pages ([0114](decisions/0114-search-text-and-document-notifications.md)), a container of its own with no network, a read-only filesystem and almost no privileges, which refuses to start if any interface but loopback is up. It takes one file at a time over a Unix socket, opens it with LibreOffice, MuPDF or FFmpeg as a user of their own, each under a time limit, and then kills every process of that user and removes everything the job wrote before the next file, which may be another org's. Its reply is fuzzed and treated as hostile: the server decodes the picture again into the thumbnail and keeps a PDF only for an Office file. A converter that cannot be reached fails the job, to be tried again; an install without one has previews of images only ([0110](decisions/0110-the-preview-converter.md)).
- Job kinds: previews and thumbnails, text extraction, malware scanning, purging trash, retention disposal, type migrations, recomputing large permission trees, eDiscovery exports, push delivery, expiring grants, dropping old event partitions, compacting CRDT history.

### 6.5 Tenancy and encryption at rest

Orgs that share an instance are kept apart at every layer. Data at rest is encrypted twice: by the storage underneath, and by Scribant itself for file contents, using a key for each org.

**Tenancy**

- Each transaction sets `coldline.org_id`, and row-level security policies refuse any row from another org.
- Each org has its own search index directory, its own object-storage prefix and its own keys.
- Rate limits and job quotas apply per org, so one busy org cannot slow the others down.
- Larger hosted customers could later get a dedicated instance with their own database and nodes.

**Key hierarchy**

1. **Instance master key:** in a KMS or HSM (cloud KMS for hosted; Vault, a KMS, or a passphrase-unlocked key file for self-hosted). It never leaves that store. **Decided for Phase 0:** a key file that only the server's user can read, made by `scribant master-key create`. It seals each org's signing key with AES-256-GCM, bound to the org id. This is for Phase 0 only: before any real deployment, a passphrase, KMS or Vault replaces the file ([0011](decisions/0011-enrolment-and-revocation.md)). **Decided:** from Phase 1 the key file is locked with a passphrase, through Argon2id (64 MiB, three passes) and AES-256-GCM, with the cost and salt covered by the seal. The passphrase is read at start from `master_key_passphrase_file`: a Docker secret, kept apart from the key and its backups. `scribant master-key change-passphrase` locks the same key with a new one. Files without a passphrase are no longer read ([0036](decisions/0036-master-key-passphrase.md)).
2. **Org key:** one per org, stored wrapped by the master key, and unwrapped in memory while the server runs.
3. **Data keys:** one per blob (file, document snapshot, recording), stored wrapped by the org key. Blobs are encrypted with AES-256-GCM.

**Decided:** the org key is sealed by the master key, bound to the org and the key's version, in `org_file_keys`, and made when the org first needs it. A data key is wrapped bound to the org and the blob. Each part has a key of its own from the data key and a random salt ([0031](decisions/0031-files.md)).

**What each layer covers**

| Data | Storage encryption | Scribant encryption with the org key |
| --- | --- | --- |
| Files, document snapshots and updates, recordings | Yes | Yes |
| Object envelopes and bodies in PostgreSQL | Yes | No: the database must be able to query them |
| Search index | Yes | No |
| Backups | Yes | Blobs: yes. Database dump: encrypted with the org key on export |

**Uses of the org key**

- **Crypto-shredding:** when an org leaves, destroying its org key makes every blob unreadable, including copies in backups.
- **Rotation:** rotating the org key rewraps the data keys and leaves the blobs as they are. Default: once a year.
- **Customer-managed keys (hosted, later):** the org key is wrapped by a key in the customer's own KMS, which they can revoke.
- **Other secrets of the org:** a mail domain's DKIM private key is sealed under the org key, bound to the org, its purpose and the domain ([0096](decisions/0096-mail-domains-and-external-contacts.md)).

### 6.6 Plugin runtime

Plugins are WebAssembly components run by `wasmtime`. The SDK is defined as WIT interfaces, the WebAssembly component model's interface language. A plugin can only reach the outside world through those host functions, and each one goes through `scribant-store` with the plugin's permission context.

- **Context:** every call carries the org, the plugin's identity, the acting user (if there is one) and the approved scopes. Access is checked as in 4.13.
- **Isolation:** a fresh instance for each call, taken from a pre-started pool so calls stay fast. Default memory limit 128 MiB. No file system. Network access only through the host's HTTP function, and only to hosts on the plugin's allow list.
- **Time limits:** epoch interruption cuts calls off: 200 ms for validators that run before a commit, 5 s for actions, 30 s for background handlers.

| Hook | When it runs | Can it block the write? |
| --- | --- | --- |
| Validator | Inside the write transaction, before commit | Yes: it can reject with a reason |
| Event handler | After commit, fed from the event log; retried on failure | No |
| Action | When a user invokes it (a button or a form submission) | Not applicable |
| Scheduled job | On a cron schedule, as a background job | Not applicable |
| UI provider | When a client opens a plugin view; returns data for the server-described UI | Not applicable |

- Plugins store their data as objects of their own types, plus a small key-value store for settings. They get no private database.
- A plugin that keeps failing or timing out is disabled automatically, and Plugin admins are told.

### 6.7 Media

- LiveKit runs beside the server: bundled settings for self-hosted installs, and our own LiveKit clusters per region for hosted orgs.
- Joining a call: the client asks `calls.join(callId)`. The server checks `view` on the call object, then returns a short-lived LiveKit room token. A call object records the participants and how long the call lasted.
- Media is encrypted in transit (DTLS-SRTP). LiveKit's TURN service handles restrictive networks.
- **Recording:** LiveKit Egress writes recordings into Scribant's file storage, encrypted per blob, and creates a recording object under the call. Transcription runs as a background job (where it runs is still open, see 8.5).

### 6.8 SMTP gateway

**Decided:** the gateway, inbound and outbound, comes in Phase 2, so customers' support email reaches Scribant and is answered from it (8.3) ([0091](decisions/0091-phase-2-documents-and-support.md)).

**Inbound**

- A built-in SMTP listener on port 25 with STARTTLS. The org's MX record points at it.
- Checks SPF, DKIM, DMARC and ARC. Spam scoring is built in, with optional rspamd for larger installs. Attachments are scanned for malware. **Decided** by Aaron: malware scanning uses ClamAV, in its own container, reached over its socket, so its GPL-2.0 code is not part of Scribant ([0093](decisions/0093-phase-2-scope.md)).
- Each recipient address is mapped to a user or role mailbox. The message becomes a mail item from an external contact, always labelled external. Messages that fail checks go to quarantine.
- HTML is sanitised on the server. Remote images are blocked by default and fetched through a proxy only when the user asks.
- **Decided:** the listener is written by hand, with STARTTLS on the instance's certificate, and acts for the instance through narrow store functions, never as a person. Unknown recipients, malware and DMARC failures under `p=reject` are refused during the session; mail is held with `451` while ClamAV cannot scan. Other failures, and a spam score of 5 or more, go to the mailbox's quarantine, from which its people may release it; unreleased mail is deleted after 30 days. An item keeps the original message, its checks, its sanitised HTML and its `Message-ID`, by which replies join their conversation; it is created and owned by the sender's external contact, written by the platform in one transaction with its files, and a message sent again with the same `Message-ID` is kept once. Remote images load only on request, through the server's `Previews.mailImage`, for the `https` images the item names, and never from private addresses. The server runs the gateway when its settings have an `[smtp]` section, and the Compose package runs ClamAV with its `mail` profile ([0098](decisions/0098-mail-coming-in.md)).
- **Decided:** mail from outside keeps its `Reply-To`: at most five addresses, as written, on the item (`answer_to`), without the org's own addresses and the sender's. A reply is addressed to them, as mail's is, and the item's header says so. They are not contacts until a reply is sent ([0194](decisions/0194-the-help-form.md)).
- **Decided:** a mailbox's people read held mail in Mail's Quarantine, as plain text, and release it or delete it. Deleting sets `coldline.mail.discarded`, a shared, audited annotation, and moves the item to the trash at once, for everyone. The app shows the sanitised HTML in a shadow root, copied again without anything that runs, loads or submits, its inline styles applied through the CSS object model so the app's content policy stays strict, and its links opened outside the app. A person may load a domain's remote images always, with `coldline.mail.images`, their own annotation ([0100](decisions/0100-external-mail-in-the-mac-app.md)).

**Outbound**

- Sending to an external address requires `mail.send_external`. Mail is DKIM-signed with the org's domain key.
- Delivered directly by MX lookup, or through a configured relay host (recommended for deliverability). Retries run through the job queue. Bounces come back as mail items.
- The admin console shows the DNS records each domain needs (MX, SPF, DKIM, DMARC) and checks they are set up correctly.
- **Decided:** a mail domain belongs to one org on the instance, and is added, checked and removed by an Owner or Admin with `scribant admin domain`. Its DKIM key is RSA-2048, selector `scribant-YYYYMM`. It needs an MX to the org's host, an SPF record authorising that host (and any relay in the server's `[mail] spf_include`), the DKIM key, and a DMARC policy. The check asks DNS afresh; the domain is verified while every record passes ([0096](decisions/0096-mail-domains-and-external-contacts.md)).
- **Decided:** `mail.send_external` is a verb of the mailbox, held by its audience as Manager. The store checks it when a mail item names an external contact, and refuses the item unless its mailbox has an external address on a verified domain, which it is sent from. The item's own write queues a `send_mail` job, which the server runs. Through `[mail.relay]` (port 587 with STARTTLS, or 465, with a password from a file and the relay's certificate checked), or else directly to each domain's MX hosts with TLS when it is offered. The message is composed from the rich text as HTML and plain text, with its attachments and inline images, at most 25 MiB, and signed with the domain's DKIM key. `To` and `Cc` show the contacts and the internal recipients that have an external address; Bcc is only in the envelope. `Message-ID` is the item's id at the domain, and replies are threaded by it. The envelope sender is `bounce+<item id>@domain`. A recipient deferred is tried again after 1, 5, 15 and 30 minutes, hourly to 8 hours, then every 4 hours, for 5 days. Each recipient's outcome is a shared annotation, `coldline.mail.outgoing`, that only the platform writes. A bounce, to the bounce address or to the mailbox about mail it sent, marks its recipients failed and joins the conversation. Three hard bounces in a row make an address undeliverable for 30 days, until mail comes from it or an Owner or Admin clears it. Mail that says it was sent by itself is marked `automatic`, and out-of-office never answers it. `[mail] hostname` is the name given to other servers, `[smtp] hostname` by default ([0099](decisions/0099-mail-going-out.md)). **Decided:** a relay such as Mailgun sends with an envelope sender of its own and keeps the bounces ([0101](decisions/0101-the-gateway-deployed.md)). The server takes Mailgun's delivery events at `/mail/relay/mailgun` instead, signed with the domain's webhook key, checked in constant time, at most 9 hours old and each taken once; a permanent failure marks its recipient failed as a bounce does, by the item its `Message-ID` names, and keeps a notice of it, as automatic mail, unread in the sending mailbox's Inbox in the item's conversation; a temporary one changes nothing ([0102](decisions/0102-mailgun-delivery-events.md)).

### 6.9 Deployment

The same binary runs in every deployment. A `roles` setting decides which parts run on each node: `api` (WebSocket and HTTP), `jobs`, `search`, `smtp`.

**Decided:** self-hosting is done with Docker.

| Profile | Shape | Typical size |
| --- | --- | --- |
| Self-hosted with Docker Compose | `docker compose up` starts `scribant-server` (all roles) and PostgreSQL, with an optional SeaweedFS for S3-style storage ([0038](decisions/0038-s3-file-storage.md)). LiveKit joins with calls. Data lives in named volumes ([0040](decisions/0040-compose-package.md)) | Up to about 500 users on one machine |
| Self-hosted, larger | The same images run as separate `api`, `jobs` and `search` containers, with external PostgreSQL and S3 storage. A Helm chart comes later | Hundreds to thousands |
| Hosted | Our regional clusters, with many orgs per instance | Any |

- **Images:** published for amd64 and arm64 on a public container registry, signed, with an SBOM attached. **Decided:** one image holds the server and the `scribant` CLI, and runs as an unprivileged user. It is published on GHCR as `ghcr.io/aaronvegh/scribant-server`, tagged `main` and `sha-<commit>`. It is signed with the project's cosign key, kept out of the public transparency log for now, with an SBOM and provenance attached ([0040](decisions/0040-compose-package.md)).
- **First start:** the container runs setup: domain, TLS (automatic ACME certificates, or the team's own), storage, the first Owner's invitation, and DNS checks for mail. **Decided:** `scribant install-audit` installs the audit schema as a database administrator, and `scribant setup --config <server config>` creates the org, its signing key and the first Owner, and prints the Owner's enrolment code and the key's fingerprint ([0011](decisions/0011-enrolment-and-revocation.md)). **Decided:** in the Compose package, `scribant init` writes the install once: the settings, a secret for each reader owned by that reader, the ports, and the master key, whose passphrase it prints. It checks everything before it writes. At every start the image makes the server's database role, which may not bypass row-level security, and installs the audit schema, then starts the server without the administrator's password. DNS checks for mail arrive with mail ([0040](decisions/0040-compose-package.md)). **Decided:** `scribant init-mail` turns mail with the outside world on in a Compose install, new or running: the gateway on the host's port 25, ClamAV in the `mail` profile, and the relay with its password as a secret, in `compose.mail.yaml` and `.env` beside the install's own files, which it never replaces ([0101](decisions/0101-the-gateway-deployed.md)). **Decided:** `scribant init-mailgun`, after it, gives the server Mailgun's webhook signing key, as a secret in `compose.mailgun.yaml` ([0102](decisions/0102-mailgun-delivery-events.md)).
- **Decided:** TLS ends at the server in every profile but a TLS proxy's, so sign-in keeps its exporter binding (5.3). With `tls.mode = "acme"` the server gets and renews its own certificate from Let's Encrypt or another ACME authority: one certificate for all its domains, proved by TLS-ALPN-01 on its own port 443, or by HTTP-01 on `http_listen`, which another web server on port 80 may forward to. The account, certificate and key are kept in `state_dir`, a restart serves the stored certificate, and renewal is due with a third of its life left. After a failed order the server waits longer each time, and keeps why it failed; setup shows that, and `scribant retry-certificate` has the server order again at once. The authority is trusted through the system's roots ([0037](decisions/0037-acme-certificates.md)).
- **Decided:** file content is kept in `files_dir` or in an S3 bucket (`files_s3`), at AWS or a compatible service, under the same names. The secret access key is read from a file, such as a Docker secret. Plain HTTP is allowed to a service on the same private network, because what is stored is sealed already. The server checks the bucket at start. MinIO's community edition is no longer published, so the Compose package's optional S3 service is SeaweedFS ([0038](decisions/0038-s3-file-storage.md)).
- **Decided (Phase 4):** a new server is set up by one command in an empty directory, `docker run … install`, given the directory and Docker's socket. It asks for the address, the certificate, where files are kept, the org's name and the Owner's, and whether an Owner may upgrade from Admin, and makes the master key's passphrase, shown once. It then writes the settings, starts the server, creates the org and shows the first Owner's code as a QR code and a link. Without the socket it writes the files and stops, for `docker compose up -d` ([0163](decisions/0163-phase-4-mockups-approved.md)). **Decided:** the installer is `scribant install`, in the server's image, which carries the `docker` command and Compose for it. It checks that the address is in DNS and, with the socket, that the port is free and the name reaches the machine. It writes what `scribant init` writes, `compose.yaml`, and the org to begin with; the server makes its master key the first time it starts, only in such an install and only while the database holds no org; and `scribant setup --first` creates the org, waits for the server to answer with its certificate, and shows the code. Without the socket the person runs `docker compose up -d` and that command ([0188](decisions/0188-how-the-installer-works.md)).
- **Upgrades:** pull the new image and restart. Database migrations run automatically (6.10). **Decided (Phase 4):** releases are listed in a feed signed with the key that signs the images, each with its version, what changed and its images by digest. The server fetches it a while after it starts and every six hours, sending nothing about itself, and tells Owners and Admins the version it runs and the newest release after it. `./upgrade`, beside `compose.yaml`, reads the feed, says what is new and asks, takes a backup and checks it without restoring it, pulls the release's images by their digests, writes them and the release's `compose.yaml` into the install, keeping what they replace, and starts the new version. If the server does not then listen, it says how to go back. The upgrade is never run from an app ([0189](decisions/0189-upgrades-from-a-signed-feed.md)). **Decided:** an install made before the code was renamed, when its service, volumes, database and settings were named `coldline`, moves once into a new install beside it with `move-from-coldline`, which leaves the old one untouched to go back to. Backups made before then are still restored ([0164](decisions/0164-renaming-the-code.md)). **Decided (2026-12-30, Aaron):** an Owner can also upgrade the server from Admin, where the install turns it on. A helper beside the server, `upgrades`, holds Docker's socket, and the server never does: it leaves a version in the database, and the helper runs the same upgrade, to that version, if the signed feed names it and it is newer. A version that does not start is undone, from Admin or at the machine: the settings go back as they were, and the version before runs again ([0200](decisions/0200-upgrading-from-admin.md)).
- **Backups:** `scribant backup` writes a consistent PostgreSQL dump plus blobs to a volume or S3 bucket, and `scribant restore` reverses it (6.11). **Decided:** a backup is one snapshot: `pg_dump` and the list of blobs come from it, so they agree. The dump is sealed like file content, under a key the master key seals, and the blobs are copied sealed, with the locked master key file and a manifest that the master key seals. Nothing in a backup reads without the passphrase. A restore checks the key, the manifest, the build, the dump and the targets before it writes anything. It goes only into an empty database and empty storage, and ends by opening every org's key ([0039](decisions/0039-backups-and-upgrades.md)). **Decided (Phase 4):** the instance takes its own backups. A `backups` service beside the server, which alone holds PostgreSQL's administrator's password, takes one when the schedule's time comes or an Owner or Admin asks: every 1 to 24 hours from an hour of the day in a named time zone, to the install's folder or an S3 bucket, kept for a number of days. They are off until set. Each is checked as an upgrade's is before it counts as good, a failure is tried again after an hour, and older backups are removed, never the newest complete one. The settings are the instance's, kept in the database, and the bucket's secret is kept sealed with the master key and never sent back. Owners and Admins are told the newest good backup, what the place holds and whatever needs someone; an instance whose orgs do not run it turns this off. A restore onto a new machine is the installer with `--restore`: with the backup's folder in `backups/`, it asks the address, the certificate, where files are kept and the passphrase, which it checks against the backup before writing anything, then restores and starts ([0190](decisions/0190-backups-on-a-schedule.md)).
- **Proposed minimum:** 2 vCPU and 4 GB RAM for a team of 50, with calls running on the same machine.
- Load balancers only need WebSocket support. Sessions don't need to stick to a node: a reconnect can land anywhere. Collaborative document updates are passed between nodes on a `NOTIFY` channel for each open document. **Decided:** one channel, `scribant_documents`, names each stored update without its content, and each node's sessions read it from the database ([0107](decisions/0107-document-sessions-and-storage.md)).

### 6.10 Upgrades

- Database migrations use expand-and-contract (add the new structure, move to it, remove the old in a later release), so old and new nodes can run side by side during a rolling upgrade. Before a node stops, it sends its clients `goAway`. **Decided:** a migration only expands. A statement that takes away what the previous release may use carries a `-- contract:` note naming the release that stopped using it, and a test checks every migration after the first deployment. The audit schema's versions are applied by `scribant install-audit` before the server starts ([0039](decisions/0039-backups-and-upgrades.md)). **Decided:** a version runs on a database that a newer one has added to. The database names the oldest release that can use it, which a contracting migration raises, and an older one refuses it ([0200](decisions/0200-upgrading-from-admin.md)).
- A single-node install restarts briefly. Clients reconnect and catch up on their own.
- Proposed release rhythm: a server release every month, each receiving security fixes for 12 months. That matches the 12-month client compatibility window (5.12). **Decided (Phase 4):** the server and the apps have one version, the workspace's. A release is cut by a pull request that raises it and adds the release's notes, then a tag. The tag publishes the apps, the server's images under the version and `latest`, and the release's entry in the signed feed (6.9), built from the notes and the images' digests and put on the site over SFTP. A release may name the oldest apps that work with it, which the server and `./upgrade` say; the protocol's version check is what refuses an app ([0191](decisions/0191-releases.md)).

### 6.11 Backups and recovery

- PostgreSQL: continuous WAL archiving plus daily base backups, so it can be restored to any point in time.
- Blobs: object-storage versioning or replication. Search indexes are rebuilt, not backed up.
- Proposed hosted targets: at most 5 minutes of data lost (RPO), service restored within 4 hours (RTO). Restores tested monthly.
- **Org export:** a complete export of one org (database rows plus decrypted blobs, in a documented format). This is used for moving between self-hosted and hosted, and for leaving Scribant entirely, and it matters for trust in an open-source product.

### 6.12 Observability and the audit log

**Operations**

- OpenTelemetry traces and metrics, Prometheus endpoint, and structured logs that contain ids but never content.
- `/healthz` and `/readyz` for orchestrators. The admin console shows job backlog, failed jobs, indexer lag and storage use.

**Audit log**

- Kept in `audit.log`, written through a database role that can only insert. No server code path can update or delete audit rows.
- Each row stores a hash of its own contents together with the previous row's hash for that org. Each day's latest hash is exported to the Auditor, so a gap or edit anywhere in the chain can be detected.
- **Decided:** the server reads the log for an Owner, an Admin or an Auditor, and only through two functions of the audit schema, which is installed at its second version before the server starts: one gives an org's rows, newest first and a page at a time, by who did it, the action, the object, the time and text; the other walks an org's chain and gives its length, its newest hash and the first row that does not hold. The server's role still holds nothing on the log's tables and cannot change or delete a row. The console's Audit and `scribant admin audit list`, `export` and `check` use them. An export is itself audited, with what was asked for; reading a page is not. Sending each day's newest hash to the Auditor, and streaming to a SIEM, come with retention in Phase 8: until then a check shows the hash to copy ([0192](decisions/0192-reading-the-audit-log.md)).
- **Decided:** `audit.append` is the only way in. `audit.verify(org)` finds the first broken row, for the Auditor and for tests. The daily export, which also catches a superuser removing the newest rows, arrives with the Auditor's tools ([0009](decisions/0009-events-and-audit.md)).
- Retention follows a policy (proposed default: 7 years). It can be streamed to the org's SIEM over syslog or OTLP.

### 6.13 The AI gateway

A new crate, `scribant-ai`, sits between the assistant (8.9, 7.10) and the model providers. It decides which model handles a request, assembles the context the person is allowed to see, carries out tool calls through the SDK, and meters usage.

**Decided: pluggable providers**

- **Hosted:** a frontier model through its provider's API by default, under terms that exclude training on customer data and keep retention to the minimum. An org can bring its own provider key instead.
- **Self-hosted:** the team configures a provider and key, or a local model server. The assistant stays off until one is configured.
- Provider adapters: the main frontier APIs, plus any OpenAI-compatible endpoint, which covers most hosted providers and local servers such as Ollama or vLLM.

**Model roles** (each configurable separately)

| Role | Used for | Typical choice |
| --- | --- | --- |
| Builder | Building apps, multi-step tasks, code | The strongest available model |
| Everyday | Answers, summaries, drafts | A fast, capable model |
| Embeddings | The semantic index | An embeddings model; a local one works well |

**Request path**

1. The assistant session sends the request with its context: the person, the open object, and the conversation so far.
2. The gateway retrieves relevant objects through search and the semantic index. Everything is filtered by `can()` as the person, and excluded spaces are skipped.
3. The provider receives only that context. Tool calls come back and run as SDK actions in the person's context (4.13), with confirmation where 8.9 requires it.
4. The audit log records the request's metadata: who, which model, which objects were read, which actions were taken. It does not record the content.

**Semantic index:** embeddings are stored in PostgreSQL (`pgvector`) with each item's `acl_root` and `path`, exactly like the search index (4.15). It is kept current from the event log and can be rebuilt at any time.

**Usage:** metered per org and per person, with limits and alerts in the admin console. Hosted plans include an allowance (10.5).

**Quality:** each release runs an evaluation suite of assistant tasks and app-building prompts, tracking answer accuracy, action correctness and the share of generated apps that pass their own tests first time.

## 7. Plugin SDK

A plugin is a signed package containing a manifest, a WebAssembly component and declarative views. It adds object types, roles, logic and UI to one org. It sees and changes data only through the SDK, under the same permissions, audit and limits as everything else. The built-in apps are written against the same SDK.

### 7.1 Principles

- **Decided:** plugins run on the server and are written for an org. They are not a public app store (one may come later).
- **Decided:** the SDK has access to the org's model, permissions and security objects, subject to declared scopes (4.13).
- A plugin is data plus logic plus views. A plugin with only types and views and no code is valid: many internal forms and record systems need nothing more.
- No direct database, file system or network access. Everything goes through host functions that check permissions and write audit records.
- Views are declared, not hand-coded. Every client draws them natively, so a plugin works on every platform the day it is installed.
- Removing a plugin never silently destroys data (7.6).

### 7.2 Anatomy of a plugin

**Package** (a `.clp` file: a zip archive signed by the publisher)

- `manifest.toml`: identity, scopes, types, roles, hooks, views
- `plugin.wasm`: the WebAssembly component (optional)
- `views/*.toml`: view definitions (they can also go inline in the manifest)
- `migrations/`: type migrations, as exports of the component
- `assets/`: icon and static images
- `SIGNATURE`: the publisher's signature over everything else

**Manifest example**

```toml
[plugin]
id        = "acme.helpdesk"          # also the namespace for its types and verbs
name      = "Help Desk"
version   = "1.4.0"
sdk       = "1"                      # SDK major version (7.7)
publisher = "Acme IT"

[scopes]
types      = { "acme.helpdesk.*" = ["read", "write"], "coldline.mail.item" = ["read"] }
verbs      = ["ticket.assign", "ticket.resolve"]
directory  = "read"                   # may look up users and groups
http       = ["status.acme.example"]  # outbound hosts allowed
notify     = true                     # may send notifications

[hooks]
validate = ["acme.helpdesk.ticket"]
events   = [{ on = "coldline.mail.item:created", in = "role-mailbox:support", handler = "mail_to_ticket" }]
schedule = [{ cron = "0 7 * * 1-5", handler = "morning_digest" }]

[roles."acme.helpdesk.agent"]
name  = "Help desk agent"
verbs = ["view", "comment", "edit", "create_child", "ticket.assign", "ticket.resolve"]

# Types are declared as in section 4.4; views as in section 7.5.
```

- **Decided:** a scope's pattern names one type or kind of annotation exactly, or every one in a namespace with `.*`; `write` needs `read`. Everything a plugin declares is in its id's namespace. Until the features they govern exist, a manifest naming `verbs`, `http` or `hooks` is refused, so that no scope goes unchecked ([0029](decisions/0029-native-sdk.md)). `notify = true` is accepted from Phase 1 step 8 ([0033](decisions/0033-notifications.md)).

### 7.3 The SDK surface

The SDK is a set of WIT interfaces in the package `coldline:sdk@1`. The host provides the imports, and the plugin implements whichever exports it needs. Every import call carries the current context, so it is checked against the acting principal and the plugin's scopes.

**Host interfaces (imported by the plugin)**

| Interface | Main functions | Needs scope |
| --- | --- | --- |
| `context` | Org, the plugin's identity, the acting user, a request id, the time | — |
| `objects` | `get`, `list-children`, `query`, `create`, `update`, `move`, `trash`, `restore`, `transition`, `invoke` | `types` |
| `links` | `link`, `unlink`, `outgoing`, `backlinks` | `types` |
| `grants` | `list`, `grant`, `revoke`. **Decided:** acting for a user, limited as the user is: only roles whose verbs they hold there, and Owner only by an Owner (4.9) ([0029](decisions/0029-native-sdk.md)) | `types` (`read` to list, `write` to change), and the user's `share` on the target |
| `directory` | Find users and groups, list a group's members, check membership | `directory` |
| `annotations` | Set, clear and read annotations (8.1). **Decided:** added ([0029](decisions/0029-native-sdk.md)) | `types` for the object's type and the kind |
| `files` | Read or write file contents as streams | `types` for `coldline.files.file` |
| `messaging` | Post a chat message, send internal mail. **Decided:** `post` and `online` ([0053](decisions/0053-chat-app-and-messaging.md)); for mail, the Mail container, mailboxes, delegates and read receipts ([0066](decisions/0066-mail-app-and-messaging.md)) | `types` for the message or mail types |
| `notify` | Send a notification to users or groups | `notify` |
| `http` | Outbound HTTPS requests, only to allowed hosts | `http` |
| `settings` | A small key-value store for configuration. Secret values are encrypted and never logged | — |
| `log` | Structured logs, shown to Plugin admins | — |

Time and randomness come from standard WASI. There is no other system access.

- **Decided:** the time is the server's clock, which every part of the server reads: the store's writes, the job queue, sessions, the mail gateway's spam scoring, and apps through `context.now`. The running server's clock is the system clock. Only `scribant fixtures`, which builds a new org from three months ago, moves a clock of its own, in its own process. The WebAssembly host gives plugins the same clock as WASI's ([0071](decisions/0071-fixture-org.md)).
- **Decided:** the fixture org plays every app. Support mail comes in from made-up customers over SMTP to the server's own gateway, which checks it against a DNS server the fixture runs; answers go to a stand-in for the customers' mail server on the same machine, so no mail leaves it. Documents are edited, commented on and versioned, and files uploaded and checked out, through each person's own client ([0116](decisions/0116-the-fixture-org-plays-the-phase-2-apps.md)).
- **Decided:** `scribant fixtures --scale large` builds the org the performance budgets are measured on (9.4): 16 teams like the fixture's, each with its own people, space, groups, role mailboxes, issue list and customers, over two years, with the Owner and Claude in every team; about 220,000 messages and 160,000 mail items. Each team's timeline is laid out from the seed, and the teams are played side by side on the one clock, which only moves forward, waiting for each other at the end of each hour of history. It is built in an install of its own beside our instance ([0167](decisions/0167-the-large-fixture-org.md)). **Decided:** one year of history by default, about 110,000 messages and 80,000 mail items. With `--state`, the fixture keeps its devices and each team's progress in a folder, saved each day of history and when it stops, and a build run again goes on from there; an act that failed is not made again. It is built on a Mac and moved to our instance by backup and restore ([0170](decisions/0170-the-large-org-built-in-stages.md)). **Decided** by Aaron: our large org ends at the half year its build reached. `--end-here` ends a saved build where it was saved and finishes the org as of that day; the fixture's server sends no pushes ([0171](decisions/0171-the-large-org-ends-at-half-a-year.md)).
- **Decided:** in Phase 1 the built-in apps call this surface natively, through `scribant-sdk`. Each call is allowed only if both the acting user's permissions and the app's scopes allow it. The object is read as the user first, so one they cannot view is "not found" before any scope is looked at. Reading needs `read` on the type and changing `write`; results of types out of scope are left out. `context`, `objects`, `links`, `grants`, `directory`, `annotations` and `settings` come in Phase 1 step 4; `notify` with notifications (step 8), `messaging` with Chat and Mail (steps 13 and 16), and `invoke`, `files`, `http` and `log` with the WebAssembly host in Phase 2, unless a built-in app needs one sooner ([0029](decisions/0029-native-sdk.md)).
- **Decided:** `notify` sends about one object the app may read and its user can view, to at most 100 people or groups, with a title of 1 to 200 characters and text of at most 1,000. It reaches only those who can view the object and have not silenced it, and never says who was skipped ([0033](decisions/0033-notifications.md)).
- **Decided:** `messaging.post` creates a message and sends the notifications it causes in one transaction: people and groups mentioned in the body, then the audiences the app names, each with a reason (`mention`, `message`, `reply` or `activity`), each person once. Posting is idempotent by the message's id, which the client chose. `messaging.online` gives who is online in a conversation, for `@here`. `objects.verbs` gives the user's verbs on an object, and `objects.direct_container` the org's Direct container ([0053](decisions/0053-chat-app-and-messaging.md)).
- **Decided:** mail is sent with `messaging.post`, in the Mail container, with the reason `mail`. `messaging` also gives the Mail container, a person's mailbox (made on first use) and every mailbox; makes and changes role mailboxes; sets a mailbox's delegates; and records a read receipt for an item's sender. These need `write` on the mailbox type, or on the item type for a receipt ([0066](decisions/0066-mail-app-and-messaging.md)).
- **Decided:** `messaging.post` takes `deliver`: the store then marks a new mail item, in the same transaction, for each person it reaches who holds a Mail rule, out-of-office or forwarding, and the job queue calls the app as that person through `on-due` ([0067](decisions/0067-mail-drafts-rules-and-away.md)).
- **Decided:** a client asks an app to act through `Session.apps`, with one method, `act`, naming the app, the action, a target and JSON input. Each action carries an id the client chose, claimed while it runs and its result kept seven days, so an action sent again runs once. The SDK's errors come back as results. An app acts with a permission context that names it, so it writes its own types ([0053](decisions/0053-chat-app-and-messaging.md)).
- **Decided:** a secret setting is text, sealed with the master key and bound to its org, plugin and key, so it opens nowhere else; changes are audited by key, never value ([0029](decisions/0029-native-sdk.md)).
- **Decided:** a panic in an app's handler is caught, logged, and reported to the user as a failure ([0029](decisions/0029-native-sdk.md)).

**Plugin exports (implemented by the plugin, all optional)**

| Export | Called when | Returns |
| --- | --- | --- |
| `validate(mutation)` | Inside the write transaction (6.6) | Allow, or reject with field errors |
| `on-event(event)` | After a matching event commits | Nothing (failures are retried) |
| `on-action(action, target, input)` | A user presses a plugin button or submits a plugin form | An outcome: a message to show, open an object, open a form, or refresh |
| `on-schedule(job)` | Its schedule fires | Nothing |
| `on-due(annotation)` | An annotation of one of its kinds falls due (4.4, [0056](decisions/0056-drafts-scheduling-and-reminders.md)) | Nothing (failures are retried; a refusal ends it) |
| `view-data(view, target, params)` | A client opens a view that needs computed data | Values bound into the view |
| `migrate(type, from, object)` | During a type migration (4.4) | The migrated body |

**Queries**

- `query(type, filter, sort, page)`. Filters can only use indexed fields (`column = true`): equals, in a set, ranges, prefix, full text, inside a container (by `path`), lifecycle state, owner, linked to.
- Results are always filtered by permissions and returned in pages with a cursor. At most 500 per page.
- **Decided:** at most 16 filters, and 100 values in a set. Sorted by creation, modification or an indexed field. "Linked to" needs `view` on the target. Full-text filters come with search (Phase 1 step 9) ([0029](decisions/0029-native-sdk.md)).
- There are no joins. Related records are followed with links or reference fields, one query at a time. This keeps every query cheap and predictable.

### 7.4 Writing handlers

In Rust, the `scribant-sdk` crate wraps the WIT bindings in typed helpers. Types declared in the manifest generate Rust structs at build time. The example below is the help desk plugin: it turns mail sent to the support mailbox into tickets, refuses to resolve a ticket without a resolution note, and offers an "Assign to me" button. The API shown is illustrative and will be settled during the build.

```rust
use scribant_sdk::prelude::*;
use crate::types::{Ticket, TicketState, Priority};   // generated from manifest.toml

#[coldline::plugin]
struct HelpDesk;

impl Plugin for HelpDesk {
    // Inside the write transaction: keep it fast, no network.
    fn validate(m: &Mutation) -> Validation {
        if let Some(t) = m.as_transition::<Ticket>() {
            if t.to == TicketState::Resolved && t.body.resolution.is_empty() {
                return Validation::reject("resolution", "Add a resolution note before resolving.");
            }
        }
        Validation::allow()
    }

    // After commit: mail to the support mailbox becomes a ticket.
    fn on_event(e: &Event) -> Result<()> {
        let mail = e.object::<MailItem>()?;
        let queue = settings::get::<ObjectId>("queue")?;
        let ticket = objects::create(queue, Ticket {
            title: mail.subject.clone(),
            detail: mail.body.clone(),
            priority: Priority::Normal,
            requester: mail.from.clone(),
            ..Default::default()
        })?;
        links::link(ticket.id, mail.id, LinkType::References)?;
        Ok(())
    }

    // A button in the ticket view, run as the user who pressed it.
    fn on_action(a: &Action) -> Result<Outcome> {
        match a.name() {
            "assign-to-me" => {
                let me = context::acting_user()?;
                objects::invoke(a.target(), "ticket.assign", json!({ "assignee": me }))?;
                Ok(Outcome::toast("Assigned to you").refresh())
            }
            _ => Ok(Outcome::none()),
        }
    }
}
```

- A handler that runs on behalf of a user gets that user's access, intersected with the plugin's scopes. `objects::invoke` fails with `Denied` if the user can't assign tickets.
- Errors come back as `Result`s. A panic is caught, counted as a failure, and logged for Plugin admins.

### 7.5 Server-described UI

A plugin declares its views as data. The client draws them with native components that follow its own design system and accessibility rules. Views are tied to types and queries, and buttons call `on-action`. A plugin never sends HTML or script.

**View kinds**

| Kind | Shows | Bound to |
| --- | --- | --- |
| `list` | A sortable, filterable table of records | A type + a query |
| `board` | Cards in columns | A type + an enum field or lifecycle state |
| `calendar` | Records on a calendar | A type + a date or datetime field |
| `record` | One record: fields, sections, tabs, comments, history, links | A type |
| `form` | Data entry for a new record, or a standalone intake form | A type, or `on-action` input |
| `dashboard` | Metric tiles, simple charts, short lists | `view-data` results and queries |

**Components** available in views: field (rendered to match the field kind), rich text editor, principal picker, object picker, attachments, comment thread, activity and history timeline, links panel, button, section, tabs, columns, markdown text, metric tile, bar/line/pie chart.

**Example**

```toml
[[views]]
id    = "queue"
kind  = "board"
title = "Support queue"
type  = "acme.helpdesk.ticket"
group_by = "state"                       # lifecycle columns
query = { in = "$container", sort = ["-priority", "created_at"] }
card  = ["title", "priority", "assignee"]

[[views]]
id   = "ticket"
kind = "record"
type = "acme.helpdesk.ticket"
header  = ["title", "state", "priority"]
sections = [
  { title = "Details", fields = ["detail", "requester", "assignee"] },
  { title = "Resolution", fields = ["resolution"], visible_if = { state = ["in_progress", "resolved"] } },
]
panels  = ["comments", "links", "history"]
actions = [
  { id = "assign-to-me", label = "Assign to me", visible_if = { can = "ticket.assign", assignee = "$none" } },
]
```

**Rules**

- `visible_if` can test field values, the lifecycle state, and whether the user holds a verb (`can`). Hidden is not the same as protected: the server still checks every action and write.
- Inputs are validated against the type's schema on the client for quick feedback, and again on the server.
- Views are listed in the client's navigation inside the containers where the plugin is installed, and can be pinned like channels.
- **Escape hatch (later):** a sandboxed web view for UI the components can't express (7.1). Not in the first version.

### 7.6 Install, upgrade and removal

A plugin goes live only after a Plugin admin approves its scopes. An upgrade that asks for more access goes back for approval. Disabling or uninstalling never destroys data without an explicit choice.

![Plugin lifecycle · review, enable, upgrade, disable, uninstall](images/plugin-lifecycle.png)

- **Install:** the server checks the signature against the org's trusted publishers, checks the manifest, and shows the scopes, types, roles and hooks to the Plugin admin. Approval registers the types and roles and creates the plugin's container, giving the plugin Manager on it (4.13).
- **Upgrade:** if the new version asks for the same or narrower scopes, its type migrations run in the background (4.4) and the new version takes over. The old version keeps serving until the switch. Wider scopes need approval first.
- **Disable:** stops hooks and hides views. Objects stay visible as read-only records with a generic view. A plugin that keeps failing is disabled automatically (6.6).
- **Uninstall:** the admin chooses what happens to the plugin's objects: keep them read-only (the default), export them, or move them to the trash, where normal retention and legal hold apply.
- Every step is recorded in the audit log, with the scopes as they were approved.

### 7.7 Developer experience

**Tooling:** the `scribant plugin` command

- `new`: scaffolds a plugin in Rust or TypeScript, with a manifest, one type and one view.
- `dev`: starts a local Scribant server with a throwaway org and sample data, and reloads the plugin whenever it changes. A desktop client connects to it like any org.
- `test`: runs tests against a simulated host that keeps objects, permissions and events in memory. In Rust these are ordinary `#[test]` functions.
- `package` and `sign`: builds the `.clp` and signs it with the publisher key.
- `install --org <address>`: uploads to an org. It needs an enrolled device belonging to a Plugin admin, and the scopes still have to be approved in the console.

**Languages**

- Rust is the first-class language, with generated types and the smallest, fastest components.
- TypeScript is compiled to a WebAssembly component with `componentize-js`. It is slower to start and larger, which is fine for actions and handlers.
- Any language that can build a component for the `coldline:sdk` WIT world will work (for example Go or Python as their tooling matures).

**Signing and trust**

- Publishers sign packages with an Ed25519 key. Each org keeps a list of trusted publisher keys and can refuse unsigned or unknown plugins. Built-in apps are signed by Scribant.

**SDK versioning**

- `coldline:sdk@1.x`: minor versions only add functions. A plugin built for 1.2 runs on any 1.x server from 1.2 on.
- A new major version runs alongside the old one for at least 24 months. The manifest's `sdk` field selects the major version.
- The server refuses a plugin that needs a newer minor version than it provides, and says which server version is required.

**Documentation:** a reference generated from the WIT files, written guides, and three complete example plugins: help desk, forms and records, and git repository integration.

### 7.8 Built-in apps on the SDK

Chat, mail, files, documents and calls use the same SDK interface as any plugin. They differ in two ways only, both for speed and quality:

- **Compiled into the server natively** rather than run as WebAssembly. They depend only on the `scribant-sdk` crate. A CI rule rejects any dependency on `scribant-store` or other internal crates, so they cannot reach around permissions or audit. **Decided:** an app crate says so with `[package.metadata.scribant] app = true`; `scripts/app-deps.mjs` refuses any direct dependency on a workspace crate but the SDK, any workspace crate reached that the SDK does not need, and any database driver, and proves itself on a fixture of bad apps. Their types live with the platform's in `scribant-model`, so their manifests declare only identity and scopes ([0029](decisions/0029-native-sdk.md)).
- **Hand-built client UI** (a chat timeline, a mail reader, the document editor) instead of server-described views, because these are where people spend their day. The data and logic still go through the SDK.

They use the reserved `coldline.` namespace, are signed by Scribant, and cannot be uninstalled. An org can turn off optional ones, such as calls.

### 7.9 Limits

| Limit | Default |
| --- | --- |
| Package size | 50 MiB |
| Memory per instance | 128 MiB |
| Validator time | 200 ms |
| Action and view-data time | 5 s |
| Event handler and scheduled job time | 30 s |
| Event handlers running at once, per plugin | 8 |
| Outbound HTTP | 10 s per request, 5 MiB response, 60 requests a minute |
| Query page size | 500 |
| Settings store | 1 MiB |
| Shortest schedule interval | 5 minutes |
| Plugin log retention | 14 days |

Admins can raise limits for a plugin, and every change is audited.

### 7.10 Building apps with the assistant

Anyone the org allows can describe an application in plain language. The assistant (8.9) produces a complete plugin package, tries it in a private preview, and hands it to the normal install review (7.6). Most team apps are types, roles and views with no code (7.1), which makes them a good fit for generation.

**The flow**

1. **Describe:** "A bug triage board with severity, component, assignee and a linked pull request. Turn messages in #bugs into new bugs, and post a summary every Monday."
2. **Draft:** the assistant writes the manifest (types, roles, views, scopes), any handler code needed (TypeScript by default for generated code), and tests that run against the simulated host (7.7).
3. **Check:** the server validates the manifest, builds the component in a sandbox, and runs the tests. Failures go back to the assistant, which fixes them before the person sees anything.
4. **Preview:** the app is installed as a draft in a private preview space, visible only to the builder and anyone they invite, with generated sample data.
5. **Refine:** "Add a 'needs repro' state" or "Show it as a table grouped by component". Each change is a new version, and type changes come with generated migrations (4.4).
6. **Deploy:** the builder requests installation. The scopes are shown in plain language ("reads messages in #bugs; creates and edits bugs"), and an Owner or Admin approves them as for any plugin. Org policy can let members deploy apps that need no extra scopes into spaces they manage.
7. **Evolve:** later changes repeat the same loop on the live app. Data is migrated, never discarded.

**Ownership of the result**

- The app's source (manifest, views, code, tests) is kept as an object in the org, so the assistant or a developer can change it later.
- It can be exported to a git repository and worked on with the `scribant plugin` tools (7.7), then deployed back. Hand-written and generated apps are the same thing.

**Guardrails**

- Generated apps ask for the narrowest scopes that work. Outbound network access (`http`) is only added when the person asks for it, with an explanation.
- Generated code runs in the same sandbox, with the same limits, as any plugin (6.6, 7.9).
- The audit log links each deployed version to the conversation that produced it.
- Org policy decides who may build drafts (default: all members) and who may deploy (default: Owners and Admins) (10.2).

## 8. Core applications

The built-in applications are sets of `coldline.*` types, roles and behaviour on the platform from sections 4 to 7, each with a hand-built client UI. Chat and mail share one messaging layer and differ in intent: chat is for conversation, mail is for formal, addressed, accountable messages. Files, documents and calls connect to both through links.

### 8.1 Shared messaging layer

**Rich text**

- Message and mail bodies use **Scribant Rich Text**: a portable JSON document tree (paragraphs, headings, lists, quotes, code, tables, links, mentions, inline images). It is the same structure documents use, so content can be copied between them without loss.
- Users type Markdown-style shortcuts or use the formatting bar. Bodies are capped at 40,000 characters (5.13). Longer content becomes a document.
- **Decided:** the composer's "Aa" toggle shows the formatting bar above the text, and selecting text shows a small bar of bold, italic, code and link. In Chat, Enter sends and Shift+Enter breaks the line, except in a list or code block; in Mail, ⌘Enter sends. "@" offers people and groups. Near the cap the composer shows the count, and past it Send is off ([0049](decisions/0049-composer.md)).
- **Decided:** Scribant Rich Text is Tiptap's JSON with a fixed set of nodes, marks and attributes; unknown ones are refused. Links go to web or mail addresses or to Scribant objects (`coldline:<id>`); images show only file objects; mentions name a user or group by id, or `here` or `channel`. Mentions, object links and images are references the writer must be able to see (4.5). The editor's schema is tested against the Rust validator ([0027](decisions/0027-coldline-rich-text.md)).

**Mentions:** `@person`, `@group`, `@here` (members who are online) and `@channel` (all members). Mentions notify (8.6). Using `@channel` in large channels needs Manager, or a channel setting that allows it. **Decided:** `@here` is the users online at that moment who can view the channel, as presence knows them ([0032](decisions/0032-presence.md)). **Decided (2026-12-22, Aaron):** in Chat, a mention of a person and the picture beside a message open that person's card: their picture and name, whether they are here now, Message, which opens the direct conversation with them, and Mail, which begins mail to them. One's own card says "You" and opens Settings; the card of someone who has left the org says so and has no buttons. It is a popover on the Mac and the iPad, and a short sheet on the iPhone. "Here now" is someone online and using a device, and "Away" someone idle or offline, as presence says of #home, which everyone in the org can view (5.8, [0061](decisions/0061-all-members-and-home.md)) and which the app watches while a card is shown; while the device is offline the card says neither. The card shows no mail address, since the directory gives each person's mailbox and not the external addresses an Owner or Admin gave it (8.3). In the field a message is written in, a name written whole after an "@" is drawn as a mention is, as it is typed.

**Attachments** are links (4.5) to file objects. Sending a message with an attachment grants recipients view access to the file if the sender has `share` on it. Otherwise sending is blocked, with an explanation.

**Decided:** messages, mail items and their drafts have `attachments`, at most 20 files, and Chat's and Mail's actions take them. The store attaches them, and the images in the body, as the message is posted. Automatic forwarding sends the words without the files ([0076](decisions/0076-attachments.md)). Changed by [0077](decisions/0077-a-forward-carries-its-attachments.md): a forward, by hand or automatic, carries the original's files, which the forwarder may pass on without `share`.

**Annotations:** small records attached to an object. They have no permissions of their own.

- *Shared* annotations: reactions and pins. Visible to everyone who can view the object, and synced as events.
- *Private* annotations: read position, saved items, reminders, "mark unread". Visible only to their owner, and synced only to that user's devices.
- **Decided:** annotations are rows beside their object, not objects, and each change is an event on the object. Seeing one needs `view` on the object, and for a private one being its holder. A person sets only their own: with `view`, plus the kind's verb for a shared kind. A kind with one per object, such as a pin, or one per object for each key, such as a ticket in each support mailbox ([0103](decisions/0103-tickets-in-mail.md)), is set and cleared by anyone with its verb. Anyone may clear their own; clearing someone else's shared one needs `manage`. Someone else's private annotation is answered as not found ([0028](decisions/0028-annotations.md)).
- **Decided:** notifications and their preferences are private annotations of built-in kinds: `coldline.notification`, created only by the platform, whose holder may only mark it read or clear it; `coldline.notification_level` on a container; and `coldline.notification_settings` on the org root (8.6, [0033](decisions/0033-notifications.md)).
- **Decided:** saved and recent searches are private annotations of built-in kinds on the org root: `coldline.saved_search`, keyed, and `coldline.recent_searches` (8.6, [0035](decisions/0035-search.md)).
- **Decided:** a kind may say `audit = true`: the audit log then records its value with each change. Only a kind whose fields are all enums, booleans or datetimes may, as the audit log holds no content. Mail's approvals are the one such kind. Mail's other kinds are read state, stars, filing per mailbox, labels, the person's own folders and labels on the Mail container, read receipts held by the sender, and claims (8.3, [0066](decisions/0066-mail-app-and-messaging.md)).

**Editing and deleting**

- Authors can edit their own messages. An edit marker is shown, and earlier versions follow the type's history setting and retention.
- Deleting moves a message to the trash. The conversation shows "message deleted" in its place, and retention and legal hold still apply (4.7).

**Link previews**

- Links to Scribant objects show a preview built from what the viewer is allowed to see.
- Previews of external links are fetched by the server, never by the client, so that recipients' IP addresses aren't exposed to outside sites. Org policy can turn external previews off.
- **Decided:** a `coldline:` link is previewed on the reader's device, from the copy it holds or the server's answer for the reader, with the nearest place in their navigation. What they may not view is "unavailable", the same as nothing. The server fetches an external page in its own process. It reaches only `http` and `https` on their own ports, with no credentials, at a host whose every resolved address is public, checked in the resolver so redirects are checked too. It follows at most 3 redirects, reads at most 512 KiB of a page and 4 MiB of an image, and stops after 8 seconds. A small, fuzzed scanner reads the page's head (Open Graph, then Twitter, then the page's own title and description), and the image is encoded again by the thumbnailer. The server keeps previews for the org for a day, and nothing-to-show for an hour; the client keeps them in its database for the same times and shows their images through `scribant-blob://`. Turning the policy off forgets what the server kept ([0055](decisions/0055-link-previews.md)).

### 8.2 Chat

Chat lives in spaces and channels for team conversation, and in direct conversations between individuals. Access always comes from grants. Membership only decides what appears in a person's channel list and what notifies them.

**Spaces** (`coldline.space`)

- A space represents a team, department or project. It holds channels, folders and plugin containers.
- Visibility: **open** (listed in the directory; anyone in the org can read, join and post in its open channels, because the All Members group holds Contributor) or **private** (hidden; members by invitation, inheritance from the org stopped).
- **Decided:** All Members holds **Contributor** on an open space, not Viewer: with Viewer, nobody could post in an open space's open channels without a grant of their own. A space made in the root that inherits is open, and gets the grant as it is made; a restricted one does not. Spaces made before the group get it when the group is made ([0061](decisions/0061-all-members-and-home.md)).
- **Decided:** every org has a **home**: an open space named for the org, holding **#home**, an open channel. Every member is in #home from their first device, and nobody leaves it or archives it; the space and the channel cannot be trashed, moved or closed. The server makes them at start for an org that has none, acting as its longest-standing active Owner, through Chat. Chat opens #home when the person has opened nothing else ([0061](decisions/0061-all-members-and-home.md)).
- Space Managers create channels, invite people, and install plugins into the space if org policy allows.

**Channels** (`coldline.chat.channel`)

| Kind | Access | Typical use |
| --- | --- | --- |
| Open | Inherits the space's grants | Day-to-day team talk |
| Private | Inheritance stopped; only invited members | Sensitive topics inside a space |
| Announcement | Members are Commenters (can react and reply in threads); named posters are Contributors | Notices from leadership |

- Each channel has a topic, a description, pinned items and a bookmarks bar (links to documents, views, files).
- An archived channel becomes read-only and stays searchable.

**Membership versus access**

- Joining an open channel adds it to the channel list and turns on notifications. Leaving takes it off. Neither changes permissions.
- In a private channel, inviting someone creates a grant and removing them revokes it. **Decided:** being added to a private channel is being in it: the channel is in the person's list at once, joined. Leaving a private channel gives up the place: the grants the person holds on it themselves are revoked, and someone who manages it must add them back; the app asks first. Someone in a private channel only through a group cannot leave it alone. Removing someone also takes them out of its members ([0062](decisions/0062-private-channel-membership.md)).

**Direct conversations** (`coldline.chat.direct`)

- One-to-one, or group conversations of up to 50 people. They live under the org's Direct container and are never inside a space.
- Participants get access implicitly (4.12). Admins cannot read them without emergency access (4.11). Retention and legal hold apply as everywhere else.
- **Decided:** one set of people has one direct conversation. A client starts one under an id it chooses and shows it at once. If the people already had one, made on another device or by another of them meanwhile, `direct.open` answers with that one, and a newer one made at the same moment goes to the trash. The client then moves what it queued for its id to theirs, and remembers the move: what is queued for its id or read by it later goes to theirs, and Chat's list says where it went, so a window showing it follows ([0181](decisions/0181-a-direct-conversation-started-twice.md)).

**Shared channels and external users.** **Decided (2027-01-01, Aaron), not yet built** ([0202](decisions/0202-external-users.md)):

- Someone who manages a private channel can mark it as shared, after a warning that external users will read all its history. Its managers can then add external users to it. Everyone in it sees that it is shared, beside the composer too.
- The org's people see "External" and the company beside an external user. An external user sees the org's name beside the org's people.
- An external user holds grants on shared channels alone. They are in no group, All Members included, and have no org role, mailbox or My files. Their directory holds only the people in their shared channels, and anyone named in what they can already read.
- A direct conversation holds one external user at most, and everyone else in it must share a channel with them. When one of them no longer does, it can be read, and nobody posts in it until they do again.
- The server refuses to invite an external user while a device of the org's people has an app that would not show the labels.

**Threads:** a reply is a child of the message it answers, so it inherits that message's access. A reply can also be posted to the channel.

**Decided:** in the native Mac app ([0179](decisions/0179-chats-gaps-and-text-files-in-the-native-mac-app.md)) a conversation is started from New Conversation at the top of the sidebar; files are attached with a paperclip and show as chips above the words; one's own message is changed where it stands; and the toolbar's search finds messages in all of Chat or in the open conversation, and goes to the one chosen. A search across every app is a window of its own. **Decided (2026-12-15, Aaron):** the rest of Chat in the native Mac app is as mocked in `spikes/6-native-mac`. A message under the pointer shows a toolbar at its corner, as decision 0058 has it: three quick reactions, any emoji, reply in thread, and a menu, also its right-click, that copies a link to it, pins it, saves it, sets a reminder on it (in 20 minutes, in an hour, tomorrow morning, next week, or a time chosen), and marks the conversation unread from it. Pinned, saved and reminded are marked above the message. Send has a menu of later times; a scheduled message shows when it goes above the composer, with Change, Send Now and Cancel, which keeps it as a draft. Times are chosen at most a year ahead. Saved, in the sidebar, lists reminders, soonest first, then what was saved, newest first; the toolbar's pin shows what is pinned in the conversation beside it, as a thread shows, and it stays open as the person moves between conversations (2026-12-16, Aaron); and the toolbar's details pane shows a channel's name, topic and description, how the person is notified of it, its people (and an announcement channel's posters), and leaving or archiving it. New Channel is at the top of the sidebar and in the File menu, with New Space in its list of spaces; open channels the person has not joined are listed under Channels to Join, and one being read shows Join in place of the composer. A thread's composer can also send the reply to its channel, and who is typing shows under the messages. **Decided (2026-12-16, Aaron):** in the native Mac app's composer, Return sends and Shift-Return or Option-Return begins a new line. While names are offered for an "@", the arrow keys move through them and Return or Tab chooses one, without sending. A name written after an "@" shows as the mention it will be once sent. A web address written out in a message is a link, as the other apps make it, so its card shows below the message. A message may be its files alone. The field at the top of each app's sidebar says what it filters (Filter Channels, Filter Mail, Filter Documents, Filter Issues), so that it is not taken for search, which is in the toolbar.

**Decided** ([0052](decisions/0052-chat-types-and-access.md)):

- **Kinds of channel:** an open channel inherits the space's grants; a private one stops inheritance; an announcement channel caps what it inherits at Commenter (4.10), so the space's members read, react and reply, and people granted Channel poster, Contributor or more on it post. The kind is fixed when the channel is made.
- **Names:** a space's channels have different names, whatever their case, archived ones included: a channel is not made or renamed with a name another channel there has. Only the channels the person can see are compared, so a private channel they are not in tells them nothing. Wherever a channel is shown outside its space (Starred, Go To, search), its space is shown with it (POL-4).
- **Replies need `comment`** on the message answered, not `create_child`, so Commenters reply in threads. A type may name the verb that creates its children of a given type.
- **The Direct container** (`coldline.direct`) is made the first time it is asked for. Every active member may view it and start a conversation in it; grants never reach it, and nobody may change, move, trash or share it. A conversation's participants, fixed when it is made, hold Contributor through its `participants` field.
- **Chat's types and annotation kinds belong to the Chat app.** The store writes them only when the Chat app is acting for the person, so Chat's rules (`@channel`, read-only archived channels, fixed participants, system notices) hold however a client calls. Reading them is like reading anything else. The platform's own kinds, such as notification levels, still go on Chat's objects.
- **Annotation kinds:** reactions (shared, keyed by emoji, `comment`), pins (shared, one per message, `create_child`), and the holder's own read position, saved messages, reminders and drafts (with `send_at` for scheduled sending).
- **Membership is shared** (`view`), so anyone who can view a channel sees who has joined it and may join it. Starring a conversation is private ([0053](decisions/0053-chat-app-and-messaging.md)).
- **Chat's actions** ([0053](decisions/0053-chat-app-and-messaging.md)): making, changing, archiving and unarchiving channels; joining and leaving; adding people to private channels by grants and removing them; opening a direct conversation, found again by exactly its people; posting, replying, editing, deleting, reacting and pinning. Each change of a channel's state posts a system notice.
- **Chat's rules** ([0053](decisions/0053-chat-app-and-messaging.md)): an archived channel is read-only, but may be left; threads are one level deep; `@channel` and `@here` need `chat.mention_all` or the channel's `mention_all`, except in direct conversations; only the author edits a message, and the author or someone with `manage` deletes it; system notices are never edited; the creator of a private or announcement channel is granted Manager on it. A notice is posted as the person whose act it records, so someone who may only read an announcement channel joins and leaves it without one ([0072](decisions/0072-quiet-joins-in-announcement-channels.md)).
- **Who a new message notifies** ([0053](decisions/0053-chat-app-and-messaging.md)): in a channel, its members who hear of everything; in a direct conversation, its participants; a reply, the thread's author and everyone who replied; `@channel`, the channel's members or the conversation's participants; `@here`, those online who can view it. A channel's members are those who joined it, and in a private channel those granted on it directly.

**Other features:** drafts that follow you across your devices, scheduled sending, reminders on messages, system notices (joined, renamed, archived), and plugin cards (a small server-described view posted by a plugin, with buttons that call `on-action`).

- **Decided:** a draft is the person's own annotation on a conversation, or on a message for a reply in its thread, set through Chat; saving again on a device replaces a save its outbox has not sent. Scheduling gives it a time, at most a year ahead, and the id of the message it becomes, chosen by the device; Chat checks then that the person may post there. At that time the server posts it as them and drops the draft, with none of their devices online. If it can no longer be posted, it stays an unscheduled draft and they are told. A reminder on a message reminds its holder at its time, however quiet the place, and is cleared ([0056](decisions/0056-drafts-scheduling-and-reminders.md)).
- **Decided:** a person stars a conversation, marks it read through one of its messages (an earlier one marks the rest unread), and saves messages, each through Chat as their own annotation. Their list shows the channels they joined by space, starred ones on top, and their direct conversations newest first, with the channels they could join. What other people posted after the read mark is unread, system notices aside; a channel never marked counts from when they joined it, and a direct conversation from its start. Their unread notifications on those messages are its mentions ([0057](decisions/0057-chats-list-and-read-marks.md)). **Decided:** a reply is read by opening its thread, not by the conversation's read mark, which never moves past it: while a thread is open its notifications are marked read, and a message's replies show how many mentions its thread holds ([0088](decisions/0088-thread-replies-read-in-their-thread.md)).
- **Decided:** a message's actions are on a toolbar at its corner, shown on hover or focus, with three quick reactions, the emoji picker, reply in thread and a menu for the rest; right-click or a long press opens the menu. Send has a menu to send tomorrow or Monday at 9:00, or at a chosen time up to a year ahead; a scheduled draft stays in the composer with when it sends. Reminders offer in 20 minutes, in an hour, tomorrow, next week or a chosen time. Messages are a feed of articles, grouped by author within five minutes, with a line for each day and one before what is new ([0058](decisions/0058-chat-ui.md)).
- **Decided:** in an announcement channel, `channel.add` and `channel.remove` name and unname posters, granting or revoking Channel poster; in a private channel they still add and remove people. A screen offers only what the person may do, from their verbs on the conversation, which the client asks the server for and keeps for offline use; the server still checks every change ([0059](decisions/0059-verbs-and-posters.md)).
- **Decided:** Chat is the shell's first app. A conversation is marked read through its newest message as the person looks at it, with the "New" line kept where it was when they opened it. A `coldline:` link opens its conversation or thread in the app; a web or mail link opens in the system's browser or mail app, and nothing else leaves the app. Clicking a notification opens what it is about ([0060](decisions/0060-chat-in-the-shell.md)).

### 8.3 Mail

Mail is Scribant's formal channel: addressed messages with a subject and clear accountability (read receipts, response deadlines, approvals). Each mail item is stored once and shown in every addressee's mailbox. It reaches the outside world only through the SMTP gateway, and is always labelled there.

**Mailboxes** (`coldline.mail.mailbox`)

- Every user has a personal mailbox. **Role mailboxes** (for example `permits@`, `clerk@`) are linked to a group, and every member sees them.
- **Decided:** a mailbox is an address. Its **audience**, a group the platform keeps, holds its user and their delegates, or its linked group; mail is addressed to the audience, which also holds Manager on the mailbox (4.8, 4.12). A personal mailbox is made the first time it is needed; an Owner or Admin makes a role mailbox, through the Mail app, and may link it to another group, whose members then read all of it. All mailboxes and mail items sit in the org's **Mail container**, one per org, made on first use, with no grants: every member may view it and send mail in it, and only the platform makes mailboxes ([0065](decisions/0065-mail-types-and-access.md)).
- Internal addresses are user handles and role mailbox names. Users and role mailboxes can also have external addresses on the org's domains, for the gateway. **Decided:** users have no handles; a person is addressed by picking them, as with mentions. A role mailbox's address is lower-case letters, digits, `.`, `_` and `-`, up to 64 characters, unique in the org and shown with `@`; the directory lists every mailbox ([0065](decisions/0065-mail-types-and-access.md)).
- **Decided:** an external address points at a mailbox: a person's own, or a role mailbox, and is given by an Owner or Admin with `scribant admin address`. Mail written to one of the org's own addresses goes to its mailbox and never leaves; an address on the org's domains that no mailbox has is refused ([0096](decisions/0096-mail-domains-and-external-contacts.md)). **Decided (2026-12-25, Aaron):** both are given in Admin too, in People, as mocked in `spikes/6-native-mac`: someone's page lists their addresses, with Add Address and Remove, and People's fourth list is the shared mailboxes, each with its name, the group that reads and answers it, its addresses, and whether customers' mail to it becomes tickets, with its ticket key. New Mailbox is that list's main action. An address is offered only on a verified domain. The app calls a role mailbox a shared mailbox. **Decided (2026-12-30, Aaron):** where a mailbox has more than one address on a verified domain, an Owner or Admin chooses the one its mail goes out from, with Send From in Admin or `scribant admin address send-from`. Until one is chosen, or when it is taken away, that is the oldest. Replies go out from it too, whichever address was written to. An item keeps the address it was written from: its `Message-ID` stays at that domain, and answers name it so, which keeps the conversation together for those outside.
- Folders and labels (Inbox, Sent, Drafts, Archive, plus custom ones), read state and flags are private annotations (8.1). Moving an item into a folder never changes the item itself.

**Mail items** (`coldline.mail.item`)

- Fields: subject (required), body, To, Cc and Bcc (users, groups, role mailboxes, external contacts), attachments, importance, classification, and optional requests (below).
- **One copy, many mailboxes:** each item lives in the org's Mail container, its single parent (4.3). Addressing gives each recipient implicit access (4.12), and every addressee's mailbox shows an entry for it.
- Replies are new items linked by `reply_to`, and are shown grouped as a conversation. Mail cannot be recalled once sent (4.12).
- **Decided:** a reply begun in a window opens with room to write, then a line saying who wrote the mail it answers and when, and that mail's words quoted below, as mail does. While it is written, the quoted lines are lighter than the reply's own words. The reply box under a conversation quotes nothing.
- **Decided:** mail being sent is the one change shown as waiting until it is final; reading, starring, filing and labelling mail show at once, as changes that are final do, since one that is refused is undone without a word.
- **Decided:** an item's `from` is the audience of the mailbox it was sent from, and grants Commenter like `to` and `cc`; `bcc` is hidden. `conversation` names the conversation's first item. Attachments are links (4.5), and classification is the envelope's (4.2). Mail's types belong to the Mail app, which keeps recipients fixed and items as sent ([0065](decisions/0065-mail-types-and-access.md)).

**Accountability features**

- **Read receipts:** the sender sees, for each recipient, when they opened the item. Org policy decides whether this is on. **Decided:** on by default ([0025](decisions/0025-phase-1-scope.md)). **Decided:** a receipt is a private annotation held by the sender, keyed by the reader, set by the store when the reader first opens the item; the sender's own opening is none. When a delegate sends, the receipts are the delegate's ([0066](decisions/0066-mail-app-and-messaging.md)).
- **Response requested by \<date>:** the item appears in the recipient's "Waiting on me" list and the sender's "Waiting on others" list until it is answered. **Decided:** the date must be in the future when the item is sent ([0066](decisions/0066-mail-app-and-messaging.md)). **Decided:** the latest item in a conversation asking for a response decides. A conversation waits on others until someone other than its sender writes in it, and on the mailbox it was addressed to until that mailbox writes; mail Mail sends by itself answers nothing. The client works this out from the whole conversation, and the list's Needs reply filter (Waiting on others, in Sent) shows it ([0069](decisions/0069-the-mail-ui.md)).
- **Approval requested:** recipients get Approve and Decline buttons. The decision, who made it and when are stored as a shared annotation, and recorded in the audit log. **Decided:** only someone in the item's To, Cc or Bcc, not its sender, decides, and decides once; the audit log records the decision itself ([0066](decisions/0066-mail-app-and-messaging.md)).
- **Claiming in role mailboxes:** a member claims an item, becoming its owner, and marks it done. This is lightweight shared-inbox handling. Customer support (below) builds on it in Mail, from Phase 2 ([0091](decisions/0091-phase-2-documents-and-support.md)); a team's own help desk can still be a plugin (7.4). **Decided:** a claim is a shared annotation keyed by the mailbox, and the claimer becomes the one handling the item, not the item's owner, which stays its sender. A claim by someone no longer in the mailbox's group no longer counts. When two claim at once, the earlier stands ([0066](decisions/0066-mail-app-and-messaging.md)).
- **Delegates:** a user can give an assistant Manager on their mailbox. Out-of-office replies and forwarding rules are per user. **Decided:** only the mailbox's user chooses delegates, at most 20 active people; a delegate may take themselves off. A delegate sends as the mailbox, and is not notified of its mail ([0066](decisions/0066-mail-app-and-messaging.md)). **Decided:** the directory shows a user their own mailbox's delegates, and nobody else's ([0069](decisions/0069-the-mail-ui.md)).
- **Decided:** mail is sent from a mailbox whose audience holds the sender. Recipients are people, groups and mailboxes, at most 500 in each field; a person stands for their personal mailbox; a principal named twice stays in the first field. A person's mailbox notifies its user, a role mailbox its group's members, and a group its members, with the reason `mail`. A mailbox changes only through Mail: never edited, moved, trashed or shared directly ([0066](decisions/0066-mail-app-and-messaging.md)).

**External mail**

- External addresses always carry an External badge. Sending to one needs `mail.send_external` (6.8).
- When internal and external recipients are mixed, the composer shows a warning before sending.
- External replies join the same conversation. Their content is still marked as external.
- **Decided:** a mail item from outside is from the sender's external contact, and carries system fields no one else may set: `external`; its `message_id`, which a reply's `In-Reply-To` or `References` finds to join its conversation; its sanitised `html` and `original` message, as files; the `remote_images` its HTML names; the `checks` it passed and failed; `quarantine`, if it is held; and `more_attachments`, past the first 20. Its subject may be empty. A held item is in no mail list until one of the mailbox's people releases it with `coldline.mail.released`, a shared, audited annotation; released, it is delivered as if it had just arrived ([0098](decisions/0098-mail-coming-in.md)).
- **Decided:** mail to an external contact goes out from the sending mailbox's external address, and only if it has one. What happened to each outside recipient (waiting, sent or failed, when, and the server's reply) is a shared annotation on the item, `coldline.mail.outgoing`, that only the platform writes. A bounce joins the conversation of the item it is about. Forwarding may go to outside addresses, from a mailbox that has an external address; a rule's senders may be outside addresses. An item from outside that says it was sent by itself, has no sender, or is a bounce is marked `automatic`, and gets no out-of-office reply ([0099](decisions/0099-mail-going-out.md)).
- **Decided:** an email address may be typed wherever mail is addressed, in forwarding and in a rule's senders, and shows as an amber Outside chip. Mail from outside carries the gateway's banner, with the checks it passed. **Decided** by Aaron: delivery shows only when it is wrong, as in Apple Mail. A recipient still being tried has a quiet line with the time of the next try, which `coldline.mail.outgoing` keeps as `next`; one that failed has a red banner with the other server's reply; and the row is marked Not delivered ([0100](decisions/0100-external-mail-in-the-mac-app.md)). **Decided:** a row is marked Outside whenever any of its conversation's mail came from outside, or its newest item went there, whoever wrote the newest ([0101](decisions/0101-the-gateway-deployed.md)).

**Other features:** signatures, templates, rules that file incoming mail, scheduled sending, and drafts synced across devices.

- **Decided:** each is the person's own annotation on the Mail container. A draft is keyed by the id its item will have, and with `send_at` is sent then as the person; one that can no longer be sent stays a draft and the person is told. A signature is per mailbox; templates are kept for the client to use. A filing rule's conditions (sender, subject text, mailbox) must all hold, and its actions file, label, star or mark read; rules run in the order made. Out-of-office answers mail to the person's own mailbox in To or Cc, once per sender per absence; forwarding sends mail to their own mailbox on to at most 10 people or groups. Mail the app sends by itself is marked `auto`, and never gets an out-of-office reply or is forwarded again ([0067](decisions/0067-mail-drafts-rules-and-away.md)).
- **Later:** snoozing an item, to bring it back to the Inbox at a chosen time, and a Snoozed list. **Decided** by Aaron: not in Phase 1 ([0069](decisions/0069-the-mail-ui.md)).

**The screen.** **Decided:** Mail follows `focus-mail.png`. In a wide column it shows the mailboxes, the list and the reading pane; in a narrow one the mailboxes are the column title's panel, and an open conversation takes the list's place. Opening a conversation marks it read. The reply at its foot is kept as a draft that follows the person's devices. Mail's settings are a sheet in Mail, not in the Settings window; in the native Mac app, which has one Settings window with a tab for each app, they are its Mail tab, which Mail's sidebar opens ([0176](decisions/0176-the-native-compose-window-and-settings.md)). **Decided (2026-12-14, Aaron):** the Mail tab looks as the other tabs do, in the system's grouped forms, with its parts in a sidebar beside them. **Decided:** outside Sent, a list's row shows its conversation's newest item, wherever it is filed, with the conversation's count; the row's marks are those of its items in the list ([0079](decisions/0079-a-mail-row-shows-its-newest-message.md)). **Decided:** Delete moves mail to the person's own Trash; deleting from it, or emptying it, hides the mail from them for good, though the sender and other recipients keep it. Rows are chosen as in a Mac list, a right-click offers what can be done to what is chosen, the Delete key deletes it, and rows from the person's own mailbox drag onto its Inbox, Archive, Trash, folders and labels, which are marked while they would take them. Mark as Unread marks a conversation's newest item someone else wrote ([0080](decisions/0080-mail-trash-and-acting-on-the-list.md)). **Discuss in Chat** (decided by Aaron) opens the direct conversation with the people on the item, its composer holding a link to the item for the person to add to and send; groups and role mailboxes are left out. **Decided (2026-12-15, Aaron):** in the native Mac app the composer holds the link as a card above the words, as a file being attached is, with the item's title and where it is; it is sent as a link on a line after the words, and can be taken off. Mail's is in the Message menu, the toolbar's More menu and a conversation's right-click, with no shortcut, since ⇧⌘D sends; Issues' in the Issue menu (⇧⌘D) and the toolbar's More menu. An issue is discussed with its reporter and assignee; anyone who has left the org is left out. Outside badges and the gateway banner came with the gateway ([0100](decisions/0100-external-mail-in-the-mac-app.md)); Draft with assistant and Make a task come with the assistant and Projects ([0069](decisions/0069-the-mail-ui.md)). **Decided:** on iOS and iPadOS a mailbox's row is swiped as in Apple's Mail: from the leading edge to mark it read or unread, and from the trailing edge to archive, delete or star it, with Archive at the edge, or Move to Inbox in the Archive and the Trash. Part of the way leaves the row open on its buttons, and all the way runs the action at the edge. Deleting from the Trash still asks first. A row acted on without being chosen, from a swipe or a long press, leaves what is chosen as it was. (Aaron, 2026-12-01) A swipe right on a row is the row's, as in Apple's Mail, and not iOS 26's swipe back from anywhere: the page tells the shell as a touch comes down on a row that swipes, and the swipe back from the middle waits for it; the swipe from the screen's edge still goes back ([0146](decisions/0146-mail-on-ios.md)).
- **Decided:** mail is written in a window of its own, as in Mac mail: New Message, Reply, Forward and a draft from Drafts each open one. A draft chosen in Drafts shows in the reading pane, with Edit; Edit, a double-click or Return opens it. Its toolbar is the title bar, with Send; To, Cc, Bcc, Subject and From are unframed lines; the words fill the rest. In the native Mac app ([0176](decisions/0176-the-native-compose-window-and-settings.md)) the title bar holds the title alone: Send with its menu for sending later, Attach, Templates and Options are in a bar of their own above the lines; the people the mail is to are chips, offered from the directory as they are typed, with an address outside the org in its own colour; and the words are typed as Markdown, in which a new line is a line break. Mail keeps the mail as a draft before opening the window, which loads it from there. Closing a window whose mail was changed asks Save Draft, Delete or Cancel in a native alert; one left unchanged keeps a draft from Drafts and drops one made for it ([0075](decisions/0075-mail-compose-windows.md)). **Decided:** a double-click or Return on a conversation in a list opens it in a message window of its own, one per conversation, which reads and acts on it as the reading pane does; the menu bar's Mail commands act on the window in front ([0086](decisions/0086-mail-message-windows.md)).

**Customer support** (Phase 2). **Decided** by Aaron: support is part of Mail, not an app of its own ([0091](decisions/0091-phase-2-documents-and-support.md)).

- A support address, such as `support@`, is a role mailbox with an external address on the org's domain. The gateway (6.8) brings customers' mail into it, always labelled external, and sends the team's replies.
- Each customer's conversation in a support mailbox is a **ticket**, with a status (new, open, waiting on the customer, solved), a priority and an assignee. Claiming (above) assigns it. A reply from the customer reopens a solved ticket.
- The team writes **internal notes** in the ticket beside the replies. The customer never sees them, and the gateway never sends them.
- A ticket **links to the issues** it reports (8.11), and shows their status. When an issue is fixed, its tickets say so, so the team can tell each customer.
- **Decided:** an Owner or Admin turns support on for a role mailbox, with a ticket key such as `SUPPORT`. A ticket is a shared annotation on the conversation's first item, keyed by the mailbox, holding its number (`SUPPORT-318`), status, priority and when its status changed. Its assignee holds the claim on that item. The store makes a ticket, `new`, when a customer's first mail arrives, and opens it again when they write; mail sent by itself does neither. Mail sets it waiting when the team answers the customer, and the mailbox's people change it with `ticket.set`. An internal note is a mail item marked `note`, addressed to the support mailbox alone, so it names nobody outside. The assignee is told of others' changes and notes. In the Mac app, a ticket's fields stand over its conversation, notes are marked as never sent, the reply switches to a note, and the list shows each ticket's status with a picker for the person's tickets or one status. Home lists the tickets assigned to the person, and `scribant mcp` reads, answers and changes tickets and writes notes ([0103](decisions/0103-tickets-in-mail.md)).
- **Decided:** a ticket names the issues it reports in its `issues`. These are references, so the store refuses one the user cannot view, as if it did not exist. Each issue holds a `coldline.mail.report` for each ticket, with its number and status. The store keeps these reports in the transaction that changes the ticket, and nobody else sets them. Mail's `ticket.link` and `ticket.unlink` are for the mailbox's people, and both need `view` on the issue. The ticket shows the issues the user can view, with their status and how many customers wait. A fixed issue says "Let the customer know", and the list marks it fixed. `scribant mcp` links them with `link_issue` ([0106](decisions/0106-tickets-tied-to-issues.md)).

### 8.4 Files and documents

Files store anything uploaded. Documents are Scribant's own collaborative pages. Both sit in folders, and use the same permissions and search.

**Files** (`coldline.files.folder`, `coldline.files.file`)

- Folders sit in spaces. Every user also has a private **My files** space.
- **Decided:** in Phase 1 a file sits in a space and is made only by uploading one; its name can be edited, and its other fields are system fields (4.4). Folders, My files, previews beyond image thumbnails and check-out come with the Files app ([0031](decisions/0031-files.md)).
- **Decided:** a folder (`coldline.files.folder`) sits in a space, My files or another folder, and holds folders, files and documents. My files (`coldline.files.my_files`) is a container in the org root, one per user, made the first time they ask, owned by them and inheriting nothing: what is in it is shared one item at a time, and it is never moved, trashed, shared whole or given another owner ([0109](decisions/0109-files-folders-versions-check-out.md)).
- **Versions:** uploading again creates a new version. Full history is kept, and any version can be restored.
- **Decided:** restoring makes a new version with the earlier one's content, keeping the file's current name; it needs `edit` ([0109](decisions/0109-files-folders-versions-check-out.md)).
- **Previews:** images, PDF, Office formats and video thumbnails, made by a sandboxed converter on the server (6.4) and shown in the client's viewer.
- **Decided:** a PDF's and an Office file's thumbnail is its first page, and a video's a frame a second in, or its first; an Office file also keeps a PDF of itself as its preview, for the viewer. Each is at most 512 pixels a side, made again from the converter's picture by the server. PDFs and Office files of more than 128 MiB, and videos of more than 1 GiB, have none. Mail from outside gets them too. A download names what it wants: the content, the thumbnail or the preview, which the client caches beside the others ([0110](decisions/0110-the-preview-converter.md)).
- **Check-out lock** (optional): one person edits a binary file at a time. Useful for design files and other binary assets that can't be merged.
- **Decided:** anyone who may edit a file may check it out, with no folder setting. The file's body names who holds it. Until it is checked in, nobody else adds a version, by upload or restore; renames and moves stay open. Its holder checks it in, or anyone who may manage the file, and it never lapses on its own ([0109](decisions/0109-files-folders-versions-check-out.md)).
- **Open in desktop app:** the client downloads the file, watches the local copy, and offers to upload a new version when it is saved. Full folder sync is not in the first version.
- **Decided:** a text or Markdown file (`.txt`, `.md`) opens in Docs' document editor: Markdown formatted, plain text as a paragraph a line. Each pause in typing saves a new version of the same file, written back as Markdown or text; the edit waits sealed in the cache until it is sent. One person edits at a time: a save after someone else's newer version is refused, and the editor offers to reload. Markdown a document cannot hold (raw HTML, footnotes and the like) is named before the first change. Files being uploaded show in their folder at once, greyed with their progress, or with Try Again ([0115](decisions/0115-text-files-in-the-editor-and-upload-progress.md)). In the native Mac app it opens in a window like a document's, without Suggesting, comments or a panel of versions ([0179](decisions/0179-chats-gaps-and-text-files-in-the-native-mac-app.md)).
- **Sharing dialog:** pick people or groups and a role. It shows everyone with effective access and where their access comes from (inherited, direct or implicit), and lets a Manager stop inheritance (4.10).
- **Decided:** `Objects.access` lists every grant that reaches an object, each naming the object it is on, outermost first; it is read from the boundary's access entries, so it matches what decides access ([0109](decisions/0109-files-folders-versions-check-out.md)).
- **Decided:** Docs is a file repository as well as an editor: it keeps files Scribant does not edit (images, Office files, PDFs, video) beside its own documents. The browser shows a folder as the Finder does, as a list (name, date modified, size, kind, owner and access), as icons with each item's thumbnail, or as columns with the chosen item's preview at the end. A file Scribant does not edit opens in the viewer, with Open in its Mac app, Download and Share ([0094](decisions/0094-docs-as-a-file-repository.md)).

**Documents** (`coldline.docs.document`)

- **Decided:** a document sits in a space, My files or a folder ([0109](decisions/0109-files-folders-versions-check-out.md)). Its body holds its title, and its content is a collaborative document beside it (5.8, [0107](decisions/0107-document-sessions-and-storage.md)).
- Collaborative Scribant Rich Text stored as CRDT (5.8): live cursors, offline editing, anchored comments, and **suggestion mode** (tracked changes that someone accepts or rejects).
- Content: headings, lists, tables, images (stored as files), code, links to any object, and embedded plugin views (a live list or board inside a page).
- Named versions ("Sent to council"), compare two versions, restore.
- **Decided:** the Docs app keeps comments, threads and version names as annotations. A version is what compaction makes, with its snapshot; a name is `coldline.docs.version`, keyed by the version's number. Restoring a version is a new edit, so the history keeps what came before ([0108](decisions/0108-document-comments-suggestions-versions-cursors.md)). (Changed 2026-11-23: a comment also keeps the people it mentions, and the app tells them, and the others in its thread, [0114](decisions/0114-search-text-and-document-notifications.md).)
- Import from DOCX and Markdown. Export to PDF, DOCX and Markdown.
- **Decided:** `scribant-formats` reads and writes Markdown and DOCX on the device, offline too, and round trips everything Scribant Rich Text holds. What Word has no element for (quotes, lists and code blocks) is kept in hidden content controls, and mentions as `coldline:` links. A Word file's images become files beside the document. A PDF is made by the server: it reads the document as the user, with only the images they may see, and its preview converter makes the PDF from the document as a Word file. Both importers are fuzzed, and an untrusted file is limited before it is read ([0111](decisions/0111-import-export-and-templates.md)).
- Templates for each space.
- **Public documents. Decided (2027-01-01, Aaron), not yet built:** someone who holds `manage` on a document can publish it, once an Owner has turned publishing on (10.2). A copy of its text and images is shown, read-only, at an address that cannot be guessed, and stays as it was until someone presses Update. The person publishing sees the page first. Comments, suggestions not yet accepted and versions are never in it; links to things in the org and mentions become plain text. Docs marks a public document for everyone who can see it, and says when it has changed since. Unpublishing it, or putting it in the trash, removes the page. Public pages have a host name of their own ([0201](decisions/0201-public-documents.md)).
- **Decided:** each space has one Templates container (`coldline.docs.templates`), made the first time anyone who can see the space asks. Everyone in the space sees its templates; adding one takes `edit`, so Contributors add none. It goes only with its space. New from template offers its documents, then three built-in starters: meeting notes, a project brief and a specification ([0111](decisions/0111-import-export-and-templates.md)).
- **Decided:** an open document keeps Docs' navigator beside it, with its folder's documents and files, and a file menu after its title (rename, move, duplicate, star, download, show in its folder, trash). A sidebar button hides the navigator to write ([0094](decisions/0094-docs-as-a-file-repository.md)). In the native Mac app ([0178](decisions/0178-docs-in-the-native-mac-app.md)) each document has a window of its own with no navigator; only its page is the web editor, and the toolbar, the bar of what can be done to the words, and the panel of comments and versions are the Mac's own; and a file Scribant does not edit is looked at with Quick Look. **Decided (2026-12-19, Aaron):** in the native Mac app an item chosen in Recent, Starred or Shared with me stays chosen there, with its details as in a folder, and Show in Enclosing Folder opens its folder. Items are dragged onto a folder, in the sidebar or among the items, to move them there, where Move would offer it. A move the person may not make, by dragging or Move, is refused at once with the reason, not sent for the server to refuse. A document's title on its page is typed over to rename it, Return or Tab going on into the words, and a new document opens with its title chosen, to be named first.
- **Decided:** in the Mac app, the browser's places and items are live queries in the client core, offline too: Recent (opened on the device, or made or changed by the user, newest first), Starred (a private annotation only the Docs app writes) and Shared with me (what the user sees without its container). The editor's Yjs mirror exchanges raw updates with the core, which owns the document. While suggesting, typing and deleting become insertion and deletion marks, one's own suggested words can be taken back, and what a mark cannot say (paragraphs, formatting, tables) is held back; someone who may only comment always suggests. Comments are marked on the device first; cursors are Yjs relative positions; a version is compared on a read-only copy. The viewer shows images, video, audio and PDFs as they are, and Office files through their PDF preview. A file opened in its app is watched, and its save is offered as a new version. Links to documents, folders and their files open in Docs ([0112](decisions/0112-docs-in-the-mac-app.md)).

**Not in the first version:** collaborative spreadsheets and presentations. Office files are stored, previewed and versioned as files.

### 8.5 Calls and meetings

Calls start from any channel or conversation, and meetings are scheduled through mail. Both run on LiveKit (6.7) and are objects in their own right, so access, recordings and transcripts follow the same rules as everything else.

**Calls** (`coldline.calls.call`)

- Start a call in a channel or direct conversation. Anyone who can view that container can join. In direct conversations the other participants' devices ring.
- During a call: audio, video, screen sharing, raise hand, a chat thread on the call object, and host controls (mute, remove).
- Up to 100 participants in the first version. LiveKit adapts video quality (simulcast) to each participant's connection.

**Meetings** (`coldline.calls.meeting`)

- Scheduled from the mail composer: time, duration, invitees, and an optional agenda document. The invitation is a mail item carrying the meeting. Invitees accept or decline (a shared annotation).
- Meetings appear in each person's **Agenda** view, and can be exported to external calendars as iCalendar.
- Meetings have a lobby, where a host admits anyone who isn't invited.
- A full calendar application (room booking, availability) is out of scope for now. It is a candidate first-party plugin.

**Recording and transcripts**

- **Decided:** calls can be recorded and transcribed.
- Only hosts can start a recording, and only if org policy allows it. Everyone in the call sees a persistent "Recording" notice, and anyone who joins later is told on joining.
- The recording and transcript become objects under the call, with its access and retention.
- Still open: where transcription runs. Running it on the server keeps call audio inside the perimeter.

**Platforms**

- Mobile calls use CallKit (iOS) and ConnectionService (Android), so they behave like phone calls.
- Linux media support follows the deferred plan in 9.3.

**Not in the first version:** external participants (the perimeter stays closed), phone dial-in, live captions.

### 8.6 Notifications, search and Home

**Notifications**

| Trigger | Default |
| --- | --- |
| Direct message | Notify |
| Mention of you or one of your groups | Notify |
| Reply in a thread you started or follow | Notify |
| New mail | Notify for Important mail only; badge for the rest |
| Approval requested, or a response is due | Notify, with a reminder on the due date |
| Meeting starting | 5 minutes before |
| Something shared with you | Notify |
| Plugin notification (7.3) | As the plugin sets it, within the user's preferences |
| A to-do or card assigned to you, or due tomorrow | Notify |
| A check-in question waiting for your answer | Notify once, then a reminder |

- Preferences per channel (everything, mentions only, nothing), quiet hours, and per device. Mobile is notified only if the desktop has been idle for 2 minutes. **Decided:** a push is sent only while none of the person's sessions is in use; the apps report idle after 2 minutes without input or when they go into the background ([0144](decisions/0144-push-in-the-app.md)). **Decided:** the client tells presence when the user goes idle and comes back; a user is active while any of their sessions is ([0032](decisions/0032-presence.md)).
- Orgs set defaults. Users can change them, except for urgent posts in announcement channels, which org policy can make mandatory.
- Delivered in the app through sync, as OS notifications on desktop, and through the content-free push relay on mobile (5.10). **Decided:** on the Mac, alerts go through Apple's notification centre. The UI words each alert in the person's language, with the org as its subtitle. A burst is one alert, and clicking an alert brings Scribant forward on its org and marks it read. The Dock badge counts unread notifications in every org. One module of the app may use `unsafe` for this ([0048](decisions/0048-os-notifications.md)). **Decided (2026-12-01, Aaron):** a notification is read once the person has seen what it is about, on any device: reading a conversation through a message reads the notifications on its messages up to there (a reply's are read in its thread), opening mail reads the mail's, and a document, file or issue open while they look reads those about it and its comments. Clicking an alert still marks it read, and one about what they had already seen, such as a message before their read mark, is read when the app next looks. One about what was deleted is neither shown nor counted, since no mark on it is taken. So the badge falls as they catch up ([0145](decisions/0145-reading-reads-its-notifications.md)). **Decided:** an alert says where it is by the nearest of its object and the object's containers with a name, as a message's channel ("in home"), on the Mac and in a phone's pushed alert; one in a direct conversation has no line under its title ([0154](decisions/0154-where-an-alert-says-it-is.md)).
- **Decided:** a notification is a private annotation held by the person notified, on the object it is about, so it syncs only to them and only while they can view the object; one whose object they lose before their device connects never arrives. The store decides who is notified, as each one, in the transaction of the change that causes it: mentions that are new (people, and groups' members), grants (the person, or the group's members) and apps' notifications. Nobody is notified of their own doing or about what they cannot view. The nearest container's level decides, `mentions` by default; `nothing` silences mentions and apps, never shares. Quiet hours, in the user's time zone, keep a notification from alerting; a muted device lists it without alerting. The client alerts once for whatever arrives together, never on an account's first sync. Notifications are kept 30 days. `@here`, `@channel`, direct messages, replies and mail come with Chat and Mail ([0033](decisions/0033-notifications.md)).
- **Decided:** a message posted through `messaging` notifies for a reason: `mention` (`@here`, `@channel`), `message` (a direct message), `reply` (a thread one takes part in) and `mail` (mail addressed to them, [0066](decisions/0066-mail-app-and-messaging.md)) reach a person unless their level is `nothing`; `activity` (any new message) reaches them only at `everything`. Each person is told once about one change ([0053](decisions/0053-chat-app-and-messaging.md)).
- **Decided:** documents tell people who is newly mentioned in their words when the edits are compacted, as the last editor. A comment tells the people it mentions, and a reply tells the other people who wrote in its thread. The Docs app sends these, and nobody is told of their own comment. "@" offers people in a document's words and in its comment boxes. Files tell people only when they are shared with them ([0114](decisions/0114-search-text-and-document-notifications.md)).
- **Decided:** an app may tell the person it acts for of what they asked to hear: `reminder` (a reminder they set) and `not_sent` (something they scheduled that could not be done). It reaches them whatever their level, while they can view the object, and their device words it ([0056](decisions/0056-drafts-scheduling-and-reminders.md)).

**Search**

- One search box covers messages, mail, files (including text extracted from them), documents and plugin records. Results are always filtered by permissions (4.15).
- Filters: type, space or channel, person, date range, has attachment, lifecycle state. Saved searches, and recent searches stored privately.
- A **quick switcher** (Ctrl/Cmd+K) jumps to any channel, person, document or view.
- **Decided:** filters are type, within an object, author, modified from and before, has attachments, lifecycle state and including the trash, with results by relevance or newest first, 50 to a page. Saved searches (`coldline.saved_search`, keyed) and recent searches (`coldline.recent_searches`, at most 20) are private annotations on the org root. The switcher matches the user's containers, people and saved searches on the device, folding words as the index does, so it works offline, and adds titles from the server when online ([0035](decisions/0035-search.md)).

**Home view**

- Home is an app tab like any other (9.6). It opens with up to three "Needs you" items, each opening the apps involved side by side, then unread conversations and mentions, **Waiting on me** (responses and approvals due), **Waiting on others**, today's meetings, my assigned to-dos and cards (8.10), recently opened documents, and pinned items.
- With several org accounts in one client, Home can show each org separately or all together, always labelled by org (9.4).
- **Decided:** ⌘K and the Ask box open the quick switcher, whose last row searches everything in a Search app column, with filters, saved and recent searches in its sidebar. Opening a result shows it at the item in its app, reading its conversation or Mail back to it first if it is older than the device holds; a space narrows the search, a file in Docs shows in Docs' viewer, and any other file opens in the Mac's app for it ([0112](decisions/0112-docs-in-the-mac-app.md)). Home is the first app tab. Its "Needs you" row holds up to three items by rule: approvals asked of the person, then mail waiting on them, soonest due first, then unread direct messages and mentions. Then come unread conversations and mentions, Waiting on me (replies and approvals), Waiting on others, and pinned items, which are what the person starred. Mail is the person's in their own mailbox, or in a role mailbox once they claim it and until they mark it done. Home shows the current org, with a switch to show all orgs together; the window opens on it, and opening another org's item shows that org. Sections whose apps do not exist yet are left out until they do. Notification settings are in the Settings window, one org at a time, and in each channel's details, where a channel that follows the level above names it; each change is made at once ([0078](decisions/0078-search-notifications-and-home.md)).
- **Decided:** Home lists Your issues after Your tickets: the issues assigned to the person and not done, the most severe first. It lists Recent documents after Waiting on others: the first five of Docs' Recent, each with the folders it is in. Search's Kind filter adds Documents and Issues ([0113](decisions/0113-home-and-search-across-the-apps.md)). **Decided (2026-12-14, Aaron):** in the native Mac app Search is a window of its own, with saved and recent searches in its sidebar, the words, the order and Save Search in its toolbar, and the filters as menus above what was found. Go To is a panel over the window in front, whose last row searches everything. Both are in the Go menu: ⌘K for Go To, ⌥⌘F for Search, as ⌘⇧F is Forward in Mail and Mark Fixed in Issues.

### 8.7 Developer integrations

Software teams are the first audience, so git, CI and code belong in the workspace from the first release. Everything below is built as first-party plugins on the SDK (section 7), which also proves the SDK is complete.

**Code in conversation**

- Code blocks with syntax highlighting in messages, mail and documents. Diffs render as diffs.
- Longer snippets are posted as file objects with a code preview, so they are searchable and versioned.

**Git hosts** (first-party plugin). **Decided:** a client of the services that host a team's repositories, over their APIs, not a git host itself: Scribant keeps no repositories ([0159](decisions/0159-polish-and-self-hosting-before-outside-teams.md)).

- GitHub, GitLab, and Gitea or Forgejo, connected by an admin with a token or app installation. The plugin's `http` scope is limited to those hosts.
- Each channel chooses which repositories and events it follows: pull or merge requests, reviews, issues, pushes to protected branches, releases.
- Pasted links to pull requests, issues and commits unfurl into cards, fetched by the server under the plugin's identity (8.1).
- Card buttons (for example "Approve" or "Comment") come later, once the plugin actions API has settled.

**CI, alerts and bots**

- **Incoming webhooks:** a signed URL per channel turns a JSON payload into a message or card. This is enough for most CI systems and monitoring tools.
- **Slash commands and bots:** plugins can register commands (`/deploy staging`) and post as their own bot identity. Every bot action is audited (4.13).
- **Scripts:** the `scribant` CLI enrols as a device (5.3), so scripts authenticate with a device key like everything else. There are no long-lived API tokens. **Decided:** Claude uses Scribant the same way, as an ordinary member, through the CLI and a small MCP server on top of it ([0025](decisions/0025-phase-1-scope.md)). `scribant mcp` serves the Model Context Protocol on stdio from the CLI's enrolled device. Its tools read and write Chat, with messages as Markdown and `@Name` mentions (a link's own words mention nobody), and wait for the server's answer to each change; Mail's tools come with Mail ([0063](decisions/0063-claudes-client.md)). **Decided:** Mail's tools list, read, search, send, reply to and forward mail, and mark, file, star, label, approve and claim it, naming people, groups and shared mailboxes (`support@`) as the app does. Reading does not mark mail read. Mail's settings stay in the app ([0070](decisions/0070-mail-in-coldline-mcp.md)).

**Incidents** (first-party plugin, after 1.0): create an incident channel from a template, keep a timeline, and generate the post-mortem document when it closes.

**Projects and issues:** Phase 5 integrates with the git host's issues; bugs themselves are tracked in the first-party Issues app from Phase 2 (8.11) ([0091](decisions/0091-phase-2-documents-and-support.md)). The first-party Projects app (8.10) adds to-dos, boards, a schedule and check-ins in Phase 6 (11), and cards can link to pull requests. Teams can also build their own with the assistant (7.10).

### 8.8 Built-in types, verbs and roles

| Type | Parent | Holds | History |
| --- | --- | --- | --- |
| `coldline.org` | — | Spaces, Direct, Mail | — |
| `coldline.mail` | Org (**Decided:** one per org, made on first use, [0065](decisions/0065-mail-types-and-access.md)) | Mailboxes, mail items, meetings | — |
| `coldline.direct` | Org (**Decided:** one per org, made on first use, [0052](decisions/0052-chat-types-and-access.md)) | Direct conversations | — |
| `coldline.space` | Org | Channels, folders, documents, plugin containers | Edits |
| `coldline.chat.channel` | Space | Messages, calls | Edits |
| `coldline.chat.direct` | Org's Direct container | Messages, calls | Edits |
| `coldline.chat.message` | Channel, direct conversation, or another message (thread) | Replies | Edits |
| `coldline.mail.mailbox` | Org's Mail container | Nothing (entries are annotations) | Edits |
| `coldline.mail.item` | Org's Mail container | Nothing | Edits |
| `coldline.files.folder` | Space or folder | Folders, files, documents | Edits |
| `coldline.files.file` | Folder or space (**Decided:** a space until folders arrive, [0031](decisions/0031-files.md)) | Nothing | Full (every version) |
| `coldline.docs.document` | Folder or space | Nothing (comments are annotations) | Full (CRDT and named versions) |
| `coldline.calls.call` | Channel or direct conversation | Recording, transcript, thread | Edits |
| `coldline.calls.meeting` | Org's Mail container (with its invitation) | A call when it starts | Edits |
| `coldline.calls.recording`, `…transcript` | Call | Nothing | None (immutable) |

**Verbs added by the built-in apps:** `chat.mention_all`, `mail.send_external`, `files.checkout`, `calls.record`.

**Roles added by the built-in apps:** Channel poster (`coldline.chat.poster`: Contributor's verbs, on channels and messages only, for announcement channels; **Decided:** declared with the built-in types, [0052](decisions/0052-chat-types-and-access.md)), Meeting host (Manager on a meeting and its call, plus `calls.record` when policy allows).

### 8.9 The assistant

The assistant is an integrated LLM that works for one person at a time, with exactly that person's access. It answers questions across the workspace, summarises and drafts, carries out tasks through the same SDK actions people use, and builds new applications (7.10). Every action it takes is audited as "person, via the assistant".

**Where it appears**

- **Ask bar:** the quick switcher (Cmd+K) doubles as a question box: "What did we decide about the release date?", "Who's handling the billing bug?"
- **Side panel:** a conversation with the assistant beside whatever is open, aware of that context (the channel, document, mail thread or plugin record).
- **In place:** summarise a long thread, a channel since you were last here, or a meeting transcript; draft a reply or a mail; tidy a document; explain a code snippet or a pull request (8.7).

**What it can do**

| Kind | Examples | Confirmation |
| --- | --- | --- |
| Find and answer | Search messages, mail, files, documents and app records; answer with links to the sources it used | None: read only |
| Summarise and draft | Thread and channel catch-ups, meeting notes, replies, mail, documents | None: the person sends or saves the result |
| Act | Create a task or record in a team app, schedule a meeting, file a document, post an update | The person confirms each action, or approves a batch |
| Build | Create, change and deploy applications (7.10) | Preview first; deployment follows the normal admin approval |

**How it works**

- **Permissions:** every read goes through `can()` as the person (4.14). The assistant never sees anything the person couldn't open themselves, and it can't change permissions, install plugins or use admin functions on its own.
- **Retrieval:** the search index (4.15) plus a semantic index of embeddings, kept per org and filtered by permission boundaries exactly like search.
- **Tools:** the assistant's actions are SDK actions. Built-in apps and plugins expose actions with typed inputs (7.3), so every team app is automatically something the assistant can operate.
- **Untrusted content:** text from external mail, webhooks and fetched pages is marked as untrusted. Instructions found inside it are never followed as commands, and any write it would lead to requires the person's confirmation.
- **Memory:** conversations with the assistant are private objects in the person's space, under the same retention rules as everything else. There is no hidden long-term memory.

**Org controls** (10.2): turn the assistant on or off, choose the model provider (6.13), exclude spaces from it, and set usage limits.

### 8.10 Projects

**Decided:** Projects is a first-party app that adds work tracking to any space: to-dos, boards, a schedule, check-ins and long-form posts. A space becomes a project by turning these tools on. It closes the gap with Basecamp (1.4), where Scribant already covers chat, direct conversations, documents and files. Like the other built-in apps, it is built on the SDK, compiled natively, and has a hand-built UI (7.8).

**Tools** (a space Manager turns each one on or off)

| Tool | What it holds | Basecamp equivalent |
| --- | --- | --- |
| To-dos | Lists of to-dos, with optional groups inside a list. Each to-do has a title, notes, assignees, an optional start and due date, comments and attachments. Completing one records who and when | To-dos |
| Board | Columns of cards. Each card has assignees, a due date, a checklist of steps, comments, and links (for example to a pull request, 8.7) | Card Table |
| Schedule | Events (single or multi-day, with attendees) and milestones. To-do due dates, card due dates and meetings (8.5) appear on it automatically | Schedule |
| Check-ins | A recurring question on a schedule ("What did you work on today?"). Answers collect in one view, and people who haven't answered get a reminder | Automatic check-ins |
| Posts | Long-form posts with a title, rich text, a category and comments. Members of the space are notified | Message Board |

**Across projects**

- **My assignments:** everything assigned to me in every space, ordered by due date, with overdue items highlighted. It is part of Home (8.6).
- **Progress:** each to-do list and board shows counts and recent completions. Hill charts can come later.
- **Templates:** a list, board or whole project setup can be saved and reused, and the assistant can create them from a description (7.10).
- **Calendar feed:** each person can subscribe to their schedule from Apple Calendar or another app. This is the one exception to "no tokens" (5.3): a read-only, revocable secret URL that carries only titles and times. Org policy can turn it off (10.2).

**Permissions:** everything inherits from the space (4.10). Contributors can add to-dos, cards and comments. Editors can change anyone's. Assignees can always complete or move the items assigned to them.

**With the assistant:** every tool exposes its actions (7.3), so people can ask "what's overdue in the website project?", "turn this meeting transcript into to-dos", or "summarise this week's check-ins".

**Types:** `coldline.projects.todolist`, `.todo`, `.board`, `.card`, `.event`, `.checkin`, `.post`. All are versioned with edit history, and all are searchable.

**Not in the first version:** dependencies between tasks, Gantt charts, time tracking.

### 8.11 Issues

**Decided** by Aaron: a first-party Issues app tracks bugs, in Phase 2 ([0091](decisions/0091-phase-2-documents-and-support.md)). Like Chat and Mail, it is built natively on the SDK, with a hand-built UI (7.8).

- An **issue** has a title, a description in rich text, a status, a severity, an assignee, a component, a milestone, comments and attachments. Its history is kept. **Decided** by Aaron: milestones come in Phase 2 ([0093](decisions/0093-phase-2-scope.md)).
- Issues live in a space's issue list, and inherit its access (4.10). Contributors can file and comment, editors can change anyone's issue, and an assignee can always change the status of their own.
- A **triage list** shows new issues to be given a severity and an assignee. A **board** shows issues by status.
- An issue shows the **support tickets** that reported it (8.3), and how many customers are waiting on it. Linking a ticket to an issue takes `view` on the issue.
- Issues are searchable, and assignment and status changes notify the people involved (8.6).
- **Decided** ([0104](decisions/0104-the-issues-app.md)):
  - An issue list has a name, a key such as `BUG`, a description, and up to 50 components. Its milestones have a name, a due date, and are open or closed.
  - Issues are numbered in order within their list by the store (4.4), so an issue's key is `BUG-142`.
  - An issue's status is `triage`, `open`, `progress`, `fixed` or `wontfix`. It is filed in triage, and opens by itself once it has both a severity and an assignee. A move to a status is made to the issue as it is when it lands: another change made at the same moment does not refuse it.
  - The assignee field grants the `coldline.issues.assignee` role: view, comment and edit on that issue. This is how an assignee can always change their own issue's status.
  - Whoever is assigned an issue by someone else is told. A status change tells the issue's reporter and assignee.
  - Claude's tools in `scribant mcp` list, read, search, file and change issues, and comment on them.
  - The app shows one list at a time, with views for Needs triage, All open, Assigned to me, Unassigned and Closed, its open milestones and its components. Its issues show as a table or as a board with Open, In progress and Fixed columns. Chips filter them by severity, component and milestone. **Decided (2026-12-19, Aaron):** a card is dragged to another column to take its status, by those who may change the issue; anyone else is told so, and the card stays. A board of work still to do shows in its Fixed column what was fixed in the last two weeks; a milestone's shows all it holds. In the native Mac app ([0177](decisions/0177-issues-in-the-native-mac-app.md)) the list is chosen in a menu at the top of the sidebar; the list layout groups issues by status in place of a table; Mark Fixed and a More menu are in the toolbar; and an issue is written, or its title and description changed, in a window of its own. **Decided (2026-12-19, Aaron):** a button at the foot of the sidebar, as Mail's settings are reached, opens the list's name, components and milestones for those who may edit it. An "@" in a comment or a description offers the org's people, as Chat does.
  - The focused app adds New Issue (⌘N) to the File menu, and an Issue menu with Assign to Me (⇧⌘A), Mark Fixed (⇧⌘F), Discuss in Chat (⇧⌘D), Edit Issue… (⌘E) and Show as Board (⇧⌘B).
- **Decided** ([0106](decisions/0106-tickets-tied-to-issues.md)): everyone who can view an issue sees Reported by customers. It shows how many customers wait, counting each conversation once while its ticket is not solved. It also shows each ticket's number and status. The customer's name, and opening the ticket in Mail, need the mail to be readable. A ticket ties to an issue through the ticket's references and the issue's reports, not through a link (4.5), since nobody holds `edit` on a customer's mail.
- Integration with git hosts' issues comes with the git hosts plugin in Phase 5 (8.7).

## 9. Clients

Every client is an app on a shared Rust core, which does all the networking, storage, sync and cryptography; the app's UI renders what the core gives it. Apple platforms come first. On the Mac, the iPhone and the iPad the app is native: SwiftUI, one Swift package for all three, linking the core through `scribant-bridge`, with web views only for a document's page and the bodies of HTML mail (0174, 0186). Windows, Linux and Android come later on the same core. How their UI is built is decided when their phase begins: the earlier app, a React UI built from Scribant's own component library in a Tauri shell, is kept, frozen, as one way (0187). How the apps look and behave is treated as a core feature, so the design language and component library are settled before feature work begins.

### 9.1 Quality goals and layers

**Decided:** Tauri with a React and TypeScript UI. Apple platforms (macOS, iOS, iPadOS) first; Windows, Linux and Android later. **Decided, changing that for the Mac:** the Mac app is native, SwiftUI on the same Rust core, with web views only for the document editor and HTML mail; the web UI is frozen until the native app replaces it ([0174](decisions/0174-the-mac-app-goes-native.md)). **Decided (2026-12-14, Aaron):** on the Mac it has: the native app is the one published, in the earlier app's place ([0180](decisions/0180-the-native-mac-app-replaces-the-earlier-one.md)). **Decided (2026-12-20, Aaron):** iOS and iPadOS go native too, next: one Swift package with the Mac app, sharing the core's client, each app's model and the look, with screens of their own for the iPhone and the iPad in the system's containers, in place of the TestFlight app ([0186](decisions/0186-native-ios-and-ipados-apps.md)). **Decided:** one device key per device, per org. **Decided:** native apps only, with no web client. Every feature ships in the native apps, and trying Scribant means installing it. **Decided (2026-12-22, Aaron):** how the apps for Windows, Linux and Android are built is left open until their phase; the frozen React UI and its Tauri shell stay in the repository as one way, not the plan ([0187](decisions/0187-other-platforms-left-open.md)).

**Quality goals**

- Feels native: fast start-up, smooth scrolling, platform keyboard shortcuts and gestures, OS notifications and call screens.
- Works offline for everything that has been cached. Nothing typed is ever lost (the outbox, 5.7).
- Accessible from the first release (9.4).
- The UI holds no security logic and no protocol code. It renders whatever the core gives it.

![Client layers · the native app, scribant-bridge, the Rust core, OS services](images/client-layers.png)

The UI talks to the core only through the bridge: in the native apps, `scribant-bridge`, the core's commands, their answers and its events as lines of JSON through a few C functions (0174); in the earlier app, typed Tauri commands and events. The core talks to the server, the local database and the operating system. Each org account runs its own core instance, with its own keys, store and connection.

**Decided:** each account's core runs on a thread of its own. In the earlier app, the commands are declared once in Rust, and `@scribant/bridge` is generated from them with `ts-rs`; CI fails when it is out of date. The Mac app is sandboxed and signed with the keychain entitlement ([0017](decisions/0017-client-core-and-mac-app.md)).

### 9.2 UI toolkit, component library and design language

**Decided:** Tauri with a React and TypeScript UI, built with Vite, on top of the shared Rust core. **Changed on Apple platforms:** the apps are SwiftUI, in the system's own controls, with the look in `apps/mac/Sources/Workspace/Shared` (0174, 0186). The component library below is the earlier app's, frozen; its editor still draws a document's page in the native apps (0178).

**Component library: Scribant UI**

- Behaviour comes from React Aria, a library of headless, accessible components: focus management, keyboard navigation, screen-reader support and platform-appropriate interactions. All styling is our own, driven by design tokens.
- Every component lives in Storybook, with examples for each theme (light and dark) and for each size class (iPhone, iPad, Mac window widths). Visual regression tests run on every change. **Decided:** each story is a test, through Storybook's Vitest addon in Playwright's WebKit. Every story is checked for its interactions and with axe, and its screenshot is compared with a baseline kept in the repository. The tests run in a pinned container, and no hosted service is used ([0016](decisions/0016-visual-regression.md)) **Decided:** axe runs in every theme and size class, the size classes are 402, 820 and 1440 px wide, `pnpm test:visual` runs the container locally, and CI's Stories job runs it on every change ([0019](decisions/0019-component-library-foundation.md)). **Decided:** a story can also ask by name for the iPad on its side (1180 × 820) and in half of that (590 × 820), and for the iPhone Duo closed, open and sideways; no story is shown in these unless it asks ([0123](decisions/0123-the-iphone-duo.md)). **Decided:** every size but the Mac's is drawn under the touch idiom, as the app is on iOS and iPadOS, and the mockups of iOS are drawn under a stand-in for the system's bars, made from what the shell tells the system ([0132](decisions/0132-the-touch-idiom.md)). **Decided:** a pull request, and `main` after a merge, run the stories when the change touches the component library or its dependencies, and `main` runs them every night ([0095](decisions/0095-ci-runs-what-a-change-affects.md)); main ran them after every merge until 2026-12-01.
- The same components render plugin views (7.5), so apps built with the SDK or the assistant look as native as the built-in ones.
- **Decided:** the core components are 22, built in three batches after Button, AppGlyph, Avatar and the shell: form controls (text field, search field, checkbox, switch, radio group, select, combo box, segmented control); collections (menu, list, tabs, tree, table); overlays and status (dialog and sheet, popover, tooltip, banner, badge, progress). Controls are 44 px tall on touch screens, and all of an option's or row's visible text is part of its name. Long lists and tables are virtualized; a single-selection list moves its selection with the arrow keys; menu shortcuts are written in the `aria-keyshortcuts` form and shown with Apple's symbols. A dialog asks one question and a sheet holds a task or settings, rising from the bottom on a narrow screen; tooltips never hold what someone needs, since touch has no hover ([0021](decisions/0021-core-components.md)).
- **Ease of development:** design tokens are the single source of truth, exported to CSS variables and to the design tool. Components are documented with live examples. A "kitchen sink" app shows every component on every platform, and hot reload works inside the Tauri shell.

**Design language: native to Apple platforms**

- Follows Apple's Human Interface Guidelines for behaviour: native menus, keyboard shortcuts and context menus, and respect for reduced motion and reduced transparency. The look (fonts, colour, shape) comes from the theme (9.7).
- **macOS:** the app bar doubles as the title bar, holding the standard window controls and the app tabs (9.6), plus a full menu bar. **Decided:** the menus are Scribant, File, Edit, View, Apps and Window. The shortcuts are Safari's for tabs: ⌘1 to ⌘9 and ⇧⌘[ ⇧⌘] for apps, ⌘W to close the focused app, ⌥⌘1 and ⌥⌘2 for Focus and Split, and ⌃⌘1 to ⌃⌘9 for orgs. Settings… (⌘,) opens a Settings window with its sections in a sidebar. The UI describes the menu bar in its own words, and the Rust shell checks and builds it ([0047](decisions/0047-menu-bar-and-settings-window.md)). **Decided:** the app is a window, not a page. Its content never scrolls or bounces as a whole; only panes inside it scroll. A right-click shows a native menu: Cut, Copy, Paste and Select All in editable text, Copy over selected text, and nothing elsewhere, unless a component has a menu of its own. The interface's own words cannot be selected; what people write can ([0073](decisions/0073-a-window-not-a-page.md)). **Decided:** the focused app adds its commands: to the File menu (New Message ⌘N) and in a menu of its own after View, such as Mail's Message menu with Apple Mail's shortcuts (Reply ⌘R, Reply All ⇧⌘R, Forward ⇧⌘F, Archive ⌃⌘A, Mark as Unread ⇧⌘U, Star ⇧⌘L). ⌘Return sends from anywhere in Mail's compose window ([0074](decisions/0074-app-commands-in-the-menu-bar.md)). **Decided (2026-12-15, Aaron):** in the native Mac app the apps are in the Go menu, in a submenu for each org (9.4), and not in the Window menu.
- **iOS and iPadOS:** safe areas, native-feeling navigation transitions and swipe-back, haptics, Dynamic Type, and on iPad, split view, pointer and keyboard support. **Decided:** pages on iOS and iPadOS are drawn in the touch idiom: iOS's text sizes, which follow Dynamic Type, iOS's layout margins and controls of at least 44 pt that grow with the text, with lists, search fields, filters and the composer in the forms iOS gives them. The theme keeps its colours, accent and fonts ([0132](decisions/0132-the-touch-idiom.md)). **Decided:** on the iPad the Mac's commands and shortcuts are in the system's menu bar, with the page's own menus after View and the system's Edit, View and Window; a pointer marks what it is over, and a secondary click opens the system's context menu ([0134](decisions/0134-ipad-menu-bar-pointer-and-shortcuts.md)). **Decided:** Go To on iOS is the system's own search field and list, whose field takes the keys at once; the page finds the matches, as on the Mac ([0135](decisions/0135-go-to-in-the-system-search-field.md)). **Decided:** Mail, Docs, Issues, Home, Search and Settings are drawn under touch as Chat is. A screen's actions are the system's bar's items and "…" menu, not buttons on the page. Docs' formatting bar is docked at the foot of the page, over the keyboard. Issues' board is a list grouped by status on a phone. Search is two screens, what is searched for and then the results. Archive and Delete join the bar's items for a mail ([0139](decisions/0139-the-other-apps-under-touch.md)). **Decided:** on iOS an open mail conversation's actions are the system's bar's: Archive, or Move to Inbox once it is filed, and Delete as items, and Reply All, Forward, Star, Mark as Unread, Move To, Labels and Discuss in Chat in its "…" menu, with Reply too where the conversation has no reply box. An entry of the bar's "…" menu may hold one level of entries, a submenu, and the menu holds 40 entries in all, as a context menu does ([0146](decisions/0146-mail-on-ios.md)). **Decided (2026-12-02, Aaron):** under touch, Undo and Redo lead Docs' formatting bar, and a shake undoes in the editor, through the shell, since WebKit's own undo sees none of the editor's history; iOS's three-finger swipes do not reach it. The paragraph's style opens the styles in a row under the bar, which never takes the text's focus. In two columns side by side, the list slides away while the keyboard is docked and up for what is chosen, in every app. In iOS's stack Suggest Changes is a ticked item of the document's "…" menu, and the bar says "Suggesting", or "Read Only", under the title; the page draws no Editing and Suggesting. The web view's scroll indicators stand at the screen's edge ([0149](decisions/0149-the-docs-editor-under-touch.md)). **Decided:** on iOS a Docs folder's "…" menu chooses Icons or List, as the Files app's does, and its Upload is a submenu of Photo Library, Take Photo and Choose File; each upload on iOS is sent from a sealed copy in the cache, since what the pickers give may be cleared. Open in shows the system's share sheet with a plain copy, which goes when the sheet closes; what another app changes does not come back ([0150](decisions/0150-docs-files-on-ios.md)). **Decided:** on iOS a tapped attachment in Chat, Mail or Issues, an image too, opens in Docs' viewer, a screen pushed over the conversation, mail or issue, shown from the encrypted cache; its Open shows the share sheet, and Save is the share sheet's Save to Files, as is Docs' Download on iOS. A search result that is an attached file opens what it is attached to ([0151](decisions/0151-attachments-on-ios.md)). **Decided:** on iOS Search's results are pushed over the search on Return, on a saved or recent search chosen, or from Go To, titled with the words; in two columns they stand beside it and follow the typing, and the location carries the search to the other page. Home is drawn as the 0139 mockup draws it, and its Needs you is where notifications are seen in the app ([0152](decisions/0152-search-and-home-on-ios.md)). **Decided:** on iOS a search result that is one thing to read, a message, a mail, an issue, a document or a file, is pushed over the results in Search's stack, in the screens of the app that shows it, and the bar's back button returns to the results; a mailbox, folder or list opens in its app's tab ([0153](decisions/0153-search-results-pushed-on-ios.md)). **Decided (2026-12-20, Aaron):** the native app for the iPhone and iPad ([0186](decisions/0186-native-ios-and-ipados-apps.md)) takes the Mac's look: each app's list is the Mac's sidebar, in the org's colour with cream type, under the app's name in the serif, with the org under it as a menu of this device's orgs and Add Organisation. On the iPhone the apps are the system's tab bar. On the iPad an app fills the window, its list a sidebar running to the top, and the apps are a segmented control on Liquid Glass at the sidebar's foot, with Search beside it, and the Go menu's ⌘1 to ⌘5 and ⌥⌘F. A device in no org shows joining: an invitation's QR code scanned with the camera, its link opened, or the address and code typed or pasted, then the org found, its key's fingerprint compared where the code brought none, and this device's name. **Decided (2026-12-20, Aaron):** Chat there is drawn as its mockup draws it. Its list is the sidebar's, a row chosen by a tap, each row on the iPhone with the newest message and its time as Messages shows them; a swipe marks a conversation read or stars it, and a held row shows it as a card in the sidebar's colour with its menu. The list's bar holds Saved and New (Conversation, Channel); a conversation's bar holds Pinned and a "…" menu of Details, Search in Conversation, Star, Notify Me About and Leave. The composer floats on Liquid Glass, with a + menu of Photos, Camera and File, and a "…" menu of the times to send later, Formatting (Markdown's marks put round what is chosen) and Mention Someone; one's own message is changed in the composer. A held message shows a row of reactions and its menu. A thread is on a cooler paper than its conversation: pushed on the iPhone, and on the iPad beside the conversation, under a top of its own in the sidebar's colour. A tapped file opens in Quick Look, whose share button saves it, until Docs comes to the native app. A link to a conversation or a message opens it in Chat, a link to a file shows it, and a link into another app says the app comes in a later update. The Chat tab counts the unread messages in direct conversations and the mentions in joined channels. **Decided:** push works there as it did in the earlier app ([0144](decisions/0144-push-in-the-app.md)): the Notification Service Extension is a target of the app's project, linking the push extension's Rust half; once an org has caught up the app asks to notify and registers, and gives each org's server the token once a launch; it keeps each org's unread count in the App Group under the org's device, for the badge the extension sets; and a tap on a pushed alert opens what it is about. **Decided (2026-12-21, Aaron):** Mail there is drawn as its mockup draws it. On the iPad it is the Mac's three columns, the mailboxes in the sidebar, the list and the conversation; on the iPhone a stack that opens at the Inbox, with the mailboxes behind it and a conversation pushed over the list. The mailboxes are the Mac's sidebar, with New Folder and New Label in its bar's "…" menu. A list's rows are the Mac's, under All, Unread and Needs reply, or under a shared mailbox's lists and a support mailbox's tickets by state; a swipe marks a conversation read, or archives or deletes it, and in Quarantine releases or deletes it. A draft in Drafts opens in the writing sheet. A conversation is the Mac's page, its ticket card, notes and approvals as on the Mac, with the conversation's actions as 0146 has them and the reply on Liquid Glass under it, whose + menu and Write in Full go on with the reply in the writing sheet. The writing sheet is the Mac's writing window, with Send in its bar and Attach, Templates, Options and Send Later at its foot. A file opens in Quick Look, as in Chat. The Mail tab counts the Inbox's unread mail. **Decided (2026-12-21, Aaron):** Issues there is drawn as its mockup draws it. On the iPad it is the Mac's three columns, the list's places in the sidebar, the place's issues grouped by status and the issue; as a board, chosen in the bar as on the Mac, the columns stand beside the sidebar and the issue chosen opens in an inspector, and a card is dragged to another column to change its status. On the iPhone it is a stack that opens at the list, with the places behind it and an issue pushed over the list, and the board is not shown there. The places are the Mac's sidebar under the list's menu, with List Settings and New Issue List in its bar's "…" menu. A row's swipes assign the issue to the user and mark it fixed, and its menu changes its status and severity, discusses it in Chat, edits it, and copies its link. An issue is the Mac's page, its fields a card of menus, with Mark Fixed or Reopen and a "…" menu of Assign to Me, Discuss in Chat, Edit Issue and Copy Link in its bar, and the comment on Liquid Glass under it, whose + menu attaches Photos, Camera and File. A report's ticket opens in Mail. A new issue, or one edited, is written in a sheet, as the Mac's window. A link to a mailbox or a mail opens it in Mail, and one to an issue or a list in Issues; one into Docs says Docs comes in a later update. **Decided (2026-12-21, Aaron):** Docs there is drawn as its mockup draws it. On the iPad it is the Mac's three columns: the places and, under the space that is open, its folders as the Mac's tree; the place's items under All, Mine and This week; and what is known of the item chosen. A document or a text file opens in the third column to be changed, and the other two slide away for it. On the iPhone it is a stack that opens at the place last shown, with the places behind it, a folder or an item pushed over its folder. **Decided (2026-12-23, Aaron):** a folder opened from the place that holds it is pushed over that place in every layout, with the way back to it, and a place chosen in a sidebar is where its column begins anew. An item is dragged onto a folder to move there, as on the Mac: onto a folder in the list, or onto My files, a space or a folder in the sidebar, each marked while it would take it; a folder in the sidebar's tree is dragged the same way. A row's swipes star and trash it, and its menu opens, downloads, quick-looks, shares, renames, moves and duplicates it. The New menu makes a document, blank or from a template, or a folder, uploads from Photos, the camera or Files, and makes a document of a Markdown or Word file. A file's page is the Mac's detail pane: its picture, Quick Look and Open In, which hands a plain copy to another app through the share sheet, its check-out, its versions, each saved to Files or restored, and who has access. A document's page is the web editor, as on the Mac, with the app's bars round it: on the iPad the formatting bar floats centred over the top of the page, its tools in groups on Liquid Glass with Comment in indigo, Editing or Suggesting is chosen in the bar, and the comments or the versions open in an inspector; on the iPhone the formatting bar rides over the keyboard, the rarer tools in a menu, Suggest Changes is in the "…" menu, and the comments and the versions are pushed over the page, a version chosen there showing the page compared with it. What is downloaded or exported is saved in Files. Sharing is the Mac's sheet, the people and groups offered as what is typed matches them. A link to a document, a folder or a file opens it in Docs. Attachments in Chat, Mail and Issues still open in Quick Look. **Decided (2026-12-22, Aaron):** Home, Search and Settings there are drawn as their mockups draw them. The app opens at Home. Home is the Mac's page: the greeting, at most three cards of what needs the person, then the lists, with Every Org in the org's menu once there are two; on the iPhone in one column, under the person's mark, which opens Settings; on the iPad with the cards in a row and the lists in two columns, beside a sidebar of Home's parts. Anything on it opens in its app's tab, in its org's window. On the iPhone, Search is the field at the top of Home, since the tab bar has no room for it beside the five apps: in use, it shows the filters and the saved and recent searches, and Return or a search chosen pushes the results (0152). On the iPad, Search is an app of its own, beside the others at the switcher's end and ⌥⌘F in the Go menu: the field and the saved and recent searches in the sidebar, and the results beside them following the field. The filters are the Mac's menus, as a row of chips that scrolls sideways, and the order and Save Search are in the results' bar. A result that is one thing to read is pushed over the results in its app's screens, whose sheets and alerts are the window's, and its app's tab leaves it to Search until that tab is shown (0153); a place opens in its app's tab, and a space narrows the search. Settings is a sheet, opened from the person's mark on Home, from Settings… in the org's menu atop every app, and with ⌘, on the iPad: the person and the org, chosen once there are two, then rows that push Appearance, Notifications, Mail and Devices, and the version, since updates come from the App Store. Appearance chooses Light, Dark or Automatic and the org's sidebar colour; text follows the size set in the device's own Settings, so the Mac's text size is not there. Notifications says when the app's alerts are off in the device's Settings, with a way there. Mail has out of office, signatures, templates and rules on its pane, and pushes forwarding, folders and labels, delegates and remote images. Devices signs a device out by a swipe, and Add a Device shows the code to scan. **Decided (2026-12-22, Aaron, on trying it on his iPhone Duo):** a window is laid out by the room it has, not by the device. In a compact width, as an iPhone's or the iPhone Duo's outer display, the apps are the tab bar and each is a stack. With a regular width and room for them, as an iPad on its side, an app has its columns, the list and what is open side by side. Between the two, as the iPhone Duo open, upright or on its side, or an iPad upright or sharing its screen, it is the wide layout: the app's sidebar, always in sight and the same width in every app, with the apps' switcher at its foot and no tab bar beside it, and one column: Mail's list, Docs' folder, Issues' list or Chat's conversation, with a mail, an item, a document, an issue or a thread pushed over it there, the sidebar staying. There a conversation's details, and what is pinned in it, float over it in a popover. What is open stays open as the window's room changes, as the iPhone Duo opens or closes. **Decided (2026-12-23, Aaron):** going back, a screen keeps what it shows until it has slid away: what was open there is closed once its screen has gone, not as the finger lets go. Beside a sidebar, changing apps is a cross-fade, the app chosen shown under a picture of the window as it was, which fades; the tab bar changes apps as the system does. On Home, the sidebar's parts choose what the page shows: Everything, or one part alone; the page has two columns only where each is as wide as an iPhone's one. A conversation's bar holds a star, which keeps the conversation in Starred without changing the screen, and its "…" menu holds Pinned Messages. The composer has a face beside its "…" menu, which puts an emoji where the caret is. A page with a field to write in at its foot puts the keyboard away when it is dragged down or tapped. A file's buttons stay one line each and the same height, and are their symbols alone where their names do not fit. **Decided (2026-12-20, Aaron):** the native app goes to TestFlight only once every app in it is native; until then TestFlight keeps the earlier app. **Decided (2026-12-22, Aaron):** every app in it is native, so the release builds, signs and uploads it to TestFlight in the earlier app's place, under its identifier and above its build numbers, as that app's next update.
- **Icons:** an open icon set chosen to sit well beside Apple's. SF Symbols' licence limits it to Apple platforms, and the same icons must work on Windows, Linux and Android later. The set is **Lucide** (ISC) ([0015](decisions/0015-icon-set.md)).
- **Fonts:** the theme fonts (Space Grotesk, Newsreader, JetBrains Mono, Inter) ship inside the app under the SIL Open Font License 1.1, and Chicago Kare under the MIT licence ([0105](decisions/0105-five-themes-light-and-dark.md)), because the content security policy forbids loading them remotely ([0014](decisions/0014-fonts-and-high-contrast.md)) **Decided:** variable weight-axis WOFF2 files in Latin and Latin Extended subsets, in `@scribant/tokens` with their licences ([0019](decisions/0019-component-library-foundation.md)).
- **Motion:** short, spring-based transitions (under 250 ms) that clarify rather than decorate.
- **Density:** comfortable by default, with a compact option for people who want more on screen.

**Settled early:** Phase 0 includes a design sprint that produces the design principles, the tokens, about 20 core components, and high-fidelity mockups of five key screens (Home, a channel, mail, a document, a plugin record view) on Mac and iPhone. These are reviewed before any Phase 1 UI work (11).

**Changed (2026-12-20, Aaron):** iOS and iPadOS are native, as the Mac is (0186); what follows is the earlier app's on iOS, whose project, Swift shell and tests were removed on 2026-12-22, once the native app was on TestFlight. The shell's gate and its contract stay in the frozen app (0187). **Risk:** Tauri on iOS is younger than on macOS. Phase 0 also builds a thin iOS shell (navigation, keyboard handling, the push extension, keychain sharing) to surface problems early. **Decided:** Phase 0 Spike 1 passed on an iPhone and an iPad: Secure Enclave key, push extension with keychain sharing, reconnect after suspension, and TestFlight. Push registration and lifecycle events need small native pieces inside the Tauri app ([0006](decisions/0006-ios-app-shell.md)). Navigation and keyboard handling are checked when the iOS UI is built in Phase 3. **Decided:** one app crate, a library on iOS, with what is the Mac's alone built on the Mac alone; the iOS project's description, entitlements and sources are kept in the repository and the Xcode project is written from them; the device key is in the keychain group the extension shares, and files are protected until the first unlock ([0121](decisions/0121-the-ios-app.md)). **Decided:** on iOS and iPadOS the navigation at the top level is the system's own: a tab bar of the org's apps, and for each app a split view of a list and a detail under the system's navigation bars, with our pages as the content in a web view for each column. The page describes its bar and the system draws and places it, which on the iPhone Duo is down the side. One column under 700 pt wide or under 500 pt tall, two otherwise. Spike 5 passed in the simulators and on Aaron's iPhone Duo ([0125](decisions/0125-ios-chrome-spike.md)). **Decided:** the shell on iOS is a plugin in Swift inside the app (`apps/client/src-tauri/ios`), registered from the app's `main` so that our Rust declares nothing `unsafe`. What the page tells the system's bars is four commands, each read and checked by a gate in Rust before it reaches Swift: only those commands, symbols from a short list, and bounded text and counts. The contract's types are Rust's, the bridge is generated from them, and examples of every message are read by the tests of both Rust and Swift ([0126](decisions/0126-the-ios-shell-plugin.md)). **Decided (2026-11-25, Aaron):** each app is a navigation stack of the system's: its places, a list over them, and what is open in it over that, each a screen pushed in the tab's navigation controller, left by the back button or the edge swipe. Mail opens on its inbox; Chat, Docs and Issues on their places. The one web view moves to the screen in front, and a snapshot of it stays on the screen left behind. The page keeps every level of the stack drawn, so going back finds a list where it was. The page's own panel of places, and its own back buttons, are gone from the stack. The tab bar stays in place on every screen, as Aaron answered in 0125; where the bars stand down the side, a screen to do something in lets the system minimise it ([0127](decisions/0127-ios-navigation-stack.md)). **Decided:** where the room allows two columns, each tab is the system's split view: the app's list in the first column, in sight, and what is chosen in it in the second, drawn by a second web view, the detail column's page. The main page still describes every level and says where the detail column starts; the two pages keep to one place by each app's location, over a channel between them. Home and Search, and an app without a location, stay one column. Choosing another item replaces what is beside the list in place, going back in the list's column leaves what is chosen beside it, a tap chooses rather than opens, and each app's way to make something new is an item of the system's bar ([0128](decisions/0128-ios-split-view.md)). **Decided (2026-11-25, Aaron):** what is a window of its own on the Mac, a mail being written and Settings, is a sheet of the system's on iOS, with the page in it. Cancel, Done or a swipe down asks the page to close, so a mail asks about its draft first, as its window does. Mail's New Message is the compose item of the bar, and Settings is opened from the person's orgs ([0129](decisions/0129-ios-sheets.md)). **Decided:** a level of an app may have items of its own in the system's bar, from a short list, and a "…" menu of its commands; an item chosen in the detail column goes to the detail column's page. On iOS a document's Share, Comments, Versions and Details are items of its bar, and what the Mac's file menu does is in its menu. (Changed 2026-12-03, Aaron: where the bar is narrow, as on the iPhone, Versions and Details are in the menu too, so the title is not cut short ([0156](decisions/0156-a-narrow-documents-bar.md)).) Beside the list it has Close, which leaves nothing chosen, and in one column the back button closes it. Its formatting bar is one row, which scrolls sideways where it is short of room. The page's sheets keep clear of the system's bars. Ask and the person are on each app's first screen only, and the way to make something new on the list's screens. A conversation's people, star and details are items of its bar. Docs on iOS is a list as the Files app draws one: each folder gone into is a screen of its own, each row says when the item changed and whose it is, and its Details button shows what the Mac shows beside the list ([0130](decisions/0130-ios-documents.md)). **Decided:** each page ends at the top of the keyboard, so what is being written stays above it and the bar and the pane behind keep their places. In two columns the screen is the theme's tile colour, and the list is a panel in its contrasting workspace colour, inset from the column's edges, with corners concentric with the screen's and a slight shadow, beside what is chosen. (Changed 2026-11-27, Aaron: two columns from 600 pt wide and 500 tall. Upright, on the iPad and the Duo's inner display, the list slides over what is chosen, which has the whole width; on its side from 700 pt wide it stands beside it. The shell lays the two columns out itself, not in the system's split view, which left what was chosen at the screen's whole width after a turn. Beside as over, the panel floats over what is chosen, which runs under it, and pages keep clear of the system by the safe areas UIKit gives their web views, which the shell tells them.) ([0131](decisions/0131-ios-keyboard-and-sidebar.md)). **Decided (2026-11-27, Aaron):** a long press on something with a menu opens iOS's own context menu: the system lifts it, blurs the rest and shows the same items as the Mac's right-click menu, and a message's quick reactions stand in a row across the menu's top. The page gives the menu, and where the thing stands, as the press begins, in a command the gate checks; what is chosen comes back as an event ([0133](decisions/0133-ios-context-menus.md)). **Decided:** CI runs the iOS app in the simulator against a real server on the Mac runner, on `main` after each merge that changes the app's Rust or TypeScript, and every night ([0095](decisions/0095-ci-runs-what-a-change-affects.md), 2026-12-01); the server's PostgreSQL is a container there, in a small VM of Colima's that the job starts and stops (0140). **Decided (2026-11-29, Aaron):** an app chosen for the first time comes in front once the page has drawn it, under a picture of the screen that was in front, so it never shows half-drawn; a swipe back to a screen never shown has the page show that level as it slides in, without going back until the swipe is let go of; and as a swipe of the system's begins, the page calls off the touch it began with, so a slow swipe back never chooses the row it began on ([0141](decisions/0141-ios-shell-without-flashes.md)). **Decided (2026-11-29, Aaron):** on iOS a composer's "+" attaches from the photo library, the camera and Files, in that order, through the system's own photo picker and camera; the shell writes what they give where only Rust reads it, and the page holds only ids. Every screen keeps a small title: a large one could not follow a list that scrolls inside the page. An attachment opens in Docs' viewer, which comes with Phase 3's step 11 ([0142](decisions/0142-chat-on-ios.md)).

**State: the core is the source of truth**

- Screens subscribe to **live queries** on the core, for example "the last 50 messages in this channel" or "my unread mail". The core runs them against the local database and sends updated results as the bridge's events whenever the data changes. **Decided:** a screen watches the account, the directory, a container's children, an object, its annotations, the outbox, uploads or notifications. Each change marks a topic; after 8 ms the core reruns the queries on marked topics once, and sends a result only if it differs. An account holds at most 256 watches. Grants and search ask the server and are not live ([0043](decisions/0043-live-queries.md)). **Decided:** so do the user's verbs on an object, which a screen asks for to offer only what they may do; the last answer is kept with the object for offline use ([0059](decisions/0059-verbs-and-posters.md)). **Decided:** a screen also watches a Chat conversation, its messages with reply counts, repliers, reactions and pins, and whether it is held back to its start, or a thread. The user's actions to Chat that are not final show as Chat will apply them; a refused post stays until discarded ([0054](decisions/0054-message-windows-and-queued-actions.md)). **Decided:** and Chat's list of conversations, with what is unread in each ([0057](decisions/0057-chats-list-and-read-marks.md)). **Decided:** and Mail's navigation, a mailbox's lists by conversation, a conversation, the user's drafts and their mail settings. The device sorts items into the user's mailboxes, which the directory names, and shows their changes not yet final ([0068](decisions/0068-mail-in-the-client.md)). **Decided:** a change to objects or the outbox says what it touched: its part of the org (Chat, Mail, Issues, Docs, files, notifications, or anything else, such as a space), and the objects with every container above them. It wakes only the queries that read what it touched, so a message arriving in one channel reruns that channel, Chat's list and Home, and not Mail, Docs, Issues or another conversation. A change the client cannot place wakes every query, as before ([0182](decisions/0182-a-change-wakes-what-it-touched.md)). Chat's list keeps each conversation as it last read it, and reads again only those that a write to it, its messages or the user's read mark, membership or star has changed since. Docs keeps the objects it shows until a write to a space, Docs' or files' objects or the user's stars moves a count, and adds the user's changes not yet final on each pass.
- Actions call core commands. The core writes them to the outbox, applies them optimistically, and the live queries update. The UI holds only view state (scroll position, open panels, unsent text).
- Long lists are virtualised (only visible rows are drawn). Images and files load through a custom `scribant-blob://` protocol that the core serves from its encrypted cache, so the web view never sees file paths or remote URLs. **Decided:** `scribant-blob://localhost/<account>/<file>/<version or current>/<content or thumbnail>` (`http://scribant-blob.localhost/…` on Windows and Android), answered in ranges of at most 8 MiB ([0031](decisions/0031-files.md)).

**Rich text editor**

- **Decided by Spike 3:** Tiptap 3 (ProseMirror). The core owns the document in `yrs`; the web view holds a Yjs mirror bound to the editor, and the two exchange Yjs updates over the bridge as raw bytes: in the native apps, between the window and its page as base64 (0178). The editor sends its updates to the core, which saves and syncs them ([0013](decisions/0013-collaborative-editing.md)).
- The message and mail composer uses the same editor without collaboration, so formatting behaves identically everywhere. **Decided:** `Composer` in the component library, with each of Tiptap's extensions narrowed to the attributes of Scribant Rich Text, and the editor's output for every feature validated by the Rust test as canonical ([0049](decisions/0049-composer.md)).

**Plugin view renderer:** one renderer turns server-described views (7.5) into native Scribant components. It is snapshot-tested against every view kind and component.

**Web view hardening**

- A strict Content Security Policy: no remote scripts, no `eval`, and no remote content loaded directly (images go through the core).
- In the native apps a document's web view loads only the app's own page and the pictures the core serves it, and reaches nothing on the network (0178); in the earlier app, Tauri's capability system allows only the commands the UI needs. Rendered content is sanitised. Links open in the system browser.

### 9.3 Platform specifics

| Platform | When | Web view | Device key | Notifications | Calls | Packaging |
| --- | --- | --- | --- | --- | --- | --- |
| macOS 26+ | First | WKWebView | Secure Enclave | UserNotifications | In-app window | Notarized DMG; Mac App Store optional |
| iOS 26+ | First (Phase 3) | WKWebView | Secure Enclave | APNs, through a Notification Service Extension | CallKit | App Store; TestFlight for pilots |
| iPadOS 26+ | First (Phase 3) | WKWebView | Secure Enclave | APNs | CallKit | Same app as iOS |
| Windows 11 | Later | WebView2 (Chromium) | TPM 2.0 | Toast notifications | In-app window | MSIX and MSI |
| Linux | Later | WebKitGTK | TPM 2.0 if present, else a software key | freedesktop notifications | Deferred (below) | Flatpak; .deb and .rpm |
| Android | Later | Android System WebView | StrongBox or TEE Keystore | FCM | ConnectionService | Play Store |

Decided: iOS 26 is the minimum, with iPadOS 26 and macOS 26 alongside it, so every Apple client targets one WebKit and one set of system APIs.

**Native code we will write:** for Apple platforms, the Notification Service Extension, CallKit glue and keychain sharing between the app and its extension (Swift), with key access through the `security-framework` crate. **Found in Spike 2 (provisional; full test in Phase 6, with calls):** the CallKit glue must also resume the web view's camera, microphone and playback after CallKit activates the call's audio session, and must leave the session's category to WebKit ([0022](decisions/0022-calls-in-the-web-view.md)). Later platforms add their own small native pieces (the Android FCM service and Telecom integration in Kotlin; TPM access on Windows and Linux).

**Linux video (decided: deferred):** settled when the Linux client is built. The plan stands: calls sit behind one module boundary in the core; try WebKitGTK with GStreamer WebRTC first, shipped as a Flatpak, and fall back to bundling CEF for Linux only.

### 9.4 Multiple orgs, performance, accessibility, languages

**Multiple orgs**

- **Decided:** a separate account per org. One client holds several accounts, each with its own core instance, device key, encrypted store and connection.
- Org switcher in the app bar, under the avatar (9.6). Home and notifications can be combined across orgs, and every item carries its org's badge and colour. **Decided:** an org's colour is one of the glyph colours, picked by its signing key's fingerprint, so it is the same for every member with nothing to set. The switcher is a menu: the person and the current org, each org with its colour and status, then adding an org and removing the current one from the device. Changes the server refused are not listed anywhere: what the person wrote says "Not sent" where it is, and anything else is undone ([0044](decisions/0044-shell-and-org-switcher.md), [0148](decisions/0148-refused-changes-are-undone.md)).
- **Decided (2026-12-15, Aaron):** in the native Mac app each window belongs to one org, and there is no switcher. The Go menu holds a submenu for each org, with its mark: its status while it is not up to date, its apps (Home, Chat, Mail, Docs, Issues), and Remove "org" from This Mac…, which asks first and says what is lost. Add Organisation… ends the Go menu and shows joining in a window of its own; an org already on the Mac is not joined again. ⌘1 to ⌘5 open the apps of the org whose window is in front, and a new window opens for the org last in front. The sidebar names the window's org with its mark, and says when it is offline; once there are two orgs, the Window menu names each window "title — org". Home's Every Org switch in its toolbar shows every org's items together, each with its org's badge, put together by the rules each org's follow, and each opens in its org's window. Settings' tabs that are an org's own, wholly or in part (Appearance, Notifications, Mail, Devices), show an org picker in the window's top-right corner, across from the window buttons; Updates shows none. **Decided (2026-12-16, Aaron):** each org has its own sidebar colour, kept on this Mac, shown on Appearance under the org's name; Light or Dark and the text size are one setting for the whole Mac. An org with no colour chosen takes the one chosen before there were per-org colours. The Dock's count is every org's unread notifications, and an alert opens in its org.
- **Decided (2026-12-29, Aaron):** on the iPhone and iPad, Settings ends with the command that takes the chosen org off the device, asked first, as the Mac's Go menu has it. On all three, the first screen of an app in no org offers a demo to someone with no invitation, by opening the website's Try page ([0198](decisions/0198-demo-servers.md)).
- Nothing is shared between accounts. Copying content from one org to another is a plain copy: links, permissions and history don't carry over.
- Adding an account is the enrolment flow (5.3). Removing one wipes its data and key.

**Performance budgets** (proposed; checked in CI on reference devices)

**Decided:** on the Mac they are measured with `scripts/measure-mac.sh`, which starts the app with `SCRIBANT_MEASURE=1` so it times itself, measures its memory across all its processes, and judges each budget at the 95th percentile ([0089](decisions/0089-measuring-the-performance-budgets.md)). The native app (0174) times the same moments, each ending at the next frame the screen shows, and writes them to its standard error; a cold start ends at the first of Chat's list, Mail's list, Home, Docs or Issues to be painted, and what the app opens by itself as a window opens is not a switch. `--data` measures it on an enrolled folder, such as the large org's (Phase 4, step 5). **Changed (2026-12-22):** the iPhone's script measured the earlier app and went with it; the native app there is measured when Aaron wants to optimise (0186). **Decided, for the earlier app:** on the iPhone they are measured with `scripts/measure-ios.sh`, from a Mac with the iPhone on its cable: it installs an optimised build signed for development, starts it with `devicectl` with the same timings on, copies the log the app writes in its container back to the Mac, and judges the mobile budgets as the Mac's are judged. Memory and the installer are the desktop's budgets alone ([0157](decisions/0157-measuring-the-ios-app.md)). **Decided:** Chat shows a window of a conversation's newest messages, widened as the person scrolls up, so a long conversation is as quick to open and as light to hold as a short one (0089).

| Measure | Target |
| --- | --- |
| Cold start to a usable cached view | Desktop under 1.5 s; mobile under 2 s |
| Switching channel or mailbox, from cache | Under 100 ms |
| Sent message visible (optimistic) | Under 50 ms |
| Scrolling long lists | 60 frames per second |
| Desktop memory at idle, 3 org accounts | Under 300 MB |
| Desktop installer | Under 40 MB (without CEF) |
| Search results from the server | Under 500 ms at the 95th percentile |

**Accessibility**

- Target WCAG 2.1 AA, as a mark of quality rather than a procurement checkbox.
- Full keyboard operation. Screen readers: VoiceOver, NVDA, JAWS, TalkBack, Orca. Reduced motion and text scaling up to 200%. **Decided:** every story with a touch size is checked again at Dynamic Type's 200%, on the narrowest touch size: axe, and the page must not scroll sideways; a story of what iOS never draws, the page's own shell, says so and is left out; under touch titles scale with the text, as body text does; and Xcode's accessibility audit runs on every screen the simulator test pictures, failing on any issue but the system's own ([0155](decisions/0155-large-text-and-the-accessibility-audit.md)). A high-contrast theme is deferred: more themes are planned later, and a high-contrast one is considered then ([0014](decisions/0014-fonts-and-high-contrast.md)).
- Plugin views are accessible automatically, because they only use Scribant's components (7.5).
- Automated checks (axe) on every build and a manual audit before every release.

**Languages**

- English at launch, French next. Every string is translatable from the first release.
- All strings are externalised (Fluent). Dates, numbers and sorting are localised. Plugin manifests and views can include translations. Right-to-left languages come later. **Decided:** the library's and the app's strings are in `.ftl` files beside their code, English first; components use `useStrings`, and code away from React returns a `Message`. Dates and numbers follow the person's own region. A check on every change finds words written in code, ids missing from English, wrong arguments and unused messages ([0045](decisions/0045-strings-in-fluent.md)). **Decided:** the native Mac app, being Swift (0174), keeps its strings in a String Catalog instead, `apps/mac/Localizable.xcstrings`, in the app's bundle. The code writes each string in English and the compiler lists them; `apps/mac/build.sh --strings` fills the catalogue from that list, and a check on every change fails when the catalogue and the code disagree. A count is one string, and the catalogue gives English its forms for one and for more ("1 comment", "2 comments"), as each language later gives its own, rather than the code choosing words by the number.

### 9.5 Distribution and updates

**Desktop**

- Signed, notarized builds with automatic updates through Sparkle: downloaded in the background and applied on restart. Update manifests are signed with our release key. **Decided:** Sparkle 2 rather than the Tauri updater, which cannot install inside the App Sandbox; Sparkle shows nothing of its own, and the Settings window's Updates section shows what it is doing, in the person's language. The app checks each time it opens, and every six hours. So an update that waited while a newer one came out holds it back only until the next start. Builds made on a developer's Mac never update themselves ([0050](decisions/0050-signing-and-updates.md)). **Decided (2026-12-14, Aaron):** the native Mac app is published in the earlier app's place: under its identifier, with its entitlements, to its feed, so that it arrives as that app's next update and opens the accounts already on the Mac. It drives Sparkle from Swift, and Settings has an Updates tab ([0180](decisions/0180-the-native-mac-app-replaces-the-earlier-one.md)).
- Release channels: Stable (monthly, matching server releases), Beta and Nightly. Org policy can delay updates by up to 30 days. **Decided:** a push to `main` publishes Nightly, a tag `v1.2.3-beta.4` Beta and `v1.2.3` Stable, in one signed appcast; each device chooses its channel in Settings (Stable by default), and Beta and Nightly also take the steadier channels' releases. The org's delay comes with org policies (10.2) ([0050](decisions/0050-signing-and-updates.md)).
- Teams with managed Macs can deploy a signed installer package through their MDM tool, with the org address pre-filled.
- A Mac App Store build is optional, and depends on whether its sandbox rules suit the app.

**Mobile**

- iOS and iPadOS: one universal app on the App Store, with TestFlight for pilot teams. Releases follow the same monthly rhythm. Server-described plugin views and server feature flags (5.12) mean most new behaviour arrives without an app release. **Decided:** every push to `main`, and every release tag, builds the app on our Mac runner, signs it with the team's Apple Distribution identity and an App Store profile, checks it, and uploads it to TestFlight for our internal testers. Its build number is the release run's, as the Mac's is. A pull request that touches the release's files builds, signs and validates it with App Store Connect, and uploads nothing ([0138](decisions/0138-testflight-from-ci.md)). **Decided (2026-12-04, Aaron):** in Phase 4 other teams get the app through a public TestFlight link, each version's release build in its group, and the App Store follows by Phase 5's end ([0162](decisions/0162-phase-4-plan-approved.md)). A release's tag adds its build to that group and submits it to Apple's Beta App Review; builds from `main` and betas stay with the internal testers ([0138](decisions/0138-testflight-from-ci.md)).
- Managed app configuration can pre-fill the org address and enforce policy.
- Android follows later, through the Play Store.

**Compatibility:** every client release supports servers up to 12 months older (5.12). A client finding an older server hides the features it lacks.

**Open source:** the client is AGPL like the server. Official builds are signed by us, and reproducible-build instructions are published so that orgs can check binaries against the source.

### 9.6 The shell

**Decided:** there is no app-wide sidebar. One app bar across the top holds the apps as tabs, and the workspace below shows one app (Focus) or several side by side (Split). The [Phase 0 mockups](https://claude.ai/artifact/GGFLhtqcv3jryhvMRCRkPG) show every app both ways, in all three themes.

**The app bar**

- Left to right: window controls and the app icon's mark, without the wordmark ([0090](decisions/0090-the-app-icon.md)); tabs for pinned and open apps, then **+** for every app, including the team's own; the Focus/Split switch; the Ask box (⌘K); the avatar and org switcher.
- A tab whose app is in the workspace is filled with the workspace colour and has no bottom edge, so it joins the content below it. The focused app's tab carries a 3 px accent strip along its top.
- Open apps that aren't on screen show as bright labels; pinned apps that aren't open are dimmed. In Split, each joined tab shows its column number.
- On iPhone the bar moves to the bottom and the tabs hang down from the content. The current app shows its name; other open apps show as icons, then **+** and the assistant button. **Decided (2026-11-25, Aaron):** this gives way to a tab bar. On the iPhone's layout the org's apps are tabs along the bottom, an icon over its name, with a count of what is unread; they are places, with nothing to open or close, and each app keeps its place while another is up. The bar shows on an app's first screens and gives way on a screen pushed over them, a conversation or a document, until the person goes back. The assistant is a round button after the tabs, and from a sixth app the fifth tab is More. The iPad, and an iPhone with two panes, keep the bar at the top. Built in Phase 3's step 5; until then the bar of open apps stands ([0124](decisions/0124-the-iphones-tab-bar.md)). **Decided:** as first built, the system's tab bar holds the org's apps as five tabs, which is what an iPhone's shows; Ask is an item of the navigation bar, with the person's orgs, and the Search app it can open is no tab ([0126](decisions/0126-the-ios-shell-plugin.md)). An app's places are the first screen of its stack, not an item of the bar ([0127](decisions/0127-ios-navigation-stack.md)).

**Focus and Split**

| Mode | What shows | Layout rule |
| --- | --- | --- |
| Focus | One app, full width and height | Other open apps stay in the bar as tabs |
| Split | Open apps side by side, each full height | Columns are at least 440 px wide; columns = floor(workspace width ÷ 440), at most 4; apps that don't fit scroll sideways |

- A 1440 px window fits 3 columns, about 1024 px fits 2, and below about 900 px Split behaves like Focus.
- There are no grids and no saved layouts to manage. Columns follow the order apps were opened; dragging a tab reorders them, and closing a column closes its tab.
- "Open beside" on a linked object adds a column to the right of the one it came from, labelled with where it came from ("from Chat").

**Navigation inside apps**

- Each app owns its navigation; the shell has none. This applies to built-in apps and to plugin views (7.5) alike.
- In a column narrower than about 900 px, the column title is the navigator: "#platform-dev ▾" or "Releases ▾" opens a panel over that column only, with search, filters and the full list.
- **Decided** by Aaron: each column's header is one slim line: the app's glyph and name, the title of what it shows, where it came from, and close, in Focus as in Split ([0083](decisions/0083-a-slim-column-header.md)).
- In Focus or a wide column, the same navigation becomes a left pane inside the app, with an optional right pane for detail (a thread, file details, a record).
- Content adapts to width as well: in a narrow column Projects shows its board as a list grouped by status, and Calls puts the speaker above the other participants.
- iPhone always uses the narrow layout. The renderer picks pane or panel for server-described views, so plugin authors get this without extra work.

**Decided:** the shell is built in `@scribant/ui` ([0020](decisions/0020-the-shell-in-code.md)).

- Its state is plain data with a tested reducer, owned by the app.
- Dragging a tab reorders the bar, and an open app's column moves to have as many open apps before it as its tab does.
- Closing a column passes focus to the column that takes its place.
- Scrolling the focused column off screen focuses the nearest one on screen.
- The navigator's panel keeps focus inside, and Escape returns focus to the title.
- Tabs are a list box with drag and drop that works from the keyboard. Each tab's state is part of its name, such as "Docs (column 2, focused)".
- In a narrow window, tabs give way to glyphs a group at a time, so a tab with its name is always on screen: first every tab not on screen, then on-screen tabs other than the focused one. Then tabs move to a » menu, those not on screen first. The focused tab always stays, and the Ask box keeps its width.
- Tabs and the controls at the bar's end share one top edge. Tabs run down to join the workspace; the controls are shorter and stand clear of the bar's bottom line, as in the mockups.
- The Mac window is at least 760 px wide. An iPad window narrower than 600 px uses the iPhone layout. (Changed 2026-11-25: the layout follows the window's size on the iPhone too, and the width is 700 px. Narrower is the iPhone's layout, on either device. An iPhone at least that wide and 500 px tall, the iPhone Duo open and sideways, shows two panes: what the app lists beside what is chosen, with the app's places in the column's title. Open and upright, or closed, the Duo shows one pane. Aaron chose the panes, [0123](decisions/0123-the-iphone-duo.md).) (Changed 2026-11-27: on iOS, open and upright, the Duo shows what is chosen with the list sliding over it, as an iPad upright does, [0131](decisions/0131-ios-keyboard-and-sidebar.md).)
- Banners for the whole org sit under the bar, above the columns. The Ask box shows once there is something for it to open: the quick switcher, in Phase 1 step 17 ([0044](decisions/0044-shell-and-org-switcher.md)).

**The brand.** **Decided (2026-12-27, Aaron):** the icon is the wordmark's "a" with two feelers, in cream on plum, on Apple's icon grid, with thicker feelers at 32 pixels and below. The wordmark is "Scribant" in Newsreader, its last three letters in red, or in gold on a dark ground, with the same feelers on its "a". No picture of an ant is used. The colours are plum, cream, red and gold, with a blue and a green where the apps need to be told apart. Scripts in `docs/brand` draw it all ([0195](decisions/0195-the-name-scribant.md)). The brands before it, a red C (0090) and the sash's arrows (0161, 0165), went with their names. The earlier, frozen app keeps the look it had.

### 9.7 Themes

**Decided:** a theme is a named set of design tokens, and every surface reads only from tokens, so one theme restyles the whole client, built-in apps and plugin views alike. **Decided** by Aaron: five themes ship with 1.0, each with a light and a dark mode ([0105](decisions/0105-five-themes-light-and-dark.md)).

**Built-in themes**

| Theme | Feel | Headings | Body text | Light mode | Dark mode | Accent | Corners |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Fjord (default) | Cool and crisp, soft shadows | Space Grotesk | Inter | Deep navy bar, pale blue-grey workspace | Navy throughout | Sea-glass teal | 14 px |
| Paper | Warm and editorial, flat | Newsreader (serif) | Newsreader | Cream bar and paper workspace | The same page under a lamp: warm brown-black | Terracotta | 6 px |
| Plasma (was Night shift) | Focused and electric | JetBrains Mono | Inter | Black bar with its lime kept, white workspace | Near-black throughout | Signal lime | 10 px |
| Mac | The Mac as it is now | The system font | The system font | The system's light greys | The system's dark greys | Blue | 12 px |
| Classic | The Mac under System 7: black outlines, hard shadows | Chicago Kare | Geneva where the system has it, else Inter | White windows on a grey desktop, with lavender | Ours, since no Mac of the time had one: white on black | Violet | 0 px, 4 px on controls |

A theme's two modes share its fonts, its shape and its own accent, and differ in colour and shadow. In the tokens each mode is a theme of its own, named for both, such as `fjord-dark`.

**Tokens**

| Group | Tokens |
| --- | --- |
| App bar | bar, bar text, bar muted text, bar line, bar accent (the focused tab's strip), selected control fill and text |
| Controls | control border: the outline of a field, checkbox or radio, at 3:1 on a tile and the workspace ([0021](decisions/0021-core-components.md)) |
| Surfaces | workspace, tile, border, separator, chip, shadow, scrim (dims the app behind a dialog or sheet, [0021](decisions/0021-core-components.md)) |
| Text | ink, muted, faint |
| Accent | accent, text on accent, accent soft, highlight, highlight line |
| Status | info fill (work in hand, with ink text, [0021](decisions/0021-core-components.md)), outside (external) fill and text, success fill and text, danger fill and text |
| Type | heading font, heading weight, body font, title size, letter spacing |
| Shape | radius, small radius, gap |
| Touch (the idiom on iOS and iPadOS, [0132](decisions/0132-the-touch-idiom.md)) | body size (iOS's Body, 17 pt), small size (Subheadline, 15 pt) and title size (the theme's, [0155](decisions/0155-large-text-and-the-accessibility-audit.md)), each a multiple of the root's size, which follows Dynamic Type; margin (iOS's layout margin, 16 pt, and 20 pt from 700 px wide) |
| The system's bars (for a story's stand-in, not the theme's, [0132](decisions/0132-the-touch-idiom.md)) | glass, line, label, muted, selected, indicator, badge and badge text, for each scheme |
| Shared (the same in every theme) | body size, small size, strong weight; margin (the theme's gap with a pointer); the system font; ring (the width of a focus or selection ring, [0020](decisions/0020-the-shell-in-code.md)); glyph colours (slate, teal, blue, violet, orange, pink, green, amber) and glyph text |

**Rules**

- **Decided** by Aaron: a theme chooses its fonts, for headings and for body text, as well as colour, shape and spacing ([0105](decisions/0105-five-themes-light-and-dark.md)). This replaces the rule that body text is Inter in every theme. The sizes of body text and its strong weight are still shared tokens, written once on `:root`, so reading size stays the person's own. UI code reads every colour, font, radius and spacing value from tokens, and CI checks it ([0019](decisions/0019-component-library-foundation.md)). **Decided:** text shows as typed: Inter's contextual alternates, which make `2x9` read `2×9` and `->` an arrow, are off throughout ([0102](decisions/0102-mailgun-delivery-events.md)).
- Every theme meets WCAG AA contrast (4.5:1 for body text, 3:1 for large text and controls) in both modes. The build checks each text and background token pair and fails a theme that misses.
  **Decided:** the pairs are each text token (ink, muted, faint) on each surface (workspace, tile, chip, accent soft, highlight); accent text on tile, chip and accent soft; each fill with its own text (ink on the info fill); status text on a tile; and accent, the selected control, the bar accent (on the bar), the control border (on a tile and the workspace), the highlight line and the accent on the chip (a progress bar's fill on its track) as controls at 3:1; danger text is also checked on the workspace. Dividing lines (border, separator, bar line) are decorative and not checked. The build also checks that "outside" is amber and that each font list ends in a generic family, so text shows where a font is missing ([0105](decisions/0105-five-themes-light-and-dark.md)). It then writes each mode of each theme as `--cl-*` CSS custom properties under `[data-theme]` ([0012](decisions/0012-theme-contrast-check.md)).
- "Outside" marking for external mail stays in an amber family in every theme, so it is always recognisable.
- Each app's glyph colour is fixed across themes, so apps stay recognisable when the theme changes. **Decided:** each app, built in or the team's own, picks one of eight shared glyph colours (slate, teal, blue, violet, orange, pink, green, amber), each checked at 4.5:1 with white, which avatars use too ([0020](decisions/0020-the-shell-in-code.md)).
- Apple behaviours (menus, shortcuts, reduced motion and transparency, Dynamic Type) apply in every theme (9.2).
- **Decided:** the idiom is a third attribute beside the theme and the mode: `data-idiom="touch"` on iOS and iPadOS, set by every page, and no attribute on the Mac. Under it the touch tokens take the place of the shared sizes ([0132](decisions/0132-the-touch-idiom.md)).
- Appearance settings: theme, mode, density (comfortable or compact) and accent override. **Decided** by Aaron: the mode is Auto, Light or Dark, as on a Mac. Auto shows the theme's light mode while the system is light and its dark mode while it is dark; this replaces pairing a light theme with a dark one ([0105](decisions/0105-five-themes-light-and-dark.md)). **Decided:** the settings belong to the device and are kept by the client core. Until someone chooses, the theme is Fjord and the mode is Auto. Each theme card pictures its theme in the mode on screen. The accents are terracotta, teal, blue, violet and lime, each tuned for both modes of every theme, and the build checks every mode with every accent. Compact density tightens each theme's gap ([0046](decisions/0046-appearance-settings.md)). **Decided (2026-12-14, Aaron):** the native Mac app, which has no themes ([0174](decisions/0174-the-mac-app-goes-native.md)), has an Appearance tab in Settings with the mode (Automatic, Light or Dark), the text size and the sidebar's colour, kept on the Mac; since 2026-12-16 the sidebar's colour is each org's own (9.6).
- Teams can publish their own theme as a token file. Proposed: admins set the org default and can lock it. A visual theme editor comes after 1.0.

## 10. Administration and operations

Administration is built for a team where the admin is also a developer with other work to do. Safe defaults mean a two-person team never has to open the console. It is a section of the normal client, open only to Owners, Admins and Auditors (4.11). Admins manage people, devices, policy and plugins but cannot read content, and every action they take is audited.

### 10.1 Admin console

| Area | What it covers | Who |
| --- | --- | --- |
| People | Invitations, users, groups, role mailboxes, account recovery, offboarding (10.3) | Owner, Admin |
| Devices | Every device, grouped by person: name, platform, key type, last seen; approve, revoke or wipe any single device | Owner, Admin |
| Spaces | Create spaces, appoint Managers, see metadata (size, activity), archive | Owner, Admin |
| Policies | Everything in 10.2 | Owner, Admin |
| Plugins | Install, approve scopes, upgrade, disable, logs, limits (7.6) | Owner, Admin |
| Mail domains | Domains, DNS checks, DKIM keys, quarantine | Owner, Admin |
| Audit | Search, export and stream the audit log; check the hash chain (6.12) | Owner, Admin, Auditor |
| Emergency access | Requests and their history (4.11) | Owner, Admin |
| Billing | Plan, seats, invoices (hosted only) | Owner |
| Health | Server version and its upgrade (6.9), job backlog, failed jobs, indexer lag, storage (self-hosted only) | Owner, Admin; an Owner upgrades |

**Decided (2027-01-01, Aaron):** an Owner can change the org's name, which everyone sees in every app, from Policies or with `scribant admin rename` (`Admin.renameOrg`). Every device is told with its directory. The space named for the org, its home (8.2), takes the new name too, unless someone has named it otherwise. The change is audited.

**Decided:** the console comes in Phase 4, apart from Plugins (Phase 5) and Billing (Phase 6) ([0159](decisions/0159-polish-and-self-hosting-before-outside-teams.md)). **Decided:** the console is an app of its own in the bar, Admin, shown only to Owners, Admins and Auditors: its areas down the side, an area's list, and what is chosen, as Issues lays out its three; an Auditor sees Audit alone. A new org's first Owner sees Getting started first: backups, their phone, inviting the team, a mail domain and the policies, until an Owner or Admin hides it ([0163](decisions/0163-phase-4-mockups-approved.md)). **Decided (2026-12-24, Aaron):** in the native apps the console is drawn as mocked in `spikes/6-native-mac`. On the Mac it is a window of its own, as each app is, and on the iPad the sixth app in the switcher: its areas in the sidebar, each with a count of what waits in it, gold for what someone should do and red for what has gone wrong, with the person's role at the sidebar's foot. An area's main action is a named button at the title bar's trailing edge (Invite, New Space, Add Domain, Export, Request Access), and inviting, offboarding, a new space, a domain to add, a request for access and the backup settings are sheets. Policies is a settings page, and Health a page of cards with those that need someone first. On the iPhone, whose tab bar holds five apps, it opens over the tabs from a shield at the leading edge of Home's bar, which counts what waits; its areas, an area's list and what is chosen are each pushed over the one before. Someone with no org role has no way into it on any of the three. **Decided (2026-12-25):** the app is built on one-shot requests through the bridge, which the server decides each time: nothing of the console is kept on a device, and an area is read again when it is shown and after each action. Whether Getting started is hidden is the org's, kept with its policies and recorded the same way. Only an Owner is offered the menu that gives org roles. What the mocks draw and the server does not yet give is left out, not drawn empty: the mailboxes a person answers, a device's app version, renaming a space, rotating a DKIM key, the quarantine, a breakdown of storage, and the card for other teams' iPhone app. Admin tasks are also available through a CLI (`scribant admin`), for scripting. It needs an enrolled device belonging to an Owner or Admin. **Decided:** it arrives with the admin work; Phase 0 exposes invitations, codes, device lists and revocation over RPC (5.5) ([0011](decisions/0011-enrolment-and-revocation.md)). **Decided:** `scribant enrol` makes the CLI a device, after checking the org key's fingerprint, and `scribant leave` revokes it. `scribant admin` covers people and codes, disabling and enabling, org roles, devices and revocation, groups and their members, role mailboxes ([0066](decisions/0066-mail-app-and-messaging.md)), spaces with their Managers, and stopped jobs. **Decided:** the console's People is one read for an Owner or Admin: everyone by name, with their roles, the groups they were put in, how many of their devices may sign in, when they were last seen, and the invitation or recovery code that still works, which is told by its times alone. Devices is another: every device of the org. A code that still works may be withdrawn, which is audited; a code someone offered themselves for another device is theirs and is not shown. `scribant admin people` and `scribant admin devices` show both, and `scribant admin withdraw` withdraws. Spaces is a third read, which also says whether a space is archived (4.11): every space of the org that is not trashed, by what is known about it and nothing in it (4.11), also one the Owner or Admin could not open: its name and description, whether it is open, its Managers, how many people who may sign in it reaches, how many things are in it, the bytes of its files with every version kept and shared content counted once, and when it or anything in it last changed (`scribant admin spaces --all`). Health's numbers are a fourth (`scribant admin health`): the org's jobs that are due or running, by kind; the file content it keeps and the size of the whole database; and how far the search index is behind, as the last event it reflects beside the org's latest. It names people, groups and spaces by id or by a unique name, and prints text or JSON. The server decides every task. Role mailbox commands come with Mail, which declares their type ([0042](decisions/0042-admin-cli.md)).

### 10.2 Policies

Every policy has a safe default, and every change is audited. Policies that weaken security show a warning and the name of whoever changes them.

| Policy | Default | Section |
| --- | --- | --- |
| Device enrolment needs an Owner's or Admin's approval | Off (an invitation is enough) | 5.3 |
| Software device keys allowed | Allowed, with a label | 5.3 |
| Wipe local data after this long without connecting | 30 days | 5.11 |
| Who can create spaces | All members | 8.2 |
| Who can send external mail (`mail.send_external`) | All members, from their mailboxes, as each mailbox's audience holds it; the setting comes with the admin console ([0099](decisions/0099-mail-going-out.md)) | 8.3 |
| Publishing documents for anyone to read | Off; only an Owner turns it on ([0201](decisions/0201-public-documents.md)), not yet built | 8.4 |
| External link previews | On; turning it off forgets kept previews ([0055](decisions/0055-link-previews.md)) | 8.1 |
| Read receipts on internal mail | On | 8.3 |
| Call recording | Hosts, with a visible notice | 8.5 |
| Trash period | 30 days | 4.7 |
| Emergency access needs a second approver | Off (recommended for teams over 20) | 4.11 |
| Mobile push through the relay | On | 5.10 |
| Unsigned or untrusted plugins | Refused | 7.7 |
| Client update delay | None | 9.5 |
| Assistant enabled | On (hosted); on once a provider is configured (self-hosted) | 8.9 |
| Model provider and model for each role | Hosted default (hosted); none (self-hosted) | 6.13 |
| Spaces excluded from the assistant | None | 8.9 |
| Who can build draft apps | All members | 7.10 |
| Who can deploy apps | Owners and Admins; members only for apps needing no extra scopes, if enabled | 7.10 |
| Maximum devices per person | No limit | 2.3 |

**Decided (2026-12-24, Aaron):** the policies of features that exist are built with the console; the rest arrive with their features. Each is a setting of the org with the default above, changed by an Owner or Admin (`Admin.setPolicy`, `scribant admin policy`), audited with its new value, and kept with who last changed it and when, which the console shows beside it. Built now:

- **Approval of new devices**, **software keys** and **the most devices a person may have** (1 to 100, or no limit) are checked at enrolment (5.3). Tightening one changes nothing for devices already enrolled.
- **Who can create spaces**, **external link previews** and **mobile push** are the settings there were, now changed in the one way.
- **Who can send external mail** is all members, Owners and Admins only, or nobody. It is asked of `scribant-authz` when mail is sent outside, on top of what the mailbox allows; mail inside the org is never affected.
- **Read receipts on internal mail**: turned off, no receipt is recorded or shown.
- **Emergency access needs a second approver** (4.11).
- **Trash period** (4.7): 7, 30 or 90 days. **Wiping a device that has not connected** (5.11): after 30, 60 or 90 days, or never.

Holding back client updates (9.5) is left out of the console for now, and comes later.

### 10.3 Joining and leaving

| Event | What happens |
| --- | --- |
| Joining | An Owner or Admin invites by email, or creates a single-use invite link (valid 72 hours). The invitation carries the enrolment code (5.3), so accepting it on a device enrols that device. **Decided:** the link is the enrolment link of [0136](decisions/0136-adding-a-device.md): the org's address, its key's fingerprint and the code; opening it opens the app with them filled in. Default groups give the new person access to their spaces |
| More devices | Enrolled from a device the person already has, by scanning a QR code, shown by either device (5.3, [0120](decisions/0120-phase-3-scope.md)) |
| Changing teams | Group changes take effect at the next permission check (4.10). Nothing needs reassigning object by object |
| Leaving | The account is disabled at once and every device revoked (5.3). Their content stays. The admin picks a successor, who takes over ownership of their objects and role-mailbox duties. Their personal mailbox and My files become read-only, and can be handed to the successor with an audit record |
| Returning | The account is re-enabled; devices must enrol again |

- **Decided (2026-12-24):** leaving is one act of an Owner or Admin (`Admin.offboard`, `scribant admin offboard`), and an Owner's to do for an Owner. The person is disabled at once, with their devices. A successor, if one is named, must be someone who can sign in. They become the owner of what the leaver owned in the org's spaces: spaces, channels, folders, files, documents, issue lists and issues, trashed ones too. What the leaver said stays theirs: a message or a comment is a record of who wrote it. The mail the leaver had claimed in role mailboxes and not finished goes to the successor where the successor reads that mailbox, and back to the mailbox's group otherwise. The leaver's own mailbox and My files are theirs alone, so nothing changes them once they are disabled; handed over, the successor reads the mailbox as a delegate of it, and the Mail app sends nothing from the mailbox of someone who has left, and views My files, as Viewer. Whoever offboards needs nothing on what changes hands and gains nothing on it. Each step is audited, and doing it again finishes what was left. Issues assigned to the leaver stay assigned until someone who works on them says otherwise.
- **Decided (2027-01-01, Aaron), not yet built:** an Owner or Admin can invite an external user, with their company and, if they choose, a date when their access ends. Default groups do not apply to them ([0202](decisions/0202-external-users.md)).
- **Later, for larger teams:** SCIM provisioning, and an optional identity check at enrolment through Google, Microsoft or GitHub sign-in. Device keys still replace passwords (2.3).

### 10.4 Retention, legal hold and export

A small team mostly needs to keep things and occasionally needs to produce them. The building blocks from 4.7 are exposed simply.

- **Retention:** the default keeps everything. Owners and Admins can add simple rules, such as "delete chat messages after 2 years" or "keep everything in Contracts for 7 years".
- **Legal hold:** place a hold on a person or a container when a dispute arises. Held items can't be purged until the hold is released.
- **Search and export:** find everything matching a search (people, containers, dates, terms), and export it as an archive containing the original items, their metadata, and a hash manifest. Every export is audited.
- **Personal export:** every user can export everything they authored, plus their private annotations.
- Operational logs and metrics contain no content (6.12). Push payloads contain no content (5.10).

### 10.5 Offerings, operations and security

**Offerings** (all running the same AGPL code)

| Offering | Who runs it | Includes |
| --- | --- | --- |
| Self-hosted (Community) | The team, with Docker (6.9) | Every feature, public releases, documentation, community forum |
| Hosted | Us | Sign-up in minutes, upgrades, backups, monitoring, mobile push, an assistant usage allowance; billed per user per month |
| Supported self-hosted (later) | The team | Self-hosted, plus support with response times and help with upgrades |

Pricing is still open (12). A free hosted tier for very small teams would help adoption, at a cost in hosting.

**Hosted operations**

- Start with one region (Canada), and add the EU and US as customers ask.
- Target availability 99.9% a month, a public status page, and notices to affected teams after incidents.
- Recovery targets as in 6.11.

**Security programme**

- Every change is reviewed, and every change is our own: outside contributions are not accepted for now ([0024](decisions/0024-contribution-terms.md)). Dependencies are checked by `cargo-audit` and `cargo-deny`. Every release publishes a software bill of materials (SBOM).
- Parsers, the protocol and the mail gateway are fuzzed. **Decided:** CI fuzzes every target for ten minutes once a week on `main`, and by hand after a `capnp` or `capnp-rpc` upgrade and before a release; pull requests do not fuzz ([0034](decisions/0034-fuzzing-weekly.md), replacing [0023](decisions/0023-fuzzing-when-rust-changes.md)). **Decided:** a target that fails does not stop the ones after it. The document target is built as it ships, and a panic that `scribant-docs` catches is not a fault there ([0117](decisions/0117-what-fuzzing-documents-found.md)). An input that takes a minute is a fault ([0118](decisions/0118-a-patched-copy-of-yrs.md)). Leaks are found on Linux only, so the run on CI is the judge of the document target ([0122](decisions/0122-subdocuments-are-refused.md)). The sandboxes (plugins, file converters) are tested as attack surfaces.
- An external penetration test before 1.0. A published vulnerability-disclosure policy and `security.txt`.
- SOC 2 when customers start asking for it.

**The website** is scribant.app: what the product is, its documentation (getting started, running a server, administering an org, using the apps) and each release's notes, in plain English for readers whose first language is not English. **Decided:** it is static files built from Markdown in the repository by a script of ours, checked in CI, with pictures taken from the apps themselves; it is read by day or by night, as the reader's system is or as they choose; its home page says apart, as still to come, the assistant (8.9), the SDK for a team's own apps (7) and the Windows and Android apps (Aaron, 2026-12-27); the product's name is written in one file; it is served from the folder the releases feed is in, apart from any instance ([0193](decisions/0193-the-website.md)).

**Help** is a page of the site with a form: a name, an email address, what the question is about, the question, and perhaps the server's version and a file. **Decided:** a small service of its own takes the form's post, keeps nothing, and sends the question as mail to our support address, from the form's own address, signed, with the asker's address as its `Reply-To`; our instance takes it at its gateway as it takes all mail from outside, and the support mailbox makes it a ticket (8.3). A token given when the page opens, a field that no person sees, limits on each address and on everyone together, and the gateway's own checks turn away what a person did not write. The site is put beside the feed by a release's last job, once `website/site.json` says that it is published ([0194](decisions/0194-the-help-form.md)).

**Try** is a page of the site where someone starts a demo: a server of their own for 24 hours, holding a small made-up org of which they are the Owner. **Decided (2026-12-29, Aaron):** there are ten places on our machine, in an install of their own, two of them kept for Apple's reviewers. Each has its own database, files, keys and port, on a network with no way out: a demo sends no mail outside and no pushes. When it ends, everything in it is deleted and another org is built. The devices in it are told when it ends (5.11) ([0198](decisions/0198-demo-servers.md)).

**Support tooling:** a diagnostic bundle (versions, settings, health, job and indexer status, recent errors) that contains no content and no personal data. The admin generates it and decides whether to send it.

## 11. Roadmap and build order

Build from the core outward, in nine phases. Each ends at a gate: something that works end to end and has been tested by real use. We run Scribant ourselves on Docker from Phase 1, show it to colleagues with customer support working at the end of Phase 2, take it to iPhone and iPad in Phase 3, polish it and make it easy for any team to host themselves in Phase 4, let outside software teams use it from Phase 5, and take paying hosted teams from Phase 6 ([0091](decisions/0091-phase-2-documents-and-support.md), [0159](decisions/0159-polish-and-self-hosting-before-outside-teams.md)). There are no dates yet, because the team is two (Aaron and Claude) and the gates matter more than the calendar.

![Roadmap · the nine phases and their gates](images/roadmap.png)

| Phase | Delivers | Gate to move on |
| --- | --- | --- |
| 0. Foundations | `scribant-proto`, `-model`, `-authz`, `-store`, `-events`; server binary and setup CLI; client core; enrolment, authentication and sync of one built-in type. **Design sprint:** design principles, tokens, about 20 core components in Storybook, and high-fidelity mockups of five key screens on Mac and iPhone (9.2). A thin iOS shell to test Tauri on iOS | Two Macs enrol and sync an object with permissions enforced; the design language and mockups are approved |
| 1. Messaging | Chat (spaces, channels, direct conversations, threads) and internal mail; the file service for attachments; the macOS client, signed, notarized and updated automatically; search; notifications; Home; the Docker Compose self-hosting package (plan, [0025](decisions/0025-phase-1-scope.md)) | Aaron and Claude's own work runs on a self-hosted Scribant every day, with no data lost and a tested restore ([0025](decisions/0025-phase-1-scope.md), [0084](decisions/0084-phase-1-gate-without-four-weeks.md)). **Closed 2026-11-20:** Aaron's daily use on the fixture org met it, and the restore is tested by CI and on the instance ([0092](decisions/0092-phase-1-gate-closed.md)) |
| 2. Documents and support | Files and collaborative documents; the SMTP gateway, inbound and outbound (6.8); customer support in Mail: support addresses whose conversations are tickets, answered from Scribant (8.3); the Issues app, with tickets tied to issues (8.11) (plan, [0091](decisions/0091-phase-2-documents-and-support.md)) | Aaron can show his colleagues the whole system on our instance, with real customer email in and out, tied to issues ([0091](decisions/0091-phase-2-documents-and-support.md)). **Closed on 2026-11-24** ([0119](decisions/0119-phase-2-gate-closed.md)) |
| 3. Mobile | The iOS and iPadOS app, with everything Phases 1 and 2 built; the push relay and mobile push (5.10) (plan, [0091](decisions/0091-phase-2-documents-and-support.md)) | Aaron and his colleagues use Scribant on iPhone and iPad every day, with push. **Decided:** the iPhone leaves out Split, the files' column view and opening a file in its Mac app; the iPad has the Mac's layout under touch; sharing into Scribant from other apps comes after the gate ([0120](decisions/0120-phase-3-scope.md)). **Closed on 2026-12-04,** with the performance budgets' measuring carried into Phase 4 ([0160](decisions/0160-phase-3-gate-closed.md)) |
| 4. Polish and self-hosting | Polish from Aaron's and his colleagues' daily use on the Mac, iPhone and iPad; the performance budgets measured with fixture data large enough to exercise them (Phase 3's step 15, deferred); installing, upgrading, backing up and restoring a self-hosted Scribant made simple; the admin console (10.1): people, devices, spaces, the policies of what exists, mail domains, audit, emergency access and health, so that running an org needs no terminal (plugins come with Phase 5, billing with Phase 6); a public website with the documentation (installing and running Scribant, and using each app) and help for teams, whose questions arrive as tickets in our own Scribant's Mail (8.3) ([0159](decisions/0159-polish-and-self-hosting-before-outside-teams.md)) | Proposed: someone new to Scribant installs it on a fresh machine from the public documentation alone, upgrades it and restores a backup, and runs the org from the admin console with no terminal after setup; a question asked through the site reaches our support mailbox as a ticket and is answered; Aaron's polish list is done ([0159](decisions/0159-polish-and-self-hosting-before-outside-teams.md)). **Decided:** installing, upgrading, backups, releases, the console and the website wait until the Mac app meets Aaron's threshold for quality; stabilisation comes first ([0173](decisions/0173-stabilisation-and-a-lighter-process.md)) |
| 5. Outside teams | The SDK preview with its tooling and the WebAssembly runtime; the first-party git hosts plugin, a client of GitHub, GitLab, Gitea and Forgejo (8.7); incoming webhooks, slash commands and bots; the AI gateway and the workspace assistant (answer, summarise, draft, act) ([0091](decisions/0091-phase-2-documents-and-support.md), [0159](decisions/0159-polish-and-self-hosting-before-outside-teams.md)) | Three outside software teams use it for 30 days |
| 6. Hosted and app building | The hosted service with sign-up and billing, and the admin console's billing; the assistant builds and deploys apps (7.10); the first-party Projects app (8.10) | Ten teams on the hosted service for 30 days; at least half have built an app with the assistant |
| 7. Calls | Calls and meetings, starting with Spike 2's deferred full test on the real call screen ([0022](decisions/0022-calls-in-the-web-view.md)); recording; CallKit on the iPhone ([0159](decisions/0159-polish-and-self-hosting-before-outside-teams.md)) | Proposed: our own team holds its calls and meetings in Scribant for 30 days ([0159](decisions/0159-polish-and-self-hosting-before-outside-teams.md)) |
| 8. 1.0 | Retention, legal hold and export; polish against the performance budgets ([0159](decisions/0159-polish-and-self-hosting-before-outside-teams.md)) | External penetration test passed; 1.0 released |

**After 1.0:** Windows, Linux and Android clients; an incidents plugin (8.7); a calendar; SCIM provisioning and identity checks at enrolment (10.3); French; supported self-hosting as a paid offering, with response times (10.5); more hosted regions; a Helm chart.

**Between Phases 4 and 5:** public documents, then external users in Chat (2.4), once Phase 4's gate has passed.

## 12. Open questions and decision log

### Decisions

From 2026-11-19, decisions are listed only in their records, in [`docs/decisions/`](decisions/), numbered in order; each change that makes one still updates this spec's text in the same change. The table below is the log up to then, and is not added to ([0087](decisions/0087-no-decision-table-in-the-spec.md)).

| Date | Decision | Section |
| --- | --- | --- |
| 2026-11-14 | Fuzzing runs weekly on `main`, ten minutes a target, and by hand after `capnp` upgrades and before releases, instead of on every change; Aaron found per-change fuzzing too costly in development time ([0034](decisions/0034-fuzzing-weekly.md)) | 2.8, 10.5 |
| 2026-11-14 | Notifications for Phase 1 step 8: private annotations held by the person notified, so they sync only to them and only while they can view the object; decided by the store in the transaction of their cause, for new mentions, grants and apps' notifications; levels on containers (`mentions` by default, `nothing` never silencing shares), quiet hours in the user's time zone and muted devices as private annotations; alerts raised by the client once per delivery, never on a first sync; `notifications.fetch` for push; the SDK's `notify` scope; kept 30 days ([0033](decisions/0033-notifications.md)) | 4.4, 5.10, 6.3, 7.3, 8.1, 8.6 |
| 2026-11-14 | Search for Phase 1 step 9: one Tantivy index per org in `search_dir`, with its cursor committed with its documents, following the log and reading again the subtrees of access changes, and rebuilt from PostgreSQL when it cannot follow; queries narrowed by the user's live boundaries, owner and the root, then decided by the store and checked again as each object is now, so a stale index can miss but never misreport; filters, paging, snippets from current text; saved and recent searches as private annotations; a switcher that works offline ([0035](decisions/0035-search.md)) | 4.15, 6.1, 6.4, 8.1, 8.6 |
| 2026-11-14 | The master key file is locked with a passphrase for Phase 1 step 10: Argon2id and AES-256-GCM, with the cost and salt sealed in; the passphrase is read at start from a file such as a Docker secret, kept apart from the key and its backups; changing it keeps the key; files without one are no longer read ([0036](decisions/0036-master-key-passphrase.md)) | 6.5, 6.9 |
| 2026-11-14 | The server gets its own certificates by ACME (`tls.mode = "acme"`), so TLS still ends at it and sign-in keeps its exporter binding: TLS-ALPN-01 on its port 443, or HTTP-01 on `http_listen` for a machine whose port 80 another web server holds; certificates are kept in `state_dir` and renewed with a third of their life left ([0037](decisions/0037-acme-certificates.md)) | 6.9 |
| 2026-11-14 | File content can be kept in S3 (`files_s3`) instead of `files_dir`: the secret key from a file, plain HTTP only to a service on a private network, the bucket checked at start; the Compose package's optional S3 is SeaweedFS, since MinIO's community edition is no longer published ([0038](decisions/0038-s3-file-storage.md)) | 6.1, 6.9 |
| 2026-11-14 | Backups and upgrades for Phase 1 step 10: one snapshot for the dump and the blobs; the dump sealed under the master key, blobs copied sealed, a sealed manifest, so nothing reads without the passphrase; restores check everything first and go only into an empty install; migrations only expand, with contracting statements noted and checked by a test ([0039](decisions/0039-backups-and-upgrades.md)) | 6.9, 6.10, 6.11 |
| 2026-11-14 | The Compose package for Phase 1 step 10: one image of the server and CLI, run unprivileged; `scribant init` writes settings and secrets, each owned by its reader; the server's role made at start, never one that bypasses row-level security; images on private GHCR, signed with a cosign key outside the public log, with an SBOM; a CI test installs, upgrades, backs up and restores ([0040](decisions/0040-compose-package.md)) | 6.9 |
| 2026-11-14 | Our instance runs on the data-centre box at `our-instance.example:8443`, with HTTP-01 forwarded from the web server on port 80, replacing our CI Mac (0041) | 6.9 |
| 2026-11-16 | Aaron: the Linux CI jobs run in an arm64 Ubuntu VM on the self-hosted Mac, with two runners, instead of on GitHub-hosted runners (0051) | 10.5, 11 |
| 2026-11-16 | Claude (delegated): Chat's built-in types and kinds, inheritance capped at Commenter for announcement channels, replies needing `comment`, the Direct container, and Chat's types written only by the Chat app ([0052](decisions/0052-chat-types-and-access.md)) | 4.10, 4.14, 8.2, 8.8 |
| 2026-11-16 | Claude (delegated): the Chat app and its actions and rules; app actions over RPC, run once for each id the client chose; the SDK's `messaging` with notification reasons, `verbs` and the Direct container; membership shared and starring private; creators manage private and announcement channels ([0053](decisions/0053-chat-app-and-messaging.md)) | 5.7, 7.3, 8.1, 8.2, 8.6 |
| 2026-11-16 | Claude (delegated): windows declared by container types and applied to snapshots and gains only; reading back with `objects.list`; notified messages kept; messages out of the navigation tree; Chat's conversation and thread live queries; app actions in the outbox ([0054](decisions/0054-message-windows-and-queued-actions.md)) | 5.6, 5.7, 9.2 |
| 2026-11-16 | Claude (delegated): internal link previews built on the reader's device; external pages fetched in-process by the server, public addresses only, checked in the resolver, within size and time limits; previews kept for the org and on the device; images re-encoded and served through `scribant-blob://` ([0055](decisions/0055-link-previews.md)) | 8.1, 10.2 |
| 2026-11-16 | Claude (delegated): annotation kinds that fall due, with an `on-due` export run by the job queue for the holder; Chat's drafts, scheduled messages and reminders; `reminder` and `not_sent` notifications; draft saves replacing unsent ones in the outbox ([0056](decisions/0056-drafts-scheduling-and-reminders.md)) | 4.4, 7.3, 8.2, 8.6 |
| 2026-11-16 | Claude (delegated): Chat actions to star a conversation, mark it read through a message and save a message; the client's list of conversations, with unread messages and mentions counted locally ([0057](decisions/0057-chats-list-and-read-marks.md)) | 8.2, 9.2 |
| 2026-11-16 | Aaron (message actions, times) and Claude (delegated): Chat's UI components; a hover toolbar and menu for a message's actions, presets and a chosen time for sending later and reminders ([0058](decisions/0058-chat-ui.md)) | 8.2, 9.2 |
| 2026-11-16 | Claude (delegated): the user's verbs on an object, asked of the server and kept on the device, so that screens offer only what they may do; `channel.add` and `channel.remove` name posters in announcement channels ([0059](decisions/0059-verbs-and-posters.md)) | 8.2, 9.2 |
| 2026-11-16 | Claude (delegated): Chat in the shell: read marks as the person looks, links opened in the app or outside it, notifications opening what they are about ([0060](decisions/0060-chat-in-the-shell.md)) | 8.1, 8.2, 9.4 |
| 2026-11-16 | Aaron: every org starts with an open space named for the org holding #home, which everyone is in and nobody leaves; All Members holds Contributor on open spaces, not Viewer. Claude (delegated): the All Members group kept by the store, the home made by the server at start through Chat, space creation in Chat, and new ids from the core ([0061](decisions/0061-all-members-and-home.md)) | 4.8, 8.2 |
| 2026-11-16 | Aaron: in a private channel, being added is being in it, and leaving gives up the place until added back. Claude (delegated): anyone may give up their own grant; the client forgets exactly the objects the server says were lost; the two-client end-to-end test ([0062](decisions/0062-private-channel-membership.md)) | 4.9, 5.6, 8.2 |
| 2026-11-17 | Claude (delegated): when a held object's shape changes, the client store forgets what is held and the device takes it again; the outbox stays ([0064](decisions/0064-held-objects-change-shape.md)) | 5.6, 5.11 |
| 2026-11-17 | Aaron: a delegate reads the whole mailbox while a delegate. Claude (delegated): each mailbox has an audience group, which mail is addressed to; the Mail container; role mailbox addresses; no user handles ([0065](decisions/0065-mail-types-and-access.md)) | 4.8, 4.12, 8.3, 8.8 |
| 2026-11-17 | Claude (delegated): the Mail app and its actions; `messaging` for mail; mailboxes changed only through Mail; read receipts held by the sender; audited annotation kinds for approvals; claims, delegates and `scribant admin` role mailboxes ([0066](decisions/0066-mail-app-and-messaging.md)) | 7.3, 8.1, 8.3, 8.6, 10.1 |
| 2026-11-17 | Claude (delegated): Mail's drafts, scheduled sending, signatures, templates, filing rules, out-of-office and forwarding as the person's annotations; delivery marks that call Mail for the recipient; `auto` and `forwarded` on mail items ([0067](decisions/0067-mail-drafts-rules-and-away.md)) | 7.3, 8.1, 8.3 |
| 2026-11-17 | Claude (delegated): windows count what the subscriber can view, and Mail's is 1,000 whole items; Mail's live queries and actions in the client ([0068](decisions/0068-mail-in-the-client.md)) | 5.6, 9.2 |
| 2026-11-17 | Aaron: Snooze left for later, and Discuss in Chat as a direct conversation starting with a link to the item. Claude (delegated): the Mail screen and its settings; when a conversation waits on whom; a user's own delegates in the directory ([0069](decisions/0069-the-mail-ui.md)) | 8.3 |
| 2026-11-17 | Claude (delegated): Mail's tools in `scribant mcp`, and what they leave to the app ([0070](decisions/0070-mail-in-coldline-mcp.md)) | 8.7 |
| 2026-11-17 | Aaron: a fixture org with months of history, replacing our instance's org. Claude (delegated): one clock for the server, `context.now` in the SDK, and `scribant fixtures` ([0071](decisions/0071-fixture-org.md)) | 7.3 |
| 2026-11-17 | Claude (delegated): readers join and leave announcement channels without a notice ([0072](decisions/0072-quiet-joins-in-announcement-channels.md)) | 8.2 |
| 2026-11-18 | Aaron: the Mac app is a window, not a page. Nothing scrolls the window as a whole; a right-click shows a native edit menu or none; interface text is not selectable ([0073](decisions/0073-a-window-not-a-page.md)) | 9.2 |
| 2026-11-18 | Aaron: the focused app's commands in the menu bar, with Apple Mail's shortcuts for Mail; ⌘Return sends from anywhere in the compose sheet; "New" for new mail ([0074](decisions/0074-app-commands-in-the-menu-bar.md)) | 9.2, 8.2, 8.3 |
| 2026-11-18 | Aaron: Mail's composer in a window of its own, looking like a Mac mail window, asking Save Draft, Delete or Cancel on closing changed mail. Claude (delegated): the draft carries the mail to the window; a native alert asks; a window made for new mail drops its draft if closed unchanged ([0075](decisions/0075-mail-compose-windows.md)) | 8.3, 9.2 |
| 2026-11-18 | Aaron: attachments in Chat and Mail, by an Attach button, paste and dropping files from Finder. Claude (delegated): an Attachments fixed container; client-chosen file ids; the store attaches every file a body names, in the write's transaction; automatic forwarding leaves files out; posts wait in the outbox for their uploads; built as three PRs ([0076](decisions/0076-attachments.md)) | 4.5, 5.9, 8.1, 8.2, 8.3 |
| 2026-11-18 | Aaron: forwarding mail carries its attachments, as mail does today. Claude (delegated): a `ref` field may declare `passes_attachments`, set on a mail item's `forwarded`; the writer may attach what the original attaches while they can view it, decided by `scribant-authz`'s `check_attach`; passing on, not copying, so the file stays its owner's ([0077](decisions/0077-a-forward-carries-its-attachments.md)) | 4.4, 4.5, 8.1, 8.3 |
| 2026-11-19 | Aaron: a double-click opens mail in a window of its own. Claude (delegated): one window per conversation, with the reading pane's reader; the menu bar's Mail commands go to the window in front; Discuss in Chat and links go to the main window ([0086](decisions/0086-mail-message-windows.md)) | 8.3, 9.2 |
| 2026-11-19 | Aaron: a draft chosen in Drafts shows in the reading pane; Edit, a double-click or Return opens it to write ([0075](decisions/0075-mail-compose-windows.md)) | 8.3 |
| 2026-11-19 | Aaron: Mail's list fixes. Claude (delegated): rows drag by pointer, since the window's file drops take HTML drags, and the list under them is marked; ⇧-click keeps where a run starts; Mark as Unread marks the newest item someone else wrote; opening marks unread items read at once ([0080](decisions/0080-mail-trash-and-acting-on-the-list.md)) | 8.3 |
| 2026-11-19 | `init --tls own` and the server check the team's certificate and key, refusing a curve spelled out in full with how to make a key that works ([0037](decisions/0037-acme-certificates.md)) | 6.9 |
| 2026-11-19 | ACME's back-off after failed orders is kept across restarts, so upgrading a misconfigured install does not use up the authority's limit on failed validations ([0037](decisions/0037-acme-certificates.md)) | 6.9 |
| 2026-11-19 | Aaron: the short TypeScript and licence CI jobs run on the Mac runner, so they do not queue behind the long Linux jobs (0085) | 10.5 |
| 2026-11-19 | Aaron: Phase 1's gate drops the four weeks in a row of daily use; fixes and updates follow from use ([0084](decisions/0084-phase-1-gate-without-four-weeks.md)) | 11 |
| 2026-11-19 | Aaron: a column's header is one slim line, about 36 pt, in every mode, with less room above the columns ([0083](decisions/0083-a-slim-column-header.md)) | 9.6 |
| 2026-11-19 | Aaron: the server must never again fill the disk with logs. Claude (delegated): idle and silent connections closed by a header timeout and TCP keepalive; a connection cap with back-pressure; failed accepts paused and logged once a minute; rotated container logs and a higher descriptor limit in Compose ([0081](decisions/0081-connection-limits-and-bounded-logs.md)) | 6.2, 6.9 |
| 2026-11-18 | Aaron: Mail's list gets a right-click menu, dragging to folders, Mac-style choosing of several rows and the Delete key; Delete moves mail to a Trash. Claude (delegated): Trash and deleting for good as filings, hidden from the person alone; the menu's items; what drops where ([0080](decisions/0080-mail-trash-and-acting-on-the-list.md)) | 8.3, 9.2 |
| 2026-11-18 | Aaron: a mail row's preview shows the newest message in its conversation. Claude (delegated): outside Sent, the row shows the conversation's newest item and count, while its marks stay the list's ([0079](decisions/0079-a-mail-row-shows-its-newest-message.md)) | 8.3 |
| 2026-11-18 | Aaron: step 17's search lives in a Search app column, opened from the ⌘K quick switcher; Home's "Needs you" follows clear rules until the assistant; Home shows the current org first, with a switch for all. Claude (delegated): pins are stars; notification settings in the Settings window and channel details; sections without an app left out; one `home` live query per account ([0078](decisions/0078-search-notifications-and-home.md)) | 8.6, 9.4, 9.6 |
| 2026-11-16 | Aaron: Claude's client delivers Chat's tools now, and Mail's when Mail is built. Claude (delegated): `scribant mcp` on stdio with `rmcp`, its tools, Markdown to and from rich text with `@Name` mentions, and a one-shot read of a live query ([0063](decisions/0063-claudes-client.md)) | 8.1, 8.7 |
| 2026-11-15 | Aaron: the Mac app is updated by Sparkle, not the Tauri updater, so the App Sandbox stays; `unsafe` allowed in its one module. Three channels now in one signed appcast on the updates host: Nightly from `main`, Beta and Stable from tags, chosen per device in Settings. The org's delay waits for org policies. Signed, notarized and published from the self-hosted Mac ([0050](decisions/0050-signing-and-updates.md)) | 9.5 |
| 2026-11-15 | Aaron: the composer for Phase 1 step 12. An "Aa" toggle shows the formatting bar, and a small bar appears on a selection; Enter sends in Chat and ⌘Enter in Mail. Tiptap's extensions are narrowed to Scribant Rich Text's attributes, and the editor's output is validated by the Rust test; links are checked by the validator's rule; "@" offers mentions as a combobox ([0049](decisions/0049-composer.md)) | 8.1, 9.2 |
| 2026-11-15 | Aaron: OS notifications for Phase 1 step 12 go through `UNUserNotificationCenter`, with `unsafe` allowed in that one module on decision 0005's terms. The UI words each alert; a click brings Scribant forward on its org and marks it read; the Dock badge counts unread notifications ([0048](decisions/0048-os-notifications.md)) | 8.6, 9.2 |
| 2026-11-15 | Aaron: the Mac menu bar for Phase 1 step 12. Settings… opens a Settings window with a sidebar of sections; the shortcuts are Safari's for tabs, with ⌥⌘1 and ⌥⌘2 for the layout and ⌃⌘ digits for orgs. The UI describes the bar and the Rust shell checks and builds it; closing the main window quits ([0047](decisions/0047-menu-bar-and-settings-window.md)) | 9.2, 9.6 |
| 2026-11-15 | Aaron: appearance for Phase 1 step 12. While following the system, the three theme cards are badged Light or Dark; the accents are the mockup's five, each tuned for every theme and checked by the build. The settings are kept by the client core for the device; compact density tightens the gap ([0046](decisions/0046-appearance-settings.md)) | 9.7 |
| 2026-11-15 | Strings for Phase 1 step 12: Fluent, with each package's `.ftl` beside its code, one provider and a `useStrings` hook, the person's region for dates and numbers, and a check on every change ([0045](decisions/0045-strings-in-fluent.md)) | 9.4 |
| 2026-11-15 | Aaron: the shell for Phase 1 step 12. An org's colour comes from its key's fingerprint; the org switcher is a menu under the avatar; refused changes show in a banner with a review sheet. The Ask box waits for the quick switcher in step 17 ([0044](decisions/0044-shell-and-org-switcher.md)) | 9.4, 9.6 |
| 2026-11-15 | Live queries for Phase 1 step 12: changes mark topics, queries on marked topics rerun once per 8 ms burst, only changed results are sent, at most 256 per account; grants and search are not live ([0043](decisions/0043-live-queries.md)) | 9.2 |
| 2026-11-15 | `scribant admin` for Phase 1 step 11: the CLI enrols as a device of its own, after a fingerprint check, with a software key in private files; admin tasks over RPC for people, codes, org roles, devices, groups, spaces and stopped jobs, decided by the server; the instance's jobs listed on the server's machine; role mailbox commands moved to Mail ([0042](decisions/0042-admin-cli.md)) | 5.3, 6.4, 10.1 |
| 2026-11-14 | Presence for Phase 1 step 7: per container, watched by clients with `view`; online while the app is connected, active or idle; typing needs `createChild`, one signal every 3 seconds, lapsing after 6; access worked out again through the store on every event that may change it and when grants lapse, holding back when the store cannot be read; rebuilt by reconnecting clients after a restart; in `scribant-events`; document cursors with the Docs app ([0032](decisions/0032-presence.md)) | 5.8, 6.1, 8.2, 8.6 |
| 2026-11-14 | Files for Phase 1 step 6: a data key per blob under a versioned org key sealed by the master key; parts sealed in 64 KiB segments under random names, the hash only in the database; duplicates found after the hash is checked; tickets stored as hashes, download tickets bound to their session; system fields only the platform writes; attachment grants that follow their source's access; an encrypted client cache and upload queue; `scribant-blob://` URLs; S3 with step 10, key rotation and size limits with step 11 ([0031](decisions/0031-files.md)) | 4.4, 4.5, 5.2, 5.9, 5.11, 6.1, 6.3, 6.5, 8.4, 8.8, 9.1 |
| 2026-11-13 | The shell in code: state as data with a tested reducer; dragging a tab moves an open app's column to match; the column rule and the narrow-column navigator; eight shared glyph colours for apps and avatars; each tab's state in its name ([0020](decisions/0020-the-shell-in-code.md)) | 9.6, 9.7 |
| 2026-11-13 | Fuzzing in CI runs when a change touches the Rust its targets are built from (crates, workspace manifests and lock file, patched crates, toolchain, the fuzz script, the workflow), not for UI or docs changes ([0023](decisions/0023-fuzzing-when-rust-changes.md)) | 2.8, 10.5 |
| 2026-11-14 | Implicit grants for Phase 1 step 5: a type's principal fields declare the role they grant, never Owner; their grants are stored beside explicit ones and rewritten with the body, so boundaries and sync treat them as grants; changing such a field is sharing; hidden fields (Bcc) live only in their grant rows, seen whole by the creator and owner and otherwise only as oneself, and never on a container; group admin commands come with step 11 ([0030](decisions/0030-implicit-grants.md)) | 4.4, 4.12, 4.14, 6.3 |
| 2026-11-14 | The native SDK for Phase 1 step 4: `scribant-sdk` for apps, `scribant-plugin-host` over the store, and a test app on the SDK alone; each call needs both the user's permissions and the app's scopes, read as the user first; scopes as type patterns with read and write, and the directory; links, queries over indexed fields, sealed plugin settings and group membership in the store; a CI rule on the resolved dependency graph keeps apps to the SDK; `notify` and `messaging` move to steps 8, 13 and 16 ([0029](decisions/0029-native-sdk.md)) | 4.5, 4.8, 6.1, 6.3, 7.2, 7.3, 7.8 |
| 2026-11-14 | Annotations for Phase 1 step 3: kinds declared in manifests and registered once; rows beside objects, one per (object, kind, holder, key), deleted with their object; rights follow the object, with the kind's verb for shared kinds and `manage` to clear someone else's; each change an event on the object, delivered only to the holder when private; snapshots and gained objects bring their annotations; last write wins, and annotation changes never rebase the object ([0028](decisions/0028-annotations.md)) | 4.4, 5.6, 5.7, 6.3, 8.1 |
| 2026-11-14 | Scribant Rich Text for Phase 1 step 2: Tiptap's JSON, validated node by node in Rust, with a fixed set of nodes, marks and attributes, links only to web, mail and Scribant addresses, images only from file objects, and mentions as principal references; the editor is tested against the validator. References in bodies now need `view`, and a hidden object is refused as if missing ([0027](decisions/0027-coldline-rich-text.md)) | 4.4, 4.5, 8.1 |
| 2026-11-14 | The job queue for Phase 1 step 1: jobs per org or for the instance, seen across orgs only by the store's worker transactions; 5-minute leases, claims counted as attempts, backoff from 10 seconds to an hour, parked after 10; recurring jobs queued again on finishing; lapses queued with their grants; event partitions, mutation results and lapsed grants now cleaned up; parked jobs seen and retried by Owners and Admins ([0026](decisions/0026-job-queue.md)) | 4.10, 6.3, 6.4 |
| 2026-11-14 | Aaron: Phase 1's plan approved. Claude is a user through the CLI and an MCP server; the instance runs on our CI Mac; the file service comes in Phase 1 for attachments; read receipts on by default; the Mac app signed with Aaron's Developer ID, notarized and auto-updated from Phase 1; the gate is four weeks of daily use with two upgrades and a tested restore ([0025](decisions/0025-phase-1-scope.md)) | 5.9, 8.3, 8.7, 9.5, 10.2, 11 |
| 2026-11-14 | Phase 0's gate passed: two Macs enrol and sync with permissions enforced (in CI on every merge), every spike has a written result (Spike 2's full test deferred to Phase 4), and Aaron approved the design system; Phase 1 begins (plan) | 11 |
| 2026-11-14 | Contribution terms: no outside contributions for now; code is public to read and fork, outside pull requests are not merged, and no outside code is copied in; a DCO with an App Store permission in the licence is the planned next step ([0024](decisions/0024-contribution-terms.md)) | 1.3, 10.5 |
| 2026-11-14 | Spike 2's full test (30 minutes, background audio, CallKit's UI, prompts from a fresh install) deferred by Aaron to Phase 4, run on the real call screen; the web SDK in the web view stands until then ([0022](decisions/0022-calls-in-the-web-view.md)) | 6.7, 11 |
| 2026-11-13 | Spike 2, first results (open): LiveKit's web SDK calls work in WKWebView on the Mac, iPhone and iPad, with Mac screen sharing; on iOS the app resumes WebKit's capture after CallKit takes the audio session. The 30-minute run and background audio are still to test ([0022](decisions/0022-calls-in-the-web-view.md)) | 6.7, 9.2, 9.3 |
| 2026-11-13 | The core components: 22 in three batches; a control-border token at 3:1; 44 px controls on touch; an option's or row's visible text in its name; virtualized lists and tables; menu shortcuts in Apple's symbols; dialogs and sheets apart, scrim and info tokens, a progress pair ([0021](decisions/0021-core-components.md)) | 7.5, 9.2, 9.7 |
| 2026-11-13 | The component library's foundation: bundled font subsets; shared tokens for body sizes and strong weight; a CI check that UI values are tokens; story tests with axe in every theme and size class, run in the pinned container by `pnpm test:visual` and CI; npm licences checked against `deny.toml`, with 0BSD and BlueOak-1.0.0 allowed and `caniuse-lite` excepted (Aaron) ([0019](decisions/0019-component-library-foundation.md)) | 9.2, 9.7 |
| 2026-11-13 | Aaron: the gate scenario runs in CI as two client instances on one machine, against a real server, with the two-Mac check done by hand before a release; `objects.grants` added so a client can remove a grant it did not make ([0018](decisions/0018-gate-scenario.md)) | 4.10, 5.5, 5.6 |
| 2026-11-13 | The client core and Mac app for step 7: SQLCipher 4.20 per account, keys in the data protection keychain; outbox changes chained per object and rebased on commit, refused ones held for the user; one engine thread per account; the bridge generated from the Rust commands with `ts-rs`; a sandboxed, signed app; traces leave the device only when a collector is configured ([0017](decisions/0017-client-core-and-mac-app.md)) | 5.7, 5.11, 6.12, 9.1 |
| 2026-11-13 | Spike 3 passed on two Macs. The core owns documents in `yrs` with UTF-16 offsets; Tiptap 3 edits a Yjs mirror over the Tauri bridge; comments are anchored by a mark, since relative positions are lost when paragraphs split ([0013](decisions/0013-collaborative-editing.md)) | 5.8, 9.2 |
| 2026-11-13 | Aaron: the four theme fonts ship in the app under the SIL Open Font License 1.1; a high-contrast theme is deferred to later theme work ([0014](decisions/0014-fonts-and-high-contrast.md)) | 9.2 |
| 2026-11-13 | Aaron: the icon set is Lucide (ISC) ([0015](decisions/0015-icon-set.md)) | 9.2 |
| 2026-11-13 | Visual regression: Storybook's Vitest addon runs each story in Playwright's WebKit, with axe and a screenshot compared with a baseline in the repository; pinned container, no hosted service ([0016](decisions/0016-visual-regression.md)) | 9.2 |
| 2026-11-13 | the theme contrast check. Every text token on every surface at 4.5:1, accent and selection controls at 3:1, dividing lines not checked; Fjord faint and accent and Night shift faint darkened or lightened to pass; amber and Inter checked too; tokens built to `--cl-*` CSS custom properties ([0012](decisions/0012-theme-contrast-check.md)) | 9.7 |
| 2026-11-13 | enrolment for step 6. The server signs every challenge with the org key; a master key file seals org keys; codes are 100-bit Crockford base 32, stored hashed; attestation waits for its policy; `scribant setup` and `owner-code`, with `scribant admin` later; revocation and disabling end live sessions on every node through the event hub; a Secure Enclave key module, tested on the Mac runner ([0011](decisions/0011-enrolment-and-revocation.md)) | 5.2, 5.3, 5.5, 6.3, 6.5, 6.9, 10.1 |
| 2026-11-13 | Protocol and sign-in for step 5: devices added directly until enrolment; all of 5.7 for existing operations, with per-property conflicts, `notFound` and `notApplied`; both TLS modes, with the signature bound to the server's own TLS exporter; a simple directory; generated code checked in; TOML configuration with `SCRIBANT_*` overrides; client-chosen object ids unique per org ([0010](decisions/0010-protocol-and-sign-in.md)) | 4.2, 5.2, 5.3, 5.5, 5.6, 5.7, 6.3 |
| 2026-11-12 | Access rules for step 3: moves need `delete` and `create_child`; creators own what they make; the org root is view-only and takes no grants; lifecycle moves need `edit`; expiry is checked at use; namespaced role names; Manager and Owner hold a type's own verbs; plugin scopes, emergency access, admin metadata and app-specific implicit grants come with their features ([0008](decisions/0008-access-rules.md)) | 4.2, 4.3, 4.4, 4.9 to 4.14 |
| 2026-11-12 | Events and audit for step 4: a separate owner role for the audit schema; minimal event rows; every write audited now, sensitive reads with the plugin SDK; daily event partitions created on demand; one event and audit row per changed object; access rechecked on access-changing events and lapsed grants; resync after any access change while offline ([0009](decisions/0009-events-and-audit.md)) | 4.16, 5.6, 6.2, 6.3, 6.4, 6.12 |
| 2026-11-12 | Walking skeleton sequencing: store takes a permission context from step 2 and checks it from step 3; step 2 registers `coldline.org` and `coldline.space`; rich text waits for Spike 3; the audit log arrives with events at step 4; types can declare their parents ([0007](decisions/0007-skeleton-sequencing.md)) | 4.3, 4.4, 4.14, 6.2, 6.12 |
| 2026-11-12 | Spike 1 passed: iOS and iPadOS use Tauri 2, with native push registration, the push extension and lifecycle observers inside the app ([0006](decisions/0006-ios-app-shell.md)) | 9.2, 5.10 |
| 2026-11-12 | `unsafe` allowed in `scribant-client-core`'s platform key module only, each block justified and tested ([0005](decisions/0005-unsafe-for-platform-keys.md)) | 5.3, 6.1 |
| 2026-11-12 | Device keys need no biometric or PIN check; no app lock; Scribant relies on the device's lock screen ([0004](decisions/0004-device-key-unlock.md)) | 2.3, 2.8, 5.3, 5.11, 10.2 |
| 2026-11-12 | Spike 4 passed: `capnp-rpc` is the protocol, over our own frame-based WebSocket transport; fuzzed continuously ([0003](decisions/0003-rpc-layer.md)) | 5.5, 6.2 |
| 2026-11-12 | Code on GitHub, private until contribution terms are decided; CI on GitHub Actions with Linux runners and a self-hosted Mac for macOS jobs (0002) | 10.5, 11 |
| 2026-11-12 | No guest or client accounts; only org members sign in, and outsiders reach the team by email | 2.4 |
| 2026-11-12 | Minimum OS: iOS 26, iPadOS 26 and macOS 26 | 9.3 |
| 2026-11-12 | Scribant is the product name | 1 |
| 2026-11-12 | Build phase by phase with no shortcuts; every app is carried to feature-complete | 11 |
| 2026-11-12 | No app-wide sidebar: apps as tabs in one app bar; Focus or Split with full-height columns of at least 440 px; no saved layouts | 9.6 |
| 2026-11-12 | Themes as design tokens; Fjord, Paper and Night shift ship with 1.0 | 9.7 |
| 2026-11-12 | First-party Projects app: to-dos, boards, schedule, check-ins and posts | 8.10 |
| 2026-11-12 | Building the team's own applications with the SDK is a core part of the product | 1.1 |
| 2026-11-12 | An integrated assistant for the workspace and for building and deploying apps | 7.10, 8.9 |
| 2026-11-12 | Pluggable model providers; a frontier model by default on hosted | 6.13 |
| 2026-11-12 | Apple platforms first (macOS, iOS, iPadOS); Windows, Linux and Android later | 9.3 |
| 2026-11-12 | Tauri with React confirmed (no longer provisional), with our own component library on React Aria | 9.2 |
| 2026-11-12 | Design language and component library settled in Phase 0, before feature UI work | 9.2, 11 |
| 2026-11-11 | Focus on small software teams from 2 people; government is not a target for now | 1.2 |
| 2026-11-11 | Native apps only; no web client | 9.1 |
| 2026-11-11 | Hosted service, plus self-hosting with Docker | 6.9 |
| 2026-11-11 | Org roles simplified to Owner, Admin, Auditor (optional) and Member | 4.11 |
| 2026-11-11 | Government-only features removed (FOI cases, redaction, records declaration); simple retention, legal hold and export kept | 10.4 |
| 2026-11-11 | Git hosting, webhooks, slash commands and bots as first-party plugins in Phase 2 | 8.7 |
| 2026-11-11 | SDK major versions run side by side for at least 24 months | 7.7 |
| 2026-11-11 | Rust first, then TypeScript; packages signed by publishers, trusted per org | 7.7 |
| 2026-11-11 | Uninstalling a plugin keeps its data read-only by default | 7.6 |
| 2026-11-11 | Built-in apps compiled natively on the SDK, with hand-built client UI | 7.8 |
| 2026-11-11 | Plugin queries filter indexed fields only; no joins | 7.3 |
| 2026-11-11 | Plugins without code (types, roles and views only) are valid | 7.1 |
| 2026-11-11 | Monthly server releases, each with 12 months of security fixes | 6.10 |
| 2026-11-11 | Full org export in a documented format | 6.11 |
| 2026-11-11 | Built-in SMTP gateway; optional rspamd for large installs | 6.8 |
| 2026-11-11 | Plugin validators run inside the write transaction (200 ms limit); everything else after commit | 6.6 |
| 2026-11-11 | Minimal stack: one binary, PostgreSQL, disk or S3; no Redis or message queue required | 6 |
| 2026-11-11 | One event sequence per org, ordering all of that org's writes | 6.3 |
| 2026-11-11 | Per-org keys encrypt blobs; database rows rely on storage encryption | 6.5 |
| 2026-11-11 | Event log keeps 30 days; older cursors get a snapshot | 5.6 |
| 2026-11-11 | Content-free mobile push through a relay we operate; orgs can turn it off | 5.10 |
| 2026-11-11 | Field-level conflict detection for record updates | 5.7 |
| 2026-11-11 | Cap'n Proto RPC with capabilities gating each interface | 5.5 |
| 2026-11-11 | Sessions last for one connection; every reconnect signs a fresh challenge; no refresh tokens | 5.3 |
| 2026-11-11 | ECDSA P-256 device keys in secure hardware; software keys allowed only by policy | 5.3 |
| 2026-11-11 | Org admins cannot read content by default; emergency access is time-limited and audited, with a second approver optional | 4.11 |
| 2026-11-11 | No deny rules; access is restricted by stopping inheritance at a container | 4.10 |
| 2026-11-11 | One parent per object (containment tree); other relationships are links that never grant access | 4.3 |
| 2026-11-11 | Open source server and clients under the AGPL; commercial hosting and support (Red Hat model) | 1.4 |
| 2026-11-11 | Call recording and transcripts, stored as objects | 8.5 |
| 2026-11-11 | React with TypeScript for the client UI | 9.2 |
| 2026-11-11 | Clients support servers up to 12 months older | 5.12 |
| 2026-11-11 | Objects can be made public (readable or writable) through a permission grant (deferred) | 2.4 |
| 2026-11-11 | Account recovery by admin, who enrols a new device key | 2.3 |
| 2026-11-11 | Cap'n Proto over WebSocket, with HTTP for files | 5.1 |
| 2026-11-11 | Role-based access control | 4.9 |
| 2026-11-11 | Server written in Rust | 6.1 |
| 2026-11-11 | Linux video deferred: try WebKitGTK first, with CEF for Linux only as the fallback | 9.3 |
| 2026-11-11 | Tauri for all clients, with a shared Rust core (confirmed 2026-11-12) | 9.1 |
| 2026-11-11 | Plugins are server-hosted, written for one org, and use the SDK for the model and permissions | 7.1 |
| 2026-11-11 | Separate account per org; no federation between instances | 2.2 |
| 2026-11-11 | SMTP gateway for external mail, with external senders visibly marked | 6.8 |
| 2026-11-11 | Mail means formal, asynchronous, addressed messages; chat means conversational | 8.3 |
| 2026-11-11 | The server is trusted (no end-to-end encryption) | 2.1 |
| 2026-11-11 | Self-hosted or hosted by us | 1.4 |

### Open questions

- [ ] Pricing for the hosted service, including how assistant usage is counted, and whether to offer a free tier for very small teams (10.5).
- [ ] Which frontier model and provider to use by default on the hosted service (6.13).
- [ ] Who are the three outside software teams for Phase 5 (11)?
- [x] Read receipts on internal mail: on or off by default (8.3, 10.2)? **Decided:** on ([0025](decisions/0025-phase-1-scope.md)).
- [ ] Where call transcription runs: on the server or through a service (8.5).
- [ ] Trademark policy for the Scribant name.
- [ ] Plugin UI escape hatch (a sandboxed web view). Later (7.5).
