/**
 * Docs' parts (Phase 2 step 14, decision 0112): the browser's New menu, filters, list and
 * viewer; files uploading (decision 0115); a text or Markdown file in the editor; the small sheets; the comments panel's states; the editor suggesting; and two editors
 * kept in step through a stand-in for the client core, which speaks the bridge's protocol:
 * the whole document first, then each update made elsewhere.
 */

import { getSchema, type JSONContent } from "@tiptap/core";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { useEffect, useMemo, useState, type ReactNode } from "react";
import { expect, fn, userEvent, waitFor, within } from "storybook/test";
import * as Y from "yjs";

import { JONAS, MAYA, people, SAM, withChat } from "../chat/fixtures.tsx";
import { at, items, spaces } from "../mockups/fixtures.tsx";
import { MenuItem } from "../menu/Menu.tsx";
import { DocPage, FIELD, prosemirrorJSONToYDoc, useDocEditor } from "./DocEditor.tsx";
import { MoveSheet, NameSheet, TemplateSheet } from "./DocsSheets.tsx";
import { CommentsPanel, DocHeader, DocToolbar } from "./Document.tsx";
import { Column } from "../shell/Column.tsx";
import { sampleApps } from "../shell/fixtures.tsx";
import { DocsNewMenu, FileFilters, FileIcons, FileListPane, FileStack, FileTable, FileViewer, filterItems, sortItems, type FileFilter } from "./Files.tsx";
import { documentExtensions } from "./schema.ts";
import { TextFileEditor, type TextFileState } from "./TextFile.tsx";
import type { CommentThread, DocsItem, EditMode, FileView, RemoteCursor } from "./types.ts";

// What the sheets and panels were given, for the stories to check.
const named = fn();
const moved = fn();
const chosenTemplate = fn();
const posted = fn();
const selected = fn();

const meta = {
  title: "Docs/Parts",
  decorators: [withChat],
} satisfies Meta;

export default meta;
type Story = StoryObj<typeof meta>;

const schema = getSchema(documentExtensions());

function paragraphs(...texts: string[]): JSONContent {
  return { type: "doc", content: texts.map((text) => ({ type: "paragraph", content: [{ type: "text", text }] })) };
}

function mirrorOf(content: JSONContent): Y.Doc {
  return prosemirrorJSONToYDoc(schema, content, FIELD);
}

/** New: a document, from a template, a folder, an import, an upload. */
export const NewMenu: Story = {
  parameters: { overlay: true },
  render: () => <DocsNewMenu canCreate on={{ onDocument: fn(), onTemplate: fn(), onFolder: fn(), onImport: fn(), onUpload: fn() }} />,
  play: async ({ canvas }) => {
    await userEvent.click(canvas.getByRole("button", { name: "New" }));
    const menu = await within(document.body).findByRole("menu", { name: "New" });
    for (const name of ["Document", "From a Template…", "Folder", "Import Markdown or Word…", "Upload…"]) {
      await expect(within(menu).getByRole("menuitem", { name })).toBeInTheDocument();
    }
  },
};

/** Where nothing can be made, as in Recent, New is held back. */
export const NewMenuHeld: Story = {
  render: () => <DocsNewMenu canCreate={false} on={{ onDocument: fn(), onTemplate: fn(), onFolder: fn(), onImport: fn(), onUpload: fn() }} />,
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("button", { name: "New" })).toBeDisabled();
  },
};

/** The filters narrow the list: the person's own, or changed this week. */
export const Filters: Story = {
  parameters: { surface: "tile" },
  render: function Render() {
    const [filter, setFilter] = useState<FileFilter>("all");
    const shown = filterItems(items, filter, "", MAYA, new Date(at(18, 0)));
    return (
      <>
        <div className="cl-files-filters">
          <FileFilters filter={filter} onFilter={setFilter} />
        </div>
        <FileTable items={shown} selected={null} onSelect={fn()} />
      </>
    );
  },
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("button", { name: "Docs and files" })).toHaveAttribute("aria-pressed", "true");
    await userEvent.click(canvas.getByRole("button", { name: "Owned by me" }));
    await expect(canvas.getByRole("button", { name: "Owned by me" })).toHaveAttribute("aria-pressed", "true");
    await expect(canvas.getByRole("rowheader", { name: /Release 0\.3 plan/ })).toBeInTheDocument();
    await expect(canvas.queryByRole("rowheader", { name: /changelog/ })).toBeNull();
  },
};

