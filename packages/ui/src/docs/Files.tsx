/**
 * The Docs app's file browser, after `focus-docs-file-manager.png` (Phase 2 steps 12 and 14; spec
 * 8.4): the spaces and folders, a folder's documents and files, the item chosen with its versions
 * and check-out, and the sharing sheet with where each person's access comes from (spec 4.10).
 *
 * Made from the mockup's drafts (decision 0093); the app gives them the bridge's data.
 */

import {
  ChevronLeft,
  ChevronRight,
  FilePlus,
  FileInput,
  FolderPlus,
  LayoutTemplate,
  Clock,
  Columns3,
  Copy,
  Download,
  FileText,
  Folder,
  Info,
  LayoutGrid,
  List,
  Play,
  HardDrive,
  Layers,
  Lock,
  PanelRight,
  Plus,
  Star,
  Search,
  Upload,
  Users,
  X,
} from "lucide-react";
import { createContext, useContext, useEffect, useId, useRef, useState, type MouseEvent as ReactMouseEvent, type ReactNode } from "react";
import { Button as AriaButton, GridList, GridListItem, ListBox, ListBoxItem, ToggleButton, ToggleButtonGroup, type SortDescriptor } from "react-aria-components";

import { fileIcon, useFileSize } from "../attachments/Attachments.tsx";
import { Avatar } from "../avatar/Avatar.tsx";
import { Banner } from "../banner/Banner.tsx";
import { Button } from "../button/Button.tsx";
import { FilterChip } from "../chip/FilterChip.tsx";
import { useChat } from "../chat/environment.tsx";
import { ComboBox } from "../combo-box/ComboBox.tsx";
import { Sheet } from "../dialog/Dialog.tsx";
import { useStrings } from "../l10n/Strings.tsx";
import { useMailWords } from "../mail/words.ts";
import { ContextMenu, Menu, MenuItem, MenuSeparator, MenuTrigger, type Point } from "../menu/Menu.tsx";
import { usePressMenu } from "../menu/PressMenu.tsx";
import { Option } from "../option-list/OptionList.tsx";
import { SearchField } from "../search-field/SearchField.tsx";
import { Select } from "../select/Select.tsx";
import { useBeside, useColumn, useStacked } from "../shell/Column.tsx";
import { PaneStack, type PhonePanes } from "../shell/Stack.tsx";
import { Switch } from "../switch/Switch.tsx";
import {
  Table,
  TableBody,
  TableCell,
  TableColumn,
  TableHeader,
  TableRow,
} from "../table/Table.tsx";
import { Tooltip } from "../tooltip/Tooltip.tsx";
import { Tree, TreeItem } from "../tree/Tree.tsx";
import type {
  AccessEntry,
  DocsFolder,
  DocsItem,
  DocsPlace,
  FileVersion,
  FileView,
  Role,
  ItemUpload,
} from "./types.ts";

import "../chat/conversation-nav.css";
import "./files.css";

const NarrowContext = createContext(false);

/** Whether the browser is in a narrow column, showing one part at a time. */
export function useDocsNarrow(): boolean {
  const stacked = useStacked();
  return useContext(NarrowContext) || stacked;
}

export interface DocsLayoutProps {
  readonly nav: ReactNode;
  readonly list: ReactNode;
  /** The item chosen; null where the view shows it itself, as columns do. */
  readonly detail: ReactNode;
  /** Whether an item is chosen: in a narrow column it then takes the list's place. */
  readonly reading: boolean;
  /** On the iPhone: the three as screens, each over the one before (decision 0120). */
  readonly phone?: PhonePanes;
}

/** In a wide column, the spaces, a folder and the item chosen; in a narrow one, one at a time. */
export function DocsLayout({
  nav,
  list,
  detail,
  reading,
  phone,
}: DocsLayoutProps): ReactNode {
  const { narrow, pair, phone: onPhone } = useColumn();
  if (onPhone && phone !== undefined) {
    return (
      <NarrowContext.Provider value>
        <PaneStack nav={nav} list={list} detail={detail} reading={reading} phone={phone} />
      </NarrowContext.Provider>
    );
  }
  if (pair) {
    // Two panes: the folder beside the item chosen, with the spaces in the column's title.
    return (
      <div className="cl-files cl-files-pair" data-detail={detail !== null || undefined}>
        <div className="cl-files-list">{list}</div>
        {detail !== null && <div className="cl-files-detail">{detail}</div>}
      </div>
    );
  }
  if (narrow) {
    return (
      <NarrowContext.Provider value>
        <div className="cl-files cl-files-narrow">
          {reading ? detail : list}
        </div>
      </NarrowContext.Provider>
    );
  }
  return (
    <div className="cl-files" data-detail={detail !== null || undefined}>
      <div className="cl-files-nav">{nav}</div>
      <div className="cl-files-list">{list}</div>
      {detail !== null && <div className="cl-files-detail">{detail}</div>}
    </div>
  );
}

export interface DocsNavProps {
  readonly place: DocsPlace;
  readonly spaces: readonly DocsFolder[];
  /** The folders shown open in the tree. */
  readonly expanded: readonly string[];
  readonly onSelect: (place: DocsPlace) => void;
  /** The New button and its menu: `DocsNewMenu`. */
  readonly newMenu: ReactNode;
  /** The document or file open beside the tree, chosen in it. */
  readonly open?: string;
  /** A document or file was chosen in the tree. */
  readonly onOpen?: (id: string) => void;
}

function folderItems(folders: readonly DocsFolder[], templates: string): ReactNode {
  return folders.map((f) => (
    <TreeItem
      key={f.id}
      id={f.id}
      title={f.kind === "templates" ? templates : f.name}
      icon={f.kind === "space" ? Layers : f.kind === "templates" ? LayoutTemplate : f.kind === "myFiles" ? HardDrive : Folder}
    >
      {folderItems(f.children, templates)}
      {(f.items ?? []).map((item) => (
        <TreeItem
          key={item.id}
          id={item.id}
          title={item.name}
          icon={item.kind === "doc" ? FileText : fileIcon(item.mediaType)}
        />
      ))}
    </TreeItem>
  ));
}

function treeItemIds(folders: readonly DocsFolder[]): Set<string> {
  const ids = new Set<string>();
  for (const f of folders) {
    for (const item of f.items ?? []) ids.add(item.id);
    for (const id of treeItemIds(f.children)) ids.add(id);
  }
  return ids;
}

