/**
 * Mail's settings (spec 8.3, decision 0067): a sheet opened from Mail's mailboxes, with a tab for
 * each of the user's signatures, templates, filing rules, out-of-office reply, forwarding,
 * folders and labels, and delegates. Each change is made as it is saved, and shows at once,
 * marked as pending until the server has it.
 */

import type { JSONContent } from "@tiptap/core";
import { Plus, Trash2 } from "lucide-react";
import { useState, type ReactNode } from "react";

import { Button } from "../button/Button.tsx";
import { Checkbox } from "../checkbox/Checkbox.tsx";
import { useChat } from "../chat/environment.tsx";
import { RichText } from "../chat/RichText.tsx";
import { Composer } from "../composer/Composer.tsx";
import { hasWords as wrote, richTextChars, sendable } from "../composer/count.ts";
import { DateTimeField } from "../date-time-field/DateTimeField.tsx";
import { Sheet } from "../dialog/Dialog.tsx";
import { useStrings } from "../l10n/Strings.tsx";
import { Option } from "../option-list/OptionList.tsx";
import { Select } from "../select/Select.tsx";
import { Switch } from "../switch/Switch.tsx";
import { Tab, TabList, TabPanel, Tabs } from "../tabs/Tabs.tsx";
import { TextField } from "../text-field/TextField.tsx";
import { mailboxName } from "./MailNav.tsx";
import { RecipientField } from "./RecipientField.tsx";
import type { Mailbox, MailAway, MailRule, MailSettingsData, MailTag, MailTemplate, Recipient } from "./types.ts";
import { useMailWords } from "./words.ts";

import "./mail-settings.css";

/** The most delegates a mailbox has (decision 0066). */
export const MOST_DELEGATES = 20;

export interface MailSettingsHandlers {
  readonly onSignature: (mailbox: string, body: JSONContent | null) => void;
  readonly onTemplate: (id: string | null, name: string, subject: string | null, body: JSONContent | null) => void;
  readonly onDeleteTemplate: (id: string) => void;
  readonly onRule: (rule: MailRule) => void;
  readonly onDeleteRule: (id: string) => void;
  readonly onAway: (away: MailAway | null) => void;
  readonly onForwarding: (to: readonly string[]) => void;
  readonly onTag: (kind: "folder" | "label", id: string | null, name: string) => void;
  readonly onDeleteTag: (kind: "folder" | "label", id: string) => void;
  readonly onDelegate: (delegate: string, on: boolean) => void;
}

export type MailSettingsTab = "signatures" | "templates" | "rules" | "away" | "forwarding" | "tags" | "delegates";

export interface MailSettingsSheetProps {
  readonly isOpen: boolean;
  readonly onOpenChange: (open: boolean) => void;
  /** Null while loading. */
  readonly settings: MailSettingsData | null;
  /** The mailboxes the user sends from: their own first. */
  readonly mailboxes: readonly Mailbox[];
  readonly folders: readonly MailTag[];
  readonly labels: readonly MailTag[];
  /** Everyone mail can be addressed to. */
  readonly candidates: readonly Recipient[];
  readonly on: MailSettingsHandlers;
  /** The tab it opens on; Signatures by default. */
  readonly tab?: MailSettingsTab;
}

function hasWords(doc: JSONContent | Record<string, unknown> | null): boolean {
  return wrote(doc as JSONContent | null);
}

