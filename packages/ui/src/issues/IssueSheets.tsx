/**
 * Issues' sheets (decision 0104): filing an issue or changing its title and description, and
 * making or changing a list, with its components and milestones. And the box an issue is
 * commented in, with its files.
 */

import type { JSONContent } from "@tiptap/core";
import { Paperclip, Plus, X } from "lucide-react";
import { useRef, useState, type ReactNode, type Ref } from "react";
import { Button as AriaButton } from "react-aria-components";

import { AttachmentList } from "../attachments/Attachments.tsx";
import type { Attachment } from "../attachments/types.ts";
import { Button } from "../button/Button.tsx";
import { useChat } from "../chat/environment.tsx";
import { Checkbox } from "../checkbox/Checkbox.tsx";
import { Composer, type ComposerHandle, type MentionCandidate } from "../composer/Composer.tsx";
import { sendable } from "../composer/count.ts";
import { DateField } from "../date-time-field/DateTimeField.tsx";
import { Sheet } from "../dialog/Dialog.tsx";
import { useStrings } from "../l10n/Strings.tsx";
import { Option } from "../option-list/OptionList.tsx";
import { Select } from "../select/Select.tsx";
import { TextField } from "../text-field/TextField.tsx";
import { Tooltip } from "../tooltip/Tooltip.tsx";
import { keyFrom } from "./places.ts";
import type { IssueList, IssueSpace } from "./types.ts";

import "./issues.css";

/** The longest title, list name, component and milestone name; the most components; a list's description. */
const TITLE_MAX = 200;
const NAME_MAX = 80;
const COMPONENTS_MAX = 50;
const DESCRIPTION_MAX = 4000;
/** A list's key: a capital letter, then one to nine capitals or digits. */
const KEY = /^[A-Z][A-Z0-9]{1,9}$/u;

/** Whether a document has any words, or anything else, in it. */
function hasContent(doc: JSONContent | null): boolean {
  if (doc === null) return false;
  const visit = (node: JSONContent): boolean =>
    (node.type === "text" && (node.text ?? "").trim() !== "") || (node.type !== undefined && node.type !== "doc" && node.type !== "paragraph" && node.type !== "text") || (node.content ?? []).some(visit);
  return visit(doc);
}

/** Files attached in a sheet or a comment, which the app holds. */
export interface IssueFiles {
  readonly attachments: readonly Attachment[];
  /** Shows the system's panel to choose files to attach. */
  readonly onAttach: () => void;
  readonly onPasteFiles: (files: readonly File[]) => void;
  readonly onRemove: (file: string) => void;
  readonly dropping?: boolean;
}

function AttachButton({ onAttach, isDisabled = false }: { readonly onAttach: () => void; readonly isDisabled?: boolean }): ReactNode {
  const t = useStrings();
  return (
    <Tooltip content={t("attachment-attach")}>
      <AriaButton className="cl-format-button" aria-label={t("attachment-attach")} isDisabled={isDisabled} onPress={onAttach}>
        <Paperclip aria-hidden="true" focusable="false" className="cl-format-icon" />
      </AriaButton>
    </Tooltip>
  );
}

/** An issue as it is filed, or its title and description as they are changed. */
export interface IssueWritten {
  readonly title: string;
  readonly description: JSONContent | null;
  /** On filing: the component it is in, if one is chosen. */
  readonly component: string | null;
}

export interface IssueSheetProps {
  readonly isOpen: boolean;
  readonly onOpenChange: (open: boolean) => void;
  /** The list it is filed in. */
  readonly list: IssueList;
  /** When changing an issue: its title and description as they are. Without it, a new issue is filed. */
  readonly initial?: { readonly title: string; readonly description: unknown };
  /** The component to start with, when filing from one. */
  readonly component?: string | null;
  readonly files: IssueFiles;
  readonly mentions?: (query: string) => readonly MentionCandidate[];
  readonly onSubmit: (issue: IssueWritten) => void;
}

/** How many times a sheet has opened: its form starts again from what it is given each time. */
function useOpenings(isOpen: boolean): number {
  const [openings, setOpenings] = useState(0);
  const [was, setWas] = useState(isOpen);
  if (isOpen !== was) {
    setWas(isOpen);
    if (isOpen) setOpenings((n) => n + 1);
  }
  return openings;
}

/** Files an issue: its title, what happened, its component and files; or changes its title and description. */
export function IssueSheet(props: IssueSheetProps): ReactNode {
  return <IssueSheetForm key={useOpenings(props.isOpen)} {...props} />;
}

