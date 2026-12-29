/**
 * A conversation's details (spec 8.2): for a channel, its name, topic and description, who may
 * use `@channel`, its people, and leaving or archiving it. Those with `edit` on it change and
 * archive it; those with `share` add and remove people in a private channel, and posters in an
 * announcement channel (decision 0059). For a direct conversation, its people, who are fixed.
 * Either way, how much of it notifies the user: its own level, or the one above (decision 0078).
 */

import { Archive, ArchiveRestore, LogOut, UserMinus } from "lucide-react";
import { useState, type ReactNode } from "react";

import { Avatar } from "../avatar/Avatar.tsx";
import { Button } from "../button/Button.tsx";
import { ComboBox } from "../combo-box/ComboBox.tsx";
import { Dialog, Sheet } from "../dialog/Dialog.tsx";
import { useStrings, type Translate } from "../l10n/Strings.tsx";
import type { NotificationLevel } from "../notifications/NotificationSettings.tsx";
import { Option } from "../option-list/OptionList.tsx";
import { Select } from "../select/Select.tsx";
import { Switch } from "../switch/Switch.tsx";
import { TextField } from "../text-field/TextField.tsx";
import { useChat } from "./environment.tsx";
import { conversationTitle } from "./names.ts";
import type { ChatConversation } from "./types.ts";

import "./chat-forms.css";

export interface ChannelChanges {
  readonly name: string;
  readonly topic: string | null;
  readonly description: string | null;
  readonly mentionAll: boolean;
}

export interface ChannelDetailsSheetProps {
  readonly isOpen: boolean;
  readonly onOpenChange: (open: boolean) => void;
  readonly conversation: ChatConversation;
  readonly description: string | null;
  readonly mentionAll: boolean;
  /** Who is in it, by id: for a private channel, who was added; otherwise who joined. */
  readonly members: readonly string[];
  /** For an announcement channel, who was named to post, by id. */
  readonly posters?: readonly string[];
  /** Whether the user may change it and archive it: `edit`. */
  readonly canEdit: boolean;
  /** Whether the user may add and remove people, or posters: `share`. */
  readonly canShare: boolean;
  /** Who may be added, or named to post. */
  readonly addable?: readonly { readonly id: string; readonly name: string }[];
  /** Whether it is the org's #home, which everyone is in and nobody leaves or archives. */
  readonly home?: boolean;
  readonly onSave: (changes: ChannelChanges) => void;
  readonly onArchive: (archived: boolean) => void;
  readonly onLeave: () => void;
  readonly onAdd: (person: string) => void;
  readonly onRemove: (person: string) => void;
  /**
   * The user's notification level here (decision 0078): the one set on it, or none to follow
   * what is above it, which `inherited` says. Without it, the sheet has no Notifications.
   */
  readonly notifications?: {
    readonly level: NotificationLevel | null;
    readonly inherited: NotificationLevel;
    readonly onLevel: (level: NotificationLevel | null) => void;
  };
}

/** The choice that follows the level above. */
const FOLLOW = "follow";

function levelWords(level: NotificationLevel, t: Translate): string {
  switch (level) {
    case "everything":
      return t("chat-notifications-everything");
    case "mentions":
      return t("chat-notifications-mentions");
    case "nothing":
      return t("chat-notifications-nothing");
  }
}

export function ChannelDetailsSheet(props: ChannelDetailsSheetProps): ReactNode {
  const { isOpen, onOpenChange, conversation: c } = props;
  const t = useStrings();
  const { person } = useChat();
  return (
    <Sheet title={conversationTitle(c, person, t)} isOpen={isOpen} onOpenChange={onOpenChange} closeLabel={t("chat-details-close")}>
      {(close) => <Details {...props} close={close} />}
    </Sheet>
  );
}