export function MailSettingsSheet({ isOpen, onOpenChange, settings, mailboxes, folders, labels, candidates, on, tab = "signatures" }: MailSettingsSheetProps): ReactNode {
  const t = useStrings();
  const own = mailboxes.find((m) => m.own) ?? null;
  return (
    <Sheet title={t("mail-settings-title")} isOpen={isOpen} onOpenChange={onOpenChange}>
      {settings === null ? (
        <p className="cl-mail-settings-note">{t("mail-loading")}</p>
      ) : (
        <div className="cl-mail-settings" data-pending={settings.pending || undefined}>
          <Tabs defaultSelectedKey={tab}>
            <TabList aria-label={t("mail-settings-title")}>
              <Tab id="signatures">{t("mail-settings-signatures")}</Tab>
              <Tab id="templates">{t("mail-settings-templates")}</Tab>
              <Tab id="rules">{t("mail-settings-rules")}</Tab>
              <Tab id="away">{t("mail-settings-away")}</Tab>
              <Tab id="forwarding">{t("mail-settings-forwarding")}</Tab>
              <Tab id="tags">{t("mail-settings-tags")}</Tab>
              <Tab id="delegates">{t("mail-settings-delegates")}</Tab>
            </TabList>
            <TabPanel id="signatures">
              <Signatures settings={settings} mailboxes={mailboxes} onSignature={on.onSignature} />
            </TabPanel>
            <TabPanel id="templates">
              <Templates templates={settings.templates} onTemplate={on.onTemplate} onDelete={on.onDeleteTemplate} />
            </TabPanel>
            <TabPanel id="rules">
              <Rules rules={settings.rules} mailboxes={mailboxes} folders={folders} labels={labels} candidates={candidates} onRule={on.onRule} onDelete={on.onDeleteRule} />
            </TabPanel>
            <TabPanel id="away">
              <Away key={settings.away?.starts ?? "none"} away={settings.away} onAway={on.onAway} />
            </TabPanel>
            <TabPanel id="forwarding">
              <div className="cl-mail-settings-panel">
                <p className="cl-mail-settings-note">{t("mail-forwarding-note")}</p>
                <RecipientField addresses label={t("mail-forwarding-to")} value={settings.forwarding} onChange={on.onForwarding} candidates={candidates} />
              </div>
            </TabPanel>
            <TabPanel id="tags">
              <div className="cl-mail-settings-panel">
                <Tags kind="folder" tags={folders} onTag={on.onTag} onDelete={on.onDeleteTag} />
                <Tags kind="label" tags={labels} onTag={on.onTag} onDelete={on.onDeleteTag} />
              </div>
            </TabPanel>
            <TabPanel id="delegates">
              <div className="cl-mail-settings-panel">
                <p className="cl-mail-settings-note">{t("mail-delegates-note")}</p>
                {own === null ? (
                  <p className="cl-mail-settings-note">{t("mail-nav-opening")}</p>
                ) : (
                  <RecipientField
                    label={t("mail-delegates")}
                    value={own.delegates}
                    onChange={(next) => {
                      for (const id of next) if (!own.delegates.includes(id)) on.onDelegate(id, true);
                      for (const id of own.delegates) if (!next.includes(id)) on.onDelegate(id, false);
                    }}
                    candidates={candidates.filter((c) => c.kind === "person" && c.id !== own.user && (own.delegates.length < MOST_DELEGATES || own.delegates.includes(c.id)))}
                  />
                )}
              </div>
            </TabPanel>
          </Tabs>
        </div>
      )}
    </Sheet>
  );
}

/** A signature for each mailbox the user sends from. */
function Signatures({ settings, mailboxes, onSignature }: { readonly settings: MailSettingsData; readonly mailboxes: readonly Mailbox[]; readonly onSignature: MailSettingsHandlers["onSignature"] }): ReactNode {
  const t = useStrings();
  const { person } = useChat();
  const [chosen, setChosen] = useState(mailboxes[0]?.id ?? null);
  if (chosen === null) return <p className="cl-mail-settings-note">{t("mail-nav-opening")}</p>;
  const held = settings.signatures.find((s) => s.mailbox === chosen) ?? null;
  return (
    <div className="cl-mail-settings-panel">
      <p className="cl-mail-settings-note">{t("mail-signature-note")}</p>
      {mailboxes.length > 1 && (
        <Select label={t("mail-signature-for")} selectedKey={chosen} onSelectionChange={(key) => key !== null && setChosen(String(key))}>
          {mailboxes.map((m) => (
            <Option key={m.id} id={m.id}>
              {mailboxName(m, person)}
            </Option>
          ))}
        </Select>
      )}
      <Composer
        key={`${chosen}:${held === null ? "" : JSON.stringify(held.body)}`}
        placeholder={t("mail-signature-placeholder")}
        sendKey="modEnter"
        sendLabel={t("mail-save")}
        {...(held === null ? {} : { initialContent: held.body as JSONContent })}
        onSend={(doc) => onSignature(chosen, hasWords(doc) ? sendable(doc) : null)}
      />
      {held !== null && (
        <div>
          <Button variant="quiet" icon={Trash2} onPress={() => onSignature(chosen, null)}>
            {t("mail-signature-remove")}
          </Button>
        </div>
      )}
    </div>
  );
}