/**
 * In a pane too narrow for the title, the search field and the tools on one line, the field is
 * a button, and in the narrowest Upload is its icon alone. Pressed, the field takes the place of
 * the view switch and Upload while it is used or holds something; emptied and left, or on
 * Escape, the tools come back.
 */
export const NarrowSearch: Story = {
  parameters: { surface: "tile" },
  render: function Render() {
    const [search, setSearch] = useState("");
    const [view, setView] = useState<FileView>("icons");
    const shown = filterItems(items, "all", search, MAYA, new Date(at(18, 0)));
    return (
      <div style={{ display: "grid", gridTemplateColumns: "minmax(0, 1fr)", inlineSize: "min(100%, 23em)", blockSize: "26em" }}>
        <FileListPane path={["Platform"]} onPath={fn()} title="Releases" search={search} onSearch={setSearch} view={view} onView={setView} onUpload={fn()} filters={<FileFilters filter="all" onFilter={fn()} />}>
          <FileIcons items={shown} selected={null} onSelect={fn()} />
        </FileListPane>
      </div>
    );
  },
  play: async ({ canvas }) => {
    const views = canvas.getByRole("radiogroup", { name: "View" });
    const upload = canvas.getByRole("button", { name: "Upload…" });
    await expect(views).toBeVisible();
    await expect(upload).toBeVisible();
    await expect(canvas.getByRole("searchbox", { hidden: true })).not.toBeVisible();
    // On one line: the title, the search button, the view switch and Upload.
    const opener = canvas.getByRole("button", { name: "Search in Releases" });
    await expect(Math.abs(opener.getBoundingClientRect().top - upload.getBoundingClientRect().top)).toBeLessThan(2);

    await userEvent.click(opener);
    const field = canvas.getByRole("searchbox", { name: "Search in Releases" });
    await waitFor(() => expect(field).toHaveFocus());
    await expect(views).not.toBeVisible();
    await expect(upload).not.toBeVisible();
    await userEvent.type(field, "plan");
    await expect(canvas.getByText("Release 0.3 plan")).toBeInTheDocument();
    await expect(canvas.queryByText(/changelog/)).toBeNull();

    // Left while it holds something, it stays: the list is still narrowed by it.
    await userEvent.click(canvas.getByText("Release 0.3 plan"));
    await expect(field).toBeVisible();
    await expect(views).not.toBeVisible();

    // Escape empties it, and then puts it away; the button that opened it has the focus.
    await userEvent.click(field);
    await userEvent.keyboard("{Escape}");
    await expect(field).toHaveValue("");
    await userEvent.keyboard("{Escape}");
    await waitFor(() => expect(views).toBeVisible());
    await expect(upload).toBeVisible();
    // The title keeps room for most of its word.
    const heading = canvas.getByRole("heading", { name: "Releases" });
    await expect(heading.getBoundingClientRect().width).toBeGreaterThan(60);
    await waitFor(() => expect(canvas.getByRole("button", { name: "Search in Releases" })).toHaveFocus());
  },
};

/** A click on the empty part of the list, on none of its items, chooses nothing. */
export const BlankClickChoosesNothing: Story = {
  parameters: { surface: "tile" },
  render: function Render() {
    const [chosen, setChosen] = useState<string | null>(items[0]?.id ?? null);
    return (
      <div style={{ display: "grid", gridTemplateColumns: "minmax(0, 1fr)", blockSize: "34em" }}>
        <FileListPane path={["Platform"]} onPath={fn()} title="Releases" search="" onSearch={fn()} view="icons" onView={fn()} filters={<FileFilters filter="all" onFilter={fn()} />} onBlank={() => setChosen(null)}>
          <FileIcons items={items.slice(0, 3)} selected={chosen} onSelect={(i) => setChosen(i.id)} />
        </FileListPane>
      </div>
    );
  },
  play: async ({ canvas }) => {
    const list = canvas.getByRole("listbox");
    const first = within(list).getAllByRole("option")[0] as HTMLElement;
    await expect(first).toHaveAttribute("aria-selected", "true");
    // Choosing another is not a click on nothing.
    const second = within(list).getAllByRole("option")[1] as HTMLElement;
    await userEvent.click(second);
    await expect(second).toHaveAttribute("aria-selected", "true");
    // Below the items, in the list's own room.
    const body = list.closest(".cl-files-list-body") as HTMLElement;
    const box = body.getBoundingClientRect();
    await userEvent.pointer({ keys: "[MouseLeft]", target: body, coords: { clientX: box.left + box.width / 2, clientY: box.bottom - 12 } });
    await expect(second).toHaveAttribute("aria-selected", "false");
  },
};

