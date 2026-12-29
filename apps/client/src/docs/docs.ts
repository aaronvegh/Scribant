/**
 * Docs' data, from the bridge's views to what `@scribant/ui`'s components take (spec 8.4,
 * decision 0112). Pure, so it is tested without a window.
 */

import type {
  AccessView,
  DocsFolderNode,
  DocsItemView,
  DocsPlace,
  DocumentThread,
  DocumentVersion,
  FileVersionView,
  GroupView,
  UploadView,
} from "@scribant/bridge";
import type { AccessEntry, CommentThread, DocsFolder, DocsItem, DocsPlaceShown, DocVersion, FilePreviewContent, FileVersion, Role } from "@scribant/ui";

/** Docs' types (decision 0094). */
export const DOCUMENT = "coldline.docs.document";
export const FOLDER = "coldline.files.folder";
export const FILE = "coldline.files.file";
export const TEMPLATES = "coldline.docs.templates";

/** The roles the sharing sheet offers, by their names in the model. */
const ROLES: readonly Role[] = ["viewer", "commenter", "contributor", "editor", "manager", "owner"];

/** `coldline.editor` as the sheet names it, or null for a role it does not offer. */
export function roleOf(name: string): Role | null {
  const short = name.startsWith("coldline.") ? name.slice("coldline.".length) : name;
  return ROLES.find((r) => r === short) ?? null;
}

/** A role as the model names it. */
export function roleName(role: Role): string {
  return `coldline.${role}`;
}

/** The browser's place as the core names it; My files is the folder `mine`, once known. */
export function placeFor(shown: DocsPlaceShown, mine: string | null): DocsPlace | null {
  if (shown.kind === "folder") return { kind: "folder", id: shown.id };
  if (shown.kind === "mine") return mine === null ? null : { kind: "folder", id: mine };
  return { kind: shown.kind };
}

/** A tree's folders, with the items of `open`'s folder beside the open document. */
export function foldersOf(nodes: readonly DocsFolderNode[], items: { readonly folder: string; readonly items: readonly DocsItemView[] } | null): readonly DocsFolder[] {
  return nodes.map((node) => ({
    id: node.id,
    name: node.name,
    kind: node.kind,
    children: foldersOf(node.children, items),
    ...(items !== null && items.folder === node.id
      ? { items: items.items.flatMap((i) => (i.kind === "folder" ? [] : [{ id: i.id, name: i.name, kind: i.kind, mediaType: i.mediaType }])) }
      : {}),
  }));
}

/** The ids of the containers from the top of the tree down to `id`, to open them; empty if it is not there. */
export function pathTo(nodes: readonly DocsFolderNode[], id: string): readonly string[] {
  for (const node of nodes) {
    if (node.id === id) return [node.id];
    const below = pathTo(node.children, id);
    if (below.length > 0) return [node.id, ...below];
  }
  return [];
}

/**
 * An item as the browser shows it. `editing` is who else has a document open, from its
 * presence; `thumbnail` the address of a file's thumbnail.
 */
export function itemOf(view: DocsItemView, editing: string | null, thumbnail: (file: string) => string): DocsItem {
  return {
    id: view.id,
    name: view.name,
    kind: view.kind,
    mediaType: view.mediaType,
    size: view.size,
    items: view.items,
    owner: view.owner,
    created: view.created,
    modified: view.modified,
    access: view.access,
    editing,
    checkOut: view.checkOut,
    preview: view.kind === "file" && view.thumbnail ? thumbnail(view.id) : null,
    starred: view.starred,
    pending: view.pending,
  };
}

/**
 * New files this device is uploading into `folder`, as items to show in it at once, greyed with
 * their progress, until they arrive (decision 0115). New versions and attachments are left out:
 * their file is already shown.
 */
export function uploadingInto(uploads: readonly UploadView[], folder: string, me: string, now: string, retry: (upload: string) => () => void): readonly DocsItem[] {
  return uploads
    .filter((u) => u.parent === folder && u.file === null && u.attachment === null)
    .map((u) => ({
      id: `upload:${u.id}`,
      name: u.name,
      kind: "file" as const,
      mediaType: u.mediaType,
      size: u.size,
      items: null,
      owner: me,
      created: now,
      modified: now,
      access: { kind: "mine" as const },
      editing: null,
      checkOut: null,
      preview: null,
      pending: true,
      upload: {
        progress: u.size === 0 ? 0 : u.sent / u.size,
        failed: u.status === "failed",
        retry: retry(u.id),
      },
    }));
}