/** Templates: kept subjects and words to start mail from. */
function Templates({ templates, onTemplate, onDelete }: { readonly templates: readonly MailTemplate[]; readonly onTemplate: MailSettingsHandlers["onTemplate"]; readonly onDelete: (id: string) => void }): ReactNode {
  const t = useStrings();
  const [editing, setEditing] = useState<MailTemplate | "new" | null>(null);
  if (editing !== null) {
    return <TemplateForm template={editing === "new" ? null : editing} onDone={() => setEditing(null)} onTemplate={onTemplate} />;
  }
  return (
    <div className="cl-mail-settings-panel">
      <p className="cl-mail-settings-note">{t("mail-templates-note")}</p>
      {templates.length === 0 ? (
        <p className="cl-mail-settings-note">{t("mail-templates-none")}</p>
      ) : (
        <ul className="cl-mail-settings-list">
          {templates.map((tpl) => (
            <li key={tpl.id} className="cl-mail-settings-item">
              <span className="cl-mail-settings-item-text">
                <span className="cl-mail-settings-item-name">{tpl.name}</span>
                {tpl.subject !== null && <span className="cl-mail-settings-item-detail">{tpl.subject}</span>}
              </span>
              <Button variant="quiet" onPress={() => setEditing(tpl)}>
                {t("mail-edit")}
              </Button>
              <Button variant="quiet" icon={Trash2} aria-label={t("mail-delete-named", { name: tpl.name })} onPress={() => onDelete(tpl.id)} />
            </li>
          ))}
        </ul>
      )}
      <div>
        <Button variant="secondary" icon={Plus} onPress={() => setEditing("new")}>
          {t("mail-template-new")}
        </Button>
      </div>
    </div>
  );
}

function TemplateForm({ template, onDone, onTemplate }: { readonly template: MailTemplate | null; readonly onDone: () => void; readonly onTemplate: MailSettingsHandlers["onTemplate"] }): ReactNode {
  const t = useStrings();
  const [name, setName] = useState(template?.name ?? "");
  const [subject, setSubject] = useState(template?.subject ?? "");
  const [body, setBody] = useState<JSONContent | null>((template?.body as JSONContent | null | undefined) ?? null);
  const save = (doc: JSONContent | null) => {
    if (name.trim() === "") return false;
    onTemplate(template?.id ?? null, name.trim(), subject.trim() === "" ? null : subject, doc !== null && hasWords(doc) ? sendable(doc) : null);
    onDone();
    return true;
  };
  return (
    <div className="cl-mail-settings-panel">
      <TextField label={t("mail-template-name")} value={name} onChange={setName} isRequired autoFocus />
      <TextField label={t("mail-field-subject")} value={subject} onChange={setSubject} />
      <Composer
        placeholder={t("mail-body-placeholder")}
        sendKey="modEnter"
        sendLabel={t("mail-save")}
        {...(body === null ? {} : { initialContent: body })}
        onChange={setBody}
        onSend={(doc) => save(doc)}
      />
      <div className="cl-mail-settings-actions">
        <Button variant="secondary" onPress={onDone}>
          {t("mail-cancel")}
        </Button>
        <Button variant="primary" isDisabled={name.trim() === ""} onPress={() => save(body)}>
          {t("mail-save")}
        </Button>
      </div>
    </div>
  );
}