export function DocsNav({
  place,
  spaces,
  expanded,
  onSelect,
  newMenu,
  open,
  onOpen,
}: DocsNavProps): ReactNode {
  const t = useStrings();
  const stacked = useStacked();
  const spacesId = useId();
  const lists: readonly [
    Exclude<DocsPlace, { kind: "folder" }>["kind"],
    typeof Clock,
    string,
  ][] = [
    ["recent", Clock, t("files-recent")],
    ["starred", Star, t("files-starred")],
    ["shared", Users, t("files-shared")],
    ["mine", HardDrive, t("files-mine")],
  ];
  return (
    <nav className="cl-nav cl-files-nav-pane" aria-label={t("files-nav")}>
      <div className="cl-files-nav-top">
        {/* In iOS's stack the system's bar names the screen (decision 0127). */}
        <span className="cl-files-nav-title" hidden={stacked}>{t("files-title")}</span>
        {newMenu}
      </div>
      <div className="cl-files-lists">
        <ListBox
          className="cl-nav-list"
          aria-label={t("files-lists")}
          selectionMode="single"
          // In iOS's stack the place chosen is the screen over this one, and no row stays chosen: a tap
          // on any, the last one too, opens it (decision 0127).
          selectedKeys={place.kind === "folder" || stacked ? [] : [place.kind]}
          onSelectionChange={(keys) => {
            if (keys === "all") return;
            const [key] = keys;
            const found = lists.find(([kind]) => kind === key);
            if (found !== undefined) onSelect({ kind: found[0] });
          }}
        >
          {lists.map(([kind, Icon, name]) => (
            <ListBoxItem
              key={kind}
              id={kind}
              textValue={name}
              className="cl-nav-row"
            >
              <Icon
                className="cl-nav-icon"
                aria-hidden="true"
                focusable="false"
              />
              <span className="cl-nav-name">{name}</span>
              {stacked && <ChevronRight className="cl-files-nav-chevron" aria-hidden="true" focusable="false" />}
            </ListBoxItem>
          ))}
        </ListBox>
      </div>
      <div className="cl-files-tree">
        <h3 className="cl-nav-heading" id={spacesId}>
          {t("files-spaces")}
        </h3>
        {stacked ? (
          // In iOS's stack each space is gone into, as a folder is, a screen of its own: its
          // folders are its screen's rows, not a tree here (decision 0130).
          <ListBox
            className="cl-nav-list"
            aria-labelledby={spacesId}
            selectionMode="single"
            selectedKeys={[]}
            onSelectionChange={(keys) => {
              if (keys === "all") return;
              const [key] = keys;
              if (key !== undefined) onSelect({ kind: "folder", id: String(key) });
            }}
          >
            {spaces.map((space) => (
              <ListBoxItem key={space.id} id={space.id} textValue={space.name} className="cl-nav-row">
                <Layers className="cl-nav-icon" aria-hidden="true" focusable="false" />
                <span className="cl-nav-name">{space.name}</span>
                <ChevronRight className="cl-files-nav-chevron" aria-hidden="true" focusable="false" />
              </ListBoxItem>
            ))}
          </ListBox>
        ) : (
        <Tree
          aria-labelledby={spacesId}
          selectionMode="single"
          selectedKeys={open !== undefined ? [open] : place.kind === "folder" ? [place.id] : []}
          defaultExpandedKeys={expanded}
          onSelectionChange={(keys) => {
            if (keys === "all") return;
            const [key] = keys;
            if (key === undefined) return;
            if (treeItemIds(spaces).has(String(key))) onOpen?.(String(key));
            else onSelect({ kind: "folder", id: String(key) });
          }}
        >
          {folderItems(spaces, t("files-templates"))}
        </Tree>
        )}
      </div>
    </nav>
  );
}

export interface DocsNewHandlers {
  readonly onDocument: () => void;
  readonly onTemplate: () => void;
  readonly onFolder: () => void;
  readonly onImport: () => void;
  readonly onUpload: () => void;
}

/**
 * New: a document, one from a template, a folder, a Markdown or Word file imported, or files
 * uploaded, into the place shown. Disabled where nothing can be made, as in Recent.
 */
export function DocsNewMenu({ canCreate, on }: { readonly canCreate: boolean; readonly on: DocsNewHandlers }): ReactNode {
  const t = useStrings();
  return (
    <MenuTrigger>
      <Button variant="primary" icon={Plus} isDisabled={!canCreate}>
        {t("files-new")}
      </Button>
      <Menu aria-label={t("files-new")}>
        <MenuItem icon={FilePlus} shortcut="Meta+N" onAction={on.onDocument}>
          {t("files-new-document")}
        </MenuItem>
        <MenuItem icon={LayoutTemplate} onAction={on.onTemplate}>
          {t("files-new-from-template")}
        </MenuItem>
        <MenuItem icon={FolderPlus} shortcut="Shift+Meta+N" onAction={on.onFolder}>
          {t("files-new-folder")}
        </MenuItem>
        <MenuSeparator />
        <MenuItem icon={FileInput} onAction={on.onImport}>
          {t("files-import")}
        </MenuItem>
        <MenuItem icon={Upload} onAction={on.onUpload}>
          {t("files-upload")}
        </MenuItem>
      </Menu>
    </MenuTrigger>
  );
}

export interface FileListPaneProps {
  /** The folders above this one, outermost first. */
  readonly path: readonly string[];
  /** One of them was chosen, by its place in `path`. */
  readonly onPath?: (index: number) => void;
  readonly title: string;
  readonly filters: ReactNode;
  /** What the list is narrowed to, by name. */
  readonly search: string;
  readonly onSearch: (text: string) => void;
  readonly view: FileView;
  readonly onView: (view: FileView) => void;
  /** Uploads into the folder shown; none where nothing can be uploaded. */
  readonly onUpload?: () => void;
  /** Something to say above the items: being offline, or a drop over the list. */
  readonly notice?: ReactNode;
  /** A click on the empty part of the list, on none of its items: chooses nothing. */
  readonly onBlank?: () => void;
  readonly children: ReactNode;
}

const VIEWS: readonly [FileView, typeof List][] = [
  ["list", List],
  ["icons", LayoutGrid],
  ["columns", Columns3],
];

/** List, Icons or Columns, as the Finder's toolbar chooses them. */
export function FileViewSwitch({ view, onView }: { readonly view: FileView; readonly onView: (view: FileView) => void }): ReactNode {
  const t = useStrings();
  const label = (v: FileView): string => (v === "list" ? t("files-view-list") : v === "icons" ? t("files-view-icons") : t("files-view-columns"));
  return (
    <ToggleButtonGroup
      className="cl-files-views"
      aria-label={t("files-view")}
      selectionMode="single"
      disallowEmptySelection
      selectedKeys={[view]}
      onSelectionChange={(keys) => {
        const found = VIEWS.find(([v]) => keys.has(v));
        if (found !== undefined) onView(found[0]);
      }}
    >
      {VIEWS.map(([v, Icon]) => (
        <Tooltip key={v} content={label(v)}>
          <ToggleButton id={v} className="cl-files-view" aria-label={label(v)}>
            <Icon className="cl-files-view-icon" aria-hidden="true" focusable="false" />
          </ToggleButton>
        </Tooltip>
      ))}
    </ToggleButtonGroup>
  );
}