function IssueSheetForm({ isOpen, onOpenChange, list, initial, component: startIn = null, files, mentions, onSubmit }: IssueSheetProps): ReactNode {
  const t = useStrings();
  const { imageUrl } = useChat();
  const [title, setTitle] = useState(initial?.title ?? "");
  const [description, setDescription] = useState<JSONContent | null>((initial?.description as JSONContent | null | undefined) ?? null);
  const [component, setComponent] = useState<string | null>(startIn);
  const filing = initial === undefined;
  const trimmed = title.trim();
  const valid = trimmed !== "" && [...trimmed].length <= TITLE_MAX;
  const submit = (close: () => void): void => {
    if (!valid) return;
    close();
    onSubmit({ title: trimmed, description: hasContent(description) && description !== null ? sendable(description) : null, component: filing ? component : null });
  };
  const closeRef = useRef<() => void>(() => onOpenChange(false));
  return (
    <Sheet
      title={filing ? t("issues-file-title", { list: list.name }) : t("issues-edit-title")}
      isOpen={isOpen}
      onOpenChange={onOpenChange}
      isDismissable={false}
      footer={(close) => {
        closeRef.current = close;
        return (
          <>
            <Button variant="secondary" onPress={close}>
              {t("issues-cancel")}
            </Button>
            <Button variant="primary" isDisabled={!valid} onPress={() => submit(close)}>
              {filing ? t("issues-file-submit") : t("issues-save")}
            </Button>
          </>
        );
      }}
    >
      <div className="cl-issues-form">
        <TextField label={t("issues-field-title")} value={title} onChange={setTitle} maxLength={TITLE_MAX} isRequired autoFocus />
        {filing && list.components.length > 0 && (
          <Select label={t("issues-field-component")} selectedKey={component ?? "none"} onSelectionChange={(key) => setComponent(key === null || key === "none" ? null : String(key))}>
            {[
              <Option key="none" id="none">
                {t("issues-no-component")}
              </Option>,
              ...list.components.map((c) => (
                <Option key={c} id={c}>
                  {c}
                </Option>
              )),
            ]}
          </Select>
        )}
        <div className="cl-issues-form-description">
          <span className="cl-issues-form-label" id="issues-description-label">
            {t("issues-description")}
          </span>
          <Composer
            variant="box"
            placeholder={t("issues-description-placeholder")}
            sendKey="modEnter"
            sendLabel={filing ? t("issues-file-submit") : t("issues-save")}
            canSend={valid}
            {...(description === null ? {} : { initialContent: description })}
            {...(mentions === undefined ? {} : { mentions })}
            {...(imageUrl === undefined ? {} : { imageUrl })}
            actions={<AttachButton onAttach={files.onAttach} />}
            above={<AttachmentList variant="composer" attachments={files.attachments} onRemove={files.onRemove} />}
            onPasteFiles={files.onPasteFiles}
            dropping={files.dropping ?? false}
            onChange={setDescription}
            onSend={(doc) => {
              setDescription(doc);
              if (!valid) return false;
              submit(closeRef.current);
              return true;
            }}
          />
        </div>
      </div>
    </Sheet>
  );
}

export interface IssueCommentBoxProps {
  readonly files: IssueFiles;
  readonly mentions?: (query: string) => readonly MentionCandidate[];
  /** A comment being changed: its words to start from. */
  readonly initial?: unknown;
  /** Whether a comment is being changed: then it saves, and can be cancelled. */
  readonly editing?: boolean;
  /** Sends the words, with the files attached. */
  readonly onSend: (body: JSONContent) => void;
  /** Stops changing a comment. */
  readonly onCancel?: () => void;
  readonly ref?: Ref<ComposerHandle>;
}

/** The box an issue is commented in, with its files; and the one a comment is changed in. */
export function IssueCommentBox({ files, mentions, initial, editing = false, onSend, onCancel, ref }: IssueCommentBoxProps): ReactNode {
  const t = useStrings();
  const { imageUrl } = useChat();
  return (
    <Composer
      {...(ref === undefined ? {} : { ref })}
      placeholder={t("issues-comment-placeholder")}
      sendKey="modEnter"
      {...(initial === undefined || initial === null ? {} : { initialContent: initial as JSONContent })}
      {...(editing ? { sendLabel: t("issues-save") } : {})}
      {...(mentions === undefined ? {} : { mentions })}
      {...(imageUrl === undefined ? {} : { imageUrl })}
      actions={
        <>
          <AttachButton onAttach={files.onAttach} />
          {onCancel !== undefined && (
            <Button variant="quiet" onPress={onCancel}>
              {t("issues-cancel")}
            </Button>
          )}
        </>
      }
      above={<AttachmentList variant="composer" attachments={files.attachments} onRemove={files.onRemove} />}
      onPasteFiles={files.onPasteFiles}
      dropping={files.dropping ?? false}
      {...(files.attachments.length > 0 ? { canSend: true } : {})}
      onSend={(doc) => {
        onSend(sendable(doc));
        return true;
      }}
    />
  );
}