/** A heading sorts by its column; a right-click shows the item's actions, and Return opens it. */
export const ListSortAndMenu: Story = {
  parameters: { surface: "tile", overlay: true },
  render: function Render() {
    const [sort, setSort] = useState<{ column: string; direction: "ascending" | "descending" }>({ column: "name", direction: "ascending" });
    const [chosen, setChosen] = useState<string | null>(null);
    const sorted = sortItems(items, sort, (i) => i.kind);
    return (
      <FileTable
        items={sorted}
        selected={chosen}
        onSelect={(i) => setChosen(i.id)}
        onOpen={fn()}
        sort={sort}
        onSort={(next) => setSort({ column: String(next.column), direction: next.direction })}
        itemMenu={(item) => <MenuItem onAction={fn()}>{`Open ${item.name}`}</MenuItem>}
      />
    );
  },
  play: async ({ canvas }) => {
    const name = canvas.getByRole("columnheader", { name: /Name/ });
    await expect(name).toHaveAttribute("aria-sort", "ascending");
    await userEvent.click(name);
    await expect(name).toHaveAttribute("aria-sort", "descending");
    const row = canvas.getByRole("row", { name: /sync-latency-oct\.pdf/ });
    await userEvent.pointer({ keys: "[MouseRight]", target: within(row).getByRole("rowheader") });
    const menu = await within(document.body).findByRole("menu", { name: "Actions for sync-latency-oct.pdf" });
    await expect(within(menu).getByRole("menuitem", { name: "Open sync-latency-oct.pdf" })).toBeInTheDocument();
  },
};

const opened = fn();
const detailed = fn();

/** On iOS a folder is a list as the Files app draws one: a folder is gone into, and each row's Details shows what is known of it (decision 0130). */
export const Stacked: Story = {
  parameters: { surface: "tile" },
  render: function Render() {
    const app = sampleApps[0];
    if (app === undefined) throw new Error("no sample apps");
    return (
      <Column app={app} title="Docs" focused={false} split={false} system={{ stacked: true }} onFocus={fn()} onClose={fn()}>
        <div style={{ blockSize: "34rem", display: "flex", flexDirection: "column" }}>
          <FileStack items={items} onOpen={opened} onDetails={detailed} />
        </div>
      </Column>
    );
  },
  play: async ({ canvas }) => {
    const folder = items.find((i) => i.kind === "folder");
    const file = items.find((i) => i.kind === "file" && i.upload === undefined);
    if (folder === undefined || file === undefined) throw new Error("no folder or file in the fixtures");
    await userEvent.click(canvas.getByRole("row", { name: folder.name }));
    await expect(opened).toHaveBeenLastCalledWith(folder);
    await userEvent.click(canvas.getByRole("button", { name: `Details for ${file.name}` }));
    await expect(detailed).toHaveBeenLastCalledWith(file);
    await expect(opened).toHaveBeenCalledTimes(1);
  },
};

/** An empty folder says so. */
export const StackedEmpty: Story = {
  parameters: { surface: "tile" },
  render: () => <FileStack items={[]} onOpen={fn()} onDetails={fn()} />,
  play: async ({ canvas }) => {
    await expect(canvas.getByText("No documents or files")).toBeInTheDocument();
  },
};

function item(id: string): DocsItem {
  const found = items.find((i) => i.id === id);
  if (found === undefined) throw new Error(`no item ${id} in the fixtures`);
  return found;
}

const image = item("bannerpng");
const design = item("banner");

