/**
 * Docs in the shell (spec 8.4, decision 0112): the browser of spaces, folders, documents and
 * files in list, icon and column views; the item chosen with its versions, check-out and who
 * has access; the viewer; the sharing sheet; and a document open in the editor, with Docs'
 * navigator and its file menu beside it. The components are `@scribant/ui`'s; this is where
 * they meet the bridge.
 *
 * `useDocsApp` keeps Docs' state above the shell, which asks every app for its title and
 * navigation as well as its content.
 */

import {
  useCallback,
  useEffect,
  useMemo,
  useReducer,
  useRef,
  useState,
  type ReactNode,
} from "react";
import * as bridge from "@scribant/bridge";
import { useLooking } from "../looking.ts";
import type {
  AccountView,
  DirectoryView,
  DocsItemView,
  DocsListing,
  DocsPathEntry,
  DocumentAccess,
  FileSaved,
  Format,
  TemplateView,
} from "@scribant/bridge";
import {
  Banner,
  Button,
  ChatEnvironmentProvider,
  DocFileMenu,
  DocsLayout,
  DocsNav,
  DocsNewMenu,
  FileColumns,
  FileDetail,
  FileFilters,
  FileIcons,
  FileListPane,
  FileStack,
  FileTable,
  FileViewer,
  filterItems,
  MenuItem,
  MenuSeparator,
  MoveSheet,
  NameSheet,
  SavedPrompt,
  ShareSheet,
  sortItems,
  TemplateSheet,
  useColumn,
  useKindWords,
  useStrings,
  type AccessEntry,
  type AppItem,
  type AppLevel,
  type AppMenuItem,
  type AppView,
  type DocPanel,
  type DocsItem,
  type DocsPlaceShown,
  type EditMode,
  type FileColumn,
  type FileFilter,
  type FileVersion,
  type FileView,
  type Message,
  type TemplateChoice,
  type Translate,
} from "@scribant/ui";

import { usePresence, useRemembered, useVerbs } from "../chat/hooks.ts";
import { docsLocation, isPlace, type DocsLocation } from "./location.ts";
import { objectLink } from "../chat/logic.ts";
import { shareFile } from "../attachments.ts";
import { useDropTarget } from "../drops.ts";
import { describe } from "../errors.ts";
import { useMailEnvironment } from "../mail/environment.ts";
import type { AppCommands } from "../menu.ts";
import { usePlatform } from "../system/useIosShell.ts";
import { uploadPhoto, uploadPhotos } from "../photos.ts";
import { useLive, useLiveMany } from "../useLive.ts";
import {
  accessOf,
  DOCUMENT,
  FILE,
  FOLDER,
  fileVersionsOf,
  foldersOf,
  freeName,
  itemOf,
  pathTo,
  placeFor,
  previewOf,
  roleName,
  TEMPLATES,
  textFormatOf,
  uploadingInto,
} from "./docs.ts";
import { OpenDocument } from "./OpenDocument.tsx";
import { OpenTextFile } from "./OpenTextFile.tsx";

export { DOCUMENT, FILE, FOLDER, TEMPLATES };

export interface DocsAppProps {
  readonly account: AccountView;
  /** Tells the person something went wrong, in a banner. */
  readonly onError: (message: Message) => void;
  /** Opens a `coldline:` link, in whichever app shows what it names. */
  readonly onLink: (object: string) => void;
  /**
   * On iOS, whether the system's bar is narrow, as on the iPhone: an open document's Versions
   * and Details go in its "…" menu, so its title is not cut to a letter (decision 0156).
   */
  readonly narrowBar?: boolean;
}

/** Something Docs is asked to show from outside: a link, a notification, a search result. */
export interface DocsOpener {
  /** Opens a document in the editor, a folder or space in the browser, or a file in the viewer. */
  open(object: string, typeName: string, parent: string | null): void;
}

/** The column a list is sorted by, and which way. */
type SortDescriptor = NonNullable<Parameters<typeof sortItems>[1]>;

/** What a sheet over Docs is doing. */
type Sheet =
  | { readonly kind: "newFolder" }
  | { readonly kind: "template" }
  | { readonly kind: "rename"; readonly item: DocsItem }
  | { readonly kind: "move"; readonly item: DocsItem }
  | { readonly kind: "share"; readonly item: DocsItem };

function isView(value: unknown): value is FileView {
  return value === "list" || value === "icons" || value === "columns";
}

function isShown(value: unknown): value is boolean {
  return typeof value === "boolean";
}

/** A container's name as the browser says it: My files and Templates are named here. */
function containerName(
  entry: { readonly name: string; readonly kind: DocsPathEntry["kind"] },
  t: Translate,
): string {
  if (entry.kind === "myFiles") return t("docs-app-mine");
  if (entry.kind === "templates") return t("docs-app-templates");
  return entry.name;
}

/** A place as a screen of iOS's stack names it: a list by its kind, a folder by its id. */
function keyOf(place: DocsPlaceShown): string {
  return place.kind === "folder" ? place.id : place.kind;
}

/** The place a screen of iOS's stack names. */
function shownOf(key: string): DocsPlaceShown {
  return key === "recent" ||
    key === "starred" ||
    key === "shared" ||
    key === "mine"
    ? { kind: key }
    : { kind: "folder", id: key };
}

/** A place's name, for the list's title and the column's. */
function placeTitle(
  place: DocsPlaceShown,
  listing: DocsListing | null,
  t: Translate,
): string {
  switch (place.kind) {
    case "recent":
      return t("docs-app-recent");
    case "starred":
      return t("docs-app-starred");
    case "shared":
      return t("docs-app-shared");
    case "mine":
      return t("docs-app-mine");
    default: {
      const last = listing?.path.at(-1);
      return last === undefined ? t("docs-app-name") : containerName(last, t);
    }
  }
}

/** A starter's title in the person's language. */
function starterTitle(
  starter: string | null,
  fallback: string,
  t: Translate,
): string {
  switch (starter) {
    case "meeting-notes":
      return t("docs-starter-meeting-notes");
    case "project-brief":
      return t("docs-starter-project-brief");
    case "spec":
      return t("docs-starter-spec");
    default:
      return fallback;
  }
}

/** The built-in starters, for a folder outside any space (decision 0111); `starterTitle` names them. */
const STARTERS: readonly TemplateView[] = [
  { id: "starter:meeting-notes", title: "", starter: "meeting-notes" },
  { id: "starter:project-brief", title: "", starter: "project-brief" },
  { id: "starter:spec", title: "", starter: "spec" },
];

/** What a document's file menu downloads as. */
const FORMATS: Readonly<Record<"pdf" | "docx" | "markdown", Format>> = {
  pdf: "pdf",
  docx: "docx",
  markdown: "markdown",
};

/**
 * Docs for `account`: its title, Docs' navigator for a narrow column's title panel, and its
 * screen. `opener` lets the rest of the app open documents, folders and files in it.
 */