/** A list's fields, as made or changed. */
export interface IssueListWritten {
  readonly name: string;
  readonly key: string;
  readonly description: string | null;
  readonly components: readonly string[];
}

/** A milestone as written in the sheet: one already made has an id. */
export interface MilestoneWritten {
  readonly id: string | null;
  readonly name: string;
  readonly due: string | null;
  readonly closed: boolean;
}

export interface IssueListSheetProps {
  readonly isOpen: boolean;
  readonly onOpenChange: (open: boolean) => void;
  /** The spaces a list may be made in. */
  readonly spaces: readonly IssueSpace[];
  /** The list to change; without it, a new one is made. */
  readonly list?: IssueList;
  /** Makes a list in `space`. */
  readonly onCreate: (space: string, list: IssueListWritten) => void;
  /** Changes the list, and its milestones: those changed or added. */
  readonly onSave: (list: IssueListWritten, milestones: readonly MilestoneWritten[]) => void;
}

function milestonesOf(list: IssueList | undefined): readonly MilestoneWritten[] {
  return (list?.milestones ?? []).map((m) => ({ id: m.id, name: m.name, due: m.due, closed: m.closed }));
}

/** Makes an issue list in a space, or changes one: its name, key, description, components and milestones. */
export function IssueListSheet(props: IssueListSheetProps): ReactNode {
  return <IssueListForm key={useOpenings(props.isOpen)} {...props} />;
}

