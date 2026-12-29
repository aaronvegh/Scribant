/**
 * The Phase 2 mockup of Docs' file browser (plan step 2, decision 0093; spec 8.4, 4.10), after
 * `focus-docs-file-manager.png`: a folder with a document chosen, a design file's versions with
 * it checked out and just saved in its app, and the sharing sheet. The whole window from the real
 * shell, with the browser's parts as first drafts. Invented people and files, at Chat's fixed time.
 */

import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState, type ReactNode } from "react";
import { expect, fn, within } from "storybook/test";

import { JONAS, LENA, MAYA, PRIYA, SAM, people } from "../chat/fixtures.tsx";
import { DocsLayout, DocsNav, DocsNewMenu, FileColumns, FileDetail, FileFilters, FileIcons, FileListPane, FileTable, FileViewer, SavedPrompt, ShareSheet, type FileFilter } from "../docs/Files.tsx";
import type { AccessEntry, DocsItem, DocsPlace, FileVersion, FileView } from "../docs/types.ts";
import { at, BANNER_DESIGN, items, layoutOf, MockWindow, notesPages, platformFolders, sized, spaces, usePhoneScreens, withPeople, type PhoneScreen } from "./fixtures.tsx";
import type { Device } from "../shell/types.ts";

const bannerVersions: readonly FileVersion[] = [
  { id: "bv4", number: 4, by: SAM, at: at(13, 58), size: 48_200_000 },
  { id: "bv3", number: 3, by: PRIYA, at: at(16, 30, -1), size: 47_900_000 },
  { id: "bv2", number: 2, by: PRIYA, at: at(11, 5, -4), size: 45_100_000 },
  { id: "bv1", number: 1, by: PRIYA, at: at(15, 45, -8), size: 39_800_000 },
];

const planAccess: readonly AccessEntry[] = [
  { id: "a1", who: { kind: "person", id: MAYA }, role: "owner", source: { kind: "implicit", reason: "owner" } },
  { id: "a2", who: { kind: "group", id: "g-Platform", name: "Platform", members: 12 }, role: "editor", source: { kind: "inherited", from: "Platform", fromKind: "space" } },
  { id: "a3", who: { kind: "group", id: "g-Release managers", name: "Release managers", members: 3 }, role: "manager", source: { kind: "inherited", from: "Releases", fromKind: "folder" } },
  { id: "a4", who: { kind: "person", id: LENA }, role: "commenter", source: { kind: "direct", by: MAYA, until: null } },
  { id: "a5", who: { kind: "group", id: "g-Finance", name: "Finance", members: 4 }, role: "viewer", source: { kind: "direct", by: MAYA, until: at(23, 59, 43) } },
];

const notesVersions: readonly FileVersion[] = [
  { id: "nv2", number: 2, by: LENA, at: at(10, 5), size: 86_000 },
  { id: "nv1", number: 1, by: LENA, at: at(16, 40, -2), size: 71_000 },
];

const bannerAccess: readonly AccessEntry[] = [
  { id: "b1", who: { kind: "person", id: PRIYA }, role: "owner", source: { kind: "implicit", reason: "owner" } },
  { id: "b2", who: { kind: "group", id: "g-Platform", name: "Platform", members: 12 }, role: "editor", source: { kind: "inherited", from: "Platform", fromKind: "space" } },
];

const candidates = [...people.map((p) => ({ id: p.id, name: p.name })), { id: "g-design", name: "Everyone in Design" }, { id: "g-support", name: "Everyone in Support" }];

const handlers = { onOpen: fn(), onOpenInApp: fn(), onCopyLink: fn(), onCheckOut: fn(), onCheckIn: fn(), onRestore: fn(), onShare: fn() };

const apps: Readonly<Record<string, string>> = {
  banner: "Affinity Designer",
  bannerpng: "Preview",
  board: "Preview",
  notes: "Microsoft Word",
  kickoff: "Keynote",
  latency: "Preview",
  checklist: "Numbers",
  video: "QuickTime Player",
};