/** Rules: what to do with arriving mail, in the order they were made. */
function Rules({
  rules,
  mailboxes,
  folders,
  labels,
  candidates,
  onRule,
  onDelete,
}: {
  readonly rules: readonly MailRule[];
  readonly mailboxes: readonly Mailbox[];
  readonly folders: readonly MailTag[];
  readonly labels: readonly MailTag[];
  readonly candidates: readonly Recipient[];
  readonly onRule: (rule: MailRule) => void;
  readonly onDelete: (id: string) => void;
}): ReactNode {
  const t = useStrings();
  const { person } = useChat();
  const words = useMailWords(new Date());
  const [editing, setEditing] = useState<MailRule | "new" | null>(null);
  if (editing !== null) {
    return (
      <RuleForm
        rule={editing === "new" ? null : editing}
        mailboxes={mailboxes}
        folders={folders}
        labels={labels}
        candidates={candidates}
        onDone={() => setEditing(null)}
        onRule={onRule}
      />
    );
  }
  const name = (id: string) => candidates.find((c) => c.id === id)?.name ?? person(id).name;
  const describe = (r: MailRule): string => {
    const when = [
      r.from.length > 0 ? t("mail-rule-from", { who: words.list(r.from.map(name)) }) : null,
      r.subject !== null ? t("mail-rule-subject", { text: r.subject }) : null,
      r.mailbox !== null ? t("mail-rule-mailbox", { mailbox: (() => { const m = mailboxes.find((b) => b.id === r.mailbox); return m === undefined ? "" : mailboxName(m, person); })() }) : null,
    ].filter((s): s is string => s !== null);
    const then = [
      r.folder === "archive" ? t("mail-rule-archive") : r.folder !== null ? t("mail-rule-move", { folder: folders.find((f) => f.id === r.folder)?.name ?? "" }) : null,
      r.label !== null ? t("mail-rule-label", { label: labels.find((l) => l.id === r.label)?.name ?? "" }) : null,
      r.star ? t("mail-rule-does-star") : null,
      r.read ? t("mail-rule-does-read") : null,
    ].filter((s): s is string => s !== null);
    return t("mail-rule-summary", { when: words.list(when), then: words.list(then) });
  };
  return (
    <div className="cl-mail-settings-panel">
      <p className="cl-mail-settings-note">{t("mail-rules-note")}</p>
      {rules.length === 0 ? (
        <p className="cl-mail-settings-note">{t("mail-rules-none")}</p>
      ) : (
        <ol className="cl-mail-settings-list">
          {rules.map((r) => (
            <li key={r.id} className="cl-mail-settings-item">
              <span className="cl-mail-settings-item-text">{describe(r)}</span>
              <Button variant="quiet" onPress={() => setEditing(r)}>
                {t("mail-edit")}
              </Button>
              <Button variant="quiet" icon={Trash2} aria-label={t("mail-rule-delete")} onPress={() => onDelete(r.id)} />
            </li>
          ))}
        </ol>
      )}
      <div>
        <Button variant="secondary" icon={Plus} onPress={() => setEditing("new")}>
          {t("mail-rule-new")}
        </Button>
      </div>
    </div>
  );
}

const NONE = "none";

