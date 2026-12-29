/**
 * Settings under touch (decisions 0132 and 0137): the first screen of the system's Settings
 * sheet, its sections as iOS lists them, each row going to its section's screen. The sheet's bar
 * holds the title and Done; the page draws only the list.
 *
 *     <SettingsList sections={sections} onOpen={(id) => go([id])} />
 */

import { ChevronRight } from "lucide-react";
import type { ReactNode } from "react";

import { useStrings } from "../l10n/Strings.tsx";
import type { SettingsSection } from "./SettingsWindow.tsx";

import "./settings-list.css";

export interface SettingsListProps {
  readonly sections: readonly Pick<SettingsSection, "id" | "label" | "icon">[];
  readonly onOpen: (id: string) => void;
}

export function SettingsList({ sections, onOpen }: SettingsListProps): ReactNode {
  const t = useStrings();
  return (
    <nav className="cl-settings-list" aria-label={t("settings-sections")}>
      <ul className="cl-settings-list-group">
        {sections.map(({ id, label, icon: Icon }) => (
          <li key={id}>
            <button type="button" className="cl-settings-list-row" onClick={() => onOpen(id)}>
              <Icon className="cl-settings-list-icon" aria-hidden="true" focusable="false" />
              <span className="cl-settings-list-label">{label}</span>
              <ChevronRight className="cl-settings-list-chevron" aria-hidden="true" focusable="false" />
            </button>
          </li>
        ))}
      </ul>
    </nav>
  );
}