export function FileListPane({
  path,
  onPath,
  title,
  filters,
  search,
  onSearch,
  view,
  onView,
  onUpload,
  notice,
  onBlank,
  children,
}: FileListPaneProps): ReactNode {
  const t = useStrings();
  const stacked = useStacked();
  // In a narrow pane the search field is a button, until it is pressed: the field then takes
  // the place of the view switch and Upload while it is used, or holds something. In the
  // narrowest, Upload is its icon alone (files.css).
  const [searching, setSearching] = useState(false);
  const heading = useRef<HTMLDivElement>(null);
  const wasSearching = useRef(false);
  useEffect(() => {
    const within = heading.current;
    if (within === null || searching === wasSearching.current) return;
    wasSearching.current = searching;
    if (searching) {
      within.querySelector<HTMLInputElement>(".cl-files-list-search input")?.focus();
    } else if (document.activeElement === null || document.activeElement === document.body || within.contains(document.activeElement)) {
      // Closed from the keyboard: focus goes back to the button that opened it, if it shows.
      within.querySelector<HTMLButtonElement>(".cl-files-list-search-open button")?.focus();
    }
  }, [searching]);
  const searchLabel = t("files-search", { folder: title });
  return (
    <section className="cl-files-list-pane" aria-label={title}>
      <div className="cl-files-list-top">
        {path.length > 0 && (
          <nav className="cl-files-path" aria-label={t("files-path")}>
            {path.map((step, i) => (
              <span key={`${String(i)}-${step}`} className="cl-files-path-part">
                {onPath === undefined ? (
                  step
                ) : (
                  <button type="button" className="cl-files-path-step" onClick={() => onPath(i)}>
                    {step}
                  </button>
                )}
                <span aria-hidden="true">›</span>
              </span>
            ))}
          </nav>
        )}
        <div ref={heading} className="cl-files-list-heading" data-searching={searching || search !== "" || undefined}>
          {/* In iOS's stack the system's bar is titled with it. */}
          <h2 className="cl-files-list-title" hidden={stacked}>
            {title}
          </h2>
          <div className="cl-files-list-search">
            <SearchField
              label={searchLabel}
              hideLabel
              placeholder={searchLabel}
              value={search}
              onChange={onSearch}
              onBlur={() => {
                if (search === "") setSearching(false);
              }}
              onKeyDown={(event) => {
                // Escape clears what is written; with nothing written, it puts the field away.
                if (event.key === "Escape" && search === "") setSearching(false);
              }}
            />
          </div>
          <div className="cl-files-list-search-open">
            <Tooltip content={searchLabel}>
              <Button icon={Search} aria-label={searchLabel} onPress={() => setSearching(true)} />
            </Tooltip>
          </div>
          <FileViewSwitch view={view} onView={onView} />
          {onUpload !== undefined && (
            <>
              <div className="cl-files-list-upload">
                <Button icon={Upload} onPress={onUpload}>
                  {t("files-upload")}
                </Button>
              </div>
              {/* In the narrowest pane, by its icon alone, so the title keeps some room. */}
              <div className="cl-files-list-upload-small">
                <Tooltip content={t("files-upload")}>
                  <Button icon={Upload} aria-label={t("files-upload")} onPress={onUpload} />
                </Tooltip>
              </div>
            </>
          )}
        </div>
        <div className="cl-files-filters">{filters}</div>
      </div>
      {notice !== undefined && notice !== null && <div className="cl-files-list-notice">{notice}</div>}
      <div
        className="cl-files-list-body"
        data-view={view}
        onClick={(event) => {
          // On no item, nor on anything of the list's own to press, such as a column's heading.
          if (onBlank === undefined || event.button !== 0 || !(event.target instanceof Element)) return;
          if (event.target.closest("[data-item], [role='columnheader'], .cl-files-column-end, button, a, input") === null) onBlank();
        }}
      >
        {children}
      </div>
    </section>
  );
}

/** Which of a folder's items show: all, the person's own, or those changed this week. */
export type FileFilter = "all" | "mine" | "week";

/** The folder's filters, one chosen at a time. */
export function FileFilters({ filter, onFilter }: { readonly filter: FileFilter; readonly onFilter: (filter: FileFilter) => void }): ReactNode {
  const t = useStrings();
  return (
    <>
      <FilterChip on={filter === "all"} onPress={() => onFilter("all")}>
        {t("files-filter-all")}
      </FilterChip>
      <FilterChip on={filter === "mine"} onPress={() => onFilter("mine")}>
        {t("files-filter-mine")}
      </FilterChip>
      <FilterChip on={filter === "week"} onPress={() => onFilter("week")}>
        {t("files-filter-week")}
      </FilterChip>
    </>
  );
}

/** The items `filter` and `search` keep, for `me` at `now`. */
export function filterItems(items: readonly DocsItem[], filter: FileFilter, search: string, me: string, now: Date): readonly DocsItem[] {
  const text = search.trim().toLocaleLowerCase();
  const weekAgo = now.getTime() - 7 * 24 * 60 * 60 * 1000;
  return items.filter((i) => {
    if (text !== "" && !i.name.toLocaleLowerCase().includes(text)) return false;
    if (filter === "mine") return i.owner === me;
    if (filter === "week") return new Date(i.modified).getTime() >= weekAgo;
    return true;
  });
}

/** Items in the order `sort` asks, folders first as the Finder keeps them. */
export function sortItems(items: readonly DocsItem[], sort: SortDescriptor | null, kindOf: (item: DocsItem) => string): readonly DocsItem[] {
  if (sort === null) return items;
  const sign = sort.direction === "descending" ? -1 : 1;
  const value = (i: DocsItem): string | number => {
    switch (sort.column) {
      case "modified":
        return new Date(i.modified).getTime();
      case "size":
        return i.size ?? -1;
      case "kind":
        return kindOf(i);
      default:
        return i.name.toLocaleLowerCase();
    }
  };
  return [...items].sort((a, b) => {
    if ((a.kind === "folder") !== (b.kind === "folder")) return a.kind === "folder" ? -1 : 1;
    const [x, y] = [value(a), value(b)];
    return (x < y ? -1 : x > y ? 1 : a.name.localeCompare(b.name)) * sign;
  });
}

/** A right-click on an item in `items`, found by its row's `data-item`, at the pointer. */
function itemAt(event: ReactMouseEvent, items: readonly DocsItem[]): DocsItem | null {
  const key = event.target instanceof Element ? event.target.closest("[data-item]")?.getAttribute("data-item") : null;
  return items.find((i) => i.id === key) ?? null;
}

/** The right-click menu over a list of items: chooses the item, and shows its actions. */
function useItemMenu(items: readonly DocsItem[], onSelect: (item: DocsItem) => void, menu: ((item: DocsItem) => ReactNode) | undefined) {
  const t = useStrings();
  const [at, setAt] = useState<{ readonly point: Point; readonly item: DocsItem } | null>(null);
  const onContextMenu = (event: ReactMouseEvent): void => {
    if (menu === undefined) return;
    const item = itemAt(event, items);
    if (item === null) return;
    event.preventDefault();
    onSelect(item);
    setAt({ point: { x: event.clientX, y: event.clientY }, item });
  };
  // Under iOS's shell a long press on an item opens the system's menu with the same items
  // (decision 0133). It leaves the item unchosen, as choosing one opens it.
  const [pressed, setPressed] = useState<DocsItem | null>(null);
  const itemOf = (element: Element): DocsItem | undefined => items.find((i) => i.id === element.getAttribute("data-item"));
  const press = usePressMenu({
    enabled: menu !== undefined,
    find: (target) => {
      const row = target.closest("[data-item]");
      return row !== null && itemOf(row) !== undefined ? row : null;
    },
    onArm: (element) => setPressed(itemOf(element) ?? null),
  });
  const shown =
    menu === undefined ? null : (
      <>
        <ContextMenu at={at?.point ?? null} onClose={() => setAt(null)} aria-label={t("files-item-actions", { name: at?.item.name ?? "" })}>
          {at !== null && menu(at.item)}
        </ContextMenu>
        {pressed !== null && press.read(menu(pressed))}
      </>
    );
  return { onContextMenu, pressProps: press.pressProps, shown };
}