export function useDocsApp(
  { account, onError, onLink, narrowBar = false }: DocsAppProps,
  opener: { current: DocsOpener | null },
): AppView & { readonly commands: AppCommands } {
  const t = useStrings();
  const kindWords = useKindWords();
  const me = account.user;
  const id = account.id;
  const fail = useCallback(
    (error: unknown) => onError(describe(error)),
    [onError],
  );
  const connection = account.connection.kind;
  const online = connection === "live" || connection === "catchingUp";

  const [shownPlace, setShownPlace] = useRemembered<DocsPlaceShown>(
    `coldline.docs.${id}.place`,
    { kind: "recent" },
    isPlace,
  );
  const [view, setView] = useRemembered<FileView>(
    `coldline.docs.${id}.view`,
    "list",
    isView,
  );
  const [sidebar, setSidebar] = useRemembered<boolean>(
    `coldline.docs.${id}.sidebar`,
    true,
    isShown,
  );
  const [filter, setFilter] = useState<FileFilter>("all");
  const [search, setSearch] = useState("");
  const [sort, setSort] = useState<SortDescriptor>({
    column: "name",
    direction: "ascending",
  });
  // How many times the person has chosen something in the list (decision 0131).
  const [choices, chose] = useReducer((n: number) => n + 1, 0);
  const [chosen, setChosen] = useState<string | null>(null);
  const [viewing, setViewing] = useState(false);
  const [openDoc, setOpenDoc] = useState<string | null>(null);
  // In iOS's stack (decision 0127): whether the places are in front, with no folder over them.
  // Docs opens on them.
  const [browsing, setBrowsing] = useState(true);
  // In iOS's stack, the places gone into to reach the one shown, each a screen of its own, as in
  // the Files app (decision 0130): a list's kind or a folder's id, outermost first.
  const [trail, setTrail] = useState<readonly string[]>([]);
  const ios = usePlatform() === "ios";
  const [mode, setMode] = useState<EditMode>("editing");
  // What the person may do with the open document, as it says: for what iOS's bar says under
  // its title, and whether its menu offers Suggest Changes (decision 0149).
  const [openAccess, setOpenAccess] = useState<{ readonly doc: string; readonly access: DocumentAccess } | null>(null);
  const [panel, setPanel] = useState<DocPanel | null>(null);
  // On iOS, whether the open document's details are shown over it (decision 0130). On the Mac
  // they are beside the list.
  const [docInfo, setDocInfo] = useState(false);
  const [sheet, setSheet] = useState<Sheet | null>(null);
  const [saved, setSaved] = useState<readonly FileSaved[]>([]);
  const commentNow = useRef<(() => void) | null>(null);

  const directoryLive = useLive(id, { kind: "directory" });
  const directory: DirectoryView | null =
    directoryLive.state === "ready" ? directoryLive.value : null;
  const navLive = useLive(id, { kind: "docsNavigation" });
  const navigation = navLive.state === "ready" ? navLive.value : null;
  const mine = navigation?.myFiles?.id ?? null;
  const place = placeFor(shownPlace, mine);
  const listingLive = useLive(
    id,
    place === null ? null : { kind: "docsListing", place },
    "docs-listing",
  );
  const listing = listingLive.state === "ready" ? listingLive.value : null;

  // My files is made the first time it is asked for.
  useEffect(() => {
    if (shownPlace.kind === "mine" && navigation !== null && mine === null) {
      bridge.myFiles(id).catch(fail);
    }
  }, [shownPlace.kind, navigation, mine, id, fail]);

  // The open document's folder, for its path, title and the navigator's items beside it.
  const [docParent, setDocParent] = useState<{
    readonly document: string;
    readonly parent: string;
  } | null>(null);
  useEffect(() => {
    if (openDoc === null) return;
    let live = true;
    bridge
      .object(id, openDoc)
      .then((found) => {
        if (live && found?.parent != null)
          setDocParent({ document: openDoc, parent: found.parent });
      })
      .catch(fail);
    return () => {
      live = false;
    };
  }, [id, openDoc, fail]);
  const parent =
    docParent !== null && docParent.document === openDoc
      ? docParent.parent
      : null;
  const parentLive = useLive(
    id,
    parent === null
      ? null
      : { kind: "docsListing", place: { kind: "folder", id: parent } },
  );
  const parentListing = parentLive.state === "ready" ? parentLive.value : null;

  // Who has each document in the list open, from its presence.
  const docIds = useMemo(
    () =>
      (listing?.items ?? []).filter((i) => i.kind === "doc").map((i) => i.id),
    [listing],
  );
  const presence = usePresence(id, docIds);
  const thumbnail = useCallback(
    (file: string) => bridge.blobUrl(id, file, { thumbnail: true }),
    [id],
  );
  const toItem = useCallback(
    (v: DocsItemView): DocsItem => {
      const editing =
        presence.get(v.id)?.cursors.find((c) => c.user !== me)?.user ?? null;
      return itemOf(v, editing, thumbnail);
    },
    [presence, me, thumbnail],
  );
  const allItems = useMemo(
    () => (listing?.items ?? []).map(toItem),
    [listing, toItem],
  );
  // Files being uploaded into the folder shown: there at once, with their progress (decision 0115).
  const uploadsLive = useLive(id, { kind: "uploads" });
  const shownFolder = place?.kind === "folder" ? place.id : null;
  const uploading = useMemo(
    () =>
      uploadsLive.state !== "ready" || shownFolder === null
        ? []
        : uploadingInto(
            uploadsLive.value,
            shownFolder,
            me,
            new Date().toISOString(),
            (upload) => () => {
              bridge.retryUpload(id, upload).catch(fail);
            },
          ),
    [uploadsLive, shownFolder, me, id, fail],
  );
  const shown = useMemo(() => {
    const kept = filterItems(allItems, filter, search, me, new Date());
    // Recent keeps its own order, newest first. Uploads come last, in the order they began.
    return [
      ...(place?.kind === "recent" ? kept : sortItems(kept, sort, kindWords)),
      ...uploading,
    ];
  }, [allItems, filter, search, me, place?.kind, sort, kindWords, uploading]);
  const item = allItems.find((i) => i.id === chosen) ?? null;

  // The folder shown, where new things go: none in Recent, Starred and Shared with me.
  const folder = place?.kind === "folder" ? place.id : null;
  const folderVerbs = useVerbs(
    id,
    folder,
    `${String(listing?.items.length ?? 0)}-${connection}`,
  );
  const mayCreate =
    folder !== null &&
    (folderVerbs === null || folderVerbs.has("create_child"));
  const itemVerbs = useVerbs(
    id,
    item?.id ?? null,
    `${item?.modified ?? ""}-${connection}`,
  );
  const docVerbs = useVerbs(id, openDoc, connection);
  // The space the folder is in, for its templates.
  const space = listing?.path.find((p) => p.kind === "space")?.id ?? null;

  const environment = useMailEnvironment({
    account: id,
    me,
    directory,
    onLink,
    fail,
  });

  // A copy opened in its app and saved there: offered to upload, while it is not uploaded.
  useEffect(() => {
    let live = true;
    bridge
      .savedCopies(id)
      .then((copies) => {
        if (live) setSaved(copies);
      })
      .catch((error: unknown) => console.debug("reading saved copies", error));
    const stop = bridge.onFileSaved((copy) => {
      if (copy.account === id)
        setSaved((now) => [...now.filter((c) => c.file !== copy.file), copy]);
    });
    return () => {
      live = false;
      void stop.then((unlisten) => unlisten());
    };
  }, [id]);
  const savedCopy =
    item === null ? undefined : saved.find((c) => c.file === item.id);
  // Shows a file where it is, chosen, for its saved copy's offer.
  const showFile = (file: string): void => {
    void bridge
      .object(id, file)
      .then((found) => {
        if (found?.parent != null)
          setShownPlace({ kind: "folder", id: found.parent });
        setOpenDoc(null);
        setViewing(false);
        setChosen(file);
        setBrowsing(false);
      })
      .catch(fail);
  };
  const anySaved = savedCopy ?? saved[0];

  // The chosen item's versions and who has access, from the server.
  const [versions, setVersions] = useState<{
    readonly file: string;
    readonly versions: readonly FileVersion[];
  } | null>(null);
  const [access, setAccess] = useState<{
    readonly object: string;
    readonly access: readonly AccessEntry[];
  } | null>(null);
  const [app, setApp] = useState<{
    readonly name: string;
    readonly app: string | null;
  } | null>(null);
  const [asked, setAsked] = useState(0);
  const accessFor = sheet?.kind === "share" ? sheet.item : item;
  const nameOf = useCallback(
    (container: string): { readonly name: string; readonly space: boolean } => {
      const entry = [
        ...(listing?.path ?? []),
        ...(parentListing?.path ?? []),
      ].find((p) => p.id === container);
      const node =
        navigation === null
          ? undefined
          : findNode(navigation.spaces, container);
      return {
        name:
          entry !== undefined
            ? containerName(entry, t)
            : (node?.name ?? t("docs-app-a-folder")),
        space: (entry?.kind ?? node?.kind) === "space",
      };
    },
    [listing, parentListing, navigation, t],
  );
  // Read when access is asked for, not asked again whenever the listing or directory changes.
  const containerNames = useRef(nameOf);
  containerNames.current = nameOf;
  const groups = useRef(directory?.groups ?? []);
  groups.current = directory?.groups ?? [];
  useEffect(() => {
    if (accessFor === null || !online) return;
    let live = true;
    const object = accessFor.id;
    bridge
      .whoHasAccess(id, object)
      .then((views) => {
        if (live)
          setAccess({
            object,
            access: accessOf(
              views,
              object,
              groups.current,
              containerNames.current,
            ),
          });
      })
      .catch((error: unknown) => console.debug("asking who has access", error));
    if (accessFor.kind === "file") {
      bridge
        .fileVersions(id, object)
        .then((views) => {
          if (live)
            setVersions({ file: object, versions: fileVersionsOf(views) });
        })
        .catch((error: unknown) =>
          console.debug("asking for a file's versions", error),
        );
    }
    return () => {
      live = false;
    };
  }, [id, accessFor?.id, accessFor?.kind, accessFor?.modified, online, asked]);
  useEffect(() => {
    if (item?.kind !== "file") return;
    let live = true;
    const name = item.name;
    bridge
      .appFor(name)
      .then((found) => {
        if (live) setApp({ name, app: found });
      })
      .catch((error: unknown) =>
        console.debug("asking which app opens a file", error),
      );
    return () => {
      live = false;
    };
  }, [item?.kind, item?.name]);
  const accessShown =
    accessFor !== null && access?.object === accessFor.id
      ? access.access
      : null;
  const versionsShown =
    item !== null && versions?.file === item.id ? versions.versions : null;
  const appShown = item !== null && app?.name === item.name ? app.app : null;

  // Columns: each container on the way to the place shown, and what it holds.
  const columnPath = useMemo(
    () => (view === "columns" && listing !== null ? listing.path : []),
    [view, listing],
  );
  const columnQueries = useMemo(
    () =>
      columnPath
        .slice(0, -1)
        .map((p) => ({
          kind: "docsListing" as const,
          place: { kind: "folder" as const, id: p.id },
        })),
    [columnPath],
  );
  const columnListings = useLiveMany(id, columnQueries);

  // On iOS the places on the way to the one shown, each a screen under it. Gone into one by one,
  // they are the trail; reached another way, as by a link, they are the folder's path.
  const here = keyOf(shownPlace);
  const stackTrail = useMemo((): readonly string[] => {
    if (trail.at(-1) === here) return trail;
    const path = listing?.path ?? [];
    if (shownPlace.kind === "folder" && path.at(-1)?.id === shownPlace.id)
      return path.map((p) => (p.id === mine ? "mine" : p.id));
    return [here === mine ? "mine" : here];
  }, [trail, here, listing, shownPlace, mine]);
  const underQueries = useMemo(
    () =>
      !ios || browsing
        ? []
        : stackTrail.slice(0, -1).flatMap((key) => {
            const under = placeFor(shownOf(key), mine);
            return under === null
              ? []
              : [{ kind: "docsListing" as const, place: under }];
          }),
    [ios, browsing, stackTrail, mine],
  );
  const underListings = useLiveMany(id, underQueries);

  const choosePlace = useCallback(
    (next: DocsPlaceShown) => {
      setShownPlace(next);
      setTrail([]);
      setChosen(null);
      setViewing(false);
      setOpenDoc(null);
      setDocInfo(false);
      setSearch("");
      setFilter("all");
      setBrowsing(false);
    },
    [setShownPlace],
  );
  const docAccess = openDoc !== null && openAccess?.doc === openDoc ? openAccess.access : null;
  // In two columns the document is open in the detail column's page, and the list's page, which
  // describes the bar, has only the person's verbs to go by (decision 0149).
  const shownAccess: DocumentAccess =
    docAccess ?? (docVerbs === null || docVerbs.has("edit") ? "edit" : docVerbs.has("comment") ? "comment" : "view");
  const tellAccess = useCallback(
    (access: DocumentAccess) => {
      if (openDoc !== null) setOpenAccess({ doc: openDoc, access });
    },
    [openDoc],
  );
  const openDocument = useCallback((document: string) => {
    setOpenDoc(document);
    setDocInfo(false);
    setPanel(null);
    setMode("editing");
    setBrowsing(false);
  }, []);
  // A folder gone into from the one shown: on iOS a screen over it.
  const goInto = (folderId: string): void => {
    const before = stackTrail;
    choosePlace({ kind: "folder", id: folderId });
    setTrail([...before, folderId]);
  };
  // Back to the `index`th place of the trail, keeping what is chosen if `keep`.
  const backTo = (index: number, keep: boolean): void => {
    const key = stackTrail[index];
    if (key === undefined) return;
    if (keep) {
      setShownPlace(shownOf(key));
    } else {
      choosePlace(shownOf(key));
    }
    setTrail(stackTrail.slice(0, index + 1));
  };
  // What is known of an item, over the list.
  const showDetails = (target: DocsItem): void => {
    setOpenDoc(null);
    setViewing(false);
    setDocInfo(false);
    setChosen(target.id);
  };
  const open = (target: DocsItem): void => {
    // A file still uploading is not there yet; one that failed is tried again.
    if (target.upload !== undefined) {
      if (target.upload.failed) target.upload.retry?.();
      return;
    }
    if (target.kind === "folder") goInto(target.id);
    else if (target.kind === "doc") openDocument(target.id);
    else {
      setChosen(target.id);
      setViewing(true);
    }
  };
  const openInApp = (file: string): void => {
    // On iOS another app is reached through the system's share sheet, with a plain copy that
    // goes once the sheet closes; what that app changes does not come back (decision 0150).
    if (ios) {
      shareFile(id, file, fail);
      return;
    }
    bridge.openInApp(id, file).catch(fail);
  };
  const copyLink = (object: string): void => {
    navigator.clipboard.writeText(objectLink(object)).catch(fail);
  };
  const star = (target: {
    readonly id: string;
    readonly starred?: boolean;
  }): void => {
    bridge.starItem(id, target.id, target.starred !== true).catch(fail);
  };
  const trash = (target: DocsItem): void => {
    bridge
      .trash(id, target.id)
      .then(() => {
        if (chosen === target.id) setChosen(null);
        if (openDoc === target.id) setOpenDoc(null);
      })
      .catch(fail);
  };
  const download = (document: string, name: string, format: Format): void => {
    bridge.exportDocument(id, document, format, name).catch(fail);
  };
  const names = allItems.map((i) => i.name);
  const newDocument = (): void => {
    if (folder === null) return;
    bridge
      .createDocument(id, folder, freeName(t("docs-app-untitled"), names))
      .then(openDocument)
      .catch(fail);
  };
  const upload = (into: string | null): void => {
    if (into === null) return;
    bridge.uploadChosen(id, into, t("docs-app-upload-title")).catch(fail);
  };
  const uploadInto = (
    into: string | null,
    send: (into: string) => Promise<readonly string[]>,
  ): void => {
    if (into === null) return;
    send(into).catch(fail);
  };
  const importInto = (into: string | null): void => {
    if (into === null) return;
    bridge
      .importDocument(id, into, t("docs-app-import-title"))
      .then((made) => {
        if (made !== null) openDocument(made);
      })
      .catch(fail);
  };

  // Dropped files are uploaded into the folder shown.
  const area = useRef<HTMLDivElement>(null);
  const dropping = useDropTarget(
    area,
    folder === null || !mayCreate || openDoc !== null
      ? null
      : (drop) => {
          bridge.uploadDropped(id, folder, drop).catch(fail);
        },
  );

  opener.current = {
    open: (object, typeName, parentId) => {
      if (typeName === DOCUMENT) {
        openDocument(object);
      } else if (typeName === FILE) {
        if (parentId !== null) choosePlace({ kind: "folder", id: parentId });
        setChosen(object);
        setViewing(true);
      } else {
        choosePlace({ kind: "folder", id: object });
      }
    },
  };

  // The right-click menu over an item.
  const itemMenu = (target: DocsItem): ReactNode =>
    target.upload !== undefined ? (
      <>
        {target.upload.failed && (
          <MenuItem onAction={() => target.upload?.retry?.()}>
            {t("docs-app-upload-retry")}
          </MenuItem>
        )}
        <MenuItem
          onAction={() => {
            bridge
              .cancelUpload(id, target.id.slice("upload:".length))
              .catch(fail);
          }}
        >
          {t("docs-app-upload-cancel")}
        </MenuItem>
      </>
    ) : (
      <>
        <MenuItem onAction={() => open(target)}>{t("docs-app-open")}</MenuItem>
        {target.kind === "file" && (
          <MenuItem onAction={() => openInApp(target.id)}>
            {appShown === null || target.id !== chosen
              ? t("docs-app-open-in-app")
              : t("docs-app-open-in", { app: appShown })}
          </MenuItem>
        )}
        {/* On iOS the Icons view has no Details button on each item, as the list has: it is
            here, as Get Info is in Files (decision 0150). */}
        {ios && (
          <MenuItem onAction={() => showDetails(target)}>
            {t("docs-app-info")}
          </MenuItem>
        )}
        <MenuSeparator />
        <MenuItem onAction={() => setSheet({ kind: "rename", item: target })}>
          {t("docs-app-rename-item")}
        </MenuItem>
        <MenuItem onAction={() => setSheet({ kind: "move", item: target })}>
          {t("docs-app-move")}
        </MenuItem>
        <MenuItem onAction={() => star(target)}>
          {target.starred === true ? t("docs-app-unstar") : t("docs-app-star")}
        </MenuItem>
        <MenuItem onAction={() => setSheet({ kind: "share", item: target })}>
          {t("docs-app-share")}
        </MenuItem>
        <MenuItem onAction={() => copyLink(target.id)}>
          {t("docs-app-copy-link")}
        </MenuItem>
        <MenuSeparator />
        <MenuItem variant="danger" onAction={() => trash(target)}>
          {t("docs-app-trash")}
        </MenuItem>
      </>
    );

  const title = placeTitle(shownPlace, listing, t);
  const path = (listing?.path ?? []).slice(0, -1);
  const where = (listing?.path ?? [])
    .map((p) => containerName(p, t))
    .join(" › ");

  const tree = useMemo(() => {
    const spaces = navigation?.spaces ?? [];
    return foldersOf(
      spaces,
      openDoc !== null && parent !== null && parentListing !== null
        ? { folder: parent, items: parentListing.items }
        : null,
    );
  }, [navigation, openDoc, parent, parentListing]);
  const myTree = navigation?.myFiles ?? null;
  const expanded = useMemo(() => {
    const target = openDoc !== null ? parent : folder;
    return target === null
      ? []
      : pathTo(
          [...(myTree === null ? [] : [myTree]), ...(navigation?.spaces ?? [])],
          target,
        );
  }, [openDoc, parent, folder, myTree, navigation]);

  const newMenu = (
    <DocsNewMenu
      canCreate={mayCreate}
      on={{
        onDocument: newDocument,
        onTemplate: () => setSheet({ kind: "template" }),
        onFolder: () => setSheet({ kind: "newFolder" }),
        onImport: () => importInto(folder),
        onUpload: () => upload(folder),
      }}
    />
  );
  const docsNav = (
    <DocsNavFor
      place={
        openDoc !== null && parent !== null
          ? { kind: "folder", id: parent }
          : shownPlace
      }
      spaces={tree}
      expanded={expanded}
      onSelect={choosePlace}
      newMenu={newMenu}
      {...(openDoc === null ? {} : { open: openDoc })}
      onOpen={(object) => {
        const found = parentListing?.items.find((i) => i.id === object);
        if (found?.kind === "doc") openDocument(object);
        else if (found !== undefined && parent !== null) {
          choosePlace({ kind: "folder", id: parent });
          setChosen(object);
          setViewing(true);
        }
      }}
    />
  );

  const savedNotice =
    savedCopy === undefined ? null : (
      <SavedPrompt
        name={savedCopy.name}
        app={appShown ?? t("docs-app-its-app")}
        number={(versionsShown?.[0]?.number ?? 0) + 1}
        onUpload={() => {
          bridge
            .uploadSaved(id, savedCopy.file)
            .then(() => {
              setSaved((now) => now.filter((c) => c.file !== savedCopy.file));
              setAsked((n) => n + 1);
            })
            .catch(fail);
        }}
        onLater={() =>
          setSaved((now) => now.filter((c) => c.file !== savedCopy.file))
        }
      />
    );

  const detail =
    item === null ? null : (
      <FileDetail
        item={item}
        where={where}
        canCheckOut={itemVerbs === null || itemVerbs.has("edit")}
        canCheckIn={itemVerbs?.has("manage") ?? false}
        versions={online ? versionsShown : null}
        access={online ? accessShown : null}
        app={appShown}
        {...(savedNotice === null ? {} : { notice: savedNotice })}
        on={{
          onOpen: () => open(item),
          ...(item.kind === "file"
            ? { onOpenInApp: () => openInApp(item.id) }
            : {}),
          onCopyLink: () => copyLink(item.id),
          onCheckOut: () => {
            bridge.checkOutFile(id, item.id).catch(fail);
          },
          onCheckIn: () => {
            bridge.checkInFile(id, item.id).catch(fail);
          },
          onRestore: (version) => {
            bridge
              .restoreFileVersion(id, item.id, version.number)
              .then(() => setAsked((n) => n + 1))
              .catch(fail);
          },
          onShare: () => setSheet({ kind: "share", item }),
        }}
      />
    );

  // Above the list: a drop about to land, being offline, or a copy saved for a file not chosen.
  const notice = dropping ? (
    <Banner tone="info" title={t("docs-app-drop", { folder: title })} />
  ) : !online ? (
    <Banner tone="info" title={t("docs-app-offline")} />
  ) : anySaved !== undefined && savedCopy === undefined ? (
    <SavedElsewhere copy={anySaved} onShow={(copy) => showFile(copy.file)} />
  ) : null;

  const columns: readonly FileColumn[] =
    view !== "columns"
      ? []
      : listing === null
        ? []
        : place?.kind !== "folder"
          ? [{ id: "place", label: title, items: shown, selected: chosen }]
          : [
              ...columnPath.slice(0, -1).map((p, index): FileColumn => {
                const held = columnListings[index];
                return {
                  id: p.id,
                  label: containerName(p, t),
                  items: (held?.items ?? []).map(toItem),
                  selected: columnPath[index + 1]?.id ?? null,
                };
              }),
              {
                id: listing.path.at(-1)?.id ?? "place",
                label: title,
                items: shown,
                selected: chosen,
              },
            ];

  const list = (
    <FileListPane
      path={path.map((p) => containerName(p, t))}
      onPath={(index) => {
        const target = path[index];
        if (target !== undefined)
          choosePlace({ kind: "folder", id: target.id });
      }}
      title={title}
      search={search}
      onSearch={setSearch}
      view={view}
      onView={setView}
      {...(mayCreate ? { onUpload: () => upload(folder) } : {})}
      notice={notice}
      onBlank={() => setChosen(null)}
      filters={<FileFilters filter={filter} onFilter={setFilter} />}
    >
      {listing === null ? null : view === "icons" ? (
        <FileIcons
          items={shown}
          selected={chosen}
          onSelect={(i) => setChosen(i.id)}
          onOpen={open}
          itemMenu={itemMenu}
        />
      ) : view === "columns" ? (
        <FileColumns
          columns={columns}
          onSelect={(_column, picked) => {
            if (picked.kind === "folder")
              choosePlace({ kind: "folder", id: picked.id });
            else setChosen(picked.id);
          }}
          onOpen={open}
          end={detail}
        />
      ) : (
        <FileTable
          items={shown}
          selected={chosen}
          onSelect={(i) => setChosen(i.id)}
          onOpen={open}
          itemMenu={itemMenu}
          sort={sort}
          onSort={setSort}
        />
      )}
    </FileListPane>
  );

  const fileViewer =
    item !== null && viewing && item.kind === "file" ? (
      <FileViewer
        item={item}
        folder={title}
        onBack={() => setViewing(false)}
        preview={previewOf(item.mediaType, (preview) =>
          bridge.blobUrl(id, item.id, preview ? { preview: true } : {}),
        )}
        app={appShown}
        onOpen={() => openInApp(item.id)}
        // On iOS the share sheet that Open in shows saves to Files (decision 0151).
        {...(ios
          ? {}
          : {
              onDownload: () => {
                bridge.saveAttachment(id, item.id).catch(fail);
              },
            })}
        onShare={() => setSheet({ kind: "share", item })}
      />
    ) : null;
  // A text or Markdown file opens in the editor (decision 0115); the viewer shows it when it
  // cannot be edited here.
  const viewer =
    item !== null &&
    fileViewer !== null &&
    textFormatOf(item.name, item.mediaType) !== null ? (
      <OpenTextFile
        key={item.id}
        account={id}
        file={item.id}
        path={(listing?.path ?? []).map((p) => containerName(p, t))}
        onPath={(index) => {
          const target = listing?.path[index];
          if (target !== undefined)
            choosePlace({ kind: "folder", id: target.id });
        }}
        onClose={() => setViewing(false)}
        editable={
          (itemVerbs === null || itemVerbs.has("edit")) &&
          (item.checkOut === null || item.checkOut.by === me)
        }
        online={online}
        app={appShown}
        onOpenInApp={() => openInApp(item.id)}
        fallback={fileViewer}
      />
    ) : (
      fileViewer
    );

  // What is open while the person looks is read: their notifications about the document or
  // file, and about its comments, are marked read (decision 0145).
  const looking = useLooking();
  const reading =
    openDoc ?? (item !== null && viewing && item.kind === "file" ? item.id : null);
  useEffect(() => {
    if (!looking || reading === null) return;
    bridge.readNotificationsUnder(id, reading).catch(fail);
  }, [looking, reading, id, fail]);

  const docItem = parentListing?.items.find((i) => i.id === openDoc) ?? null;
  const docPath = (parentListing?.path ?? []).map((p) => containerName(p, t));
  const docTitle = docItem?.name ?? "";
  const document =
    openDoc === null ? null : (
      <OpenDocument
        key={openDoc}
        account={id}
        document={openDoc}
        me={me}
        title={docTitle}
        path={docPath}
        onPath={(index) => {
          const target = parentListing?.path[index];
          if (target !== undefined)
            choosePlace({ kind: "folder", id: target.id });
        }}
        menu={
          docItem === null ? null : (
            <DocFileMenu
              folder={docPath.at(-1) ?? ""}
              starred={docItem.starred}
              on={{
                onRename: () =>
                  setSheet({ kind: "rename", item: toItem(docItem) }),
                onMove: () => setSheet({ kind: "move", item: toItem(docItem) }),
                onDuplicate: () => {
                  if (parent === null) return;
                  bridge
                    .createFromTemplate(
                      id,
                      parent,
                      t("docs-app-copy-of", { name: docItem.name }),
                      docItem.id,
                      language(),
                    )
                    .then(openDocument)
                    .catch(fail);
                },
                onStar: () => star(docItem),
                onDownload: (format) =>
                  download(docItem.id, docItem.name, FORMATS[format]),
                onShowInFolder: () => {
                  if (parent === null) return;
                  choosePlace({ kind: "folder", id: parent });
                  setChosen(docItem.id);
                },
                onTrash: () => trash(toItem(docItem)),
              }}
            />
          )
        }
        nav={docsNav}
        sidebar={sidebar}
        onSidebar={setSidebar}
        mode={mode}
        onMode={setMode}
        panel={panel}
        onPanel={setPanel}
        onShare={() => {
          if (docItem !== null)
            setSheet({ kind: "share", item: toItem(docItem) });
        }}
        onClose={() => setOpenDoc(null)}
        verbs={docVerbs}
        online={online}
        onChooseImages={
          parent === null
            ? null
            : () => bridge.uploadChosen(id, parent, t("docs-app-image-title"))
        }
        fail={fail}
        commentNow={commentNow}
        onAccess={tellAccess}
      />
    );

  // On iOS the document's own items in the system's bar, and its "…" menu (decision 0130): the
  // Mac's header and file menu, which the page does not draw there.
  const docTarget = docItem === null ? null : toItem(docItem);
  // Versions and Details, in the bar where there is room for them and in the menu where not.
  const docAside: readonly AppItem[] =
    docTarget === null
      ? []
      : [
          {
            id: "versions",
            title: t("docs-app-command-versions"),
            run: () =>
              setPanel((now) => (now === "versions" ? null : "versions")),
          },
          {
            id: "info",
            title: t("docs-app-info"),
            run: () => {
              setChosen(docTarget.id);
              setDocInfo(true);
            },
          },
        ];
  const docItems: readonly AppItem[] =
    docTarget === null
      ? []
      : [
          {
            // Beside the list, closing leaves nothing chosen there, rather than the document's
            // details in its place.
            id: "close",
            title: t("docs-app-command-close"),
            run: () => {
              setOpenDoc(null);
              setDocInfo(false);
              setChosen(null);
            },
          },
          {
            id: "share",
            title: t("docs-app-share"),
            run: () => setSheet({ kind: "share", item: docTarget }),
          },
          {
            id: "comments",
            title: t("docs-app-command-comments"),
            run: () =>
              setPanel((now) => (now === "comments" ? null : "comments")),
          },
          ...(narrowBar ? [] : docAside),
        ];
  const docMenu: readonly AppMenuItem[] =
    docItem === null || docTarget === null
      ? []
      : [
          ...(narrowBar ? docAside : []),
          // A switch, ticked while on, as the 0139 mockup has it: the page has no Editing and
          // Suggesting under iOS's bar, which says "Suggesting" under the title (decision 0149).
          ...(shownAccess === "edit"
            ? [
                {
                  id: "suggest",
                  title: t("docs-app-command-suggest"),
                  checked: mode === "suggesting",
                  run: () =>
                    setMode(mode === "suggesting" ? "editing" : "suggesting"),
                },
              ]
            : []),
          {
            id: "rename",
            title: t("docs-app-rename-item"),
            run: () => setSheet({ kind: "rename", item: docTarget }),
          },
          {
            id: "move",
            title: t("docs-app-move"),
            run: () => setSheet({ kind: "move", item: docTarget }),
          },
          {
            id: "duplicate",
            title: t("docs-app-duplicate"),
            enabled: parent !== null,
            run: () => {
              if (parent === null) return;
              bridge
                .createFromTemplate(
                  id,
                  parent,
                  t("docs-app-copy-of", { name: docItem.name }),
                  docItem.id,
                  language(),
                )
                .then(openDocument)
                .catch(fail);
            },
          },
          {
            id: "star",
            title: docItem.starred ? t("docs-app-unstar") : t("docs-app-star"),
            run: () => star(docItem),
          },
          {
            id: "download-pdf",
            title: t("docs-app-download-pdf"),
            run: () => download(docItem.id, docItem.name, FORMATS.pdf),
          },
          {
            id: "download-docx",
            title: t("docs-app-download-docx"),
            run: () => download(docItem.id, docItem.name, FORMATS.docx),
          },
          {
            id: "download-markdown",
            title: t("docs-app-download-markdown"),
            run: () => download(docItem.id, docItem.name, FORMATS.markdown),
          },
          {
            id: "trash",
            title: t("docs-app-trash"),
            run: () => trash(docTarget),
          },
        ];

  const allFolders = useMemo(
    () => [
      ...(myTree === null
        ? []
        : [{ ...myTree, children: foldersOf(myTree.children, null) }]),
      ...foldersOf(navigation?.spaces ?? [], null),
    ],
    [myTree, navigation],
  );

  const sheets =
    sheet === null ? null : sheet.kind === "newFolder" ? (
      <NameSheet
        title={t("docs-app-new-folder")}
        label={t("docs-app-name-label")}
        initial={freeName(t("docs-app-untitled-folder"), names)}
        action={t("docs-app-create")}
        onDone={(name) => {
          if (folder !== null)
            bridge.createFolder(id, folder, name).catch(fail);
        }}
        onClose={() => setSheet(null)}
      />
    ) : sheet.kind === "rename" ? (
      <NameSheet
        title={t("docs-app-rename", { name: sheet.item.name })}
        label={
          sheet.item.kind === "doc"
            ? t("docs-app-title-label")
            : t("docs-app-name-label")
        }
        initial={sheet.item.name}
        action={t("docs-app-rename-button")}
        onDone={(name) => {
          bridge
            .update(
              id,
              sheet.item.id,
              sheet.item.kind === "doc" ? { title: name } : { name },
            )
            .catch(fail);
        }}
        onClose={() => setSheet(null)}
      />
    ) : sheet.kind === "move" ? (
      <MoveSheet
        name={sheet.item.name}
        folders={allFolders}
        from={[
          parentOf(sheet.item, listing, parentListing) ?? "",
          ...(sheet.item.kind === "folder" ? [sheet.item.id] : []),
        ]}
        onMove={(to) => {
          bridge.moveObject(id, sheet.item.id, to).catch(fail);
        }}
        onClose={() => setSheet(null)}
      />
    ) : sheet.kind === "template" ? (
      <Templates
        account={id}
        space={space}
        onChoose={(template) => {
          if (folder === null) return;
          bridge
            .createFromTemplate(
              id,
              folder,
              freeName(template.title, names),
              template.id,
              language(),
            )
            .then(openDocument)
            .catch(fail);
        }}
        onClose={() => setSheet(null)}
        fail={fail}
      />
    ) : (
      <ShareFor
        account={id}
        item={sheet.item}
        access={online ? accessShown : null}
        parentName={
          nameOf(parentOf(sheet.item, listing, parentListing) ?? "").name
        }
        directory={directory}
        fail={fail}
        onChanged={() => setAsked((n) => n + 1)}
        onClose={() => setSheet(null)}
        onCopyLink={() => copyLink(sheet.item.id)}
      />
    );

  const content = (
    <ChatEnvironmentProvider value={environment}>
      <div ref={area} className="cl-docs-app">
        {document ?? (
          <DocsLayout
            nav={docsNav}
            list={viewer ?? list}
            detail={view === "columns" || viewer !== null ? null : detail}
            reading={viewer === null && item !== null}
          />
        )}
      </div>
      {sheets}
    </ChatEnvironmentProvider>
  );

  // In iOS's stack (decision 0127): the places; each list or folder gone into over them, as in
  // the Files app (decision 0130); and over that, what is open from it: a document, a file, or
  // what is known of an item. Another folder or item is a screen of its own.
  const within = (node: ReactNode): ReactNode => (
    <ChatEnvironmentProvider value={environment}>
      {node}
    </ChatEnvironmentProvider>
  );
  const levels: AppLevel[] = [
    { id: "places", title: t("docs-app-name"), content: within(docsNav) },
  ];
  // A list's own commands, where new things may go: the Mac's File menu.
  const folderMenu: readonly AppMenuItem[] = mayCreate
    ? [
        {
          id: "new-folder",
          title: t("docs-app-command-new-folder"),
          run: () => setSheet({ kind: "newFolder" }),
        },
        // On iOS from the photo library, the camera or Files, in the order of Chat's "+"
        // (decisions 0142, 0150); on the Mac the Open panel.
        ios
          ? {
              id: "upload",
              title: t("docs-app-upload-menu"),
              items: [
                {
                  id: "upload-photos",
                  title: t("docs-app-upload-photos"),
                  run: () => uploadInto(folder, (into) => uploadPhotos(id, into)),
                },
                {
                  id: "upload-camera",
                  title: t("docs-app-upload-camera"),
                  run: () =>
                    uploadInto(folder, (into) =>
                      uploadPhoto(id, into, t("attach-photo-name")),
                    ),
                },
                {
                  id: "upload-file",
                  title: t("docs-app-upload-file"),
                  run: () => upload(folder),
                },
              ],
            }
          : {
              id: "upload",
              title: t("docs-app-command-upload"),
              run: () => upload(folder),
            },
        {
          id: "import",
          title: t("docs-app-command-import"),
          run: () => importInto(folder),
        },
      ]
    : [];
  // On iOS a list is shown as icons or as a list, as the Files app's "…" menu chooses; the
  // Mac's columns are not offered (decision 0150).
  const iconsShown = view === "icons";
  const listMenu: readonly AppMenuItem[] = [
    {
      id: "view-icons",
      title: t("docs-app-view-icons"),
      checked: iconsShown,
      run: () => setView("icons"),
    },
    {
      id: "view-list",
      title: t("docs-app-view-list"),
      checked: !iconsShown,
      run: () => setView("list"),
    },
    ...folderMenu,
  ];
  // What is open or chosen stays a level after the places are gone back to: in two columns it
  // is beside them (decision 0128). In one, going back to them leaves it.
  if (!browsing) {
    let under = 0;
    stackTrail.forEach((key, index) => {
      const front = index === stackTrail.length - 1;
      const held = front
        ? null
        : placeFor(shownOf(key), mine) === null
          ? null
          : (underListings[under++] ?? null);
      const items = front ? shown : (held?.items ?? []).map(toItem);
      levels.push({
        id: `list.${key}`,
        title: front ? title : placeTitle(shownOf(key), held, t),
        content: within(
          iconsShown ? (
            <FileIcons
              items={items}
              selected={chosen}
              onSelect={(target) => setChosen(target.id)}
              onOpen={(target) => {
                chose();
                open(target);
              }}
              itemMenu={itemMenu}
            />
          ) : (
          <FileStack
            items={items}
            loading={front ? listing === null : held === null}
            {...(front ? { notice } : {})}
            onOpen={(target) => {
              chose();
              open(target);
            }}
            onDetails={(target) => {
              chose();
              showDetails(target);
            }}
          />
          ),
        ),
        ...(front ? { menu: listMenu } : {}),
      });
    });
  }
  const folders = levels.length;
  const shareItem = (target: DocsItem): AppItem => ({
    id: "share",
    title: t("docs-app-share"),
    run: () => setSheet({ kind: "share", item: target }),
  });
  const infoItem = (target: DocsItem): AppItem => ({
    id: "info",
    title: t("docs-app-info"),
    run: () => {
      setChosen(target.id);
      setDocInfo(true);
    },
  });
  if (openDoc !== null && document !== null) {
    levels.push({
      id: `open.${openDoc}`,
      title: docTitle === "" ? t("docs-app-name") : docTitle,
      subtitle:
        shownAccess === "view"
          ? t("docs-app-subtitle-read-only")
          : shownAccess === "comment" || mode === "suggesting"
            ? t("docs-app-subtitle-suggesting")
            : "",
      content: within(document),
      task: true,
      items: docItems,
      menu: docMenu,
    });
    // What is known of it, over it: the Mac shows the same beside the list.
    if (docInfo && item !== null && item.id === openDoc && detail !== null) {
      levels.push({
        id: `info.${item.id}`,
        title: t("docs-app-info"),
        content: within(detail),
        task: true,
      });
    }
  } else if (item !== null && viewer !== null) {
    levels.push({
      id: `open.${item.id}`,
      title: item.name,
      content: within(viewer),
      task: true,
      items: [shareItem(item), infoItem(item)],
    });
    if (docInfo && detail !== null) {
      levels.push({
        id: `info.${item.id}`,
        title: t("docs-app-info"),
        content: within(detail),
        task: true,
      });
    }
  } else if (item !== null && detail !== null) {
    levels.push({
      id: `info.${item.id}`,
      title: item.name,
      content: within(detail),
      task: true,
      items: [shareItem(item)],
    });
  }

  // Where Docs is, for the other page of two columns to follow (decision 0128).
  const location = JSON.stringify({
    place: shownPlace,
    chosen,
    viewing,
    open: openDoc,
    info: docInfo,
    suggesting: mode === "suggesting",
    browsing,
    trail: stackTrail,
  } satisfies DocsLocation);
  const go = useCallback(
    (to: string) => {
      const where = docsLocation(to);
      if (where === null) return;
      setShownPlace(where.place);
      setChosen(where.chosen);
      setViewing(where.viewing);
      setOpenDoc(where.open);
      setDocInfo(where.info);
      setMode(where.suggesting ? "suggesting" : "editing");
      setBrowsing(where.browsing);
      setTrail(where.trail);
    },
    [setShownPlace],
  );

  const doc = docItem;
  const commands: AppCommands = {
    file: [
      {
        id: "new-document",
        label: t("docs-app-command-new"),
        shortcut: "Meta+N",
        enabled: mayCreate && openDoc === null,
        run: newDocument,
      },
      {
        id: "new-folder",
        label: t("docs-app-command-new-folder"),
        shortcut: "Shift+Meta+N",
        enabled: mayCreate && openDoc === null,
        run: () => setSheet({ kind: "newFolder" }),
      },
      {
        id: "import",
        label: t("docs-app-command-import"),
        shortcut: null,
        enabled: mayCreate && openDoc === null,
        run: () => importInto(folder),
      },
      {
        id: "upload",
        label: t("docs-app-command-upload"),
        shortcut: null,
        enabled: mayCreate && openDoc === null,
        run: () => upload(folder),
      },
    ],
    menu: {
      label: t("docs-app-menu"),
      items: [
        {
          id: "comment",
          label: t("docs-app-command-comment"),
          shortcut: "Alt+Meta+M",
          enabled:
            openDoc !== null && (docVerbs === null || docVerbs.has("comment")),
          run: () => commentNow.current?.(),
        },
        {
          id: "suggest",
          label:
            mode === "suggesting"
              ? t("docs-app-command-edit-directly")
              : t("docs-app-command-suggest"),
          shortcut: "Shift+Meta+E",
          enabled:
            openDoc !== null && (docVerbs === null || docVerbs.has("edit")),
          run: () => setMode(mode === "suggesting" ? "editing" : "suggesting"),
        },
        {
          id: "comments",
          label: t("docs-app-command-comments"),
          shortcut: "Shift+Meta+M",
          enabled: openDoc !== null,
          run: () => setPanel(panel === "comments" ? null : "comments"),
        },
        {
          id: "versions",
          label: t("docs-app-command-versions"),
          shortcut: null,
          enabled: openDoc !== null && online,
          run: () => setPanel(panel === "versions" ? null : "versions"),
        },
        null,
        {
          id: "star",
          label:
            (doc ?? item)?.starred === true
              ? t("docs-app-unstar")
              : t("docs-app-star"),
          shortcut: null,
          enabled: (doc ?? item) !== null,
          run: () => star(doc ?? item ?? { id: "" }),
        },
        {
          id: "share",
          label: t("docs-app-share"),
          shortcut: null,
          enabled: (doc ?? item) !== null,
          run: () => {
            const target = doc === null ? item : toItem(doc);
            if (target !== null) setSheet({ kind: "share", item: target });
          },
        },
        {
          id: "sidebar",
          label: sidebar
            ? t("docs-app-command-hide-sidebar")
            : t("docs-app-command-show-sidebar"),
          shortcut: "Alt+Meta+S",
          enabled: openDoc !== null,
          run: () => setSidebar(!sidebar),
        },
        {
          id: "close",
          label: t("docs-app-command-close"),
          shortcut: null,
          enabled: openDoc !== null,
          run: () => setOpenDoc(null),
        },
      ],
    },
  };

  return {
    title: openDoc !== null ? docTitle || t("docs-app-name") : title,
    navigator: (
      <ChatEnvironmentProvider value={environment}>
        {docsNav}
      </ChatEnvironmentProvider>
    ),
    content,
    levels: {
      levels,
      back: (depth, keepsChosen) => {
        // The details are the level in front while shown: any way back leaves them.
        if (docInfo && depth < levels.length && !keepsChosen) setDocInfo(false);
        // Back past what is open from the list closes it, unless it stays beside the list.
        if (depth < folders + 1 && !keepsChosen) {
          setOpenDoc(null);
          setViewing(false);
          setChosen(null);
          setDocInfo(false);
        }
        // Back among the places gone into: the one left in front is shown.
        if (depth < 2) setBrowsing(true);
        else if (depth < folders) backTo(depth - 2, keepsChosen);
      },
      around: within(sheets),
      location,
      go,
      nothing: t("docs-app-choose"),
      chosen: choices,
      // In a folder the person may add to; elsewhere, as in Recent, there is nowhere to put one.
      ...(mayCreate
        ? {
            create: {
              title: t("docs-app-command-new"),
              kind: "add" as const,
              run: newDocument,
            },
          }
        : {}),
    },
    commands,
  };
}