/** An image, shown as it is. */
export const ViewerImage: Story = {
  parameters: { frame: false },
  render: () => (
    <div style={{ blockSize: "34rem", display: "flex", flexDirection: "column" }}>
      <FileViewer item={image} folder="Releases" onBack={fn()} preview={{ kind: "image", url: image.preview ?? "" }} app="Preview" onOpen={fn()} onDownload={fn()} onShare={fn()} />
    </div>
  ),
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("img", { name: "release-0.3-banner.png" })).toBeInTheDocument();
  },
};

/** A file nothing here can show and that has no thumbnail: its icon on a sheet, and its app. */
export const ViewerNone: Story = {
  parameters: { frame: false },
  render: () => (
    <div style={{ blockSize: "34rem", display: "flex", flexDirection: "column" }}>
      <FileViewer item={{ ...design, preview: null }} folder="Releases" onBack={fn()} preview={null} app="Affinity Designer" onOpen={fn()} onDownload={fn()} onShare={fn()} />
    </div>
  ),
  play: async ({ canvas }) => {
    await expect(canvas.getByText("There’s no preview of this file. Open it in Affinity Designer to see it.")).toBeInTheDocument();
  },
};

const retried = fn();

/** Files dropped into the folder, there at once: greyed, with how much has been sent, or Try Again. */
const uploading: readonly DocsItem[] = [
  ...items.slice(0, 3),
  { ...design, id: "upload:a", name: "launch-video.mov", mediaType: "video/quicktime", preview: null, checkOut: null, upload: { progress: 0.4, failed: false } },
  { ...design, id: "upload:b", name: "budget.xlsx", mediaType: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", preview: null, checkOut: null, upload: { progress: 0, failed: true, retry: retried } },
];

export const Uploading: Story = {
  parameters: { surface: "tile" },
  render: () => <FileTable items={uploading} selected={null} onSelect={fn()} onOpen={fn()} />,
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("progressbar", { name: "Uploading launch-video.mov" })).toHaveAttribute("aria-valuenow", "40");
    await expect(canvas.getByText("Couldn’t upload")).toBeInTheDocument();
    await userEvent.click(canvas.getByRole("button", { name: "Try Again to upload budget.xlsx" }));
    await expect(retried).toHaveBeenCalled();
  },
};

/** The same, as icons. */
export const UploadingIcons: Story = {
  parameters: { surface: "tile" },
  render: () => <FileIcons items={uploading} selected={null} onSelect={fn()} onOpen={fn()} />,
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("progressbar", { name: "Uploading launch-video.mov" })).toBeInTheDocument();
  },
};

const notes: JSONContent = {
  type: "doc",
  content: [
    { type: "heading", attrs: { level: 1 }, content: [{ type: "text", text: "Release notes" }] },
    { type: "paragraph", content: [{ type: "text", text: "Sync is " }, { type: "text", text: "twice as fast", marks: [{ type: "bold" }] }, { type: "text", text: " on large folders." }] },
    { type: "bulletList", content: [{ type: "listItem", content: [{ type: "paragraph", content: [{ type: "text", text: "Uploads show their progress" }] }] }] },
  ],
};
const savedText = fn();
const reloaded = fn();

function TextFile({ unkept = false, state = { kind: "saved" }, format = "markdown", content = notes }: { readonly unkept?: boolean; readonly state?: TextFileState; readonly format?: "markdown" | "plain"; readonly content?: JSONContent }): ReactNode {
  return (
    <div style={{ blockSize: "34rem", display: "grid", gridTemplateColumns: "minmax(0, 1fr)" }}>
      <TextFileEditor
        path={["Platform", "Releases"]}
        onPath={fn()}
        onClose={fn()}
        name={format === "markdown" ? "RELEASE-NOTES.md" : "Indigo Mktg.txt"}
        format={format}
        content={content}
        editable
        unkept={unkept}
        state={state}
        onSave={savedText}
        onReload={reloaded}
        app="TextEdit"
        onOpenInApp={fn()}
        pause={50}
      />
    </div>
  );
}

