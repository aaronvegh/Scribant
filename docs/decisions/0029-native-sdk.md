# 0029: The native SDK: one Rust surface, checked against the user and the app's scopes

- **Date:** 2026-11-14
- **Status:** Decided. Aaron left the technical choices to Claude.
- **Spec sections:** 4.5, 4.8, 6.1, 6.3, 7.2, 7.3, 7.8, 7.9

## Question

Phase 1 step 4 builds `coldline-sdk`: the interface the built-in apps compile against, which the WebAssembly host exposes through WIT in Phase 2. Before this step, the store had no links, no queries over indexed fields and no plugin settings, so the step must also decide:

- which crates hold what, and how an app is kept from reaching around the SDK;
- what a manifest's scopes look like, and how they combine with the user's permissions;
- how links, queries, settings and group lookups behave;
- what an app's failures look like to the server;
- which of the spec's interfaces belong to this step, and which wait for the features they serve.

## Decision

**Three crates.**

| Crate | What it holds | Depends on |
| --- | --- | --- |
| `coldline-sdk` | The app's side: `Sdk` and its interfaces, the `App` trait, the `Host` trait, errors | `coldline-model` and small libraries only |
| `coldline-plugin-host` | The host's side: `PluginHost`, which registers and installs apps, makes an `Sdk` for each call bound to one user, and runs actions; a `Session` that implements `Host` over `coldline-store`; the `Sealer` trait for secret settings | The SDK and the store |
| `coldline-test-app` | A task-board app that does its work through the SDK alone, to prove it | `coldline-sdk` alone |

`Host` is object-safe, with each method returning a boxed future, so the same app code runs against the native host now and the WebAssembly bindings in Phase 2. The built-in apps (`coldline-chat`, `coldline-mail`) arrive with steps 13 and 16. Their types live in `coldline_model::builtin` with the platform's, so their manifests declare only identity and scopes.

**The CI rule.** An app crate marks itself in its `Cargo.toml` with `[package.metadata.coldline] app = true`. `scripts/app-deps.mjs` reads `cargo metadata` and refuses:

- any direct dependency, of any kind, on a workspace crate other than `coldline-sdk`;
- any workspace crate reached indirectly that the SDK itself does not need;
- any database driver (`sqlx`, `postgres`, `rusqlite` and the like), however it is reached.

Its `--self-test` runs it over a small fixture workspace (`scripts/fixtures/app-deps`) with one good app and apps that break each rule, and fails unless exactly those are caught. CI runs both. It also fails if there are no app crates, so it can never pass by checking nothing.

**Scopes.** A manifest's `[plugin]` table gives `id`, `name`, `version`, `sdk` and optionally `publisher`. Every type, role and kind it declares is in the id's namespace. Its `[scopes]` are:

```toml
[scopes]
types     = { "acme.helpdesk.*" = ["read", "write"], "coldline.space" = ["read"] }
directory = "read"
```

A pattern names one type or kind exactly, or every one in a namespace with `.*`. The same patterns cover types and kinds of annotation. `write` needs `read`. The scopes for `verbs`, `http`, `notify` and `hooks` are refused until the features they govern exist, so that no manifest claims a scope nothing checks.

**Each call is allowed only if both the user and the app may.** The host first reads the object as the user. One the user cannot view is `NotFound`, before any scope is looked at, so scopes never reveal what the user could not see. Then:

| Call | Scope needed |
| --- | --- |
| Get, list children, query | `read` on the type; children of types out of scope are left out |
| Create | `write` on the new type, `read` on the parent's |
| Update, move, trash, restore, transition | `write` on the type; a move also needs `read` on the new parent's |
| Link, unlink | `write` on the source's type, `read` on the target's |
| Outgoing links, backlinks | `read` on the object's type; far ends out of scope are treated as ones the user cannot view |
| List grants | `read` on the type |
| Grant, revoke | `write` on the type; the user's own rules on sharing hold as everywhere (4.9, 4.10) |
| Annotations | `read` on the object's type; `read` on the kind to see one, `write` to set or clear it |
| Directory | `directory = "read"` |
| Settings | None: each app has its own |

A scope the call lacks is `Error::OutOfScope`. Spec 7.3 said grants were "limited to roles the plugin itself holds". An app acting for a user holds no roles of its own, so the limit is the user's: they may give only roles whose verbs they hold there, and only an Owner gives Owner. A revoke names its object, and the grant must be one made on that object, so the scope check on the object is the one that counts.