/** The person's language, for a starter's words. */
function language(): string {
  return typeof navigator === "undefined" ? "en" : navigator.language;
}

/** A container in the tree, by id. */
function findNode<
  N extends { readonly id: string; readonly children: readonly N[] },
>(nodes: readonly N[], id: string): N | undefined {
  for (const node of nodes) {
    if (node.id === id) return node;
    const below = findNode(node.children, id);
    if (below !== undefined) return below;
  }
  return undefined;
}

/** The folder an item is in, as the listings shown say. */
function parentOf(
  item: DocsItem,
  listing: DocsListing | null,
  parentListing: DocsListing | null,
): string | null {
  for (const l of [listing, parentListing]) {
    const found = l?.items.find((i) => i.id === item.id);
    if (found !== undefined) return found.parent;
  }
  return null;
}

/** Docs' navigator, which closes the column's title panel once something is chosen there. */
function DocsNavFor(props: Parameters<typeof DocsNav>[0]): ReactNode {
  const { closeNavigator } = useColumn();
  return (
    <DocsNav
      {...props}
      onSelect={(place) => {
        props.onSelect(place);
        closeNavigator();
      }}
      {...(props.onOpen === undefined
        ? {}
        : {
            onOpen: (object: string) => {
              props.onOpen?.(object);
              closeNavigator();
            },
          })}
    />
  );
}

