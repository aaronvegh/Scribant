/**
 * Docs on iOS, as the touch idiom draws it (decision 0132), after Chat's approved mockups: the
 * places, a folder as the Files app draws one (decision 0130), a file in the viewer, and the
 * Release 0.3 plan being edited with the keyboard up, its formatting bar docked over the keyboard
 * (the plan's row for the editor under touch), with its comments and its versions. The page is
 * the real shell inside the system's, with Docs' real parts; the bars round it, and the keyboard,
 * are a stand-in for the system's (`system-frame/fixtures.tsx`). Invented people, files and words,
 * at Chat's fixed time.
 */

import { getSchema } from "@tiptap/core";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { useMemo, useState, type ReactNode } from "react";
import { expect, fn, userEvent, waitFor, within } from "storybook/test";

import { JONAS, LENA, MAYA, SAM } from "../chat/fixtures.tsx";
import { CommentsPanel, CompareBar, DocHeader, DocLayout, DocToolbar, VersionsPanel } from "../docs/Document.tsx";
import { DocPage, FIELD, prosemirrorJSONToYDoc, useDocEditor } from "../docs/DocEditor.tsx";
import { DocsNav, DocsNewMenu, FileIcons, FileStack, FileViewer } from "../docs/Files.tsx";
import { documentExtensions, findText } from "../docs/schema.ts";
import type { DocPanel, DocsItem, RemoteCursor } from "../docs/types.ts";
import { renderSampleApp, sampleSwitcher } from "../shell/fixtures.tsx";
import { Shell, useShellState, type AppItem, type AppLevel, type AppMenuItem, type AppView } from "../shell/Shell.tsx";
import type { SystemChrome } from "../shell/system.ts";
import type { Device, ShellApp } from "../shell/types.ts";
import { SystemFrame, useStandIn, type FrameArrangement, type FrameBars } from "../system-frame/fixtures.tsx";
import { apps, items, notesPages, spacesWithItems, unread, withPeople } from "./fixtures.tsx";
import { compared, now, threads, versions } from "./plan/fixtures.tsx";

const pinned = apps.map((app) => app.id);

type Place = "places" | "folder" | "file" | "plan";

const notes = items.find((i) => i.id === "notes") as DocsItem;

interface ScreenProps {
  readonly bars: FrameBars;
  /** One column, or the list beside or over what is chosen (decisions 0128 and 0131). */
  readonly arrangement?: FrameArrangement;
  readonly at: Place;
  /** The plan's panel: its comments or its versions, over the page on an iPhone. */
  readonly panel?: DocPanel | null;
  /** In the versions, the one compared with now. */
  readonly comparing?: string | null;
  /** The keyboard is up, as while the plan is written in. */
  readonly keyboard?: boolean;
  /** Changes to the plan are suggested, which its bar says under the title (decision 0149). */
  readonly suggesting?: boolean;
  /** The folder shown as icons, as its "…" menu chooses (decision 0150). */
  readonly icons?: boolean;
  readonly device?: Device;
}