**Links** (spec 4.5) are rows in `links`, keyed by (org, source, target, type), with both ends deleted in cascade with their objects and no link from an object to itself. Making or removing one needs `edit` on the source and `view` on the target; linking again changes nothing. Each change is an event on the source, `link_created` or `link_removed`, naming the target and the link type. Clients that can view the source receive it like any event on the object; they keep links of their own when the apps that show them arrive. Reading follows the spec: a link to something the reader cannot view keeps its place with no target for attachments and replies ("restricted item"), and is left out for the other types. Backlinks come only from sources the reader can view. The five link types of 4.5 are the only ones for now; types a plugin defines come with plugin installs in Phase 2.

**Queries** (spec 7.3) name one type and filter only on indexed fields: equals, in a set (at most 100 values), a range, a prefix, inside a container, lifecycle state, owner, and links to an object (which needs `view` on it). At most 16 filters. They sort by creation, modification or an indexed field, and page with an opaque cursor, at most 500 a page. Every value is a bound parameter, the field names too. The candidates are narrowed in SQL to objects the user owns or whose access boundary names one of their principals, and each is then decided by `coldline-authz`, as children are listed. Full-text filters come with search in step 9.

**Settings** are rows in `plugin_settings`, keyed by (org, plugin, key), holding either a JSON value or a sealed secret, never both. Keys are 1 to 128 characters. An app's settings hold at most 1 MiB (7.9). Every change is audited with the plugin, the key and whether it is secret, never the value. Secrets are text, sealed by the server's master key with AES-256-GCM, bound to the org, the app and the key, so a sealed value moved to another row does not open. The host sees only the `Sealer` trait; the server implements it for its `MasterKey`, under its own context, apart from org signing keys.

**The directory.** Any active member may see a group's direct members and ask whether someone belongs to a group, directly or through nested groups, as they see the groups themselves.

**Errors.** The SDK's errors say no more than the user may know: `NotFound` (does not exist, or cannot be viewed), `Denied` (the verb or org action lacking, including sharing beyond what one holds), `OutOfScope`, `Invalid` (field errors), `Conflict` (with the object now, if visible), `Refused` (in words) and `Failed`. Failures of the server itself are logged and reported as `Failed` without detail. A panic in an app's handler is caught, logged and reported as `Failed`; the host carries on.

**Registering and installing.** The server registers each app it runs. Only built-in apps use the `coldline` namespace, and they declare no types in their manifests. Installing an app in an org registers its types, roles and kinds, which needs an Owner or Admin. Installing again with the same declarations changes nothing; with different ones it is refused, since upgrades come with plugin installs (7.6) in Phase 2, as do per-org install records.

## What waits, and for what

The plan named `messaging` and `notify` for this step. Each would have nothing real to call yet, and the rules forbid stubbing it, so each comes with the step that builds what it uses:

- `notify` with notifications, step 8;
- `messaging` with Chat and Mail, steps 13 and 16, whose apps implement it;
- full-text query with search, step 9.

`invoke`, `files`, `http` and `log`, and the plugin exports other than actions (`validate`, `on-event`, `on-schedule`, `view-data`, `migrate`), come with the WebAssembly host in Phase 2, or earlier if a built-in app needs one, each with its host side.

## Why

- **One surface for native and WebAssembly apps.** An object-safe `Host` with boxed futures is what a WIT binding can implement, so nothing the built-in apps do now has to change when plugins arrive.
- **Both checks, in a fixed order.** Reading the object as the user before checking scopes keeps scopes from leaking existence, and the store's own checks stay the only authority on the user's access.
- **The CI rule reads the resolved graph.** A rule on `Cargo.toml` text would miss a helper crate that brings the store in; `cargo metadata` sees every path.
- **Secrets never leave the server's key.** Binding each sealed setting to its org, app and key stops a database writer from moving one secret to where another app can read it.

## Consequences

- `coldline-server` depends on `coldline-plugin-host` for the `Sealer`. It wires the host into its sessions with the first built-in app, Chat, in step 13.
- New tables: `links` and `plugin_settings`, both under row-level security.
- New store calls: `link`, `unlink`, `links_from`, `links_to`, `query`, `setting`, `set_setting`, `delete_setting`, `setting_keys`, `group_members` and `is_member`, each tested against a real PostgreSQL.
- The plugin host's tests run the test app as several users: the user's permissions and the app's scopes both hold, secrets are sealed at rest and absent from the audit log, panics are contained, and installing twice changes nothing.