function Details({
  conversation: c,
  description,
  mentionAll,
  members,
  posters = [],
  canEdit,
  canShare,
  addable,
  home = false,
  onSave,
  onArchive,
  onLeave,
  onAdd,
  onRemove,
  notifications,
  close,
}: ChannelDetailsSheetProps & { readonly close: () => void }): ReactNode {
  const t = useStrings();
  const { person, me } = useChat();
  const direct = c.kind === "direct";
  const [name, setName] = useState(c.name ?? "");
  const [topic, setTopic] = useState(c.topic ?? "");
  const [about, setAbout] = useState(description ?? "");
  const [everyone, setEveryone] = useState(mentionAll);
  // Leaving a private channel gives up the place, so it is asked first (decision 0062).
  const [leaving, setLeaving] = useState(false);
  const leave = () => {
    close();
    onLeave();
  };
  const editable = canEdit && !direct && !c.archived;
  const sharing = canShare && !c.archived;
  const changed = name.trim() !== (c.name ?? "") || topic.trim() !== (c.topic ?? "") || about.trim() !== (description ?? "") || everyone !== mentionAll;
  const nobody = (text: string) => (text.trim() === "" ? null : text.trim());
  const people = direct ? [me, ...c.participants] : members;

  return (
    <div className="cl-chat-form">
      {!direct && (
        <>
          <TextField label={t("chat-channel-name")} value={name} onChange={setName} isReadOnly={!editable} maxLength={80} />
          <TextField label={t("chat-channel-topic")} value={topic} onChange={setTopic} isReadOnly={!editable} maxLength={250} />
          <TextField label={t("chat-channel-description")} value={about} onChange={setAbout} isReadOnly={!editable} multiline rows={3} maxLength={4000} />
          {canEdit && c.kind !== "announcement" && (
            <Switch isSelected={everyone} onChange={setEveryone} isDisabled={!editable}>
              {t("chat-mention-all-allowed")}
            </Switch>
          )}
          {editable && (
            <div className="cl-chat-actions-row">
              <Button
                variant="primary"
                isDisabled={!changed || name.trim() === ""}
                onPress={() => onSave({ name: name.trim().replace(/^#/, ""), topic: nobody(topic), description: nobody(about), mentionAll: everyone })}
              >
                {t("chat-save-changes")}
              </Button>
            </div>
          )}
        </>
      )}

      <section>
        <h3 className="cl-chat-section-title">{t("chat-people", { count: people.length })}</h3>
        <ul className="cl-chat-members">
          {people.map((id) => {
            const p = person(id);
            return (
              <li key={id} className="cl-chat-person">
                <Avatar name={p.name} color={p.color} size="small" decorative />
                <span className="cl-chat-person-name">{id === me ? t("chat-you", { name: p.name }) : p.name}</span>
                {c.kind === "private" && sharing && id !== me && (
                  <Button variant="quiet" icon={UserMinus} aria-label={t("chat-remove-person", { name: p.name })} onPress={() => onRemove(id)} />
                )}
              </li>
            );
          })}
        </ul>
        {c.kind === "private" && sharing && addable !== undefined && (
          <ComboBox
            label={t("chat-add-person")}
            items={addable.filter((p) => !members.includes(p.id))}
            onSelectionChange={(key) => {
              if (key !== null) onAdd(String(key));
            }}
          >
            {(p: { readonly id: string; readonly name: string }) => <Option id={p.id}>{p.name}</Option>}
          </ComboBox>
        )}
      </section>

      {c.kind === "announcement" && (
        <section>
          <h3 className="cl-chat-section-title">{t("chat-posters", { count: posters.length })}</h3>
          <p className="cl-chat-section-note">{t("chat-posters-about")}</p>
          <ul className="cl-chat-members">
            {posters.map((id) => {
              const p = person(id);
              return (
                <li key={id} className="cl-chat-person">
                  <Avatar name={p.name} color={p.color} size="small" decorative />
                  <span className="cl-chat-person-name">{id === me ? t("chat-you", { name: p.name }) : p.name}</span>
                  {sharing && (
                    <Button variant="quiet" icon={UserMinus} aria-label={t("chat-remove-poster", { name: p.name })} onPress={() => onRemove(id)} />
                  )}
                </li>
              );
            })}
          </ul>
          {sharing && addable !== undefined && (
            <ComboBox
              label={t("chat-add-poster")}
              items={addable.filter((p) => !posters.includes(p.id))}
              onSelectionChange={(key) => {
                if (key !== null) onAdd(String(key));
              }}
            >
              {(p: { readonly id: string; readonly name: string }) => <Option id={p.id}>{p.name}</Option>}
            </ComboBox>
          )}
        </section>
      )}

      {notifications !== undefined && (
        <section>
          <h3 className="cl-chat-section-title">{t("chat-notifications")}</h3>
          <Select
            label={t("chat-notifications-level")}
            hideLabel
            selectedKey={notifications.level ?? FOLLOW}
            onSelectionChange={(key) => {
              if (key === FOLLOW) notifications.onLevel(null);
              else if (key === "everything" || key === "mentions" || key === "nothing") notifications.onLevel(key);
            }}
          >
            <Option id={FOLLOW}>{t("chat-notifications-follow", { level: levelWords(notifications.inherited, t) })}</Option>
            <Option id="everything">{t("chat-notifications-everything")}</Option>
            <Option id="mentions">{t("chat-notifications-mentions")}</Option>
            <Option id="nothing">{t("chat-notifications-nothing")}</Option>
          </Select>
        </section>
      )}

      {home && <p className="cl-chat-section-note">{t("chat-home-about")}</p>}

      {!direct && !home && (
        <div className="cl-chat-actions-row">
          {c.joined && (
            <Button
              variant="secondary"
              icon={LogOut}
              onPress={() => (c.kind === "private" ? setLeaving(true) : leave())}
            >
              {t("chat-leave")}
            </Button>
          )}
          <Dialog
            title={t("chat-leave-private-title")}
            isOpen={leaving}
            onOpenChange={setLeaving}
            actions={(closeDialog) => (
              <>
                <Button variant="secondary" onPress={closeDialog}>
                  {t("chat-leave-private-cancel")}
                </Button>
                <Button
                  variant="danger"
                  onPress={() => {
                    closeDialog();
                    leave();
                  }}
                >
                  {t("chat-leave")}
                </Button>
              </>
            )}
          >
            {t("chat-leave-private-body")}
          </Dialog>
          {canEdit && (
            <Button variant={c.archived ? "secondary" : "danger"} icon={c.archived ? ArchiveRestore : Archive} onPress={() => onArchive(!c.archived)}>
              {t(c.archived ? "chat-unarchive" : "chat-archive")}
            </Button>
          )}
        </div>
      )}
    </div>
  );
}
