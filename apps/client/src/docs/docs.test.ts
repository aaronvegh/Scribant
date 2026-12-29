import assert from "node:assert/strict";
import { test } from "node:test";

import type { AccessView, DocsFolderNode, DocsItemView, DocumentThread, DocumentVersion, UploadView } from "@scribant/bridge";

import { accessOf, foldersOf, freeName, fromBase64, itemOf, pathTo, placeFor, previewOf, roleName, roleOf, textFormatOf, threadOf, uploadingInto, versionsOf } from "./docs.ts";

const tree: readonly DocsFolderNode[] = [
  {
    id: "platform",
    name: "Platform",
    kind: "space",
    pending: false,
    children: [
      { id: "releases", name: "Releases", kind: "folder", pending: false, children: [{ id: "archive", name: "archive", kind: "folder", pending: false, children: [] }] },
      { id: "templates", name: "", kind: "templates", pending: false, children: [] },
    ],
  },
];

function view(fields: Partial<DocsItemView> & Pick<DocsItemView, "id" | "name" | "kind">): DocsItemView {
  return {
    parent: "releases",
    mediaType: null,
    size: null,
    items: null,
    fileVersion: null,
    thumbnail: false,
    owner: "ada",
    created: "2026-11-20T10:00:00Z",
    modified: "2026-11-21T10:00:00Z",
    modifiedBy: "ada",
    access: { kind: "space", name: "Platform" },
    checkOut: null,
    starred: false,
    pending: false,
    ...fields,
  };
}

test("roles go between the model's names and the sheet's", () => {
  assert.equal(roleOf("coldline.editor"), "editor");
  assert.equal(roleOf("coldline.mailbox.agent"), null);
  assert.equal(roleName("commenter"), "coldline.commenter");
});

test("My files is a folder once its id is known", () => {
  assert.deepEqual(placeFor({ kind: "mine" }, "m1"), { kind: "folder", id: "m1" });
  assert.equal(placeFor({ kind: "mine" }, null), null);
  assert.deepEqual(placeFor({ kind: "starred" }, null), { kind: "starred" });
  assert.deepEqual(placeFor({ kind: "folder", id: "f" }, null), { kind: "folder", id: "f" });
});

test("the tree holds an open document's folder's items, not its folders", () => {
  const items = [view({ id: "plan", name: "Plan", kind: "doc" }), view({ id: "sub", name: "Sub", kind: "folder" })];
  const shown = foldersOf(tree, { folder: "releases", items });
  const releases = shown[0]?.children[0];
  assert.deepEqual(releases?.items, [{ id: "plan", name: "Plan", kind: "doc", mediaType: null }]);
  assert.equal(shown[0]?.items, undefined);
  assert.deepEqual(pathTo(tree, "archive"), ["platform", "releases", "archive"]);
  assert.deepEqual(pathTo(tree, "nowhere"), []);
});

test("a file's thumbnail is asked for only when it has one", () => {
  const url = (file: string) => `thumb:${file}`;
  assert.equal(itemOf(view({ id: "a", name: "a.png", kind: "file", thumbnail: true }), null, url).preview, "thumb:a");
  assert.equal(itemOf(view({ id: "b", name: "b.bin", kind: "file" }), null, url).preview, null);
  assert.equal(itemOf(view({ id: "c", name: "C", kind: "doc", thumbnail: true }), "bob", url).editing, "bob");
});

test("the viewer shows what the web view can, and Office files through their PDF", () => {
  const url = (preview: boolean) => (preview ? "preview" : "content");
  assert.deepEqual(previewOf("image/png", url), { kind: "image", url: "content" });
  assert.deepEqual(previewOf("video/quicktime", url), { kind: "video", url: "content" });
  assert.deepEqual(previewOf("application/pdf", url), { kind: "pdf", url: "content" });
  assert.deepEqual(previewOf("application/vnd.openxmlformats-officedocument.wordprocessingml.document", url), { kind: "pdf", url: "preview" });
  assert.equal(previewOf("application/x-affinity-designer", url), null);
  assert.equal(previewOf(null, url), null);
});

