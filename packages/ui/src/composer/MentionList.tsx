/**
 * The "@" list of people to mention, shared by every editor that takes mentions: the composer,
 * a document's page and a comment's box (decision 0114).
 *
 * `useMentionPicker` makes the suggestion the editor's mention node is built with, and an
 * extension that keeps the list's state in the editor; `MentionList` draws the list for that
 * editor, at the caret, and makes the text box a combobox while it is open. The suggestion
 * plugin handles the keys: arrows move, Return or Tab chooses, Escape closes.
 */

import { Extension, type Editor } from "@tiptap/core";
import type { SuggestionKeyDownProps, SuggestionProps } from "@tiptap/suggestion";
import { useEffect, useId, useRef, useState, useSyncExternalStore, type CSSProperties, type ReactNode } from "react";
import { createPortal } from "react-dom";

import { useStrings } from "../l10n/Strings.tsx";
import type { MentionAttrs } from "./schema.ts";

/** Someone, or a group, an editor can mention. */
export interface MentionCandidate extends MentionAttrs {
  /** A second line: a person's title, or a group's member count, already in words. */
  readonly detail?: string;
}

/** The list's state, kept outside React for the suggestion plugin to update. */
interface Suggesting {
  readonly items: readonly MentionCandidate[];
  readonly active: number;
  /** The caret's place on screen, read again whenever the layout moves. */
  readonly rect: () => DOMRect | null;
  readonly choose: (item: MentionCandidate) => void;
}

export interface SuggestionStore {
  readonly get: () => Suggesting | null;
  readonly set: (next: Suggesting | null) => void;
  readonly subscribe: (listener: () => void) => () => void;
}

function suggestionStore(): SuggestionStore {
  let state: Suggesting | null = null;
  const listeners = new Set<() => void>();
  return {
    get: () => state,
    set(next) {
      state = next;
      for (const listener of listeners) listener();
    },
    subscribe(listener) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
  };
}

/** The most suggestions shown at once. */
const SHOWN = 8;

const NAME = "scribantMentionPicker";

/** Keeps the list's state where `MentionList` finds it from the editor alone. */
const PickerStorage = Extension.create<{ store: SuggestionStore | null }, { store: SuggestionStore | null }>({
  name: NAME,
  addOptions: () => ({ store: null }),
  addStorage() {
    return { store: this.options.store };
  },
});

export interface MentionPicker {
  /** The mention node's suggestion: give it to the schema as `mentionSuggestion`. */
  readonly suggestion: Record<string, unknown>;
  /** Add to the editor's extensions, for `MentionList` to find the list. */
  readonly extension: Extension;
  /** Whether the list is open now, for an editor's Return to leave to it. */
  readonly isOpen: () => boolean;
}

/** The suggestion and state of an editor's "@" list, offering `mentions(query)`; made once. */
export function useMentionPicker(mentions: ((query: string) => readonly MentionCandidate[]) | undefined): MentionPicker {
  const latest = useRef(mentions);
  latest.current = mentions;
  const [picker] = useState(() => {
    const store = suggestionStore();
    const suggestion = {
      char: "@",
      allowSpaces: false,
      items: ({ query }: { query: string }) => (latest.current?.(query) ?? []).slice(0, SHOWN),
      render: () => {
        const show = (next: SuggestionProps<MentionCandidate>, active: number) => {
          store.set(
            next.items.length === 0
              ? null
              : {
                  items: next.items,
                  active: Math.min(active, next.items.length - 1),
                  rect: () => next.clientRect?.() ?? null,
                  choose: (item) => next.command({ kind: item.kind, id: item.id, label: item.label }),
                },
          );
        };
        return {
          onStart: (next: SuggestionProps<MentionCandidate>) => show(next, 0),
          onUpdate: (next: SuggestionProps<MentionCandidate>) => show(next, store.get()?.active ?? 0),
          onKeyDown: ({ event }: SuggestionKeyDownProps) => {
            const current = store.get();
            if (current === null) return false;
            const count = current.items.length;
            if (event.key === "ArrowDown" || event.key === "ArrowUp") {
              const step = event.key === "ArrowDown" ? 1 : -1;
              store.set({ ...current, active: (current.active + step + count) % count });
              return true;
            }
            if (event.key === "Enter" || event.key === "Tab") {
              const item = current.items[current.active];
              if (item !== undefined) current.choose(item);
              return true;
            }
            if (event.key === "Escape") {
              store.set(null);
              return true;
            }
            return false;
          },
          onExit: () => store.set(null),
        };
      },
    };
    return { suggestion, extension: PickerStorage.configure({ store }), isOpen: () => store.get() !== null };
  });
  return picker;
}

