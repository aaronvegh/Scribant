/**
 * An attached file shown on iOS (decision 0151). The Mac opens an attachment in its own app;
 * iOS shows it in Docs' viewer, as a screen pushed over the conversation, mail or issue it is
 * in, from the encrypted cache. The viewer's Open shows the system's share sheet with a plain
 * copy, from which it opens in another app or is saved to Files (decision 0150).
 *
 * Which file is shown is part of the app's location, so that in two columns the other page
 * shows it too (decision 0128). It is shown over where it was opened from, and goes once the
 * person goes back or anywhere else.
 */

import { useCallback, useEffect, useMemo, useState, type ReactNode } from "react";
import * as bridge from "@scribant/bridge";
import type { FileContentView } from "@scribant/bridge";
import { FileViewer, useStrings, type AppView } from "@scribant/ui";

import { shareFile, type ViewFile } from "./attachments.ts";
import { previewOf } from "./docs/docs.ts";
import { fileOver, settled, type Shown } from "./viewingLevels.ts";

export interface Viewing {
  /** Shows `file` over the app in front; null on the Mac. */
  readonly view: (app: string) => ViewFile;
  /** `app`'s view, with the file shown over it when there is one. */
  readonly over: <V extends AppView>(app: string, view: V) => V;
}

/**
 * Attached files shown in the viewer over each app, on iOS (`ios`). `account` reads them, and
 * `fail` says what went wrong.
 */
export function useViewing(account: string, ios: boolean, fail: (error: unknown) => void): Viewing {
  const t = useStrings();
  const [shown, setShown] = useState<Shown | null>(null);
  // What the file is, read from the cache, which fetches it if this device has not yet.
  const [content, setContent] = useState<FileContentView | null>(null);
  const file = shown?.file ?? null;
  useEffect(() => {
    setContent(null);
    if (file === null) return;
    let current = true;
    bridge
      .openFile(account, file, null, false)
      .then((opened) => {
        if (current) setContent(opened);
      })
      .catch((error: unknown) => {
        if (!current) return;
        setShown(null);
        fail(error);
      });
    return () => {
      current = false;
    };
  }, [account, file, fail]);

  // Each app's location as it was last drawn, for where a file is opened from.
  const [locations] = useState(() => new Map<string, string>());

  // One way to show a file for each app, kept, so that what holds it need not change.
  const [viewers] = useState(() => new Map<string, (file: string) => void>());
  const view = useCallback(
    (app: string): ViewFile => {
      if (!ios) return null;
      let viewer = viewers.get(app);
      if (viewer === undefined) {
        viewer = (opened) => {
          setShown({ app, file: opened, at: locations.get(app) ?? "", arrived: true });
        };
        viewers.set(app, viewer);
      }
      return viewer;
    },
    [ios, locations, viewers],
  );

  const over = useCallback(
    <V extends AppView>(app: string, appView: V): V => {
      const levels = appView.levels;
      if (levels === undefined) return appView;
      locations.set(app, levels.location ?? "");
      const wrapped = fileOver(levels, app, shown, setShown, (file) => ({
        id: `file.${file}`,
        title: content?.file === file ? content.name : t("attachment-viewer-title"),
        task: true,
        content: <AttachedFile account={account} content={content?.file === file ? content : null} onBack={() => setShown(null)} fail={fail} />,
      }));
      return { ...appView, levels: wrapped };
    },
    [shown, content, account, fail, t, locations],
  );

  // Once the app has been where the file was opened from and is now elsewhere, the file goes.
  // Sent there by the other page, it is shown once the app arrives. Each render's locations are
  // known once it has drawn, so this looks after every one.
  useEffect(() => {
    if (shown === null) return;
    const next = settled(shown, locations.get(shown.app) ?? "");
    if (next !== shown) setShown(next);
  });

  return useMemo(() => ({ view, over }), [view, over]);
}

/** The viewer of an attached file, once the cache has it. */
function AttachedFile({ account, content, onBack, fail }: { readonly account: string; readonly content: FileContentView | null; readonly onBack: () => void; readonly fail: (error: unknown) => void }): ReactNode {
  if (content === null) return <div className="cl-files-viewer" aria-busy="true" />;
  return (
    <FileViewer
      item={{ id: content.file, name: content.name, kind: "file", mediaType: content.mediaType, size: content.size, preview: null, checkOut: null }}
      folder=""
      onBack={onBack}
      preview={previewOf(content.mediaType, (preview) => bridge.blobUrl(account, content.file, preview ? { preview: true } : {}))}
      app={null}
      onOpen={() => shareFile(account, content.file, fail)}
    />
  );
}
