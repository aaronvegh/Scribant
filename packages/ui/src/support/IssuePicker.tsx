/**
 * Finding an issue for a ticket to report (decision 0106): "Link an issue" opens a popover with a
 * search field over the issues the user can see, those not done first. Choosing one links it, and
 * the popover closes. The app searches; this shows what it found.
 */

import { Link2 } from "lucide-react";
import { useState, type ReactNode } from "react";

import { Button } from "../button/Button.tsx";
import { DialogTrigger } from "../dialog/Dialog.tsx";
import { statusWords } from "../issues/Issues.tsx";
import { useStrings } from "../l10n/Strings.tsx";
import { List, ListItem } from "../list/List.tsx";
import { Popover } from "../popover/Popover.tsx";
import { SearchField } from "../search-field/SearchField.tsx";
import type { LinkedIssue } from "./types.ts";

export interface IssuePickerProps {
  /** The issues found for what was typed last. */
  readonly choices: readonly LinkedIssue[];
  /** The issues the ticket reports already, which are not offered. */
  readonly linked: readonly string[];
  /** Asks for the issues matching `text`; called with "" as the picker opens. */
  readonly onSearch: (text: string) => void;
  readonly onChoose: (issue: LinkedIssue) => void;
}

export function IssuePicker({ choices, linked, onSearch, onChoose }: IssuePickerProps): ReactNode {
  const t = useStrings();
  const [text, setText] = useState("");
  const offered = choices.filter((c) => !linked.includes(c.id));
  return (
    <DialogTrigger
      onOpenChange={(open) => {
        if (open) {
          setText("");
          onSearch("");
        }
      }}
    >
      <Button variant="quiet" icon={Link2}>
        {t("ticket-link-issue")}
      </Button>
      <Popover title={t("ticket-link-issue")}>
        {(close) => (
          <div className="cl-issue-picker">
            <SearchField
              label={t("ticket-find-issue")}
              hideLabel
              placeholder={t("ticket-find-issue-placeholder")}
              value={text}
              autoFocus
              onChange={(value) => {
                setText(value);
                onSearch(value);
              }}
            />
            <List aria-label={t("ticket-issue-choices")} emptyMessage={t("ticket-no-issues")} selectionMode="none">
              {offered.map((issue) => (
                <ListItem
                  key={issue.id}
                  id={issue.id}
                  title={`${issue.key} ${issue.title}`}
                  description={statusWords(t, issue.status)}
                  onAction={() => {
                    onChoose(issue);
                    close();
                  }}
                />
              ))}
            </List>
          </div>
        )}
      </Popover>
    </DialogTrigger>
  );
}
