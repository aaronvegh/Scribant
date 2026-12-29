/**
 * Makes a channel (spec 8.2): its space, its name, whether it is open, private or for
 * announcements (fixed once made), and an optional topic. A new space can be made from here
 * too: open, so that everyone in the org can see it and post in its open channels, or
 * restricted to the people added to it (decision 0061).
 */

import { useState, type ReactNode } from "react";

import { Button } from "../button/Button.tsx";
import { Sheet } from "../dialog/Dialog.tsx";
import { useStrings } from "../l10n/Strings.tsx";
import { Option } from "../option-list/OptionList.tsx";
import { Radio, RadioGroup } from "../radio/RadioGroup.tsx";
import { Select } from "../select/Select.tsx";
import { TextField } from "../text-field/TextField.tsx";

import "./chat-forms.css";

/** The longest name and topic Chat takes. */
const NAME_MAX = 80;
const TOPIC_MAX = 250;
/** The longest space name and description. */
const SPACE_NAME_MAX = 200;
const SPACE_DESCRIPTION_MAX = 2000;

export interface NewChannel {
  readonly space: string;
  readonly name: string;
  readonly kind: "open" | "private" | "announcement";
  readonly topic: string | null;
}

export interface NewSpace {
  readonly name: string;
  readonly description: string | null;
  /** Open to everyone in the org, or restricted to the people added. */
  readonly open: boolean;
}

export interface NewChannelSheetProps {
  readonly isOpen: boolean;
  readonly onOpenChange: (open: boolean) => void;
  /** The spaces a channel may be made in. */
  readonly spaces: readonly { readonly id: string; readonly name: string }[];
  readonly defaultSpace?: string;
  readonly onCreate: (channel: NewChannel) => void;
  /** Makes a space, giving its id, or null if it could not; without it, no space can be made here. */
  readonly onNewSpace?: (space: NewSpace) => Promise<string | null>;
}

