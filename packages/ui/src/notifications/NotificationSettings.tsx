/**
 * The Notifications settings (spec 8.6, decisions 0033 and 0078), one org at a time: the level
 * that applies wherever none is set, quiet hours with their time zone, and whether this Mac
 * raises alerts. With several orgs on the Mac, the org is chosen at the top. The app shows it
 * in the Settings window (decision 0047); each change is made at once, as Mac settings are.
 *
 * Quiet hours keep notifications listed but stop them alerting; turning them on starts them
 * at 22:00 to 07:00 in the Mac's time zone, which the person then changes. Muting is this
 * Mac's alone; the person's other devices keep alerting.
 */

import type { DeviceKind } from "../devices/Devices.tsx";
import type { ReactNode } from "react";

import { ComboBox } from "../combo-box/ComboBox.tsx";
import { useStrings, type Translate } from "../l10n/Strings.tsx";
import { Option } from "../option-list/OptionList.tsx";
import { Radio, RadioGroup } from "../radio/RadioGroup.tsx";
import { Select } from "../select/Select.tsx";
import { Switch } from "../switch/Switch.tsx";
import { TimeField } from "../time-field/TimeField.tsx";

import "./notification-settings.css";

/** How much reaches the person from a place (decision 0033). */
export type NotificationLevel = "everything" | "mentions" | "nothing";

/** The person's settings in one org, as `@scribant/bridge` gives them. */
export interface NotificationPreferences {
  /** When quiet hours start, as `HH:MM`, or none. */
  readonly quietFrom: string | null;
  readonly quietTo: string | null;
  /** An IANA time zone, such as `Europe/Oslo`; UTC if none. */
  readonly timeZone: string | null;
  readonly thisDeviceMuted: boolean;
}

export interface NotificationSettingsProps {
  /** The orgs on this Mac, by id and name; chosen among at the top when there are several. */
  readonly orgs: readonly { readonly id: string; readonly name: string }[];
  readonly org: string;
  readonly onOrg: (org: string) => void;
  /** The level set for the whole org, or none: then it is `mentions`. */
  readonly level: NotificationLevel | null;
  readonly onLevel: (level: NotificationLevel) => void;
  readonly preferences: NotificationPreferences;
  readonly onPreferences: (preferences: NotificationPreferences) => void;
  /** The time zones to choose among, and the Mac's own. */
  readonly timeZones: readonly string[];
  readonly macTimeZone: string;
  /** What this device is, for muting it in words: "on this iPhone". */
  readonly device?: DeviceKind;
}

const LEVELS: readonly NotificationLevel[] = ["everything", "mentions", "nothing"];

/** Where quiet hours start when turned on: a night. */
const QUIET_FROM = "22:00";
const QUIET_TO = "07:00";

function levelName(level: NotificationLevel, t: Translate): string {
  switch (level) {
    case "everything":
      return t("notifications-level-everything");
    case "mentions":
      return t("notifications-level-mentions");
    case "nothing":
      return t("notifications-level-nothing");
  }
}

function levelDescription(level: NotificationLevel, t: Translate): string {
  switch (level) {
    case "everything":
      return t("notifications-level-everything-description");
    case "mentions":
      return t("notifications-level-mentions-description");
    case "nothing":
      return t("notifications-level-nothing-description");
  }
}

export function NotificationSettings({ orgs, org, onOrg, level, onLevel, preferences, onPreferences, timeZones, macTimeZone, device = "mac" }: NotificationSettingsProps): ReactNode {
  const t = useStrings();
  const quiet = preferences.quietFrom !== null && preferences.quietTo !== null;
  const zone = preferences.timeZone ?? "UTC";
  const zones = timeZones.includes(zone) ? timeZones : [zone, ...timeZones];
  const change = (patch: Partial<NotificationPreferences>): void => onPreferences({ ...preferences, ...patch });

  return (
    <div className="cl-notification-settings">
      {orgs.length > 1 && (
        <div className="cl-notification-settings-row">
          <Select label={t("notifications-org")} selectedKey={org} onSelectionChange={(key) => key !== null && onOrg(String(key))}>
            {orgs.map((o) => (
              <Option key={o.id} id={o.id}>
                {o.name}
              </Option>
            ))}
          </Select>
        </div>
      )}

      <RadioGroup
        label={t("notifications-level")}
        description={t("notifications-level-note")}
        value={level ?? "mentions"}
        onChange={(chosen) => {
          const found = LEVELS.find((l) => l === chosen);
          if (found !== undefined) onLevel(found);
        }}
      >
        {LEVELS.map((l) => (
          <Radio key={l} value={l} description={levelDescription(l, t)}>
            {levelName(l, t)}
          </Radio>
        ))}
      </RadioGroup>

      <section className="cl-notification-settings-group" aria-labelledby="cl-notification-settings-quiet">
        <Switch
          isSelected={quiet}
          onChange={(on) =>
            change(
              on
                ? { quietFrom: QUIET_FROM, quietTo: QUIET_TO, timeZone: preferences.timeZone ?? macTimeZone }
                : { quietFrom: null, quietTo: null },
            )
          }
        >
          <span id="cl-notification-settings-quiet">{t("notifications-quiet")}</span>
        </Switch>
        <p className="cl-notification-settings-description">{t("notifications-quiet-note")}</p>
        {quiet && (
          <div className="cl-notification-settings-quiet">
            <TimeField
              label={t("notifications-quiet-from")}
              value={preferences.quietFrom}
              onChange={(at) => {
                if (at !== null) change({ quietFrom: at });
              }}
            />
            <TimeField
              label={t("notifications-quiet-to")}
              value={preferences.quietTo}
              onChange={(at) => {
                if (at !== null) change({ quietTo: at });
              }}
            />
            <ComboBox<{ readonly id: string }>
              label={t("notifications-time-zone")}
              items={zones.map((id) => ({ id }))}
              selectedKey={zone}
              onSelectionChange={(key) => {
                if (key !== null) change({ timeZone: String(key) });
              }}
            >
              {(z) => <Option id={z.id}>{z.id.replaceAll("_", " ")}</Option>}
            </ComboBox>
          </div>
        )}
      </section>

      <section className="cl-notification-settings-group">
        <Switch isSelected={preferences.thisDeviceMuted} onChange={(thisDeviceMuted) => change({ thisDeviceMuted })}>
          {t("notifications-mute", { device })}
        </Switch>
        <p className="cl-notification-settings-description">{t("notifications-mute-note")}</p>
      </section>
    </div>
  );
}