export interface SavedPromptProps {
  readonly name: string;
  readonly app: string;
  /** The version it would become. */
  readonly number: number;
  readonly onUpload: () => void;
  readonly onLater: () => void;
}

/** A file opened from Scribant was saved in its app: offer to upload it as a new version (spec 8.4). */
export function SavedPrompt({
  name,
  app,
  number,
  onUpload,
  onLater,
}: SavedPromptProps): ReactNode {
  const t = useStrings();
  return (
    <Banner
      tone="success"
      icon={Upload}
      title={t("files-saved-title", { name, app })}
      actions={
        <>
          <Button variant="quiet" onPress={onLater}>
            {t("files-saved-later")}
          </Button>
          <Button variant="primary" onPress={onUpload}>
            {t("files-saved-upload")}
          </Button>
        </>
      }
    >
      {t("files-saved-body", { number })}
    </Banner>
  );
}

/** What a row says under an item's name: who is editing it, who has it checked out, its kind and size. */
function useItemLine(withSize = false): (item: DocsItem) => string {
  const t = useStrings();
  const { person, me } = useChat();
  const size = useFileSize();
  return (item) => {
    if (item.kind === "folder")
      return t("files-items", { count: item.items ?? 0 });
    if (item.editing !== null)
      return t("files-editing", { name: person(item.editing).name });
    if (item.checkOut !== null)
      return item.checkOut.by === me
        ? t("files-checked-out-by-you")
        : t("files-checked-out-by", { name: person(item.checkOut.by).name });
    if (item.kind === "doc" || !withSize) return "";
    return item.size === null ? "" : size(item.size);
  };
}

/** What kind of item it is, in words, as the Finder's Kind column says it. */
export function useKindWords(): (item: ViewedFile) => string {
  const t = useStrings();
  return (item) => {
    if (item.kind === "folder") return t("files-kind-folder");
    if (item.kind === "doc") return t("files-kind-doc");
    const type = item.mediaType ?? "";
    if (type === "image/png") return t("files-kind-png");
    if (type.startsWith("image/")) return t("files-kind-image");
    if (type.startsWith("video/")) return t("files-kind-video");
    if (type === "application/pdf") return t("files-kind-pdf");
    if (/wordprocessing|msword/u.test(type)) return t("files-kind-word");
    if (/spreadsheet|excel/u.test(type)) return t("files-kind-sheet");
    if (/presentation|powerpoint/u.test(type)) return t("files-kind-slides");
    if (type === "application/x-affinity-designer") return t("files-kind-affinity");
    return t("files-kind-file");
  };
}

/** An item's thumbnail from the preview converter, or its kind's icon; a video's shows it plays. */
export function FilePreview({ item, size: shown }: { readonly item: ViewedFile; readonly size: "tile" | "large" }): ReactNode {
  const Icon = item.kind === "folder" ? Folder : item.kind === "doc" ? FileText : fileIcon(item.mediaType);
  const paged = item.kind === "doc" || /pdf|wordprocessing|msword/u.test(item.mediaType ?? "");
  return (
    <span className="cl-files-thumb" data-size={shown} data-paged={paged || undefined} aria-hidden="true">
      {item.preview === null ? (
        <Icon className="cl-files-thumb-icon" focusable="false" />
      ) : (
        <img className="cl-files-thumb-image" src={item.preview} alt="" draggable={false} />
      )}
      {item.mediaType?.startsWith("video/") === true && (
        <span className="cl-files-thumb-play">
          <Play focusable="false" />
        </span>
      )}
      {item.checkOut !== null && (
        <span className="cl-files-thumb-lock">
          <Lock focusable="false" />
        </span>
      )}
    </span>
  );
}

export interface FileGridProps {
  readonly items: readonly DocsItem[];
  readonly selected: string | null;
  readonly onSelect: (item: DocsItem) => void;
  /** An item was opened: double-clicked, or Return pressed on it. */
  readonly onOpen?: (item: DocsItem) => void;
  /** What its right-click menu offers: `MenuItem`s. */
  readonly itemMenu?: (item: DocsItem) => ReactNode;
}

/** The Icons view: each item's thumbnail with its name under it. */
export function FileIcons({ items, selected, onSelect, onOpen, itemMenu }: FileGridProps): ReactNode {
  const t = useStrings();
  const line = useItemLine(false);
  const menu = useItemMenu(items, onSelect, itemMenu);
  // In iOS's stack a tap opens what it is on, as in Files (decision 0127).
  const stacked = useStacked();
  // In two columns a tap chooses, and what is chosen shows beside the list; a folder is still
  // a place to go into (decision 0128).
  const beside = useBeside();
  const choose = (item: DocsItem): void => (stacked && onOpen !== undefined && (!beside || item.kind === "folder") ? onOpen : onSelect)(item);
  return (
    <div className="cl-files-frame" onContextMenu={menu.onContextMenu} {...menu.pressProps}>
    <ListBox
      className="cl-files-icons"
      aria-label={t("files-items-label")}
      layout="grid"
      selectionMode="single"
      selectionBehavior="replace"
      selectedKeys={selected === null ? [] : [selected]}
      {...(onOpen === undefined ? {} : { onAction: (key) => {
        const found = items.find((i) => i.id === key);
        if (found !== undefined) onOpen(found);
      } })}
      onSelectionChange={(keys) => {
        if (keys === "all") return;
        const [key] = keys;
        const found = items.find((i) => i.id === key);
        if (found !== undefined) choose(found);
      }}
    >
      {items.map((item) => {
        const sub = line(item);
        return (
          <ListBoxItem key={item.id} id={item.id} textValue={item.name} className="cl-files-tile" data-item={item.id} data-uploading={item.upload !== undefined || undefined}>
            <FilePreview item={item} size="tile" />
            <span className="cl-files-tile-name">{item.name}</span>
            {item.upload !== undefined ? (
              <UploadLine upload={item.upload} name={item.name} retryButton={false} />
            ) : sub !== "" && (
              <span className="cl-files-sub" data-busy={item.editing !== null || item.checkOut !== null || undefined}>
                {sub}
              </span>
            )}
          </ListBoxItem>
        );
      })}
    </ListBox>
    {menu.shown}
    </div>
  );
}

export interface FileColumn {
  readonly id: string;
  /** The folder it lists, for assistive technology. */
  readonly label: string;
  readonly items: readonly DocsItem[];
  readonly selected: string | null;
}

/** The Columns view: each folder beside the one it is in, and the item chosen at the end. */
export function FileColumns({ columns, onSelect, onOpen, end }: { readonly columns: readonly FileColumn[]; readonly onSelect: (column: number, item: DocsItem) => void; readonly onOpen?: (item: DocsItem) => void; readonly end: ReactNode }): ReactNode {
  return (
    <div className="cl-files-columns">
      {columns.map((column, index) => (
        <ListBox
          key={column.id}
          className="cl-files-column"
          aria-label={column.label}
          selectionMode="single"
          selectionBehavior="replace"
          selectedKeys={column.selected === null ? [] : [column.selected]}
          {...(onOpen === undefined ? {} : { onAction: (key) => {
            const found = column.items.find((i) => i.id === key);
            if (found !== undefined && found.kind !== "folder") onOpen(found);
          } })}
          onSelectionChange={(keys) => {
            if (keys === "all") return;
            const [key] = keys;
            const found = column.items.find((i) => i.id === key);
            if (found !== undefined) onSelect(index, found);
          }}
        >
          {column.items.map((item) => (
            <ListBoxItem key={item.id} id={item.id} textValue={item.name} className="cl-files-column-row" data-item={item.id} data-uploading={item.upload !== undefined || undefined}>
              <ItemIcon item={item} />
              <span className="cl-files-column-name">{item.name}</span>
              {item.upload !== undefined && <UploadLine upload={item.upload} name={item.name} retryButton={false} />}
              {item.kind === "folder" && <ChevronRight className="cl-files-column-chevron" aria-hidden="true" focusable="false" />}
            </ListBoxItem>
          ))}
        </ListBox>
      ))}
      {end !== null && <div className="cl-files-column-end">{end}</div>}
    </div>
  );
}