/** The plan, open: the page, with who else is in it, and the formatting bar at its foot. */
function Plan({ panel: first, comparing: compare, suggesting }: { readonly panel: DocPanel | null; readonly comparing: string | null; readonly suggesting: boolean }): ReactNode {
  const [panel, setPanel] = useState(first);
  const [comparing, setComparing] = useState(compare);
  const [active, setActive] = useState<string | null>(first === "comments" ? "c2" : null);
  const ydoc = useMemo(() => prosemirrorJSONToYDoc(getSchema(documentExtensions()), comparing === null ? now : compared, FIELD), [comparing]);
  const cursors: RemoteCursor[] = [{ person: MAYA, on: "milestones, a board and triage", select: true }].flatMap((c) => {
    const found = findText(now, c.on);
    return found === null ? [] : [{ person: c.person, anchor: c.select ? found.from : found.to, head: found.to }];
  });
  const editor = useDocEditor({
    label: "Release 0.3 plan",
    ydoc,
    editable: comparing === null,
    mode: suggesting ? "suggesting" : "editing",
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
  return (
    <DocLayout
      header={
        <DocHeader
          path={["Platform", "Releases"]}
          onPath={fn()}
          title="Release 0.3 plan"
          menu={null}
          sidebar={false}
          onSidebar={fn()}
          presence={[{ person: MAYA }, { person: JONAS }, { person: LENA }]}
          access="edit"
          mode={suggesting ? "suggesting" : "editing"}
          onMode={fn()}
          comments={threads.length}
          panel={panel}
          onPanel={setPanel}
          onShare={fn()}
          onClose={fn()}
        />
      }
      toolbar={version === undefined ? <DocToolbar editor={editor} onComment={fn()} onImage={fn()} suggesting={suggesting} /> : <CompareBar version={version.name ?? ""} onRestore={fn()} onStop={() => setComparing(null)} />}
      page={<DocPage editor={editor} />}
      panel={
        panel === "comments" ? (
          <CommentsPanel
            items={threads.map((thread) => ({ kind: "comment" as const, thread }))}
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
}

/** The document's own items and "…" menu, as the app gives them (`DocsApp.tsx`, decision 0130). */
const planItems: readonly AppItem[] = [
  { id: "close", title: "Close", run: fn() },
  { id: "share", title: "Share", run: fn() },
  { id: "comments", title: "Comments", run: fn() },
  { id: "versions", title: "Versions", run: fn() },
  { id: "info", title: "Details", run: fn() },
];
const planMenu = (suggesting: boolean): AppMenuItem[] => [
  { id: "suggest", title: "Suggest Changes", checked: suggesting, run: fn() },
  { id: "rename", title: "Rename…", run: fn() },
  { id: "move", title: "Move…", run: fn() },
  { id: "duplicate", title: "Duplicate", run: fn() },
  { id: "star", title: "Unstar", run: fn() },
  { id: "download-pdf", title: "Download as PDF", run: fn() },
  { id: "trash", title: "Move to Trash", run: fn() },
];

/** Docs' levels, as the app gives them to the shell: the places, a folder, then what is open in it. */
function docsView(place: Place, go: (place: Place) => void, plan: ReactNode, suggesting: boolean, icons: boolean): AppView {
  const nav = (
    <DocsNav
      place={{ kind: "folder", id: "releases" }}
      spaces={spacesWithItems}
      expanded={["platform"]}
      onSelect={() => go("folder")}
      onOpen={fn()}
      newMenu={<DocsNewMenu canCreate on={{ onDocument: fn(), onTemplate: fn(), onFolder: fn(), onImport: fn(), onUpload: fn() }} />}
    />
  );
  const openItem = (item: DocsItem): void => go(item.id === "notes" ? "file" : "plan");
  const folder = icons ? <FileIcons items={items} selected={null} onSelect={fn()} onOpen={openItem} /> : <FileStack items={items} onOpen={openItem} onDetails={fn()} />;
  const viewer = <FileViewer item={notes} folder="Releases" onBack={() => go("folder")} preview={{ kind: "pages", urls: notesPages }} app="Microsoft Word" onOpen={fn()} onDownload={fn()} onShare={fn()} />;
  const levels: AppLevel[] = [{ id: "places", title: "Docs", content: nav }];
  if (place !== "places") {
    levels.push({
      id: "list.releases",
      title: "Releases",
      content: folder,
      menu: [
        { id: "view-icons", title: "Icons", checked: icons, run: fn() },
        { id: "view-list", title: "List", checked: !icons, run: fn() },
        { id: "new-folder", title: "New Folder", run: fn() },
        {
          id: "upload",
          title: "Upload",
          items: [
            { id: "upload-photos", title: "Photo Library", run: fn() },
            { id: "upload-camera", title: "Take Photo", run: fn() },
            { id: "upload-file", title: "Choose File", run: fn() },
          ],
        },
        { id: "import", title: "Import…", run: fn() },
      ],
    });
  }
  if (place === "file") levels.push({ id: "open.notes", title: notes.name, content: viewer, task: true, items: [{ id: "share", title: "Share", run: fn() }, { id: "info", title: "Details", run: fn() }] });
  if (place === "plan") levels.push({ id: "open.plan", title: "Release 0.3 plan", subtitle: suggesting ? "Suggesting" : "", content: plan, task: true, items: planItems, menu: planMenu(suggesting) });
  return {
    title: levels.at(-1)?.title ?? "Docs",
    content: place === "places" ? nav : place === "folder" ? folder : place === "file" ? viewer : plan,
    levels: {
      levels,
      back: (depth, keepsChosen) => {
        if (depth < 2) go("places");
        else if (!keepsChosen) go("folder");
      },
      location: place,
      go: (to) => go(to === "plan" || to === "file" || to === "places" ? to : "folder"),
      nothing: "Nothing chosen",
      create: { title: "New Document", kind: "compose", run: fn() },
    },
  };
}

/** One page of the app: the main one, or in two columns the detail column's. */
function Page({ chrome, role, columns, device, docs }: { readonly chrome: SystemChrome; readonly role: "main" | "detail"; readonly columns: 1 | 2; readonly device: Device; readonly docs: AppView }): ReactNode {
  const [state, dispatch] = useShellState(pinned, ["docs"]);
  const system = useMemo(() => ({ chrome, counts: unread, columns, role }), [chrome, columns, role]);
  const renderApp = (app: ShellApp): AppView => (app.id === "docs" ? docs : renderSampleApp(app));
  return <Shell apps={apps} state={state} onAction={dispatch} switcher={{ ...sampleSwitcher, onSwitch: fn(), onAdd: fn(), onRemove: fn() }} device={device} system={system} onAsk={fn()} renderApp={renderApp} />;
}

function Screen({ bars, arrangement = "one", at, panel = null, comparing = null, keyboard = false, suggesting = false, icons = false, device = "iphone" }: ScreenProps): ReactNode {
  const standIn = useStandIn();
  const detailStandIn = useStandIn();
  const [place, setPlace] = useState<Place>(at);
  const docs = docsView(place, setPlace, <Plan panel={panel} comparing={comparing} suggesting={suggesting} />, suggesting, icons);
  const two = arrangement !== "one";
  return (
    <SystemFrame
      standIn={standIn}
      bars={bars}
      arrangement={arrangement}
      apps={apps}
      keyboard={keyboard}
      {...(two ? { detail: <Page chrome={detailStandIn.chrome} role="detail" columns={2} device={device} docs={docs} /> } : {})}
    >
      <Page chrome={standIn.chrome} role="main" columns={two ? 2 : 1} device={device} docs={docs} />
    </SystemFrame>
  );
}

const meta = {
  title: "Mockups/iOS Docs",
  component: Screen,
  decorators: [withPeople],
  parameters: { frame: false, sizeClasses: ["iphone"], playSize: "iphone", everyMode: true },
  args: { bars: "bottom", at: "folder" },
} satisfies Meta<typeof Screen>;

export default meta;

/** Two columns are two pages, each a web view of its own in the app (decision 0128). */
const twoPages = {
  pagesInOne: true,
  a11y: { config: { rules: [{ id: "landmark-no-duplicate-main", enabled: false }, { id: "landmark-unique", enabled: false }] } },
} as const;
type Story = StoryObj<typeof meta>;

/** Docs' first screen: the person's files, the spaces and their folders, as iOS's list. */
export const Places: Story = {
  args: { at: "places" },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("listbox", { name: "Spaces" })).toBeVisible();
  },
};

/**
 * A folder, as the Files app draws one: a row for each item with its name, and under it when it
 * changed and whose it is, or its size. New Folder, Upload and Import are in the bar's "…".
 */
export const Folder: Story = {
  play: async ({ canvas }) => {
    await expect(await canvas.findByText("Release 0.3 plan")).toBeVisible();
    await expect(await canvas.findByRole("button", { name: "More" })).toBeVisible();
  },
};

/** The folder as icons, chosen in its "…" menu as in the Files app; a tap opens (decision 0150). */
export const FolderAsIcons: Story = {
  args: { icons: true },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("listbox", { name: "Documents and files" })).toBeVisible();
    await expect(canvas.getByRole("option", { name: /Release 0.3 plan/ })).toBeVisible();
  },
};

/** A Word file in the viewer: its pages, and opening it in Word; Share and Details in the system's bar. */
export const AFile: Story = {
  args: { at: "file" },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("button", { name: "Share" })).toBeVisible();
  },
};

