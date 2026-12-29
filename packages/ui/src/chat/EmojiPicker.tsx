/**
 * Picks an emoji to react with: a search field over every emoji, and the emoji of one group at
 * a time, the person's recent ones first. A grid that arrow keys move through; Enter or a press
 * picks.
 */

import { useEffect, useState, type ReactNode } from "react";
import { Clock, Coffee, Flag, Hand, Heart, Lightbulb, PawPrint, Plane, Smile, Trophy, type LucideIcon } from "lucide-react";
import { ListBox, ListBoxItem, ToggleButton, ToggleButtonGroup } from "react-aria-components";

import { useStrings } from "../l10n/Strings.tsx";
import { msg, type Message } from "../l10n/strings.ts";
import { SearchField } from "../search-field/SearchField.tsx";
import { Tooltip } from "../tooltip/Tooltip.tsx";
import { EMOJI_GROUPS, loadEmoji, searchEmoji, type Emoji, type EmojiGroup } from "./emoji.ts";

import "./emoji-picker.css";

export interface EmojiPickerProps {
  readonly onPick: (emoji: string) => void;
  /** The person's recent emoji, most recent first. */
  readonly recent?: readonly string[];
}

/** Each group's name, and the icon on its button. */
const GROUPS: Readonly<Record<number, { readonly name: Message; readonly icon: LucideIcon }>> = {
  0: { name: msg("emoji-group-smileys"), icon: Smile },
  1: { name: msg("emoji-group-people"), icon: Hand },
  3: { name: msg("emoji-group-nature"), icon: PawPrint },
  4: { name: msg("emoji-group-food"), icon: Coffee },
  5: { name: msg("emoji-group-travel"), icon: Plane },
  6: { name: msg("emoji-group-activities"), icon: Trophy },
  7: { name: msg("emoji-group-objects"), icon: Lightbulb },
  8: { name: msg("emoji-group-symbols"), icon: Heart },
  9: { name: msg("emoji-group-flags"), icon: Flag },
};
const RECENT = "recent";

/** At most this many emoji are shown for a search, so the grid stays light. */
const MOST_FOUND = 200;

/**
 * One group shows at a time, chosen from a row of buttons over the grid, so that the grid holds
 * a few hundred emoji rather than every one. A search looks through them all.
 */
export function EmojiPicker({ onPick, recent = [] }: EmojiPickerProps): ReactNode {
  const t = useStrings();
  const [groups, setGroups] = useState<readonly EmojiGroup[] | null>(null);
  const [query, setQuery] = useState("");
  const [shown, setShown] = useState<string>(recent.length > 0 ? RECENT : "0");
  useEffect(() => {
    let live = true;
    void loadEmoji().then((loaded) => {
      if (live) setGroups(loaded);
    });
    return () => {
      live = false;
    };
  }, []);

  const label = (emoji: string): string =>
    groups?.flatMap((g) => g.emoji).find((e) => e.emoji === emoji)?.label ?? emoji;
  const item = (e: Emoji, key: string): ReactNode => (
    <ListBoxItem key={key} id={key} textValue={e.label} aria-label={e.label} className="cl-emoji-item">
      {e.emoji}
    </ListBoxItem>
  );
  const searching = query.trim() !== "";
  const found = groups === null || !searching ? [] : searchEmoji(groups, query).slice(0, MOST_FOUND);
  const group = groups?.find((g) => String(g.group) === shown);
  const heading = shown === RECENT ? msg("emoji-group-recent") : (GROUPS[group?.group ?? 0]?.name ?? msg("emoji-group-smileys"));
  const tabs = [...(recent.length > 0 ? [{ id: RECENT, name: msg("emoji-group-recent"), icon: Clock }] : []), ...EMOJI_GROUPS.map((g) => ({ id: String(g), ...(GROUPS[g] ?? { name: msg("emoji-group-symbols"), icon: Heart }) }))];

  return (
    <div className="cl-emoji-picker">
      <SearchField label={t("emoji-search")} hideLabel placeholder={t("emoji-search")} value={query} onChange={setQuery} autoFocus />
      {!searching && (
        <ToggleButtonGroup
          className="cl-emoji-groups"
          aria-label={t("emoji-groups")}
          selectionMode="single"
          disallowEmptySelection
          selectedKeys={[shown]}
          onSelectionChange={(keys) => {
            const [key] = keys;
            if (key !== undefined) setShown(String(key));
          }}
        >
          {tabs.map((tab) => (
            <Tooltip key={tab.id} content={t(tab.name)}>
              <ToggleButton id={tab.id} className="cl-emoji-group" aria-label={t(tab.name)}>
                <tab.icon aria-hidden="true" size="1.1em" />
              </ToggleButton>
            </Tooltip>
          ))}
        </ToggleButtonGroup>
      )}
      {groups === null ? (
        <p className="cl-emoji-note" aria-busy="true">
          {t("emoji-loading")}
        </p>
      ) : searching && found.length === 0 ? (
        <p className="cl-emoji-note">{t("emoji-none")}</p>
      ) : (
        <>
          {!searching && (
            <p className="cl-emoji-heading" aria-hidden="true">
              {t(heading)}
            </p>
          )}
          <ListBox
            aria-label={searching ? t("emoji-list") : t(heading)}
            layout="grid"
            selectionMode="none"
            className="cl-emoji-grid"
            onAction={(key) => onPick(String(key).split(":")[1] ?? "")}
          >
            {searching
              ? found.map((e) => item(e, `found:${e.emoji}`))
              : shown === RECENT
                ? recent.map((emoji) => item({ emoji, label: label(emoji), tags: [] }, `recent:${emoji}`))
                : (group?.emoji ?? []).map((e) => item(e, `${shown}:${e.emoji}`))}
          </ListBox>
        </>
      )}
    </div>
  );
}