/** A Markdown file in the editor: formatted, and saved after a pause in typing. */
export const TextFileMarkdown: Story = {
  parameters: { frame: false },
  render: () => <TextFile />,
  play: async ({ canvas }) => {
    await expect(canvas.getByText("Markdown")).toBeInTheDocument();
    await expect(canvas.getByRole("status")).toHaveTextContent("Saved");
    const text = canvas.getByRole("textbox", { name: "RELEASE-NOTES.md" });
    text.focus();
    await waitFor(() => expect(text).toHaveFocus());
    await userEvent.keyboard("Now ");
    await waitFor(() => expect(savedText).toHaveBeenCalled());
  },
};

/** A text file: a paragraph a line, with no formatting bar. */
export const TextFilePlain: Story = {
  parameters: { frame: false },
  render: () => (
    <TextFile
      format="plain"
      content={{ type: "doc", content: [...(paragraphs("Indigo marketing").content ?? []), { type: "paragraph" }, ...(paragraphs("Launch in March; budget to follow.").content ?? [])] }}
    />
  ),
  play: async ({ canvas }) => {
    await expect(canvas.getByText("Plain Text")).toBeInTheDocument();
    await expect(canvas.queryByRole("toolbar")).not.toBeInTheDocument();
  },
};

/** Markdown a document cannot keep: said before the first change, and editing waits until asked. */
export const TextFileUnkept: Story = {
  parameters: { frame: false },
  render: () => <TextFile unkept />,
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("textbox", { name: "RELEASE-NOTES.md" })).toHaveAttribute("aria-readonly", "true");
    await expect(canvas.queryByRole("toolbar")).not.toBeInTheDocument();
  },
};

/** Edit Anyway: the page may be edited, with its formatting bar. */
export const TextFileUnkeptAccepted: Story = {
  parameters: { frame: false },
  render: () => <TextFile unkept />,
  play: async ({ canvas }) => {
    const text = canvas.getByRole("textbox", { name: "RELEASE-NOTES.md" });
    await userEvent.click(canvas.getByRole("button", { name: "Edit Anyway" }));
    await expect(text).toHaveAttribute("aria-readonly", "false");
    await expect(canvas.queryByText("Saving changes some of this Markdown.")).not.toBeInTheDocument();
    await waitFor(() => expect(canvas.getByRole("toolbar")).toBeInTheDocument());
  },
};

/** Someone else saved a newer version: nothing more is saved until it is reloaded. */
export const TextFileNewer: Story = {
  parameters: { frame: false },
  render: () => <TextFile state={{ kind: "newer" }} />,
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("textbox", { name: "RELEASE-NOTES.md" })).toHaveAttribute("aria-readonly", "true");
    await userEvent.click(canvas.getByRole("button", { name: "Reload" }));
    await expect(reloaded).toHaveBeenCalled();
  },
};

/** A name asked for: a new folder's, chosen whole to type over. */
export const NewFolder: Story = {
  parameters: { overlay: true },
  render: () => <NameSheet title="New Folder" label="Name" initial="Untitled folder" action="Create" onDone={named} onClose={fn()} />,
  play: async () => {
    const sheet = within(document.body).getByRole("dialog", { name: "New Folder" });
    await userEvent.keyboard("Launch notes");
    await userEvent.click(within(sheet).getByRole("button", { name: "Create" }));
    await expect(named).toHaveBeenCalledWith("Launch notes");
  },
};

/** Moving: the folder it is in can't be chosen. */
export const Move: Story = {
  parameters: { overlay: true },
  render: () => <MoveSheet name="Release 0.3 plan" folders={spaces} from={["releases"]} onMove={moved} onClose={fn()} />,
  play: async () => {
    const sheet = within(document.body).getByRole("dialog", { name: "Move “Release 0.3 plan”" });
    await userEvent.click(within(sheet).getByRole("row", { name: "Website" }));
    await userEvent.click(within(sheet).getByRole("button", { name: "Move" }));
    await expect(moved).toHaveBeenCalledWith("website");
  },
};

/** The space's templates first, then those built in. */
export const Templates: Story = {
  parameters: { overlay: true },
  render: () => (
    <TemplateSheet
      templates={[
        { id: "t1", title: "Release plan", own: true },
        { id: "starter:meeting-notes", title: "Meeting notes", own: false },
        { id: "starter:spec", title: "Specification", own: false },
      ]}
      onChoose={chosenTemplate}
      onClose={fn()}
    />
  ),
  play: async () => {
    const sheet = within(document.body).getByRole("dialog", { name: "New from Template" });
    await userEvent.dblClick(within(sheet).getByRole("option", { name: /Meeting notes/ }));
    await expect(chosenTemplate).toHaveBeenCalledWith({ id: "starter:meeting-notes", title: "Meeting notes", own: false });
  },
};

