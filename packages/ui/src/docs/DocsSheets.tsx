/**
 * Docs' small sheets (spec 8.4, decision 0112): naming something (a new folder, a rename, a
 * version), choosing a folder to move an item to, and choosing a template for a new document.
 */

import { FileText, Folder, HardDrive, Layers, LayoutTemplate } from "lucide-react";
import { useState, type ReactNode } from "react";
import { ListBox, ListBoxItem } from "react-aria-components";

import { Button } from "../button/Button.tsx";
import { Sheet } from "../dialog/Dialog.tsx";
import { useStrings } from "../l10n/Strings.tsx";
import { TextField } from "../text-field/TextField.tsx";
import { Tree, TreeItem } from "../tree/Tree.tsx";
import type { DocsFolder } from "./types.ts";

import "./files.css";

/** The most characters in a name or title (the model's limit). */
export const NAME_MOST = 255;

export interface NameSheetProps {
  readonly title: string;
  /** What the field is: "Name", "Title". */
  readonly label: string;
  readonly initial: string;
  /** The button that takes it: "Create", "Rename", "Save". */
  readonly action: string;
  /** Whether an empty name is taken: a version's name can be cleared. */
  readonly allowEmpty?: boolean;
  readonly onDone: (name: string) => void;
  readonly onClose: () => void;
}

/** Asks for a name. Open while shown; it closes itself when the name is taken. */
export function NameSheet({ title, label, initial, action, allowEmpty = false, onDone, onClose }: NameSheetProps): ReactNode {
  const t = useStrings();
  const [name, setName] = useState(initial);
  const trimmed = name.trim();
  const valid = (allowEmpty || trimmed !== "") && [...trimmed].length <= NAME_MOST;
  const take = (): void => {
    if (!valid) return;
    onDone(trimmed);
    onClose();
  };
  return (
    <Sheet
      title={title}
      isOpen
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
      isDismissable={false}
      footer={() => (
        <>
          <Button variant="secondary" onPress={onClose}>
            {t("docs-sheet-cancel")}
          </Button>
          <Button variant="primary" isDisabled={!valid} onPress={take}>
            {action}
          </Button>
        </>
      )}
    >
      <form
        className="cl-files-sheet-form"
        onSubmit={(event) => {
          event.preventDefault();
          take();
        }}
      >
        <TextField label={label} value={name} onChange={setName} maxLength={NAME_MOST} isRequired={!allowEmpty} autoFocus onFocus={(e) => {
            // As the Finder does, the whole name is chosen, to type over.
            if (e.target instanceof HTMLInputElement) e.target.select();
          }} />
      </form>
    </Sheet>
  );
}

function folderItems(folders: readonly DocsFolder[], templates: string, mine: string, disabled: ReadonlySet<string>): ReactNode {
  return folders
    .filter((f) => !disabled.has(f.id))
    .map((f) => (
      <TreeItem key={f.id} id={f.id} title={f.kind === "templates" ? templates : f.kind === "myFiles" ? mine : f.name} icon={f.kind === "space" ? Layers : f.kind === "templates" ? LayoutTemplate : f.kind === "myFiles" ? HardDrive : Folder}>
        {folderItems(f.children, templates, mine, disabled)}
      </TreeItem>
    ));
}

export interface MoveSheetProps {
  /** What is moved, by name. */
  readonly name: string;
  /** Where it can go: My files and the spaces, with their folders. */
  readonly folders: readonly DocsFolder[];
  /** Where it is now, and, for a folder, itself: neither can be chosen, nor what is in it. */
  readonly from: readonly string[];
  readonly onMove: (folder: string) => void;
  readonly onClose: () => void;
}

/** Moves an item to another folder, chosen in the tree. */
export function MoveSheet({ name, folders, from, onMove, onClose }: MoveSheetProps): ReactNode {
  const t = useStrings();
  const [chosen, setChosen] = useState<string | null>(null);
  const take = (): void => {
    if (chosen === null) return;
    onMove(chosen);
    onClose();
  };
  return (
    <Sheet
      title={t("docs-move-title", { name })}
      isOpen
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
      footer={() => (
        <>
          <Button variant="secondary" onPress={onClose}>
            {t("docs-sheet-cancel")}
          </Button>
          <Button variant="primary" isDisabled={chosen === null} onPress={take}>
            {t("docs-move")}
          </Button>
        </>
      )}
    >
      <div className="cl-files-sheet-tree">
        <Tree
          aria-label={t("docs-move-where")}
          selectionMode="single"
          selectedKeys={chosen === null ? [] : [chosen]}
          disabledKeys={from.slice(0, 1)}
          onSelectionChange={(keys) => {
            if (keys === "all") return;
            const [key] = keys;
            setChosen(key === undefined ? null : String(key));
          }}
        >
          {folderItems(folders, t("files-templates"), t("files-mine"), new Set(from.slice(1)))}
        </Tree>
      </div>
    </Sheet>
  );
}

export interface TemplateChoice {
  /** What makes the document: a document's id, or a starter's. */
  readonly id: string;
  /** Its name, in the person's language. */
  readonly title: string;
  /** Whether it is one of the space's own, not built in. */
  readonly own: boolean;
}

export interface TemplateSheetProps {
  /** The templates, or null while they are asked for. */
  readonly templates: readonly TemplateChoice[] | null;
  readonly onChoose: (template: TemplateChoice) => void;
  readonly onClose: () => void;
}

/** Chooses the template a new document starts from: the space's own first, then the starters. */
export function TemplateSheet({ templates, onChoose, onClose }: TemplateSheetProps): ReactNode {
  const t = useStrings();
  const [chosen, setChosen] = useState<string | null>(null);
  const take = (id: string | null): void => {
    const found = templates?.find((x) => x.id === id);
    if (found === undefined) return;
    onChoose(found);
    onClose();
  };
  return (
    <Sheet
      title={t("docs-template-title")}
      isOpen
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
      footer={() => (
        <>
          <Button variant="secondary" onPress={onClose}>
            {t("docs-sheet-cancel")}
          </Button>
          <Button variant="primary" isDisabled={chosen === null} onPress={() => take(chosen)}>
            {t("docs-template-create")}
          </Button>
        </>
      )}
    >
      {templates === null ? (
        <p className="cl-files-note">{t("docs-template-loading")}</p>
      ) : (
        <ListBox
          className="cl-files-templates"
          aria-label={t("docs-template-title")}
          selectionMode="single"
          selectionBehavior="replace"
          selectedKeys={chosen === null ? [] : [chosen]}
          onSelectionChange={(keys) => {
            if (keys === "all") return;
            const [key] = keys;
            setChosen(key === undefined ? null : String(key));
          }}
          onAction={(key) => take(String(key))}
        >
          {templates.map((x) => (
            <ListBoxItem key={x.id} id={x.id} textValue={x.title} className="cl-files-template">
              {x.own ? <FileText aria-hidden="true" focusable="false" /> : <LayoutTemplate aria-hidden="true" focusable="false" />}
              <span>{x.title}</span>
              {!x.own && <span className="cl-files-template-kind">{t("docs-template-built-in")}</span>}
            </ListBoxItem>
          ))}
        </ListBox>
      )}
    </Sheet>
  );
}
