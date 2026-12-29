/**
 * A text or Markdown file open in Docs' editor (decision 0115): opened through the client core
 * as a document, and saved after each pause in typing as a new version of the same file. How
 * saving is going comes from this device's uploads: sending, waiting to be online, or stopped.
 */

import { useEffect, useMemo, useState, type ReactNode } from "react";
import * as bridge from "@scribant/bridge";
import type { TextFileView } from "@scribant/bridge";
import { Banner, TextFileEditor, useStrings, type TextFileContent, type TextFileState } from "@scribant/ui";

import { describe } from "../errors.ts";
import { useLive } from "../useLive.ts";

export interface OpenTextFileProps {
  readonly account: string;
  readonly file: string;
  readonly path: readonly string[];
  readonly onPath: (index: number) => void;
  /** Closes the file, back to its folder. */
  readonly onClose: () => void;
  /** Whether the person may change it: they may edit it, and no one else has it checked out. */
  readonly editable: boolean;
  readonly online: boolean;
  /** The app it opens in on this Mac. */
  readonly app: string | null;
  readonly onOpenInApp: () => void;
  /** Shown, below why, when the file cannot be edited here: the viewer. */
  readonly fallback: ReactNode;
}

export function OpenTextFile({ account, file, path, onPath, onClose, editable, online, app, onOpenInApp, fallback }: OpenTextFileProps): ReactNode {
  const t = useStrings();
  const [opened, setOpened] = useState<TextFileView | null>(null);
  const [refused, setRefused] = useState<string | null>(null);
  const [loads, setLoads] = useState(0);
  // What the last save said, until the next: someone else's newer version, or a failure.
  const [said, setSaid] = useState<TextFileState | null>(null);
  useEffect(() => {
    let live = true;
    bridge
      .openTextFile(account, file)
      .then((view) => {
        if (!live) return;
        setOpened(view);
        setRefused(null);
        setSaid(null);
      })
      .catch((error: unknown) => {
        if (live) setRefused(t(describe(error)));
      });
    return () => {
      live = false;
    };
  }, [account, file, loads]);

  const uploads = useLive(account, { kind: "uploads" });
  const mine = uploads.state === "ready" ? uploads.value.find((u) => u.file === file) : undefined;
  const state = useMemo((): TextFileState => {
    if (said !== null) return said;
    if (mine === undefined) return { kind: "saved" };
    if (mine.status === "failed") return { kind: "failed", reason: mine.error ?? "" };
    return online ? { kind: "saving" } : { kind: "waiting" };
  }, [said, mine, online]);

  if (refused !== null) {
    return (
      <div className="cl-docs-text-refused">
        <Banner tone="info" title={t("docs-app-text-refused")}>
          {refused}
        </Banner>
        {fallback}
      </div>
    );
  }
  if (opened === null) return null;
  return (
    <TextFileEditor
      key={`${String(opened.version)}-${String(loads)}`}
      path={path}
      onPath={onPath}
      onClose={onClose}
      name={opened.name}
      format={opened.format}
      content={opened.content as TextFileContent}
      editable={editable}
      unkept={opened.unkept}
      state={state}
      onSave={(content) => {
        setSaid({ kind: "saving" });
        bridge
          .saveTextFile(account, file, content as bridge.JsonValue)
          .then((saved) => setSaid(saved.newer === null ? null : { kind: "newer" }))
          .catch((error: unknown) => setSaid({ kind: "failed", reason: t(describe(error)) }));
      }}
      onReload={() => setLoads((n) => n + 1)}
      app={app}
      onOpenInApp={onOpenInApp}
      imageUrl={(image) => bridge.blobUrl(account, image, {})}
    />
  );
}