const thread = (id: string, quote: string, resolved = false, orphaned = false): CommentThread => ({
  id,
  quote,
  resolved,
  orphaned,
  messages: [{ id, by: JONAS, at: at(10, 12), body: "Can the freeze move to Wednesday?" }],
});

/** The people "@" offers in these stories. */
const mentionable = (query: string) =>
  [
    { kind: "user" as const, id: MAYA, label: "Maya Chen" },
    { kind: "user" as const, id: JONAS, label: "Jonas Weber" },
  ].filter((p) => p.label.toLowerCase().split(" ").some((w) => w.startsWith(query.toLowerCase())));

/** A comment being written on words just marked; one resolved, hidden until asked for. */
export const CommentDraft: Story = {
  parameters: { surface: "tile" },
  render: function Render() {
    const [shown, setShown] = useState(false);
    return (
      <div className="cl-doc-panel">
        <CommentsPanel
          items={[
            { kind: "comment", thread: thread("c1", "when we freeze") },
            { kind: "comment", thread: thread("c2", "a week of real mail", true) },
            { kind: "comment", thread: thread("c3", "the old plan", false, true) },
          ]}
          active={null}
          draft={{ id: "d1", quote: "Thursday" }}
          canComment
          canResolve
          showResolved={shown}
          onShowResolved={setShown}
          onChoose={fn()}
          onPost={posted}
          onCancelDraft={fn()}
          onReply={fn()}
          mentions={mentionable}
          onResolve={fn()}
          onAccept={fn()}
          onReject={fn()}
          onClose={fn()}
        />
      </div>
    );
  },
  play: async ({ canvas }) => {
    await expect(canvas.queryByRole("article", { name: "Comment on “a week of real mail”" })).toBeNull();
    // "@" offers the people to mention; Return chooses, and posts once the list is closed.
    await userEvent.keyboard("@ma");
    const list = await within(document.body).findByRole("listbox", { name: "People and groups" });
    await expect(within(list).getByRole("option", { name: /Maya Chen/ })).toBeInTheDocument();
    await userEvent.keyboard("{Enter}Thursday works.{Enter}");
    await expect(posted).toHaveBeenCalledWith("d1", "@Maya Chen Thursday works.", [MAYA]);
    await userEvent.click(canvas.getByRole("button", { name: "Show 1 resolved comment" }));
    await expect(canvas.getByRole("article", { name: "Comment on “a week of real mail”" })).toBeInTheDocument();
  },
};

/** Someone who may only comment: no Editing and Suggesting, and suggestions they can't accept. */
export const CommenterHeader: Story = {
  parameters: { surface: "tile" },
  render: () => (
    <DocHeader
      path={["Platform", "Releases"]}
      onPath={fn()}
      onClose={fn()}
      title="Release 0.3 plan"
      menu={null}
      sidebar={false}
      onSidebar={fn()}
      presence={[{ person: MAYA }]}
      access="comment"
      mode="suggesting"
      onMode={fn()}
      comments={2}
      panel={null}
      onPanel={fn()}
      onShare={fn()}
    />
  ),
  play: async ({ canvas }) => {
    await expect(canvas.getByText("You can suggest and comment")).toBeInTheDocument();
    await expect(canvas.queryByRole("radio", { name: "Suggesting" })).toBeNull();
  },
};

/** An editor over a mirror, placed at the end of its text once shown. */
function Editing({ ydoc, mode, author, cursors = [], onSelection }: { readonly ydoc: Y.Doc; readonly mode: EditMode; readonly author: string; readonly cursors?: readonly RemoteCursor[]; readonly onSelection?: (s: { readonly anchor: Uint8Array; readonly head: Uint8Array } | null) => void }): ReactNode {
  const editor = useDocEditor({ label: `${author === SAM ? "Sam" : "Maya"}’s page`, ydoc, editable: true, mode, author, newId: () => crypto.randomUUID(), cursors, mentions: mentionable, ...(onSelection === undefined ? {} : { onSelection }) });
  useEffect(() => {
    editor.commands.focus("end");
  }, [editor]);
  return (
    <div>
      <DocToolbar editor={editor} onComment={fn()} suggesting={mode === "suggesting"} />
      <DocPage editor={editor} />
    </div>
  );
}