/** How a file is edited in Docs' editor, if it is (decision 0115): as the client core decides. */
export function textFormatOf(name: string, mediaType: string | null): "markdown" | "plain" | null {
  const type = (mediaType ?? "").split(";")[0]?.trim().toLowerCase() ?? "";
  const dot = name.lastIndexOf(".");
  const extension = dot < 0 ? "" : name.slice(dot + 1).toLowerCase();
  if (type === "text/markdown" || type === "text/x-markdown" || extension === "md" || extension === "markdown") return "markdown";
  if (type === "text/plain" || extension === "txt") return "plain";
  return null;
}

/** Whether a file of `mediaType` is shown by the web view itself. */
function shownAsIs(mediaType: string): Exclude<FilePreviewContent["kind"], "pages"> | null {
  if (mediaType.startsWith("image/")) return "image";
  if (mediaType.startsWith("video/")) return "video";
  if (mediaType.startsWith("audio/")) return "audio";
  if (mediaType === "application/pdf") return "pdf";
  return null;
}

/** Office files, which the server's converter makes a PDF of (decision 0110). */
const CONVERTED = /^application\/(msword|vnd\.ms-(excel|powerpoint)|vnd\.openxmlformats-officedocument\.|vnd\.oasis\.opendocument\.|rtf)/u;

/**
 * What the viewer shows of a file: the file itself where the web view can show it, the PDF the
 * converter made of an Office file, or nothing. `url` gives a file's address, or its preview's.
 */
export function previewOf(mediaType: string | null, url: (preview: boolean) => string): FilePreviewContent | null {
  if (mediaType === null) return null;
  const kind = shownAsIs(mediaType);
  if (kind !== null) return { kind, url: url(false) };
  if (CONVERTED.test(mediaType)) return { kind: "pdf", url: url(true) };
  return null;
}

/** A file's versions, newest first. */
export function fileVersionsOf(views: readonly FileVersionView[]): readonly FileVersion[] {
  return [...views]
    .sort((a, b) => b.version - a.version)
    .map((v) => ({ id: String(v.version), number: v.version, by: v.by, at: v.at, size: v.size }));
}

/**
 * Who has access to `object`, and where it comes from: a grant on it, or on a container
 * above it, named by `nameOf`. A role the sheet does not offer is left out.
 */
export function accessOf(views: readonly AccessView[], object: string, groups: readonly GroupView[], nameOf: (container: string) => { readonly name: string; readonly space: boolean }): readonly AccessEntry[] {
  return views.flatMap((view): AccessEntry[] => {
    const { grant } = view;
    const role = roleOf(grant.role);
    if (role === null) return [];
    const group = groups.find((g) => g.id === grant.principal);
    const who: AccessEntry["who"] = group === undefined ? { kind: "person", id: grant.principal } : { kind: "group", id: group.id, name: group.name, members: null };
    if (grant.object === object) {
      return [{ id: grant.id, who, role, source: { kind: "direct", by: grant.grantedBy, until: grant.expiresAt } }];
    }
    const from = nameOf(grant.object);
    return [{ id: grant.id, who, role, source: { kind: "inherited", from: from.name, fromKind: from.space ? "space" : "folder" } }];
  });
}

/** A comment thread as the panel shows it: its words as they read now, or as they were once deleted. */
export function threadOf(thread: DocumentThread): CommentThread {
  return {
    id: thread.id,
    quote: thread.words ?? thread.quote ?? "",
    orphaned: thread.words === null,
    resolved: thread.resolved,
    messages: thread.comments.map((c) => ({ id: c.id, by: c.author, at: c.at, body: c.text })),
  };
}

/** A document's versions, newest first, as the panel lists them; the first is now. */
export function versionsOf(views: readonly DocumentVersion[]): readonly DocVersion[] {
  return [...views].sort((a, b) => b.version - a.version).map((v) => ({ id: String(v.version), name: v.name, at: v.at, by: v.editors }));
}

/** Bytes from base64, as the core sends snapshots and cursors. */
export function fromBase64(text: string): Uint8Array {
  const binary = atob(text);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i += 1) bytes[i] = binary.charCodeAt(i);
  return bytes;
}

/** A name not yet taken in a folder: "Untitled", then "Untitled 2", and so on. */
export function freeName(wanted: string, taken: readonly string[]): string {
  const names = new Set(taken.map((n) => n.toLocaleLowerCase()));
  if (!names.has(wanted.toLocaleLowerCase())) return wanted;
  for (let n = 2; ; n += 1) {
    const next = `${wanted} ${String(n)}`;
    if (!names.has(next.toLocaleLowerCase())) return next;
  }
}