/** What the viewer shows of a file: the file itself, or the PDF the converter made of it (spec 8.4). */
export type FilePreviewContent =
  | { readonly kind: "image" | "video" | "audio" | "pdf"; readonly url: string }
  /** Pages drawn already, for stories. */
  | { readonly kind: "pages"; readonly urls: readonly string[] };

/** What the viewer shows of a file: a Docs item, or a file attached to a message (decision 0151). */
export type ViewedFile = Pick<DocsItem, "id" | "name" | "kind" | "mediaType" | "size" | "preview" | "checkOut">;

export interface FileViewerProps {
  readonly item: ViewedFile;
  /** The folder it is in, to go back to. */
  readonly folder: string;
  readonly onBack: () => void;
  /** What it shows; none for a file nothing here can show. */
  readonly preview: FilePreviewContent | null;
  /** The app it opens in on this Mac: "Microsoft Word". */
  readonly app: string | null;
  readonly onOpen: () => void;
  /** Saves a copy; none on iOS, where the share sheet's Save to Files does. */
  readonly onDownload?: () => void;
  /** Shares it with people; none for an attachment, which goes with its message. */
  readonly onShare?: () => void;
}

/** A file Scribant stores but does not edit, shown in the viewer: its pages, and opening it in its app. */
export function FileViewer({ item, folder, onBack, preview, app, onOpen, onDownload, onShare }: FileViewerProps): ReactNode {
  const t = useStrings();
  const kindWords = useKindWords();
  const size = useFileSize();
  // In iOS's stack the system's bar goes back (decision 0127).
  const stacked = useStacked();
  return (
    <section className="cl-files-viewer" aria-label={item.name}>
      <header className="cl-files-viewer-top">
        {!stacked && (
          <Button variant="quiet" icon={ChevronLeft} onPress={onBack}>
            {folder}
          </Button>
        )}
        <div className="cl-files-viewer-title">
          <h2 className="cl-files-viewer-name">{item.name}</h2>
          <span className="cl-files-quiet">{item.size === null ? kindWords(item) : t("files-kind-size", { kind: kindWords(item), size: size(item.size) })}</span>
        </div>
        <div className="cl-files-viewer-actions">
          {onDownload !== undefined && (
            <Button icon={Download} onPress={onDownload}>
              {t("files-download")}
            </Button>
          )}
          {onShare !== undefined && (
            <Button icon={Users} onPress={onShare}>
              {t("files-share")}
            </Button>
          )}
          <Button variant="primary" onPress={onOpen}>
            {app === null ? t("files-open") : t("files-open-in", { app })}
          </Button>
        </div>
      </header>
      <div className="cl-files-viewer-pages" role="group" aria-label={t("files-pages")} tabIndex={0} data-kind={preview?.kind}>
        {preview === null ? (
          <div className="cl-files-viewer-none">
            <FilePreview item={item} size="large" />
            <p className="cl-files-note">{app === null ? t("files-no-preview") : t("files-no-preview-app", { app })}</p>
          </div>
        ) : preview.kind === "pages" ? (
          preview.urls.map((page, i) => <img key={page} className="cl-files-viewer-page" src={page} alt={t("files-page", { number: i + 1, count: preview.urls.length })} />)
        ) : preview.kind === "image" ? (
          <img className="cl-files-viewer-page" src={preview.url} alt={item.name} />
        ) : preview.kind === "video" ? (
          <video className="cl-files-viewer-media" src={preview.url} controls aria-label={item.name} />
        ) : preview.kind === "audio" ? (
          <audio className="cl-files-viewer-audio" src={preview.url} controls aria-label={item.name} />
        ) : (
          <iframe className="cl-files-viewer-pdf" src={preview.url} title={item.name} />
        )}
      </div>
    </section>
  );
}

/**
 * Under an uploading item's name: a thin bar of how much has been sent, or, once it has
 * stopped, that it failed, and in a table's row a button to try again (decision 0115). An
 * option in a list holds no button: there, opening the item or its menu tries again.
 */
function UploadLine({ upload, name, retryButton }: { readonly upload: ItemUpload; readonly name: string; readonly retryButton: boolean }): ReactNode {
  const t = useStrings();
  if (upload.failed) {
    return (
      <span className="cl-files-upload" data-failed>
        <span className="cl-files-upload-words">{t("files-upload-failed")}</span>
        {retryButton && upload.retry !== undefined && (
          <button
            type="button"
            className="cl-files-upload-retry"
            aria-label={t("files-upload-retry-named", { name })}
            // Within a row that is chosen by a press: this press is the button's own.
            onPointerDown={(e) => e.stopPropagation()}
            onKeyDown={(e) => e.stopPropagation()}
            onClick={(e) => {
              e.stopPropagation();
              upload.retry?.();
            }}
          >
            {t("files-upload-retry")}
          </button>
        )}
      </span>
    );
  }
  const percent = Math.round(Math.min(1, Math.max(0, upload.progress)) * 100);
  return (
    <span className="cl-files-upload">
      <span
        className="cl-files-upload-bar"
        role="progressbar"
        aria-label={t("files-uploading-named", { name })}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={percent}
      >
        <span className="cl-files-upload-fill" style={{ inlineSize: `${String(percent)}%` }} />
      </span>
    </span>
  );
}

function ItemIcon({ item }: { readonly item: DocsItem }): ReactNode {
  const Icon =
    item.kind === "folder"
      ? Folder
      : item.kind === "doc"
        ? FileText
        : fileIcon(item.mediaType);
  return (
    <span className="cl-files-icon" data-kind={item.kind}>
      <Icon aria-hidden="true" focusable="false" />
    </span>
  );
}

function AccessWords({ item }: { readonly item: DocsItem }): ReactNode {
  const t = useStrings();
  const Icon = item.access.kind === "space" ? Layers : item.access.kind === "shared" ? Users : Lock;
  return (
    <span className="cl-files-access">
      <Icon
        className="cl-files-access-icon"
        aria-hidden="true"
        focusable="false"
      />
      {item.access.kind === "space"
        ? item.access.name
        : item.access.kind === "mine"
          ? t("files-access-mine")
          : item.access.kind === "shared"
            ? t("files-access-shared")
            : t("files-access-restricted")}
    </span>
  );
}