/** "@" in a document's words offers the people to mention, who are told once it is saved (decision 0114). */
export const MentionInWords: Story = {
  parameters: { surface: "tile" },
  render: function Render() {
    const [ydoc] = useState(() => mirrorOf(paragraphs("Over to ")));
    return <Editing ydoc={ydoc} mode="editing" author={SAM} />;
  },
  play: async ({ canvas }) => {
    const page = canvas.getByRole("textbox", { name: "Sam’s page" });
    await userEvent.keyboard("@jo");
    const list = await within(document.body).findByRole("listbox", { name: "People and groups" });
    await expect(within(list).getByRole("option", { name: /Jonas Weber/ })).toBeInTheDocument();
    await expect(page).toHaveAttribute("role", "combobox");
    await userEvent.keyboard("{Enter}");
    await expect(within(page).getByText("@Jonas Weber")).toHaveClass("cl-mention");
  },
};

/**
 * Suggesting: what is typed is marked inserted, Backspace over one's own suggestion takes it
 * back, and over other words marks them deleted; a new paragraph is held back.
 */
export const SuggestingChanges: Story = {
  parameters: { surface: "tile" },
  render: function Render() {
    const ydoc = useMemo(() => mirrorOf(paragraphs("We ship on Friday.")), []);
    return <Editing ydoc={ydoc} mode="suggesting" author={SAM} />;
  },
  play: async ({ canvas, canvasElement }) => {
    const page = canvas.getByRole("textbox", { name: "Sam’s page" });
    await waitFor(() => expect(page).toHaveFocus());
    await expect(canvas.getByText("Suggesting: what you type and delete is marked for someone to accept.")).toBeInTheDocument();
    await userEvent.keyboard(" Or Monday");
    await waitFor(() => expect(canvasElement.querySelector("ins.cl-doc-insertion")).toHaveTextContent("Or Monday"));
    // Taking back one's own words removes them.
    await userEvent.keyboard("{Backspace}{Backspace}{Backspace}{Backspace}{Backspace}{Backspace}{Backspace}{Backspace}{Backspace}{Backspace}");
    await waitFor(() => expect(canvasElement.querySelector("ins.cl-doc-insertion")).toBeNull());
    // Others' words are marked deleted, and stay.
    await userEvent.keyboard("{Backspace}");
    await waitFor(() => expect(canvasElement.querySelector("del.cl-doc-deletion")).toHaveTextContent("."));
    await expect(page).toHaveTextContent("We ship on Friday.");
    await userEvent.keyboard("{Enter}");
    await expect(page.querySelectorAll("p")).toHaveLength(1);
  },
};

/**
 * A stand-in for the client core, as the bridge speaks to it (decision 0013): an editor opens
 * the document and is sent all of it, then every update made elsewhere; its own go to the core.
 */
class Relay {
  readonly doc = new Y.Doc({ gc: false });
  private readonly open = new Map<number, (update: Uint8Array) => void>();
  private next = 1;

  constructor(content: JSONContent) {
    Y.applyUpdate(this.doc, Y.encodeStateAsUpdate(mirrorOf(content)));
  }

  /** Opens the document for an editor; returns its number. */
  openDocument(listener: (update: Uint8Array) => void): number {
    const viewer = this.next;
    this.next += 1;
    listener(Y.encodeStateAsUpdate(this.doc));
    this.open.set(viewer, listener);
    return viewer;
  }

  editDocument(viewer: number, update: Uint8Array): void {
    Y.applyUpdate(this.doc, update);
    for (const [other, listener] of this.open) if (other !== viewer) listener(update);
  }
}

const FROM_CORE = Symbol("core");