function IssueListForm({ isOpen, onOpenChange, spaces, list, onCreate, onSave }: IssueListSheetProps): ReactNode {
  const t = useStrings();
  const making = list === undefined;
  const [space, setSpace] = useState<string | null>(null);
  const [name, setName] = useState(list?.name ?? "");
  const [key, setKey] = useState(list?.key ?? "");
  const [keyTouched, setKeyTouched] = useState(!making);
  const [description, setDescription] = useState(list?.description ?? "");
  const [components, setComponents] = useState<readonly string[]>(list?.components ?? []);
  const [milestones, setMilestones] = useState<readonly MilestoneWritten[]>(milestonesOf(list));
  const chosenSpace = space !== null && spaces.some((s) => s.id === space) ? space : (spaces[0]?.id ?? null);
  const shownKey = keyTouched ? key : keyFrom(name);
  const cleanComponents = components.map((c) => c.trim()).filter((c) => c !== "");
  const keyValid = KEY.test(shownKey);
  const valid =
    name.trim() !== "" &&
    [...name.trim()].length <= NAME_MAX &&
    keyValid &&
    [...description].length <= DESCRIPTION_MAX &&
    cleanComponents.length <= COMPONENTS_MAX &&
    new Set(cleanComponents).size === cleanComponents.length &&
    milestones.every((m) => m.name.trim() !== "" && [...m.name.trim()].length <= NAME_MAX) &&
    (!making || chosenSpace !== null);
  const written = (): IssueListWritten => ({ name: name.trim(), key: shownKey, description: description.trim() === "" ? null : description.trim(), components: cleanComponents });
  const changedMilestones = (): readonly MilestoneWritten[] => {
    const before = milestonesOf(list);
    return milestones
      .map((m) => ({ ...m, name: m.name.trim() }))
      .filter((m) => {
        if (m.id === null) return true;
        const was = before.find((b) => b.id === m.id);
        return was === undefined || was.name !== m.name || was.due !== m.due || was.closed !== m.closed;
      });
  };
  const setComponent = (at: number, value: string): void => setComponents((cs) => cs.map((c, i) => (i === at ? value : c)));
  const setMilestone = (at: number, change: Partial<MilestoneWritten>): void => setMilestones((ms) => ms.map((m, i) => (i === at ? { ...m, ...change } : m)));
  return (
    <Sheet
      title={making ? t("issues-new-list-title") : t("issues-edit-list-title", { list: list.name })}
      isOpen={isOpen}
      onOpenChange={onOpenChange}
      isDismissable={false}
      footer={(close) => (
        <>
          <Button variant="secondary" onPress={close}>
            {t("issues-cancel")}
          </Button>
          <Button
            variant="primary"
            isDisabled={!valid}
            onPress={() => {
              if (!valid) return;
              close();
              if (making) {
                if (chosenSpace !== null) onCreate(chosenSpace, written());
              } else {
                onSave(written(), changedMilestones());
              }
            }}
          >
            {making ? t("issues-create") : t("issues-save")}
          </Button>
        </>
      )}
    >
      {making && spaces.length === 0 ? (
        <div className="cl-issues-form">
          <p>{t("issues-no-spaces")}</p>
        </div>
      ) : (
        <div className="cl-issues-form">
          {making && (
            <Select label={t("issues-list-space")} description={t("issues-list-space-about")} selectedKey={chosenSpace} onSelectionChange={(k) => setSpace(k === null ? null : String(k))}>
              {spaces.map((s) => (
                <Option key={s.id} id={s.id}>
                  {s.name}
                </Option>
              ))}
            </Select>
          )}
          <TextField label={t("issues-list-name")} value={name} onChange={setName} maxLength={NAME_MAX} isRequired autoFocus />
          <TextField
            label={t("issues-list-key")}
            description={t("issues-list-key-about", { example: `${shownKey === "" ? "BUG" : shownKey}-42` })}
            value={shownKey}
            onChange={(v) => {
              setKeyTouched(true);
              setKey(v.toUpperCase().replace(/[^A-Z0-9]/gu, ""));
            }}
            maxLength={10}
            isRequired
            isInvalid={shownKey !== "" && !keyValid}
            errorMessage={t("issues-list-key-invalid")}
          />
          <TextField label={t("issues-list-description")} value={description} onChange={setDescription} maxLength={DESCRIPTION_MAX} multiline rows={3} />
          <fieldset className="cl-issues-form-group">
            <legend className="cl-issues-form-label">{t("issues-nav-components")}</legend>
            <p className="cl-issues-quiet">{t("issues-list-components-about")}</p>
            <ul className="cl-issues-form-rows">
              {components.map((c, i) => (
                // The rows are edited in place, by position; a row's key is where it is.
                <li key={i} className="cl-issues-form-row">
                  <TextField label={t("issues-component-name", { n: i + 1 })} hideLabel value={c} onChange={(v) => setComponent(i, v)} maxLength={NAME_MAX} />
                  <Button variant="quiet" icon={X} aria-label={t("issues-component-remove", { name: c.trim() === "" ? String(i + 1) : c })} onPress={() => setComponents((cs) => cs.filter((_, j) => j !== i))} />
                </li>
              ))}
            </ul>
            {components.length < COMPONENTS_MAX && (
              <Button variant="quiet" icon={Plus} onPress={() => setComponents((cs) => [...cs, ""])}>
                {t("issues-component-add")}
              </Button>
            )}
          </fieldset>
          {!making && (
            <fieldset className="cl-issues-form-group">
              <legend className="cl-issues-form-label">{t("issues-nav-milestones")}</legend>
              <ul className="cl-issues-form-rows">
                {milestones.map((m, i) => (
                  <li key={m.id ?? `new-${String(i)}`} className="cl-issues-form-row cl-issues-milestone-row">
                    <TextField label={t("issues-milestone-name")} value={m.name} onChange={(v) => setMilestone(i, { name: v })} maxLength={NAME_MAX} isRequired />
                    <DateField label={t("issues-milestone-due-label")} value={m.due} onChange={(due) => setMilestone(i, { due })} />
                    {m.id === null ? (
                      <Button variant="quiet" icon={X} aria-label={t("issues-milestone-remove")} onPress={() => setMilestones((ms) => ms.filter((_, j) => j !== i))} />
                    ) : (
                      <Checkbox isSelected={m.closed} onChange={(closed) => setMilestone(i, { closed })}>
                        {t("issues-milestone-closed-label")}
                      </Checkbox>
                    )}
                  </li>
                ))}
              </ul>
              <Button variant="quiet" icon={Plus} onPress={() => setMilestones((ms) => [...ms, { id: null, name: "", due: null, closed: false }])}>
                {t("issues-milestone-add")}
              </Button>
            </fieldset>
          )}
        </div>
      )}
    </Sheet>
  );
}