export interface FileStackProps {
  readonly items: readonly DocsItem[];
  /** The items are still being read: the list says nothing of being empty. */
  readonly loading?: boolean;
  /** Above the rows: a drop about to land, being offline. */
  readonly notice?: ReactNode;
  /** A folder is gone into, a document or file opened: each a screen over the list. */
  readonly onOpen: (item: DocsItem) => void;
  /** What is known of an item, as the Mac shows beside the list: a screen over it. */
  readonly onDetails: (item: DocsItem) => void;
}

/**
 * A folder or list in iOS's stack, as the Files app draws one (Aaron, decision 0130): a row for
 * each item with its name and, under it, when it changed and whose it is, or its size. A folder
 * has a chevron and is gone into, a screen of its own; a document or a file opens. Each row's
 * Details button shows what the Mac shows of it beside the list.
 */
export function FileStack({ items, loading = false, notice, onOpen, onDetails }: FileStackProps): ReactNode {
  const t = useStrings();
  const { person, now } = useChat();
  const words = useMailWords(now());
  const line = useItemLine();
  const size = useFileSize();
  const below = (item: DocsItem): string => {
    const busy = line(item);
    if (item.kind === "folder" || busy !== "") return busy;
    const when = words.short(new Date(item.modified));
    if (item.kind === "file" && item.size !== null) return t("files-row-sized", { when, size: size(item.size) });
    return t("files-row-owned", { when, owner: person(item.owner).name });
  };
  return (
    <div className="cl-files-stack">
      {notice}
      <GridList
        className="cl-files-stack-list"
        aria-label={t("files-items-label")}
        renderEmptyState={() => (loading ? null : <p className="cl-files-stack-empty">{t("files-stack-empty")}</p>)}
        onAction={(key) => {
          const found = items.find((i) => i.id === key);
          if (found !== undefined) onOpen(found);
        }}
      >
        {items.map((item) => (
          <GridListItem key={item.id} id={item.id} textValue={item.name} className="cl-files-stack-row" data-item={item.id} data-uploading={item.upload !== undefined || undefined}>
            <ItemIcon item={item} />
            <span className="cl-files-name-text">
              <span className="cl-files-name">
                {item.name}
                {item.starred === true && <Star className="cl-files-star" aria-label={t("files-starred-item")} focusable="false" />}
              </span>
              {item.upload !== undefined ? (
                <UploadLine upload={item.upload} name={item.name} retryButton />
              ) : (
                <span className="cl-files-sub" data-busy={item.editing !== null || item.checkOut !== null || undefined}>
                  {item.checkOut !== null && <Lock className="cl-files-sub-icon" aria-hidden="true" focusable="false" />}
                  {below(item)}
                </span>
              )}
            </span>
            {item.upload === undefined && (
              <AriaButton className="cl-files-stack-details" aria-label={t("files-details-of", { name: item.name })} onPress={() => onDetails(item)}>
                <Info aria-hidden="true" focusable="false" />
              </AriaButton>
            )}
            {/* Every row keeps the chevron's room, so that the Details buttons line up. */}
            <span className="cl-files-stack-end">{item.kind === "folder" && <ChevronRight className="cl-files-stack-chevron" aria-hidden="true" focusable="false" />}</span>
          </GridListItem>
        ))}
      </GridList>
    </div>
  );
}

export interface FileTableProps {
  readonly items: readonly DocsItem[];
  readonly selected: string | null;
  readonly onSelect: (item: DocsItem) => void;
  /** An item was opened: double-clicked, or Return pressed on it. */
  readonly onOpen?: (item: DocsItem) => void;
  /** What its right-click menu offers: `MenuItem`s. */
  readonly itemMenu?: (item: DocsItem) => ReactNode;
  /** The column the items are sorted by, which the person chooses by its heading. */
  readonly sort?: SortDescriptor;
  readonly onSort?: (sort: SortDescriptor) => void;
}

export function FileTable({
  items,
  selected,
  onSelect,
  onOpen,
  itemMenu,
  sort,
  onSort,
}: FileTableProps): ReactNode {
  const t = useStrings();
  const { person, now } = useChat();
  const words = useMailWords(now());
  const line = useItemLine();
  const size = useFileSize();
  const kindWords = useKindWords();
  const menu = useItemMenu(items, onSelect, itemMenu);
  // In iOS's stack a tap opens what it is on, as in Files: a folder, a document or a file,
  // each a screen over the list (decision 0127).
  const stacked = useStacked();
  // In two columns a tap chooses, and what is chosen shows beside the list; a folder is still
  // a place to go into (decision 0128).
  const beside = useBeside();
  const choose = (item: DocsItem): void => (stacked && onOpen !== undefined && (!beside || item.kind === "folder") ? onOpen : onSelect)(item);
  return (
    <div className="cl-files-frame" onContextMenu={menu.onContextMenu} {...menu.pressProps}>
    <Table
      aria-label={t("files-items-label")}
      selectionMode="single"
      selectionBehavior="replace"
      selectedKeys={selected === null ? [] : [selected]}
      {...(sort === undefined ? {} : { sortDescriptor: sort })}
      {...(onSort === undefined ? {} : { onSortChange: onSort })}
      {...(onOpen === undefined ? {} : { onRowAction: (key) => {
        const found = items.find((i) => i.id === key);
        if (found !== undefined) onOpen(found);
      } })}
      onSelectionChange={(keys) => {
        if (keys === "all") return;
        const [key] = keys;
        const found = items.find((i) => i.id === key);
        if (found !== undefined) choose(found);
      }}
    >
      <TableHeader>
        <TableColumn id="name" isRowHeader allowsSorting={onSort !== undefined}>
          {t("files-column-name")}
        </TableColumn>
        <TableColumn id="modified" allowsSorting={onSort !== undefined}>{t("files-column-modified")}</TableColumn>
        <TableColumn id="size" allowsSorting={onSort !== undefined}>{t("files-column-size")}</TableColumn>
        <TableColumn id="kind" allowsSorting={onSort !== undefined}>{t("files-column-kind")}</TableColumn>
        <TableColumn id="owner">{t("files-column-owner")}</TableColumn>
        <TableColumn id="access">{t("files-column-access")}</TableColumn>
      </TableHeader>
      <TableBody>
        {items.map((item) => {
          const owner = person(item.owner);
          const sub = line(item);
          return (
            <TableRow key={item.id} id={item.id} data-item={item.id} data-uploading={item.upload !== undefined || undefined}>
              <TableCell>
                <span className="cl-files-name-cell">
                  <ItemIcon item={item} />
                  <span className="cl-files-name-text">
                    <span className="cl-files-name">
                      {item.name}
                      {item.starred === true && <Star className="cl-files-star" aria-label={t("files-starred-item")} focusable="false" />}
                    </span>
                    {item.upload !== undefined ? (
                      <UploadLine upload={item.upload} name={item.name} retryButton />
                    ) : sub !== "" && (
                      <span
                        className="cl-files-sub"
                        data-busy={
                          item.editing !== null ||
                          item.checkOut !== null ||
                          undefined
                        }
                      >
                        {item.checkOut !== null && (
                          <Lock
                            className="cl-files-sub-icon"
                            aria-hidden="true"
                            focusable="false"
                          />
                        )}
                        {sub}
                      </span>
                    )}
                  </span>
                </span>
              </TableCell>
              <TableCell>{words.short(new Date(item.modified))}</TableCell>
              <TableCell>
                <span className="cl-files-quiet">{item.size === null ? "—" : size(item.size)}</span>
              </TableCell>
              <TableCell>
                <span className="cl-files-quiet">{kindWords(item)}</span>
              </TableCell>
              <TableCell>
                <Avatar name={owner.name} color={owner.color} size="small" />
              </TableCell>
              <TableCell>
                <AccessWords item={item} />
              </TableCell>
            </TableRow>
          );
        })}
      </TableBody>
    </Table>
    {menu.shown}
    </div>
  );
}