/**
 * The plan, being written in with the keyboard up: the page ends at the keyboard, and the
 * formatting bar is docked over it. Maya's selection is in the list; who else is here, and how
 * the person is changing it, at the top. Share, Comments, Versions and Details are in the
 * system's bar, with the rest in its "…" (decision 0130).
 */
export const EditingWithTheKeyboard: Story = {
  args: { at: "plan", keyboard: true },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("textbox", { name: "Release 0.3 plan" })).toBeInTheDocument();
    await expect(canvas.getByRole("toolbar", { name: "Formatting" })).toBeVisible();
  },
};

/**
 * Undo and Redo lead the formatting bar, and the paragraph's style opens the styles in a row
 * under it: choosing one keeps the text's focus, so the keyboard stays up (decision 0149).
 */
export const ChoosingAStyle: Story = {
  args: { at: "plan", keyboard: true },
  play: async ({ canvas }) => {
    const page = await canvas.findByRole("textbox", { name: "Release 0.3 plan" });
    const bar = canvas.getByRole("toolbar", { name: "Formatting" });
    await expect(within(bar).getByRole("button", { name: "Undo" })).toBeDisabled();
    await expect(within(bar).getByRole("button", { name: "Redo" })).toBeDisabled();
    await userEvent.click(page);
    await userEvent.click(within(bar).getByRole("button", { name: /^Paragraph style/ }));
    const styles = canvas.getByRole("toolbar", { name: "Paragraph style" });
    await userEvent.click(within(styles).getByRole("button", { name: "Heading" }));
    await expect(page).toHaveFocus();
    await expect(canvas.queryByRole("toolbar", { name: "Paragraph style" })).toBeNull();
    await expect(within(bar).getByRole("button", { name: /^Paragraph style/ })).toHaveTextContent("Heading");
    await expect(within(bar).getByRole("button", { name: "Undo" })).toBeEnabled();
    await userEvent.click(within(bar).getByRole("button", { name: "Undo" }));
    await expect(within(bar).getByRole("button", { name: /^Paragraph style/ })).not.toHaveTextContent("Heading");
    await expect(page).toHaveFocus();
    // Shown again open, for its picture.
    await userEvent.click(within(bar).getByRole("button", { name: /^Paragraph style/ }));
  },
};

