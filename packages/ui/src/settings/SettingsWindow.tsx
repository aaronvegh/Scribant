/**
 * The Settings window (spec 9.2, decision 0047): its sections in a sidebar, as Mac settings
 * windows have them, and the chosen section beside it under its name. The sidebar is a vertical
 * tab list, so the arrow keys move between sections and Tab moves into the section.
 *
 *     <SettingsWindow
 *       sections={[{ id: "appearance", label: "Appearance", icon: Palette, content: <…/> }]}
 *       selected={section}
 *       onSelect={setSection}
 *     />
 */

import type { LucideIcon } from "lucide-react";
import type { ReactNode } from "react";
import { Heading, Tab, TabList, TabPanel, Tabs, type Key } from "react-aria-components";

import { useStrings } from "../l10n/Strings.tsx";

import "../controls.css";
import "./settings.css";

export interface SettingsSection {
  readonly id: string;
  readonly label: string;
  readonly icon: LucideIcon;
  readonly content: ReactNode;
}

export interface SettingsWindowProps {
  readonly sections: readonly SettingsSection[];
  readonly selected: string;
  readonly onSelect: (id: string) => void;
}

export function SettingsWindow({ sections, selected, onSelect }: SettingsWindowProps): ReactNode {
  const t = useStrings();
  return (
    <div className="cl-settings-frame">
      <Tabs className="cl-settings" orientation="vertical" selectedKey={selected} onSelectionChange={(key: Key) => onSelect(String(key))}>
        <TabList className="cl-settings-sidebar" aria-label={t("settings-sections")}>
          {sections.map(({ id, label, icon: Icon }) => (
            <Tab key={id} id={id} className="cl-settings-tab">
              <Icon className="cl-settings-icon" aria-hidden="true" focusable="false" />
              {label}
            </Tab>
          ))}
        </TabList>
        {sections.map(({ id, label, content }) => (
          <TabPanel key={id} id={id} className="cl-settings-pane">
            <Heading level={1} className="cl-settings-title">
              {label}
            </Heading>
            {content}
          </TabPanel>
        ))}
      </Tabs>
    </div>
  );
}