/** Words for a role, as the sharing sheet and the access list say them. */
export function useRoleWords(): (role: Role) => string {
  const t = useStrings();
  return (role) => {
    switch (role) {
      case "viewer":
        return t("files-role-viewer");
      case "commenter":
        return t("files-role-commenter");
      case "contributor":
        return t("files-role-contributor");
      case "editor":
        return t("files-role-editor");
      case "manager":
        return t("files-role-manager");
      case "owner":
        return t("files-role-owner");
    }
  };
}

function useAccessName(): (entry: AccessEntry) => string {
  const t = useStrings();
  const { person } = useChat();
  return (entry) =>
    entry.who.kind === "person"
      ? person(entry.who.id).name
      : t("files-group", { name: entry.who.name });
}

function Principal({ entry }: { readonly entry: AccessEntry }): ReactNode {
  const { person } = useChat();
  if (entry.who.kind === "person") {
    const who = person(entry.who.id);
    return <Avatar name={who.name} color={who.color} size="small" decorative />;
  }
  return (
    <span className="cl-files-group" aria-hidden="true">
      <Users className="cl-files-group-icon" focusable="false" />
    </span>
  );
}

export interface FileDetailHandlers {
  /** Opens it: a document in the editor, a folder in the browser, a file in the viewer. */
  readonly onOpen: () => void;
  /** Opens a document in a column of its own, beside the browser; none where there is no room. */
  readonly onOpenBeside?: () => void;
  /** Opens a file in its app on this Mac. */
  readonly onOpenInApp?: () => void;
  readonly onCopyLink: () => void;
  readonly onCheckOut: () => void;
  readonly onCheckIn: () => void;
  readonly onRestore: (version: FileVersion) => void;
  readonly onShare: () => void;
}

export interface FileDetailProps {
  readonly item: DocsItem;
  /** The folder it is in, and its space: "Platform › Releases". */
  readonly where: string;
  /** Whether the person may check the file out: anyone who may edit it (decision 0109). */
  readonly canCheckOut: boolean;
  /** Whether they may check in someone else's: those who may manage it. */
  readonly canCheckIn?: boolean;
  /** A file's uploads, newest first; null while they are asked for, or offline. */
  readonly versions: readonly FileVersion[] | null;
  /** Who has access; null while asked for, or offline. */
  readonly access: readonly AccessEntry[] | null;
  /** The app the file opens in on this Mac, if any: "Affinity Designer". */
  readonly app: string | null;
  /** Something to say about it now, above the rest: the offer to upload a copy just saved. */
  readonly notice?: ReactNode;
  /** Beside the viewer, which shows the file and its actions: no preview, no buttons. */
  readonly compact?: boolean;
  readonly on: FileDetailHandlers;
}

/** The item chosen: its preview, what can be done with it, its versions and who has access. */
export function FileDetail({
  item,
  where,
  canCheckOut,
  canCheckIn = false,
  versions,
  access,
  app,
  notice,
  compact = false,
  on,
}: FileDetailProps): ReactNode {
  const t = useStrings();
  const { person, now, me } = useChat();
  const words = useMailWords(now());
  const size = useFileSize();
  const roleWords = useRoleWords();
  const name = useAccessName();
  const kindWords = useKindWords();
  const owner = person(item.owner);
  const mine = item.checkOut !== null && item.checkOut.by === me;
  const kind = item.size === null ? kindWords(item) : t("files-kind-size", { kind: kindWords(item), size: size(item.size) });
  return (
    <section className="cl-files-detail-pane" aria-label={compact ? t("files-about", { name: item.name }) : item.name}>
      <div className="cl-files-detail-scroll">
        {!compact && <FilePreview item={item} size="large" />}
        <h2 className="cl-files-detail-title">{item.name}</h2>
        <p className="cl-files-detail-where">
          {t("files-kind-where", { kind, where })}
        </p>
        {!compact && (
        <div className="cl-files-detail-actions">
          {item.kind === "file" && on.onOpenInApp !== undefined ? (
            <>
              <Button variant="primary" onPress={on.onOpenInApp}>
                {app === null ? t("files-open-in-app") : t("files-open-in", { app })}
              </Button>
              <Button onPress={on.onOpen}>{t("files-preview")}</Button>
            </>
          ) : (
            <Button variant="primary" onPress={on.onOpen}>
              {t("files-open")}
            </Button>
          )}
          {item.kind === "doc" && on.onOpenBeside !== undefined && (
            <Button icon={PanelRight} onPress={on.onOpenBeside}>
              {t("files-open-beside")}
            </Button>
          )}
          <Button icon={Copy} onPress={on.onCopyLink}>
            {t("files-copy-link")}
          </Button>
        </div>
        )}
        {notice !== undefined && (
          <div className="cl-files-notice">{notice}</div>
        )}
        {item.kind === "file" && (canCheckOut || item.checkOut !== null) && (
          <div className="cl-files-checkout">
            {item.checkOut === null ? (
              canCheckOut && <>
                <Button icon={Lock} onPress={on.onCheckOut}>
                  {t("files-check-out")}
                </Button>
                <p className="cl-files-note">{t("files-check-out-note")}</p>
              </>
            ) : mine ? (
              <Banner
                tone="success"
                icon={Lock}
                title={t("files-checked-out-you", {
                  time: words.time(new Date(item.checkOut.at)),
                })}
                actions={
                  <Button onPress={on.onCheckIn}>{t("files-check-in")}</Button>
                }
              >
                {t("files-checked-out-you-note")}
              </Banner>
            ) : (
              <Banner
                tone="outside"
                icon={Lock}
                title={t("files-checked-out-other", {
                  name: person(item.checkOut.by).name,
                  time: words.time(new Date(item.checkOut.at)),
                })}
                {...(canCheckIn ? { actions: <Button onPress={on.onCheckIn}>{t("files-check-in-theirs")}</Button> } : {})}
              >
                {t("files-checked-out-other-note")}
              </Banner>
            )}
          </div>
        )}
        {item.kind === "file" && versions === null && <p className="cl-files-note">{t("files-versions-unknown")}</p>}
        {versions !== null && versions.length > 0 && (
          <>
            <h3 className="cl-files-section-heading">{t("files-versions")}</h3>
            <ol className="cl-files-versions">
              {versions.map((v, i) => (
                <li key={v.id} className="cl-files-version">
                  <span className="cl-files-version-text">
                    <span className="cl-files-version-name">
                      {i === 0
                        ? t("files-version-current", { number: v.number })
                        : t("files-version", { number: v.number })}
                    </span>
                    <span className="cl-files-version-line">
                      {t("files-version-line", {
                        name: person(v.by).name,
                        when: words.short(new Date(v.at)),
                        size: size(v.size),
                      })}
                    </span>
                  </span>
                  {i > 0 && (
                    <Button variant="quiet" onPress={() => on.onRestore(v)}>
                      {t("files-restore")}
                    </Button>
                  )}
                </li>
              ))}
            </ol>
          </>
        )}
        <dl className="cl-files-facts">
          <div>
            <dt>{t("files-column-owner")}</dt>
            <dd className="cl-files-owner">
              <Avatar
                name={owner.name}
                color={owner.color}
                size="small"
                decorative
              />
              {owner.name}
            </dd>
          </div>
          <div>
            <dt>{t("files-column-modified")}</dt>
            <dd>{words.short(new Date(item.modified))}</dd>
          </div>
          <div>
            <dt>{t("files-created")}</dt>
            <dd>{words.date(new Date(item.created))}</dd>
          </div>
        </dl>
        <h3 className="cl-files-section-heading">{t("files-who")}</h3>
        {access === null && <p className="cl-files-note">{t("files-who-unknown")}</p>}
        <ul className="cl-files-who">
          {(access ?? []).map((entry) => (
            <li key={entry.id} className="cl-files-who-row">
              <Principal entry={entry} />
              <span className="cl-files-who-name">{name(entry)}</span>
              <span className="cl-files-who-role">{roleWords(entry.role)}</span>
            </li>
          ))}
        </ul>
      </div>
{!compact && (
      <div className="cl-files-detail-foot">
        <Button icon={Users} onPress={on.onShare}>
          {t("files-share")}
        </Button>
      </div>
)}
    </section>
  );
}