function RuleForm({
  rule,
  mailboxes,
  folders,
  labels,
  candidates,
  onDone,
  onRule,
}: {
  readonly rule: MailRule | null;
  readonly mailboxes: readonly Mailbox[];
  readonly folders: readonly MailTag[];
  readonly labels: readonly MailTag[];
  readonly candidates: readonly Recipient[];
  readonly onDone: () => void;
  readonly onRule: (rule: MailRule) => void;
}): ReactNode {
  const t = useStrings();
  const { person } = useChat();
  const [r, setR] = useState<MailRule>(rule ?? { id: "", from: [], subject: null, mailbox: null, folder: null, label: null, star: false, read: false });
  const asks = r.from.length > 0 || (r.subject ?? "").trim() !== "" || r.mailbox !== null;
  const does = r.folder !== null || r.label !== null || r.star || r.read;
  return (
    <div className="cl-mail-settings-panel">
      <fieldset className="cl-mail-rule-part">
        <legend className="cl-mail-rule-legend">{t("mail-rule-when")}</legend>
        <RecipientField addresses label={t("mail-rule-from-label")} value={r.from} onChange={(from) => setR({ ...r, from: [...from] })} candidates={candidates.filter((c) => c.kind !== "group")} />
        <TextField label={t("mail-rule-subject-label")} value={r.subject ?? ""} onChange={(subject) => setR({ ...r, subject: subject === "" ? null : subject })} />
        {mailboxes.length > 1 && (
          <Select label={t("mail-rule-mailbox-label")} selectedKey={r.mailbox ?? NONE} onSelectionChange={(key) => setR({ ...r, mailbox: key === null || key === NONE ? null : String(key) })}>
            {[
              <Option key={NONE} id={NONE}>
                {t("mail-rule-any-mailbox")}
              </Option>,
              ...mailboxes.map((m) => (
                <Option key={m.id} id={m.id}>
                  {mailboxName(m, person)}
                </Option>
              )),
            ]}
          </Select>
        )}
      </fieldset>
      <fieldset className="cl-mail-rule-part">
        <legend className="cl-mail-rule-legend">{t("mail-rule-then")}</legend>
        <Select label={t("mail-rule-file")} selectedKey={r.folder ?? NONE} onSelectionChange={(key) => setR({ ...r, folder: key === null || key === NONE ? null : String(key) })}>
          {[
            <Option key={NONE} id={NONE}>
              {t("mail-rule-leave")}
            </Option>,
            <Option key="archive" id="archive">
              {t("mail-archive")}
            </Option>,
            ...folders.map((f) => (
              <Option key={f.id} id={f.id}>
                {f.name}
              </Option>
            )),
          ]}
        </Select>
        {labels.length > 0 && (
          <Select label={t("mail-rule-label-label")} selectedKey={r.label ?? NONE} onSelectionChange={(key) => setR({ ...r, label: key === null || key === NONE ? null : String(key) })}>
            {[
              <Option key={NONE} id={NONE}>
                {t("mail-rule-no-label")}
              </Option>,
              ...labels.map((l) => (
                <Option key={l.id} id={l.id}>
                  {l.name}
                </Option>
              )),
            ]}
          </Select>
        )}
        <Checkbox isSelected={r.star} onChange={(star) => setR({ ...r, star })}>
          {t("mail-rule-star")}
        </Checkbox>
        <Checkbox isSelected={r.read} onChange={(read) => setR({ ...r, read })}>
          {t("mail-rule-read")}
        </Checkbox>
      </fieldset>
      <div className="cl-mail-settings-actions">
        <Button variant="secondary" onPress={onDone}>
          {t("mail-cancel")}
        </Button>
        <Button
          variant="primary"
          isDisabled={!asks || !does}
          onPress={() => {
            onRule({ ...r, subject: r.subject === null || r.subject.trim() === "" ? null : r.subject.trim() });
            onDone();
          }}
        >
          {t("mail-save")}
        </Button>
      </div>
    </div>
  );
}