export function NewChannelSheet({ isOpen, onOpenChange, spaces, defaultSpace, onCreate, onNewSpace }: NewChannelSheetProps): ReactNode {
  const t = useStrings();
  // Spaces made here, before the directory has them.
  const [made, setMade] = useState<readonly { readonly id: string; readonly name: string }[]>([]);
  const all = [...spaces, ...made.filter((m) => !spaces.some((s) => s.id === m.id))];
  const [making, setMaking] = useState(false);
  // The space chosen here; until then, or once it is no longer offered, the one asked for, or
  // else the first. The spaces may arrive after the sheet opens.
  const [chosen, setSpace] = useState<string | null>(null);
  const offered = (id: string | null | undefined): id is string => id != null && all.some((s) => s.id === id);
  const space = offered(chosen) ? chosen : offered(defaultSpace) ? defaultSpace : (all[0]?.id ?? null);
  const [name, setName] = useState("");
  const [kind, setKind] = useState<NewChannel["kind"]>("open");
  const [topic, setTopic] = useState("");
  const trimmed = name.trim().replace(/^#/, "");
  const valid = space !== null && trimmed.length > 0 && [...trimmed].length <= NAME_MAX && [...topic].length <= TOPIC_MAX;

  if (making && onNewSpace !== undefined) {
    return (
      <NewSpaceForm
        isOpen={isOpen}
        onBack={() => setMaking(false)}
        onClose={() => {
          setMaking(false);
          onOpenChange(false);
        }}
        onCreate={async (newSpace) => {
          const id = await onNewSpace(newSpace);
          if (id === null) return;
          setMade((before) => [...before, { id, name: newSpace.name }]);
          setSpace(id);
          setMaking(false);
        }}
      />
    );
  }

  const newSpace =
    onNewSpace === undefined ? null : (
      <Button variant="quiet" onPress={() => setMaking(true)}>
        {t("chat-new-space")}
      </Button>
    );

  return (
    <Sheet
      title={t("chat-new-channel")}
      isOpen={isOpen}
      onOpenChange={(open) => {
        if (open) {
          setName("");
          setTopic("");
          setKind("open");
          setMade([]);
          setSpace(null);
        }
        onOpenChange(open);
      }}
      isDismissable={false}
      footer={(close) => (
        <>
          <Button variant="secondary" onPress={close}>
            {t("chat-cancel")}
          </Button>
          <Button
            variant="primary"
            isDisabled={!valid}
            onPress={() => {
              if (space !== null && valid) {
                close();
                onCreate({ space, name: trimmed, kind, topic: topic.trim() === "" ? null : topic.trim() });
              }
            }}
          >
            {t("chat-create")}
          </Button>
        </>
      )}
    >
      {all.length === 0 ? (
        <div className="cl-chat-form">
          <p>{t(onNewSpace === undefined ? "chat-no-spaces" : "chat-no-spaces-yet")}</p>
          {newSpace}
        </div>
      ) : (
        <div className="cl-chat-form">
          <div className="cl-chat-form-row">
            <Select label={t("chat-channel-space")} selectedKey={space} onSelectionChange={(key) => setSpace(key === null ? null : String(key))}>
              {all.map((s) => (
                <Option key={s.id} id={s.id}>
                  {s.name}
                </Option>
              ))}
            </Select>
            {newSpace}
          </div>
          <TextField label={t("chat-channel-name")} value={name} onChange={setName} maxLength={NAME_MAX} isRequired autoFocus />
          <RadioGroup label={t("chat-channel-kind")} value={kind} onChange={(v) => setKind(v === "private" || v === "announcement" ? v : "open")} description={t("chat-channel-kind-fixed")}>
            <Radio value="open">{t("chat-kind-open")}</Radio>
            <Radio value="private">{t("chat-kind-private")}</Radio>
            <Radio value="announcement">{t("chat-kind-announcement")}</Radio>
          </RadioGroup>
          <TextField label={t("chat-channel-topic")} value={topic} onChange={setTopic} maxLength={TOPIC_MAX} />
        </div>
      )}
    </Sheet>
  );
}

interface NewSpaceFormProps {
  readonly isOpen: boolean;
  readonly onBack: () => void;
  readonly onClose: () => void;
  readonly onCreate: (space: NewSpace) => Promise<void>;
}

/** A new space: its name, a description, and whether everyone in the org can see it. */
function NewSpaceForm({ isOpen, onBack, onClose, onCreate }: NewSpaceFormProps): ReactNode {
  const t = useStrings();
  const [name, setName] = useState("");
  const [description, setDescription] = useState("");
  const [open, setOpen] = useState(true);
  const [busy, setBusy] = useState(false);
  const trimmed = name.trim();
  const valid = trimmed.length > 0 && [...trimmed].length <= SPACE_NAME_MAX && [...description].length <= SPACE_DESCRIPTION_MAX;
  return (
    <Sheet
      title={t("chat-new-space-title")}
      isOpen={isOpen}
      onOpenChange={(stillOpen) => {
        if (!stillOpen) onClose();
      }}
      isDismissable={false}
      footer={() => (
        <>
          <Button variant="secondary" onPress={onBack}>
            {t("chat-back")}
          </Button>
          <Button
            variant="primary"
            isDisabled={!valid || busy}
            onPress={() => {
              if (!valid || busy) return;
              setBusy(true);
              void onCreate({ name: trimmed, description: description.trim() === "" ? null : description.trim(), open }).finally(() => setBusy(false));
            }}
          >
            {t("chat-create-space")}
          </Button>
        </>
      )}
    >
      <div className="cl-chat-form">
        <TextField label={t("chat-space-name")} value={name} onChange={setName} maxLength={SPACE_NAME_MAX} isRequired autoFocus />
        <TextField label={t("chat-space-description")} value={description} onChange={setDescription} maxLength={SPACE_DESCRIPTION_MAX} />
        <RadioGroup label={t("chat-space-access")} value={open ? "open" : "restricted"} onChange={(v) => setOpen(v !== "restricted")}>
          <Radio value="open">{t("chat-space-open")}</Radio>
          <Radio value="restricted">{t("chat-space-restricted")}</Radio>
        </RadioGroup>
      </div>
    </Sheet>
  );
}