const ROLES: readonly Role[] = ["viewer", "commenter", "editor", "manager"];

export interface ShareSheetProps {
  readonly isOpen: boolean;
  readonly onOpenChange: (open: boolean) => void;
  readonly item: DocsItem;
  /** Who has access; null while asked for, or offline. */
  readonly access: readonly AccessEntry[] | null;
  /** The folder or space it inherits from, and whether it does (spec 4.10). */
  readonly parent: string;
  readonly inherits: boolean;
  /** Whether the person may share it: grant roles up to their own. */
  readonly canShare: boolean;
  /** Whether the person may stop inheritance: it needs `manage`, and only a folder has the choice. */
  readonly canManage: boolean;
  /** People and groups to add, by name. */
  readonly candidates: readonly {
    readonly id: string;
    readonly name: string;
  }[];
  readonly onAdd: (principal: string, role: Role) => void;
  readonly onInherit: (inherits: boolean) => void;
  readonly onRole: (entry: AccessEntry, role: Role) => void;
  readonly onRemove: (entry: AccessEntry) => void;
  readonly onCopyLink: () => void;
}

/** Sharing: add people or groups with a role, and see everyone with access and where it comes from. */
export function ShareSheet({
  isOpen,
  onOpenChange,
  item,
  access,
  parent,
  inherits,
  canShare,
  canManage,
  candidates,
  onAdd,
  onInherit,
  onRole,
  onRemove,
  onCopyLink,
}: ShareSheetProps): ReactNode {
  const t = useStrings();
  const { person, now } = useChat();
  const words = useMailWords(now());
  const roleWords = useRoleWords();
  const name = useAccessName();
  const [adding, setAdding] = useState<string | null>(null);
  const [role, setRole] = useState<Role>("editor");
  const source = (entry: AccessEntry): string => {
    const s = entry.source;
    switch (s.kind) {
      case "implicit":
        return s.reason === "owner"
          ? t("files-from-owner")
          : t("files-from-author");
      case "inherited":
        return s.fromKind === "space"
          ? t("files-from-space", { name: s.from })
          : t("files-from-folder", { name: s.from });
      case "direct":
        return s.until === null
          ? t("files-from-direct", { name: person(s.by).name })
          : t("files-from-direct-until", {
              name: person(s.by).name,
              date: words.date(new Date(s.until)),
            });
    }
  };
  return (
    <Sheet
      title={t("files-share-title", { name: item.name })}
      isOpen={isOpen}
      onOpenChange={onOpenChange}
      footer={(close) => (
        <>
          <Button icon={Copy} onPress={onCopyLink}>
            {t("files-copy-link")}
          </Button>
          <Button variant="primary" onPress={close}>
            {t("files-done")}
          </Button>
        </>
      )}
    >
      <div className="cl-files-share">
        {canShare && (
        <div className="cl-files-share-add">
          <div className="cl-files-share-who">
            <ComboBox
              label={t("files-share-add")}
              hideLabel
              placeholder={t("files-share-add")}
              defaultItems={candidates}
              selectedKey={adding}
              onSelectionChange={(key) => setAdding(key === null ? null : String(key))}
            >
              {(c) => <Option id={c.id}>{c.name}</Option>}
            </ComboBox>
          </div>
          <div className="cl-files-share-role">
            <Select
              label={t("files-share-role")}
              hideLabel
              selectedKey={role}
              onSelectionChange={(key) => {
                const chosen = ROLES.find((r) => r === key);
                if (chosen !== undefined) setRole(chosen);
              }}
            >
              {ROLES.map((r) => (
                <Option key={r} id={r}>
                  {roleWords(r)}
                </Option>
              ))}
            </Select>
          </div>
          <Button
            variant="primary"
            isDisabled={adding === null}
            onPress={() => {
              if (adding === null) return;
              onAdd(adding, role);
              setAdding(null);
            }}
          >
            {t("files-share-add-button")}
          </Button>
        </div>
        )}
        <h3 className="cl-files-section-heading">{t("files-who")}</h3>
        {access === null && <p className="cl-files-note">{t("files-who-unknown")}</p>}
        <ul className="cl-files-share-list">
          {(access ?? []).map((entry) => (
            <li key={entry.id} className="cl-files-share-row">
              <Principal entry={entry} />
              <span className="cl-files-share-text">
                <span className="cl-files-who-name">
                  {name(entry)}
                  {entry.who.kind === "group" && entry.who.members !== null && (
                    <span className="cl-files-share-members">
                      {t("files-group-members", { count: entry.who.members })}
                    </span>
                  )}
                </span>
                <span
                  className="cl-files-share-source"
                  data-source={entry.source.kind}
                >
                  {source(entry)}
                </span>
              </span>
              {entry.source.kind === "direct" && canShare ? (
                <span className="cl-files-share-controls">
                  <Select
                    label={t("files-share-role-for", { name: name(entry) })}
                    hideLabel
                    selectedKey={entry.role}
                    onSelectionChange={(key) => {
                      const role = ROLES.find((r) => r === key);
                      if (role !== undefined) onRole(entry, role);
                    }}
                  >
                    {ROLES.map((r) => (
                      <Option key={r} id={r}>
                        {roleWords(r)}
                      </Option>
                    ))}
                  </Select>
                  <Button
                    variant="quiet"
                    icon={X}
                    aria-label={t("files-share-remove", { name: name(entry) })}
                    onPress={() => onRemove(entry)}
                  />
                </span>
              ) : (
                <span className="cl-files-who-role">
                  {roleWords(entry.role)}
                </span>
              )}
            </li>
          ))}
        </ul>
        {canManage && (
          <div className="cl-files-share-inherit">
            <Switch isSelected={inherits} onChange={onInherit}>
              {t("files-inherit", { name: parent })}
            </Switch>
            <p className="cl-files-note">
              {inherits ? t("files-inherit-on") : t("files-inherit-off")}
            </p>
          </div>
        )}
      </div>
    </Sheet>
  );
}