test("access says where it comes from", () => {
  const grant = (id: string, object: string, principal: string, role: string): AccessView => ({
    capped: false,
    grant: { id, object, principal, role, grantedBy: "ada", grantedAt: "2026-11-20T10:00:00Z", expiresAt: null, reason: null, field: null, via: null },
  });
  const entries = accessOf(
    [grant("g1", "doc", "bob", "coldline.editor"), grant("g2", "platform", "eng", "coldline.viewer"), grant("g3", "doc", "cy", "coldline.mailbox.agent")],
    "doc",
    [{ id: "eng", name: "Engineering", everyone: false }],
    (id) => ({ name: id === "platform" ? "Platform" : id, space: id === "platform" }),
  );
  assert.deepEqual(entries, [
    { id: "g1", who: { kind: "person", id: "bob" }, role: "editor", source: { kind: "direct", by: "ada", until: null } },
    { id: "g2", who: { kind: "group", id: "eng", name: "Engineering", members: null }, role: "viewer", source: { kind: "inherited", from: "Platform", fromKind: "space" } },
  ]);
});

test("a thread whose words are gone keeps its quote", () => {
  const thread: DocumentThread = { id: "t", quote: "old words", words: null, resolved: false, comments: [{ id: "t", author: "bob", text: "Hm", at: "2026-11-20T10:00:00Z" }] };
  assert.deepEqual(threadOf(thread), { id: "t", quote: "old words", orphaned: true, resolved: false, messages: [{ id: "t", by: "bob", at: "2026-11-20T10:00:00Z", body: "Hm" }] });
  assert.equal(threadOf({ ...thread, words: "new words" }).quote, "new words");
});

test("versions are newest first", () => {
  const v = (version: number, name: string | null): DocumentVersion => ({ version, at: "2026-11-20T10:00:00Z", editors: ["ada"], snapshot: "", name });
  assert.deepEqual(
    versionsOf([v(1, "First"), v(3, null), v(2, null)]).map((x) => x.id),
    ["3", "2", "1"],
  );
});

test("base64 and free names", () => {
  assert.deepEqual([...fromBase64("AQID")], [1, 2, 3]);
  assert.equal(freeName("Untitled", ["Plan"]), "Untitled");
  assert.equal(freeName("Untitled", ["untitled", "Untitled 2"]), "Untitled 3");
});

test("files uploading into the folder show in it, with their progress, until they arrive", () => {
  const upload = (id: string, fields: Partial<UploadView>): UploadView => ({
    id,
    name: `${id}.pdf`,
    mediaType: "application/pdf",
    size: 200,
    sent: 50,
    parent: "f1",
    file: null,
    attachment: null,
    status: "sending",
    error: null,
    ...fields,
  });
  const retried: string[] = [];
  const shown = uploadingInto(
    [upload("a", {}), upload("b", { status: "failed", sent: 0 }), upload("c", { parent: "f2" }), upload("d", { file: "x" }), upload("e", { attachment: "y" })],
    "f1",
    "me",
    "2026-11-23T10:00:00Z",
    (id) => () => retried.push(id),
  );
  assert.deepEqual(
    shown.map((i) => [i.id, i.upload?.progress, i.upload?.failed]),
    [
      ["upload:a", 0.25, false],
      ["upload:b", 0, true],
    ],
  );
  assert.equal(shown[0]?.owner, "me");
  shown[1]?.upload?.retry?.();
  assert.deepEqual(retried, ["b"]);
});

test("text and Markdown files open in the editor, by type or name", () => {
  assert.equal(textFormatOf("notes.md", "application/octet-stream"), "markdown");
  assert.equal(textFormatOf("README", "text/markdown; charset=utf-8"), "markdown");
  assert.equal(textFormatOf("Indigo Mktg.txt", "text/plain"), "plain");
  assert.equal(textFormatOf("data.csv", "text/csv"), null);
  assert.equal(textFormatOf("report.pdf", "application/pdf"), null);
});
