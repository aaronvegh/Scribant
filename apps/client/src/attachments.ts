/**
 * Attaching files, in any window (decision 0076): from the system's Open panel, a paste, or a
 * drop, through the core, which seals each into the cache and uploads it. What is attached is
 * shown with its progress from the live list of uploads, which changes as each part is sent,
 * over what the views know of each file.
 *
 * A file taken out of a composer is let go once the draft no longer names it: its upload is
 * cancelled after the draft is kept, as the core requires.
 */

import { useCallback, useMemo, useRef, useState } from "react";
import * as bridge from "@scribant/bridge";
import type { AttachmentView, OutboxEntryView, UploadView } from "@scribant/bridge";
import type { Attached, Attachment, AttachmentActions } from "@scribant/ui";

import { pressedRect } from "./system/pressed.ts";
import { iosShell } from "./system/useIosShell.ts";
import { useLive } from "./useLive.ts";

/**
 * On iOS, shows an attached file in Docs' viewer, pushed over the app it is in (decision 0151);
 * `null` on the Mac, where it opens in its own app.
 */
export type ViewFile = ((file: string) => void) | null;

/** Hands a plain copy of `file` to iOS's share sheet, pointing at what was pressed (decision 0150). */
export function shareFile(account: string, file: string, fail: (error: unknown) => void): void {
  const at = pressedRect();
  bridge
    .shareCopy(account, file)
    .then((copy) => iosShell().share(copy, at))
    .catch(fail);
}

/**
 * What can be done with an attachment's file, through the bridge. On iOS it opens in the
 * viewer, and is saved through the share sheet's Save to Files (decision 0151).
 */
export function fileActions(account: string, fail: (error: unknown) => void, view: ViewFile = null): AttachmentActions {
  return {
    url: (file, thumbnail) => bridge.blobUrl(account, file, { thumbnail }),
    open: (file) => {
      if (view !== null) {
        view(file);
        return;
      }
      bridge.openAttachment(account, file).catch(fail);
    },
    save: (file) => {
      if (view !== null) {
        shareFile(account, file, fail);
        return;
      }
      bridge.saveAttachment(account, file).catch(fail);
    },
    retry: (upload) => {
      bridge.retryUpload(account, upload).catch(fail);
    },
  };
}

/** An upload as the file it attaches, before the file arrives by sync. */
function fromUpload(upload: UploadView, file: string): Attachment {
  return {
    id: file,
    name: upload.name,
    mediaType: upload.mediaType,
    size: upload.size,
    thumbnail: false,
    width: null,
    height: null,
    restricted: false,
    upload: null,
  };
}

/** A just-attached file, from its upload. */
export function attachedFrom(upload: UploadView): Attached | null {
  return upload.attachment === null ? null : { id: upload.attachment, name: upload.name, mediaType: upload.mediaType };
}

/** This device's uploads of files to attach, by file, as they go. */
export function useAttaching(account: string): ReadonlyMap<string, UploadView> {
  const live = useLive(account, { kind: "uploads" });
  return useMemo(() => {
    const map = new Map<string, UploadView>();
    if (live.state === "ready") {
      for (const upload of live.value) {
        if (upload.attachment !== null) map.set(upload.attachment, upload);
      }
    }
    return map;
  }, [live]);
}

/** `attachments` with their progress as it is now. */
export function withProgress(attachments: readonly AttachmentView[], uploads: ReadonlyMap<string, UploadView>): readonly Attachment[] {
  return attachments.map((a) => {
    const upload = uploads.get(a.id);
    return upload === undefined ? { ...a, upload: null } : { ...(a.restricted ? fromUpload(upload, a.id) : a), upload };
  });
}

/** Reads pasted files as base64, for the bridge. */
async function base64(file: File): Promise<string> {
  const bytes = new Uint8Array(await file.arrayBuffer());
  let binary = "";
  const chunk = 0x8000;
  for (let at = 0; at < bytes.length; at += chunk) {
    binary += String.fromCharCode(...bytes.subarray(at, at + chunk));
  }
  return btoa(binary);
}

/** Attaches pasted files, one after another; `unnamed` names one the clipboard did not. */
export async function attachPasted(account: string, files: readonly File[], unnamed: string): Promise<readonly UploadView[]> {
  const done: UploadView[] = [];
  for (const file of files) {
    done.push(await bridge.attachPasted(account, file.name.trim() === "" ? unnamed : file.name, file.type, await base64(file)));
  }
  return done;
}