/** A copy saved in its app, for a file not chosen: a line that shows it. */
function SavedElsewhere({
  copy,
  onShow,
}: {
  readonly copy: FileSaved;
  readonly onShow: (copy: FileSaved) => void;
}): ReactNode {
  const t = useStrings();
  return (
    <Banner
      tone="success"
      title={t("docs-app-saved-elsewhere", { name: copy.name })}
      actions={
        <Button onPress={() => onShow(copy)}>{t("docs-app-saved-show")}</Button>
      }
    />
  );
}

/** Choosing a template: the space's own, then the starters, named in the person's language. */
function Templates({
  account,
  space,
  onChoose,
  onClose,
  fail,
}: {
  readonly account: string;
  readonly space: string | null;
  readonly onChoose: (template: TemplateChoice) => void;
  readonly onClose: () => void;
  readonly fail: (error: unknown) => void;
}): ReactNode {
  const t = useStrings();
  const [templates, setTemplates] = useState<readonly TemplateView[] | null>(
    null,
  );
  useEffect(() => {
    let live = true;
    // Outside a space, as in My files, only the starters are offered.
    const asked =
      space === null
        ? Promise.resolve<readonly TemplateView[]>(STARTERS)
        : bridge.templates(account, space);
    asked
      .then((views) => {
        if (live) setTemplates(views);
      })
      .catch(fail);
    return () => {
      live = false;
    };
  }, [account, space, fail]);
  const choices =
    templates?.map((v) => ({
      id: v.id,
      title: v.starter === null ? v.title : starterTitle(v.starter, v.title, t),
      own: v.starter === null,
    })) ?? null;
  return (
    <TemplateSheet templates={choices} onChoose={onChoose} onClose={onClose} />
  );
}