const idle: SuggestionStore = { get: () => null, set: () => undefined, subscribe: () => () => undefined };

function storeOf(editor: Editor): SuggestionStore {
  const storage = (editor.storage as unknown as Record<string, { store?: SuggestionStore | null } | undefined>)[NAME];
  return storage?.store ?? idle;
}

/**
 * Where the list goes: on the side of the caret with more room, which is above it when the
 * editor sits at the foot of the window, as in Chat.
 */
function listPlace(rect: DOMRect | null): CSSProperties {
  if (rect === null) {
    return {};
  }
  const gap = 4;
  return rect.top > window.innerHeight - rect.bottom
    ? { insetBlockEnd: window.innerHeight - rect.top + gap, insetInlineStart: rect.left, maxBlockSize: rect.top - gap * 2 }
    : { insetBlockStart: rect.bottom + gap, insetInlineStart: rect.left, maxBlockSize: window.innerHeight - rect.bottom - gap * 2 };
}

/** The "@" list of `editor`, made with `useMentionPicker`'s extension; nothing while closed. */
export function MentionList({ editor }: { readonly editor: Editor }): ReactNode {
  const t = useStrings();
  const store = storeOf(editor);
  const suggesting = useSyncExternalStore(store.subscribe, store.get);
  const listId = useId();
  const optionId = (i: number) => `${listId}-${i}`;

  // The text box is a combobox while the list is open, and what it was once it closes.
  const was = useRef<{ role: string | null; multiline: string | null } | null>(null);
  const active = suggesting?.active ?? null;
  useEffect(() => {
    if (editor.isDestroyed) return;
    const element = editor.view.dom;
    if (active === null) {
      if (was.current !== null) {
        element.removeAttribute("aria-expanded");
        element.removeAttribute("aria-controls");
        element.removeAttribute("aria-activedescendant");
        for (const [name, value] of [["role", was.current.role], ["aria-multiline", was.current.multiline]] as const) {
          if (value === null) element.removeAttribute(name);
          else element.setAttribute(name, value);
        }
        was.current = null;
      }
      return;
    }
    was.current ??= { role: element.getAttribute("role"), multiline: element.getAttribute("aria-multiline") };
    // A combobox has no aria-multiline (ARIA 1.2).
    element.removeAttribute("aria-multiline");
    element.setAttribute("role", "combobox");
    element.setAttribute("aria-expanded", "true");
    element.setAttribute("aria-controls", listId);
    element.setAttribute("aria-activedescendant", `${listId}-${active}`);
  }, [editor, active, listId]);

  // While open, the list follows the caret as the window scrolls or resizes, or the editor
  // changes size (a theme or density change, a bar shown above it).
  const [, moved] = useState(0);
  const open = suggesting !== null;
  useEffect(() => {
    if (!open || editor.isDestroyed) {
      return undefined;
    }
    const again = () => moved((n) => n + 1);
    const observer = new ResizeObserver(again);
    observer.observe(editor.view.dom);
    observer.observe(document.documentElement);
    window.addEventListener("resize", again);
    window.addEventListener("scroll", again, true);
    return () => {
      observer.disconnect();
      window.removeEventListener("resize", again);
      window.removeEventListener("scroll", again, true);
    };
  }, [open, editor]);

  if (suggesting === null) return null;
  // On the page's body, so that no frame around the editor can hold or clip it.
  return createPortal(
    <ul id={listId} role="listbox" aria-label={t("composer-mentions")} className="cl-floating cl-mention-list" style={listPlace(suggesting.rect())}>
      {suggesting.items.map((item, i) => (
        <li
          key={`${item.kind}:${item.id ?? item.label}`}
          id={optionId(i)}
          role="option"
          aria-selected={i === suggesting.active}
          className="cl-mention-option"
          onMouseDown={(event) => {
            event.preventDefault();
            suggesting.choose(item);
          }}
        >
          <span className="cl-mention-name">@{item.label}</span>
          {item.detail !== undefined && <span className="cl-mention-detail">{item.detail}</span>}
        </li>
      ))}
    </ul>,
    document.body,
  );
}

/** The people a document's words mention, each once, by id: users only. */
export function mentionedPeople(doc: unknown): string[] {
  const found: string[] = [];
  const walk = (node: unknown): void => {
    if (typeof node !== "object" || node === null) return;
    const n = node as { type?: unknown; attrs?: { kind?: unknown; id?: unknown }; content?: unknown };
    if (n.type === "mention" && n.attrs?.kind === "user" && typeof n.attrs.id === "string" && !found.includes(n.attrs.id)) {
      found.push(n.attrs.id);
    }
    if (Array.isArray(n.content)) n.content.forEach(walk);
  };
  walk(doc);
  return found;
}