/**
 * Suggesting: the bar says so under the title, and Suggest Changes is ticked in its "…"; the
 * page has no Editing and Suggesting of its own (decision 0149).
 */
export const Suggesting: Story = {
  args: { at: "plan", keyboard: true, suggesting: true },
  play: async ({ canvas }) => {
    await expect(await canvas.findByText("Suggesting")).toBeVisible();
    await expect(canvas.queryByRole("radiogroup", { name: "How you change it" })).toBeNull();
    await expect(within(canvas.getByRole("toolbar", { name: "Formatting" })).getByRole("button", { name: "Undo" })).toBeInTheDocument();
  },
};

/** Opening the plan from the folder, and back. */
export const OpeningAndBack: Story = {
  parameters: { screenshots: false },
  play: async ({ canvas }) => {
    await userEvent.click(await canvas.findByText("Release 0.3 plan"));
    await expect(await canvas.findByRole("textbox", { name: "Release 0.3 plan" })).toBeInTheDocument();
    await userEvent.click(await canvas.findByRole("button", { name: "Back to Releases" }));
    await waitFor(() => expect(canvas.queryByRole("textbox", { name: "Release 0.3 plan" })).toBeNull());
  },
};

/** The plan's comments: on an iPhone they take the page's width until closed (decision 0130). */
export const Comments: Story = {
  args: { at: "plan", panel: "comments" },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("region", { name: "Comments" })).toBeVisible();
  },
};

/** The plan's versions, with "Sent to the team" compared with now, ready to restore. */
export const Versions: Story = {
  args: { at: "plan", panel: "versions", comparing: "v3" },
  play: async ({ canvas }) => {
    await expect(await canvas.findByText("Comparing “Sent to the team” with now.")).toBeInTheDocument();
  },
};

/** The iPhone Duo closed: the folder, with the system's bars down the trailing side. */
export const DuoClosedFolder: Story = {
  args: { bars: "side" },
  parameters: { sizeClasses: ["duo-closed"], playSize: "duo-closed" },
  play: async ({ canvas }) => {
    await expect(await canvas.findByText("Release 0.3 plan")).toBeVisible();
  },
};

/** The Duo upright, writing with the keyboard up: the plan at the whole width, the list away. */
export const DuoOpenWriting: Story = {
  args: { arrangement: "over", at: "plan", keyboard: true },
  parameters: { ...twoPages, sizeClasses: ["duo-open"], playSize: "duo-open" },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("textbox", { name: "Release 0.3 plan" })).toBeInTheDocument();
  },
};

/** The Duo opened like a book: the folder beside the plan, with its comments beside the page. */
export const DuoSideways: Story = {
  args: { bars: "side", arrangement: "beside", at: "plan", panel: "comments" },
  parameters: { ...twoPages, sizeClasses: ["duo-sideways"], playSize: "duo-sideways" },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("region", { name: "Comments" })).toBeVisible();
  },
};

/** The iPad on its side: the folder beside the plan, and the comments beside the page. */
export const IPadLandscape: Story = {
  args: { bars: "top", arrangement: "beside", at: "plan", panel: "comments", device: "ipad" },
  parameters: { ...twoPages, sizeClasses: ["ipad-landscape"], playSize: "ipad-landscape" },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("region", { name: "Comments" })).toBeVisible();
  },
};

/** The iPad upright, writing with the keyboard up. */
export const IPadWriting: Story = {
  args: { bars: "top", arrangement: "over", at: "plan", keyboard: true, device: "ipad" },
  parameters: { ...twoPages, sizeClasses: ["ipad"], playSize: "ipad" },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("textbox", { name: "Release 0.3 plan" })).toBeInTheDocument();
  },
};
