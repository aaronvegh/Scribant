/**
 * Who mail goes to (spec 8.3, decision 0065): people, groups and mailboxes, picked by name from
 * the directory, as mentions are, and anyone outside by their email address, typed in
 * (decision 0100). Each chosen recipient is a tag that can be taken off; someone outside is
 * marked so.
 */

import { Inbox, User, Users, X } from "lucide-react";
import { useState, type ReactNode } from "react";
import { Button as AriaButton, Label, Tag, TagGroup, TagList } from "react-aria-components";

import { ComboBox } from "../combo-box/ComboBox.tsx";
import { useStrings } from "../l10n/Strings.tsx";
import { Option } from "../option-list/OptionList.tsx";
import type { Recipient } from "./types.ts";

import "./recipient-field.css";

/** The most a field holds (decision 0065). */
export const MOST_RECIPIENTS = 500;

/** The most suggestions shown at once. */
const SHOWN = 8;

/** Whether `text` reads as an email address: something, `@`, and a domain with a dot. */
export function looksLikeAddress(text: string): boolean {
  return /^[^\s@<>(),;:"]+@[^\s@<>(),;:"]+\.[^\s@<>(),;:".]{2,}$/u.test(text);
}

export interface RecipientFieldProps {
  readonly label: string;
  /** Who is chosen, by principal. */
  readonly value: readonly string[];
  readonly onChange: (value: readonly string[]) => void;
  /** Everyone mail can be addressed to. */
  readonly candidates: readonly Recipient[];
  readonly autoFocus?: boolean;
  /**
   * `field` (the default) is labelled above, as in a form. `row` is one line of a compose
   * window, as in Mac mail: "To:" before the chosen and what is typed, unframed.
   */
  readonly variant?: "field" | "row";
  /** At the end of a row, such as the button that adds Cc and Bcc. */
  readonly end?: ReactNode;
  /** Whether an email address can be typed in, for someone outside (decision 0100). */
  readonly addresses?: boolean;
  /**
   * Who a chosen principal is when no candidate is: an outside contact, such as the sender a
   * reply answers, is known by id and not offered to choose (decision 0100).
   */
  readonly known?: (id: string) => Recipient | undefined;
}

function KindIcon({ kind }: { readonly kind: Recipient["kind"] }): ReactNode {
  const Icon = kind === "person" ? User : kind === "group" ? Users : Inbox;
  return <Icon className="cl-recipient-icon" aria-hidden="true" focusable="false" />;
}

export function RecipientField({ label, value, onChange, candidates, autoFocus = false, variant = "field", end, addresses = false, known }: RecipientFieldProps): ReactNode {
  const t = useStrings();
  const [query, setQuery] = useState("");
  // Each pick makes the field afresh, empty and closed, and keeps focus there for the next.
  const [picks, setPicks] = useState(0);
  const byId = new Map(candidates.map((c) => [c.id, c]));
  const q = query.trim().toLocaleLowerCase();
  const matching = candidates.filter((c) => !value.includes(c.id) && (q === "" || c.name.toLocaleLowerCase().includes(q)));
  // An address typed in is offered first, unless someone already has it (decision 0100).
  const typed: Recipient | null = addresses && looksLikeAddress(q) && !value.includes(q) && !matching.some((c) => c.name.toLocaleLowerCase() === q) ? { id: q, name: q, kind: "person", outside: true } : null;
  const offered = [...(typed === null ? [] : [typed]), ...matching].slice(0, SHOWN);
  const named = (id: string): Recipient | undefined => byId.get(id) ?? (looksLikeAddress(id) ? { id, name: id, kind: "person", outside: true } : known?.(id));
  const full = value.length >= MOST_RECIPIENTS;

  return (
    <div className="cl-recipient-field" data-variant={variant}>
      {/* A row is named by its field's label; this one is only seen. */}
      {variant === "row" && (
        <span className="cl-recipient-row-label" aria-hidden="true">
          {t("mail-row-label", { field: label })}
        </span>
      )}
      {value.length > 0 && (
        <TagGroup
          className="cl-recipient-tags"
          aria-label={t("mail-recipients-chosen", { field: label })}
          onRemove={(keys) => onChange(value.filter((id) => !keys.has(id)))}
        >
          <Label className="cl-recipient-tags-label">{label}</Label>
          <TagList className="cl-recipient-list">
            {value.map((id) => {
              const r = named(id);
              const name = r?.name ?? t("mail-someone");
              return (
                <Tag key={id} id={id} textValue={r?.outside === true ? t("gateway-recipient-outside", { name }) : name} className="cl-recipient" data-outside={r?.outside === true || undefined}>
                  {r !== undefined && <KindIcon kind={r.kind} />}
                  <span>{name}</span>
                  <AriaButton slot="remove" className="cl-recipient-remove" aria-label={t("mail-recipient-remove", { name })}>
                    <X aria-hidden="true" focusable="false" />
                  </AriaButton>
                </Tag>
              );
            })}
          </TagList>
        </TagGroup>
      )}
      <ComboBox<Recipient>
        key={picks}
        label={value.length > 0 ? t("mail-recipients-add", { field: label }) : label}
        {...(value.length > 0 || variant === "row" ? { hideLabel: true } : {})}
        placeholder={t("mail-recipients-placeholder")}
        items={offered}
        inputValue={query}
        onInputChange={setQuery}
        selectedKey={null}
        isDisabled={full}
        autoFocus={autoFocus || picks > 0}
        menuTrigger="input"
        onSelectionChange={(key) => {
          if (key === null) return;
          const id = String(key);
          if (!value.includes(id)) onChange([...value, id]);
          setQuery("");
          setPicks((n) => n + 1);
        }}
        {...(full ? { description: t("mail-recipients-full", { most: MOST_RECIPIENTS }) } : {})}
      >
        {(r) => (
          <Option id={r.id} leading={<KindIcon kind={r.kind} />} description={t(r.outside === true ? "mail-kind-outside" : r.kind === "person" ? "mail-kind-person" : r.kind === "group" ? "mail-kind-group" : "mail-kind-mailbox")}>
            {r.name}
          </Option>
        )}
      </ComboBox>
      {end}
    </div>
  );
}
