/**
 * Docs' data as its components take it (Phase 2 step 14; spec 8.4, 5.8; decisions 0094 and
 * 0112): the browser's items and places, and a document's comments, suggestions and versions.
 * The app turns the bridge's views into these.
 */

/** How the person is changing the document: straight in, or as suggestions someone accepts. */
export type EditMode = "editing" | "suggesting";

/** What the panel beside the page shows, if anything. */
export type DocPanel = "comments" | "versions";

/** A place in the document: a Yjs relative position, encoded, which follows the text; or an editor position, for stories. */
export type CursorAt = Uint8Array | number;

/** Someone else in the document, where their caret and selection are (decision 0032). */
export interface RemoteCursor {
  /** The person, by id. */
  readonly person: string;
  /** Where the selection starts, and where it ends with the caret; the same for a caret. */
  readonly anchor: CursorAt;
  readonly head: CursorAt;
}

export interface CommentMessage {
  readonly id: string;
  readonly by: string;
  readonly at: string;
  readonly body: string;
}

/** A comment and its replies, anchored by a `comment` mark on the text (decision 0013). */
export interface CommentThread {
  readonly id: string;
  /** The text it is anchored to, as it reads now, or as it was when its words are gone. */
  readonly quote: string;
  /** Whether its words are all deleted. */
  readonly orphaned?: boolean;
  readonly resolved?: boolean;
  readonly messages: readonly CommentMessage[];
}

/** A tracked change waiting for someone to accept or reject it. */
export interface Suggestion {
  readonly id: string;
  readonly by: string;
  readonly at: string;
  /** What it adds and what it takes away; a replacement has both. */
  readonly inserted: string | null;
  readonly deleted: string | null;
}

/** A version of the document: named by someone, or kept as people edit. */
export interface DocVersion {
  readonly id: string;
  /** "Sent to the team"; null for a version kept on its own. */
  readonly name: string | null;
  readonly at: string;
  /** Who edited the document in this version. */
  readonly by: readonly string[];
}

/** Who else has the document open now. */
export interface DocPresence {
  readonly person: string;
}

/** What the person may do with a document (decision 0108). */
export type DocAccess = "edit" | "comment" | "view";

/** Where the file browser is: one of its lists, or a folder (spec 8.4). */
export type DocsPlace = { readonly kind: "recent" | "starred" | "shared" | "mine" } | { readonly kind: "folder"; readonly id: string };

/** A space or a folder in the browser's tree, a space's templates, or My files. */
export interface DocsFolder {
  readonly id: string;
  /** Its name; the components name My files and Templates. */
  readonly name: string;
  readonly kind: "space" | "folder" | "templates" | "myFiles";
  readonly children: readonly DocsFolder[];
  /** Its documents and files, when the tree shows them: beside an open document. */
  readonly items?: readonly DocsTreeItem[];
}

/** A document or file as the tree lists it. */
export interface DocsTreeItem {
  readonly id: string;
  readonly name: string;
  readonly kind: "doc" | "file";
  readonly mediaType: string | null;
}

/**
 * Who can reach an item, as its row says it: a space's members; only its owner, in My files;
 * only those it is shared with, below a folder that stopped inheriting; or someone shared it
 * from where the person cannot see.
 */
export type ItemAccess = { readonly kind: "space"; readonly name: string } | { readonly kind: "mine" } | { readonly kind: "restricted" } | { readonly kind: "shared" };

/** Someone has a file checked out: only they can upload a new version until they check it in. */
export interface CheckOut {
  readonly by: string;
  readonly at: string;
}

/** A row in the browser: a folder, a document, or a file. */
export interface DocsItem {
  readonly id: string;
  readonly name: string;
  readonly kind: "folder" | "doc" | "file";
  /** A file's type, for its icon and preview. */
  readonly mediaType: string | null;
  /** A file's size, in bytes; a folder's items. */
  readonly size: number | null;
  readonly items: number | null;
  readonly owner: string;
  readonly created: string;
  readonly modified: string;
  readonly access: ItemAccess;
  /** Who is editing a document now. */
  readonly editing: string | null;
  readonly checkOut: CheckOut | null;
  /** Its thumbnail, made by the server's preview converter (spec 8.4); none for a folder. */
  readonly preview: string | null;
  /** Whether the person starred it. */
  readonly starred?: boolean;
  /** Whether some of it is the person's own change, not yet final. */
  readonly pending?: boolean;
  /** A file still being uploaded from this device: shown in its folder at once, greyed. */
  readonly upload?: ItemUpload;
}

/** How an upload into the folder is going. */
export interface ItemUpload {
  /** How much the server has, from 0 to 1. */
  readonly progress: number;
  /** It stopped, and waits to be tried again. */
  readonly failed: boolean;
  /** Tries a failed upload again. */
  readonly retry?: () => void;
}

/** How the browser shows a folder, as the Finder does. */
export type FileView = "list" | "icons" | "columns";

/** One upload of a file. */
export interface FileVersion {
  readonly id: string;
  readonly number: number;
  readonly by: string;
  readonly at: string;
  readonly size: number;
}

export type Role = "viewer" | "commenter" | "contributor" | "editor" | "manager" | "owner";

/** Someone or a group with access to an item, and where that access comes from (spec 4.10, 4.12). */
export interface AccessEntry {
  readonly id: string;
  readonly who: { readonly kind: "person"; readonly id: string } | { readonly kind: "group"; readonly id: string; readonly name: string; readonly members: number | null };
  readonly role: Role;
  readonly source:
    | { readonly kind: "direct"; readonly by: string; readonly until: string | null }
    | { readonly kind: "inherited"; readonly from: string; readonly fromKind: "space" | "folder" }
    | { readonly kind: "implicit"; readonly reason: "owner" | "author" };
}
