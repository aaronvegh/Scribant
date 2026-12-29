/**
 * The Phase 2 mockup of the document editor (plan step 2, decision 0093; spec 8.4, 5.8): editing
 * with others in the document, suggesting changes, and comparing a version with now. The whole
 * window from the real shell, with the editor's parts as first drafts. Invented people and words,
 * at Chat's fixed time.
 */

import { getSchema, type JSONContent } from "@tiptap/core";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { useMemo, useState, type ReactNode } from "react";
import { expect, fn, userEvent, within } from "storybook/test";

import { JONAS, LENA, MAYA, PRIYA, SAM } from "../chat/fixtures.tsx";
import { CommentsPanel, CompareBar, DocFileMenu, DocHeader, DocLayout, DocToolbar, VersionsPanel, type CommentsPanelProps } from "../docs/Document.tsx";
import { DocPage, FIELD, prosemirrorJSONToYDoc, useDocEditor } from "../docs/DocEditor.tsx";
import { DocsNav, DocsNewMenu } from "../docs/Files.tsx";
import { documentExtensions, findText } from "../docs/schema.ts";
import type { CommentThread, DocPanel, DocVersion, EditMode, RemoteCursor, Suggestion } from "../docs/types.ts";
import type { Device } from "../shell/types.ts";
import { MockWindow, spacesWithItems, withPeople } from "./fixtures.tsx";
import { compared, now, suggested, suggestions, threads, versions } from "./plan/fixtures.tsx";

interface Moment {
  readonly content: JSONContent;
  readonly mode: EditMode;
  readonly panel: DocPanel | null;
  /** Where Maya's selection and Jonas's caret are, by the words they are on. */
  readonly cursors: readonly { readonly person: string; readonly on: string; readonly select: boolean }[];
  readonly active: string | null;
  readonly items: CommentsPanelProps["items"];
  readonly comparing?: string;
  /** Whether Docs' navigator is shown beside the document; it is unless hidden. */
  readonly sidebar?: boolean;
}

const fileMenu = { onRename: fn(), onMove: fn(), onDuplicate: fn(), onStar: fn(), onDownload: fn(), onShowInFolder: fn(), onTrash: fn() };

function DocWindow({ moment, device = "mac" }: { readonly moment: Moment; readonly device?: Device }): ReactNode {
  const [mode, setMode] = useState(moment.mode);
  const [panel, setPanel] = useState(moment.panel);
  const [active, setActive] = useState(moment.active);
  const [comparing, setComparing] = useState(moment.comparing ?? null);
  const [sidebar, setSidebar] = useState(moment.sidebar ?? true);
  const cursors: RemoteCursor[] = moment.cursors.flatMap((c) => {
    const found = findText(moment.content, c.on);
    return found === null ? [] : [{ person: c.person, anchor: c.select ? found.from : found.to, head: found.to }];
  });
  // The mirror the core would fill; while comparing, the comparison as it is drawn.
  const ydoc = useMemo(() => prosemirrorJSONToYDoc(getSchema(documentExtensions()), comparing === null ? moment.content : compared, FIELD), [comparing, moment.content]);
  const editor = useDocEditor({
    label: "Release 0.3 plan",
    ydoc,
    editable: comparing === null,
    mode,
    author: SAM,
    newId: () => crypto.randomUUID(),
    cursors: comparing === null ? cursors : [],
    activeComment: active,
    onChooseComment: (id) => {
      setActive(id);
      setPanel("comments");
    },
  });
  const version = versions.find((v) => v.id === comparing);
  const nav = (
    <DocsNav
      place={{ kind: "folder", id: "releases" }}
      spaces={spacesWithItems}
      expanded={["platform", "releases"]}
      open="plan"
      onSelect={fn()}
      onOpen={fn()}
      newMenu={<DocsNewMenu canCreate on={{ onDocument: fn(), onTemplate: fn(), onFolder: fn(), onImport: fn(), onUpload: fn() }} />}
    />
  );
  const view = (
    <DocLayout
      {...(sidebar ? { nav } : {})}
      header={
        <DocHeader
          path={["Platform", "Releases"]}
          onPath={fn()}
          title="Release 0.3 plan"
          menu={<DocFileMenu folder="Releases" starred={false} on={fileMenu} />}
          sidebar={sidebar}
          onSidebar={setSidebar}
          presence={[{ person: MAYA }, { person: JONAS }, { person: LENA }]}
          access="edit"
          mode={mode}
          onMode={setMode}
          comments={threads.length}
          panel={panel}
          onPanel={setPanel}
          onShare={fn()}
          onClose={fn()}
        />
      }
      toolbar={
        version === undefined ? (
          <DocToolbar editor={editor} onComment={fn()} onImage={fn()} suggesting={mode === "suggesting"} />
        ) : (
          <CompareBar version={version.name ?? ""} onRestore={fn()} onStop={() => setComparing(null)} />
        )
      }
      page={<DocPage editor={editor} />}
      panel={
        panel === "comments" ? (
          <CommentsPanel
            items={moment.items}
            active={active}
            canComment
            canResolve
            showResolved={false}
            onShowResolved={fn()}
            onChoose={setActive}
            onReply={fn()}
            onResolve={fn()}
            onAccept={fn()}
            onReject={fn()}
            onClose={() => setPanel(null)}
          />
        ) : panel === "versions" ? (
          <VersionsPanel versions={versions} chosen={comparing} onChoose={(id) => setComparing(id === "now" ? null : id)} onName={fn()} onClose={() => setPanel(null)} />
        ) : null
      }
    />
  );
  return <MockWindow device={device} open="docs" view={{ title: "Release 0.3 plan", navigator: nav, content: view }} />;
}