interface ShareForProps {
  readonly account: string;
  readonly item: DocsItem;
  readonly access: readonly AccessEntry[] | null;
  readonly parentName: string;
  readonly directory: DirectoryView | null;
  readonly fail: (error: unknown) => void;
  readonly onChanged: () => void;
  readonly onClose: () => void;
  readonly onCopyLink: () => void;
}

/** The sharing sheet for an item: grants made, changed and taken away through the core. */
function ShareFor({
  account,
  item,
  access,
  parentName,
  directory,
  fail,
  onChanged,
  onClose,
  onCopyLink,
}: ShareForProps): ReactNode {
  const verbs = useVerbs(account, item.id, item.modified);
  // Whether it inherits, as the device holds it; until read, as most things do.
  const [inherits, setInherits] = useState(true);
  useEffect(() => {
    let live = true;
    bridge
      .object(account, item.id)
      .then((found) => {
        if (live && found !== null) setInherits(found.inherits);
      })
      .catch(fail);
    return () => {
      live = false;
    };
  }, [account, item.id, fail]);
  const candidates = useMemo(
    () => [
      ...(directory?.people ?? [])
        .filter((p) => p.active)
        .map((p) => ({ id: p.id, name: p.name })),
      ...(directory?.groups ?? []).map((g) => ({ id: g.id, name: g.name })),
    ],
    [directory],
  );
  const changed = (done: Promise<unknown>): void => {
    done.then(onChanged).catch(fail);
  };
  return (
    <ShareSheet
      isOpen
      onOpenChange={(isOpen) => {
        if (!isOpen) onClose();
      }}
      item={item}
      access={access}
      parent={parentName}
      inherits={inherits}
      canShare={verbs === null || verbs.has("share")}
      canManage={item.kind === "folder" && (verbs?.has("manage") ?? false)}
      candidates={candidates}
      onAdd={(principal, role) =>
        changed(bridge.grant(account, item.id, principal, roleName(role)))
      }
      onInherit={(next) => {
        setInherits(next);
        changed(bridge.setInherits(account, item.id, next));
      }}
      onRole={(entry, role) => {
        const principal = entry.who.id;
        changed(
          bridge
            .revoke(account, item.id, entry.id)
            .then(() =>
              bridge.grant(account, item.id, principal, roleName(role)),
            ),
        );
      }}
      onRemove={(entry) => changed(bridge.revoke(account, item.id, entry.id))}
      onCopyLink={onCopyLink}
    />
  );
}