interface WindowProps {
  readonly chosen: string;
  readonly view?: FileView;
  readonly sharing?: boolean;
  readonly saved?: boolean;
  /** The file shown in the viewer, if one is open. */
  readonly viewing?: boolean;
  readonly device?: Device;
  readonly platform?: Device;
  readonly screen?: PhoneScreen;
}

function FilesWindow({ chosen: startChosen, view: startView = "list", sharing = false, saved = false, viewing: startViewing = false, device = "mac", platform, screen = "chosen" }: WindowProps): ReactNode {
  const screens = usePhoneScreens(device, screen, "Docs", "Releases", { placesTitled: true, listTitled: true, ownBack: startViewing });
  const [place, setPlace] = useState<DocsPlace>({ kind: "folder", id: "releases" });
  const [chosen, setChosen] = useState(startChosen);
  const [view, setView] = useState<FileView>(startView);
  const [viewing, setViewing] = useState(startViewing);
  const [share, setShare] = useState(sharing);
  const [inherits, setInherits] = useState(true);
  const [filter, setFilter] = useState<FileFilter>("all");
  const [search, setSearch] = useState("");
  const open = items.find((i) => i.id === chosen);
  const newMenu = <DocsNewMenu canCreate on={{ onDocument: fn(), onTemplate: fn(), onFolder: fn(), onImport: fn(), onUpload: fn() }} />;
  const nav = <DocsNav place={place} spaces={spaces} expanded={["platform", "releases"]}
      onSelect={(to) => {
        setPlace(to);
        screens.toList();
      }}
      newMenu={newMenu} />;
  const detail = (compact: boolean) =>
    open === undefined ? null : (
      <FileDetail
        item={open}
        where="Platform › Releases"
        canCheckOut
        compact={compact}
        versions={open.id === "banner" ? bannerVersions : open.id === "notes" ? notesVersions : []}
        access={open.id === "banner" ? bannerAccess : planAccess.slice(0, 4)}
        app={apps[open.id] ?? null}
        {...(saved && open.id === "banner" ? { notice: <SavedPrompt name={BANNER_DESIGN} app="Affinity Designer" number={5} onUpload={fn()} onLater={fn()} /> } : {})}
        on={{ ...handlers, onOpen: () => open.kind === "file" && setViewing(true), onShare: () => setShare(true) }}
      />
    );
  const select = (i: DocsItem): void => {
    setChosen(i.id);
    screens.toChosen();
  };
  const viewer =
    open === undefined ? null : (
      <FileViewer
        item={open}
        folder="Releases"
        onBack={() => setViewing(false)}
        preview={open.id === "notes" ? { kind: "pages", urls: notesPages } : open.preview === null ? null : { kind: "pages", urls: [open.preview] }}
        app={apps[open.id] ?? null}
        onOpen={fn()}
        onDownload={fn()}
        onShare={() => setShare(true)}
      />
    );
  const folder = (
    <FileListPane path={["Platform"]} onPath={fn()} title="Releases" search={search} onSearch={setSearch} view={view} onView={setView} onUpload={fn()} filters={<FileFilters filter={filter} onFilter={setFilter} />}>
        {view === "list" && <FileTable items={items} selected={chosen} onSelect={select} />}
        {view === "icons" && <FileIcons items={items} selected={chosen} onSelect={select} />}
        {view === "columns" && (
          <FileColumns
            columns={[
              { id: "platform", label: "Platform", items: platformFolders, selected: "releases" },
              { id: "releases", label: "Releases", items, selected: chosen },
            ]}
            onSelect={(column, i) => column === 1 && select(i)}
            end={detail(false)}
          />
        )}
      </FileListPane>
  );
  // On the iPhone the viewer comes over the folder; elsewhere it takes the folder's place.
  const content = viewing && viewer !== null && !screens.onPhone ? viewer : folder;
  const layout = <DocsLayout nav={nav} list={content} detail={screens.onPhone && viewing ? viewer : view === "columns" && !viewing ? null : detail(viewing)} reading={screens.onPhone && viewing ? true : screens.reading} phone={screens.phone} />;
  return (
    <>
      <MockWindow device={device} {...(platform === undefined ? {} : { platform })} open="docs" view={{ title: viewing && open !== undefined ? open.name : "Releases", navigator: nav, ownBar: true, content: layout }} />
      {open !== undefined && (
        <ShareSheet
          isOpen={share}
          onOpenChange={setShare}
          item={open}
          access={planAccess}
          parent="Releases"
          inherits={inherits}
          canShare
          canManage
          onAdd={fn()}
          candidates={candidates}
          onInherit={setInherits}
          onRole={fn()}
          onRemove={fn()}
          onCopyLink={fn()}
        />
      )}
    </>
  );
}

