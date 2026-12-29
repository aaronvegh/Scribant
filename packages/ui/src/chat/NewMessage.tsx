/**
 * Starts a direct conversation (spec 8.2): with one person, or a group of up to 50 people
 * including the user. One set of people has one conversation, so choosing people already
 * talking opens theirs.
 */

import { useState, type ReactNode } from "react";
import { ListBox, ListBoxItem } from "react-aria-components";

import { Avatar } from "../avatar/Avatar.tsx";
import { Button } from "../button/Button.tsx";
import { Sheet } from "../dialog/Dialog.tsx";
import { useStrings } from "../l10n/Strings.tsx";
import { SearchField } from "../search-field/SearchField.tsx";
import { useChat } from "./environment.tsx";

import "./chat-forms.css";

/** Everyone in a direct conversation, the user included (spec 8.2). */
const MOST = 50;

export interface NewMessageSheetProps {
  readonly isOpen: boolean;
  readonly onOpenChange: (open: boolean) => void;
  /** Everyone the user may message. */
  readonly people: readonly { readonly id: string; readonly name: string }[];
  /** Opens the conversation with these people, the user aside. */
  readonly onOpen: (people: readonly string[]) => void;
}

export function NewMessageSheet({ isOpen, onOpenChange, people, onOpen }: NewMessageSheetProps): ReactNode {
  const t = useStrings();
  const { me, person } = useChat();
  const [query, setQuery] = useState("");
  const [chosen, setChosen] = useState<ReadonlySet<string>>(new Set());
  const others = people.filter((p) => p.id !== me);
  const shown = others.filter((p) => p.name.toLocaleLowerCase().includes(query.trim().toLocaleLowerCase()));
  const tooMany = chosen.size + 1 > MOST;

  return (
    <Sheet
      title={t("chat-new-message")}
      isOpen={isOpen}
      onOpenChange={(open) => {
        if (open) {
          setQuery("");
          setChosen(new Set());
        }
        onOpenChange(open);
      }}
      footer={(close) => (
        <>
          <Button variant="secondary" onPress={close}>
            {t("chat-cancel")}
          </Button>
          <Button
            variant="primary"
            isDisabled={chosen.size === 0 || tooMany}
            onPress={() => {
              close();
              onOpen([...chosen]);
            }}
          >
            {t("chat-open-conversation")}
          </Button>
        </>
      )}
    >
      <div className="cl-chat-form">
        <SearchField label={t("chat-find-people")} value={query} onChange={setQuery} autoFocus />
        {chosen.size > 0 && (
          <p className="cl-chat-form-note" aria-live="polite">
            {tooMany ? t("chat-too-many-people", { most: MOST - 1 }) : t("chat-people-chosen", { count: chosen.size })}
          </p>
        )}
        <ListBox
          className="cl-chat-people"
          aria-label={t("chat-people-list")}
          selectionMode="multiple"
          selectedKeys={chosen}
          onSelectionChange={(keys) => setChosen(keys === "all" ? new Set(others.map((p) => p.id)) : new Set([...keys].map(String)))}
          renderEmptyState={() => <p className="cl-chat-form-note">{t("chat-nobody-found")}</p>}
        >
          {shown.map((p) => (
            <ListBoxItem key={p.id} id={p.id} textValue={p.name} className="cl-chat-person">
              <Avatar name={p.name} color={person(p.id).color} size="small" decorative />
              <span className="cl-chat-person-name">{p.name}</span>
            </ListBoxItem>
          ))}
        </ListBox>
      </div>
    </Sheet>
  );
}