/** A mirror kept in step with the relay, as the app keeps one with the core. */
function useRelayed(relay: Relay): Y.Doc {
  const ydoc = useMemo(() => new Y.Doc({ gc: false }), []);
  useMemo(() => {
    const viewer = relay.openDocument((update) => Y.applyUpdate(ydoc, update, FROM_CORE));
    ydoc.on("update", (update: Uint8Array, origin: unknown) => {
      if (origin !== FROM_CORE) relay.editDocument(viewer, update);
    });
  }, [relay, ydoc]);
  return ydoc;
}

function decode(selection: { readonly anchor: Uint8Array; readonly head: Uint8Array } | null, person: string): readonly RemoteCursor[] {
  return selection === null ? [] : [{ person, anchor: selection.anchor, head: selection.head }];
}

/**
 * Two editors on one document, through the relay: what Sam types shows on Maya's page, and
 * Maya's, on Sam's; each sees the other's caret, which follows the words as they change.
 */
export const TwoEditors: Story = {
  // Two people's editors side by side, to show them working together: no screen of the app, so
  // not one to check at Dynamic Type's 200%, which each editor alone is.
  parameters: { surface: "tile", largeText: false },
  render: function Render() {
    const relay = useMemo(() => new Relay(paragraphs("The plan for Release 0.3.")), []);
    const sams = useRelayed(relay);
    const mayas = useRelayed(relay);
    const [samAt, setSamAt] = useState<{ readonly anchor: Uint8Array; readonly head: Uint8Array } | null>(null);
    const [mayaAt, setMayaAt] = useState<{ readonly anchor: Uint8Array; readonly head: Uint8Array } | null>(null);
    return (
      <div className="cl-story-pair">
        <Editing ydoc={sams} mode="editing" author={SAM} cursors={decode(mayaAt, MAYA)} onSelection={setSamAt} />
        <Editing ydoc={mayas} mode="editing" author={MAYA} cursors={decode(samAt, SAM)} onSelection={setMayaAt} />
      </div>
    );
  },
  play: async ({ canvas }) => {
    const sam = canvas.getByRole("textbox", { name: "Sam’s page" });
    const maya = canvas.getByRole("textbox", { name: "Maya’s page" });
    const name = (id: string): string => people.find((p) => p.id === id)?.name ?? "";
    // Maya's page, shown last, has the caret at its end.
    await waitFor(() => expect(maya).toHaveFocus());
    await userEvent.keyboard(" Ship it.");
    await waitFor(() => expect(sam).toHaveTextContent("The plan for Release 0.3. Ship it."));
    // Sam sees where Maya is, named.
    await waitFor(() => expect(within(sam).getByText(name(MAYA))).toBeInTheDocument());
    // Sam types; it reaches Maya, and Maya, who left her page, no longer shows on his.
    await userEvent.click(sam);
    await userEvent.keyboard("Draft ");
    await waitFor(() => expect(maya).toHaveTextContent("Draft"));
    await expect(maya).toHaveTextContent("Ship it.");
    await waitFor(() => expect(within(sam).queryByText(name(MAYA))).toBeNull());
    await waitFor(() => expect(within(maya).getByText(name(SAM))).toBeInTheDocument());
  },
};

/** The editor reports where the person is as Yjs relative positions, and that they left. */
export const SelectionReported: Story = {
  parameters: { surface: "tile", screenshots: false },
  render: function Render() {
    const ydoc = useMemo(() => mirrorOf(paragraphs("Words.")), []);
    return <Editing ydoc={ydoc} mode="editing" author={SAM} onSelection={selected} />;
  },
  play: async ({ canvas }) => {
    const page = canvas.getByRole("textbox", { name: "Sam’s page" });
    await waitFor(() => expect(page).toHaveFocus());
    selected.mockClear();
    await userEvent.keyboard("!");
    // A caret: one place, given as a Yjs relative position.
    const last: unknown = selected.mock.lastCall?.[0];
    await expect(last).toEqual({ anchor: expect.any(Uint8Array), head: expect.any(Uint8Array) });
    const { anchor, head } = last as { anchor: Uint8Array; head: Uint8Array };
    await expect(Y.compareRelativePositions(Y.decodeRelativePosition(anchor), Y.decodeRelativePosition(head))).toBe(true);
    // Leaving the page takes the cursor away.
    await userEvent.tab();
    await waitFor(() => expect(selected).toHaveBeenLastCalledWith(null));
  },
};