/** A file as it is shown: from what views know of it, or what its upload said, with progress. */
function resolved(id: string, known: readonly AttachmentView[], added: ReadonlyMap<string, Attachment>, uploads: ReadonlyMap<string, UploadView>): Attachment {
  const view = known.find((k) => k.id === id && !k.restricted);
  const base: Attachment =
    view === undefined
      ? (added.get(id) ?? { id, name: null, mediaType: null, size: null, thumbnail: false, width: null, height: null, restricted: true, upload: null })
      : { ...view, upload: null };
  const upload = uploads.get(id);
  return upload === undefined ? base : { ...(base.restricted ? fromUpload(upload, id) : base), upload };
}

/** Files attached in a window: shown from `known`, the views of them, or what their uploads said. */
export function useFiles(uploads: ReadonlyMap<string, UploadView>, known: readonly AttachmentView[]): {
  readonly resolve: (ids: readonly string[]) => readonly Attachment[];
  readonly remember: (uploads: readonly UploadView[]) => void;
} {
  const [added, setAdded] = useState<ReadonlyMap<string, Attachment>>(new Map());
  const remember = useCallback((more: readonly UploadView[]) => {
    setAdded((before) => new Map([...before, ...more.flatMap((u) => (u.attachment === null ? [] : [[u.attachment, fromUpload(u, u.attachment)] as const]))]));
  }, []);
  const resolve = useCallback((ids: readonly string[]) => ids.map((id) => resolved(id, known, added, uploads)), [known, added, uploads]);
  return { resolve, remember };
}

export interface Attachments {
  /** The files attached, by id, in order. */
  readonly ids: readonly string[];
  /** As they are shown, with their progress. */
  readonly views: readonly Attachment[];
  /** Adds files just attached. */
  readonly add: (uploads: readonly UploadView[]) => void;
  /** Takes one out; its upload stops once `saved` says the draft no longer names it. */
  readonly remove: (file: string) => void;
  /** Empties the list, as when the message is sent: the files go with it. */
  readonly clear: () => void;
  /** The draft was kept: files taken out may now stop uploading. */
  readonly saved: () => void;
}

/**
 * A composer's files: those its draft held when it opened, and those attached since. `initial`
 * is null until the draft is known; the files start from it then. Each is shown from `known`,
 * the views of it, or what its upload said, with the upload's progress.
 */
export function useAttachments(account: string, initial: readonly AttachmentView[] | null, uploads: ReadonlyMap<string, UploadView>, known: readonly AttachmentView[] = []): Attachments {
  const [ids, setIds] = useState<readonly string[]>(() => (initial ?? []).map((a) => a.id));
  const [seeded, setSeeded] = useState(initial !== null);
  if (!seeded && initial !== null) {
    // The draft is known now: its files are where the composer starts.
    setSeeded(true);
    setIds(initial.map((a) => a.id));
  }
  const files = useFiles(uploads, known);
  const letGo = useRef<string[]>([]);
  const views = useMemo(() => files.resolve(ids), [files, ids]);

  const { remember } = files;
  const add = useCallback(
    (more: readonly UploadView[]) => {
      remember(more);
      const added = more.flatMap((u) => (u.attachment === null ? [] : [u.attachment]));
      setIds((before) => [...before, ...added.filter((id) => !before.includes(id))]);
    },
    [remember],
  );
  const remove = useCallback((file: string) => {
    letGo.current.push(file);
    setIds((before) => before.filter((id) => id !== file));
  }, []);
  const clear = useCallback(() => {
    letGo.current = [];
    setIds([]);
  }, []);
  const saved = useCallback(() => {
    const gone = letGo.current;
    letGo.current = [];
    for (const file of gone) {
      // Named by a change still waiting, as when the same file was attached again, it uploads on.
      bridge.cancelAttachment(account, file).catch((error: unknown) => console.debug("letting go of an attachment", error));
    }
  }, [account]);

  return { ids, views, add, remove, clear, saved };
}

/** What a change held for its files says: the first file that stopped, to try again. */
export interface Held {
  /** The outbox change, to discard it. */
  readonly change: string;
  readonly stopped: UploadView | null;
}

/** The changes held for files still uploading, by the object they change. */
export function useHeld(account: string, uploads: ReadonlyMap<string, UploadView>): ReadonlyMap<string, Held> {
  const outbox = useLive(account, { kind: "outbox" });
  return useMemo(() => {
    const held = new Map<string, Held>();
    const entries: readonly OutboxEntryView[] = outbox.state === "ready" ? outbox.value : [];
    for (const entry of entries) {
      if (entry.status !== "pending" || entry.waitingFor.length === 0 || held.has(entry.object)) continue;
      const stopped = entry.waitingFor.map((file) => uploads.get(file)).find((u) => u?.status === "failed") ?? null;
      held.set(entry.object, { change: entry.id, stopped });
    }
    return held;
  }, [outbox, uploads]);
}