const meta = {
  title: "Mockups/Docs files",
  decorators: [withPeople],
  // The page's own shell, which iOS never draws (decision 0126): Dynamic Type's 200% is checked
  // in the system shell's stories, which are what iOS shows (decision 0155).
  parameters: { frame: false, largeText: false, sizeClasses: ["mac"], everyMode: true },
} satisfies Meta;

export default meta;
type Story = StoryObj<typeof meta>;

/** Releases, with the plan chosen: Maya is editing it. A video is checked out by Priya. */
export const Folder: Story = {
  render: () => <FilesWindow chosen="plan" />,
  play: async ({ canvas }) => {
    const detail = canvas.getByRole("region", { name: "Release 0.3 plan" });
    await expect(within(detail).getByRole("button", { name: "Open" })).toBeInTheDocument();
    await expect(within(detail).queryByRole("button", { name: "Open beside" })).toBeNull();
    await expect(canvas.getByText("Checked out by Priya Nair")).toBeInTheDocument();
  },
};

/** The same folder as icons: each file's thumbnail from the preview converter, whatever made it. */
export const Icons: Story = {
  render: () => <FilesWindow chosen="notes" view="icons" />,
  play: async ({ canvas }) => {
    const grid = canvas.getByRole("listbox", { name: "Documents and files" });
    await expect(within(grid).getByRole("option", { name: "Release notes for customers.docx" })).toHaveAttribute("aria-selected", "true");
    await expect(canvas.getByRole("radio", { name: "as Icons" })).toBeChecked();
  },
};

/** As columns, as in the Finder: Platform, then Releases, then the chosen file with its details. */
export const Columns: Story = {
  render: () => <FilesWindow chosen="board" view="columns" />,
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("listbox", { name: "Platform" })).toBeInTheDocument();
    await expect(canvas.getByRole("region", { name: "Issues board.png" })).toBeInTheDocument();
  },
};

/** A Word document in the viewer: its pages as the converter made them, and opening it in Word. */
export const Viewer: Story = {
  render: () => <FilesWindow chosen="notes" viewing />,
  play: async ({ canvas }) => {
    const viewer = canvas.getByRole("region", { name: "Release notes for customers.docx" });
    await expect(within(viewer).getByRole("img", { name: "Page 2 of 2" })).toBeInTheDocument();
    await expect(within(viewer).getByRole("button", { name: "Open in Microsoft Word" })).toBeInTheDocument();
  },
};

/** A design file Sam has checked out and just saved in its app: Scribant offers to upload it as version 5. */
export const CheckedOut: Story = {
  render: () => <FilesWindow chosen="banner" saved />,
  play: async ({ canvas }) => {
    const detail = canvas.getByRole("region", { name: BANNER_DESIGN });
    await expect(within(detail).getByText("Version 4 · current")).toBeInTheDocument();
    await expect(within(detail).getAllByRole("button", { name: "Restore" })).toHaveLength(3);
  },
};

/** Sharing the plan: who has access, and whether from the space, the folder, ownership or a share. */
export const Sharing: Story = {
  render: () => <FilesWindow chosen="plan" sharing />,
  play: async () => {
    const sheet = within(document.body).getByRole("dialog", { name: "Share “Release 0.3 plan”" });
    await expect(within(sheet).getByText("From the folder Releases")).toBeInTheDocument();
    await expect(within(sheet).getByRole("switch", { name: "Get access from Releases" })).toBeChecked();
  },
};