/** The out-of-office reply: on between two times, sent once to each sender. */
function Away({ away, onAway }: { readonly away: MailAway | null; readonly onAway: (away: MailAway | null) => void }): ReactNode {
  const t = useStrings();
  const { now } = useChat();
  const [starts, setStarts] = useState<Date | null>(away === null ? now() : new Date(away.starts));
  const [ends, setEnds] = useState<Date | null>(away === null ? null : new Date(away.ends));
  const [subject, setSubject] = useState(away?.subject ?? t("mail-away-subject-default"));
  const [body, setBody] = useState<JSONContent | null>((away?.body as JSONContent | null | undefined) ?? null);
  const [on, setOn] = useState(away !== null);
  const valid = starts !== null && ends !== null && ends > starts && subject.trim() !== "";
  return (
    <div className="cl-mail-settings-panel">
      <p className="cl-mail-settings-note">{t("mail-away-note")}</p>
      <Switch
        isSelected={on}
        onChange={(next) => {
          setOn(next);
          if (!next && away !== null) onAway(null);
        }}
      >
        {t("mail-away-on")}
      </Switch>
      {on && (
        <>
          <div className="cl-mail-settings-pair">
            <DateTimeField label={t("mail-away-starts")} value={starts} onChange={setStarts} />
            <DateTimeField label={t("mail-away-ends")} value={ends} onChange={setEnds} isInvalid={ends !== null && starts !== null && ends <= starts} errorMessage={t("mail-away-ends-after")} {...(starts === null ? {} : { min: starts })} />
          </div>
          <TextField label={t("mail-field-subject")} value={subject} onChange={setSubject} isRequired />
          <Composer
            placeholder={t("mail-away-placeholder")}
            sendKey="modEnter"
            sendLabel={t("mail-save")}
            {...(body === null ? {} : { initialContent: body })}
            onChange={setBody}
            onSend={(doc) => {
              if (!valid) return false;
              onAway({ starts: starts.toISOString(), ends: ends.toISOString(), subject: subject.trim(), body: hasWords(doc) ? sendable(doc) : null });
              return true;
            }}
          />
          {away !== null && (
            <div className="cl-mail-settings-held">
              <span className="cl-mail-settings-note">{t("mail-away-held")}</span>
              {away.body !== null && <RichText doc={away.body} />}
            </div>
          )}
        </>
      )}
      {on && body === null && !valid && <span className="cl-mail-settings-note">{t("mail-away-incomplete")}</span>}
    </div>
  );
}

/** The user's folders or labels: each renamed or deleted, and new ones made. */
function Tags({ kind, tags, onTag, onDelete }: { readonly kind: "folder" | "label"; readonly tags: readonly MailTag[]; readonly onTag: MailSettingsHandlers["onTag"]; readonly onDelete: MailSettingsHandlers["onDeleteTag"] }): ReactNode {
  const t = useStrings();
  const [name, setName] = useState("");
  const heading = t(kind === "folder" ? "mail-nav-folders" : "mail-nav-labels");
  const add = () => {
    if (name.trim() === "") return;
    onTag(kind, null, name.trim());
    setName("");
  };
  return (
    <section className="cl-mail-settings-group" aria-label={heading}>
      <h3 className="cl-mail-settings-heading">{heading}</h3>
      {tags.length === 0 ? (
        <p className="cl-mail-settings-note">{t(kind === "folder" ? "mail-folders-none" : "mail-labels-none")}</p>
      ) : (
        <ul className="cl-mail-settings-list">
          {tags.map((tag) => (
            <TagRow key={`${tag.id}:${tag.name}`} tag={tag} onRename={(next) => onTag(kind, tag.id, next)} onDelete={() => onDelete(kind, tag.id)} />
          ))}
        </ul>
      )}
      <div className="cl-mail-settings-row">
        <TextField
          label={t(kind === "folder" ? "mail-folder-new" : "mail-label-new")}
          value={name}
          onChange={setName}
          onKeyDown={(e) => {
            if (e.key === "Enter") add();
          }}
        />
        <Button variant="secondary" icon={Plus} isDisabled={name.trim() === ""} onPress={add}>
          {t("mail-add")}
        </Button>
      </div>
    </section>
  );
}

function TagRow({ tag, onRename, onDelete }: { readonly tag: MailTag; readonly onRename: (name: string) => void; readonly onDelete: () => void }): ReactNode {
  const t = useStrings();
  const [name, setName] = useState(tag.name);
  const changed = name.trim() !== "" && name.trim() !== tag.name;
  return (
    <li className="cl-mail-settings-item" data-pending={tag.pending || undefined}>
      <span className="cl-mail-settings-item-text">
        <TextField
          label={t("mail-rename-named", { name: tag.name })}
          hideLabel
          value={name}
          onChange={setName}
          onKeyDown={(e) => {
            if (e.key === "Enter" && changed) onRename(name.trim());
          }}
        />
      </span>
      {changed && (
        <Button variant="secondary" onPress={() => onRename(name.trim())}>
          {t("mail-save")}
        </Button>
      )}
      <Button variant="quiet" icon={Trash2} aria-label={t("mail-delete-named", { name: tag.name })} onPress={onDelete} />
    </li>
  );
}
