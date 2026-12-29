/**
 * The system's undo, for an editor that keeps its own history (decision 0149).
 *
 * A document's editor undoes through Yjs, change by change, as the people writing see them. On
 * iOS, WebKit's own undo, the one a shake asks, sees none of it, so a shake did nothing (Aaron,
 * 2026-12-02). Under iOS's shell the page tells the shell what the editor can undo and redo, and
 * the words to ask in; a shake asks as the system's own does, and the answer comes back here.
 * Elsewhere there is no system to tell, and ⌘Z is the editor's own key.
 */

import type { Editor } from "@tiptap/core";
import { useEditorState } from "@tiptap/react";
import { createContext, useContext, useEffect, useRef, type ReactNode } from "react";

import { useStrings } from "../l10n/Strings.tsx";

/** What the page can undo and redo, with the words a shake asks in. */
export interface UndoState {
  readonly canUndo: boolean;
  readonly canRedo: boolean;
  readonly undo: string;
  readonly redo: string;
  readonly cancel: string;
}

/** The system's undo, as the page's shell gives it. */
export interface UndoSystem {
  /** Says what the page can undo and redo now. */
  readonly set: (state: UndoState) => void;
  /** Calls `handler` with each answer to a shake: Undo, or Redo with `redo`. Returns what stops it. */
  readonly onAnswer: (handler: (redo: boolean) => void) => () => void;
}

const UndoContext = createContext<UndoSystem | null>(null);

/** Gives the editors within the system's undo. */
export function UndoSystemProvider({ system, children }: { readonly system: UndoSystem; readonly children: ReactNode }): ReactNode {
  return <UndoContext.Provider value={system}>{children}</UndoContext.Provider>;
}

/** What `editor` can undo and redo now, which its bar's buttons show. */
export function useUndoable(editor: Editor): { readonly canUndo: boolean; readonly canRedo: boolean } {
  return useEditorState({
    editor,
    selector: ({ editor: e }) => ({
      canUndo: e.isEditable && e.can().undo(),
      canRedo: e.isEditable && e.can().redo(),
    }),
  });
}

/** Ties `editor` to the system's undo, if there is one, while it is shown. */
export function useSystemUndo(editor: Editor): void {
  const system = useContext(UndoContext);
  const t = useStrings();
  const { canUndo, canRedo } = useUndoable(editor);
  const words = useRef({ undo: "", redo: "", cancel: "" });
  words.current = { undo: t("doc-undo"), redo: t("doc-redo"), cancel: t("doc-undo-cancel") };
  useEffect(() => {
    if (system === null) return;
    system.set({ canUndo, canRedo, ...words.current });
  }, [system, canUndo, canRedo]);
  useEffect(() => {
    if (system === null) return;
    const stop = system.onAnswer((redo) => {
      if (editor.isDestroyed) return;
      if (redo) editor.chain().focus().redo().run();
      else editor.chain().focus().undo().run();
    });
    return () => {
      stop();
      // Gone from the screen, the editor has nothing for a shake to undo.
      system.set({ canUndo: false, canRedo: false, ...words.current });
    };
  }, [system, editor]);
}