const commentItems: CommentsPanelProps["items"] = threads.map((thread) => ({ kind: "comment" as const, thread }));

const meta = {
  title: "Mockups/Docs editor",
  decorators: [withPeople],
  // The page's own shell, which iOS never draws (decision 0126): Dynamic Type's 200% is checked
  // in the system shell's stories, which are what iOS shows (decision 0155).
  parameters: { frame: false, largeText: false, sizeClasses: ["mac"], everyMode: true },
} satisfies Meta;

export default meta;
type Story = StoryObj<typeof meta>;

/** Three people in the plan: Maya selecting words, Jonas in the table, Lena reading. A comment chosen. */
export const EditingTogether: Story = {
  render: () => (
    <DocWindow
      moment={{
        content: now,
        mode: "editing",
        panel: "comments",
        cursors: [
          { person: MAYA, on: "milestones, a board and triage", select: true },
          { person: JONAS, on: "Tue, Dec 1", select: false },
        ],
        active: "c2",
        items: commentItems,
      }}
    />
  ),
  play: async ({ canvas }) => {
    const panel = canvas.getByRole("region", { name: "Comments" });
    await expect(within(panel).getByRole("article", { name: "Comment on “when we freeze”" })).toBeInTheDocument();
    await expect(canvas.getByRole("textbox", { name: "Release 0.3 plan" })).toBeInTheDocument();
    const tree = canvas.getByRole("treegrid", { name: "Spaces" });
    await expect(within(tree).getByRole("row", { name: "Release 0.3 plan" })).toHaveAttribute("aria-selected", "true");
  },
};

/** Suggesting: Maya's and Priya's changes in the text, waiting beside it to be accepted or rejected. */
export const Suggesting: Story = {
  render: () => (
    <DocWindow
      moment={{
        content: suggested,
        mode: "suggesting",
        panel: "comments",
        sidebar: false,
        cursors: [{ person: MAYA, on: "from Monday", select: false }],
        active: null,
        items: [
          { kind: "comment", thread: threads[0] as CommentThread },
          { kind: "suggestion", suggestion: suggestions[0] as Suggestion },
          { kind: "suggestion", suggestion: suggestions[1] as Suggestion },
          { kind: "comment", thread: threads[1] as CommentThread },
          { kind: "suggestion", suggestion: suggestions[2] as Suggestion },
        ],
      }}
    />
  ),
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("radio", { name: "Suggesting" })).toBeChecked();
    await expect(canvas.getByText("Replace “first” with “from Monday”")).toBeInTheDocument();
  },
};

/** The versions, with "Sent to the team" compared with now, ready to restore. */
export const Versions: Story = {
  render: () => <DocWindow moment={{ content: now, mode: "editing", panel: "versions", cursors: [], active: null, items: commentItems, comparing: "v3" }} />,
  play: async ({ canvas }) => {
    await expect(canvas.getByText("Comparing “Sent to the team” with now.")).toBeInTheDocument();
    await expect(canvas.getByRole("option", { name: /^Sent to the team/ })).toHaveAttribute("aria-selected", "true");
  },
};

/**
 * A new document's versions, before the first is kept half a minute after its first change
 * (spec 4.6): the panel says when one will be, rather than nothing.
 */
export const NoVersionsYet: Story = {
  render: () => (
    <DocLayout header={null} toolbar={null} page={null} panel={<VersionsPanel versions={[]} chosen={null} onChoose={fn()} onClose={fn()} />} />
  ),
  play: async ({ canvas }) => {
    await expect(canvas.getByText("The first version is kept shortly after the first change.")).toBeVisible();
    await expect(canvas.queryByRole("listbox", { name: "Versions" })).toBeNull();
  },
};

/** The document's file menu: renaming, moving, copying, starring, downloading, finding it, and the trash. */
export const FileMenu: Story = {
  render: () => <DocWindow moment={{ content: now, mode: "editing", panel: null, cursors: [], active: null, items: commentItems }} />,
  play: async ({ canvas }) => {
    await userEvent.click(canvas.getByRole("button", { name: "Document" }));
    const menu = within(document.body).getByRole("menu", { name: "Document" });
    await expect(within(menu).getByRole("menuitem", { name: "Show in Releases" })).toBeInTheDocument();
    await userEvent.hover(within(menu).getByRole("menuitem", { name: "Download as" }));
    await expect(await within(document.body).findByRole("menuitem", { name: "Word document" })).toBeInTheDocument();
  },
};
