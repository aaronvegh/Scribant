/**
 * The org switcher, under the avatar at the end of the app bar (spec 9.4, decision 0044): the
 * person and the current org at the top, each org with its colour and how it is doing, then
 * adding an org and removing the current one from this device.
 *
 * Each org is a separate account with its own data (spec 9.4); choosing one shows its apps.
 */

import type { GlyphColor } from "@scribant/tokens";
import type { ReactNode } from "react";
import { VisuallyHidden } from "react-aria";
import { Button as AriaButton, Menu as AriaMenu, MenuTrigger, Popover } from "react-aria-components";

import { Avatar } from "../avatar/Avatar.tsx";
import { useStrings } from "../l10n/Strings.tsx";
import { MenuItem, MenuSection } from "../menu/Menu.tsx";

import "../overlay/floating.css";
import "../menu/menu.css";
import "./org-switcher.css";

/** An org as the switcher lists it. */
export interface SwitcherOrg {
  /** The account's id. */
  readonly id: string;
  readonly name: string;
  readonly color: GlyphColor;
  /** How it is doing, in a few words: "Up to date", "2 waiting to send", "Offline". */
  readonly status: string;
}

export interface OrgSwitcherProps {
  /** The person's name in the current org. Empty until its directory arrives. */
  readonly person: string;
  readonly orgs: readonly SwitcherOrg[];
  /** The current org's id. */
  readonly current: string;
  /** Where the app runs, to name it in "Remove … from this Mac". */
  readonly device: "mac" | "ipad" | "iphone";
  readonly onSwitch: (org: string) => void;
  /** Starts enrolling this device in another org (spec 5.3). */
  readonly onAdd: () => void;
  /** Asks to remove the org from this device, which deletes its data here (spec 9.4). */
  readonly onRemove: (org: string) => void;
  /** Given while the current org is offline: tries to connect now rather than wait. */
  readonly onReconnect?: () => void;
  /** Opens Settings: on the iPhone and iPad, which have no menu bar to hold it (decision 0120). */
  readonly onSettings?: () => void;
}

export function OrgSwitcher(props: OrgSwitcherProps): ReactNode {
  const org = props.orgs.find((o) => o.id === props.current) ?? props.orgs[0];
  if (org === undefined) {
    return null;
  }
  const who = props.person === "" ? org.name : props.person;
  return (
    <MenuTrigger>
      <AriaButton className="cl-bar-account">
        <Avatar name={who} color={org.color} />
        {props.person === "" ? null : <VisuallyHidden>{org.name}</VisuallyHidden>}
      </AriaButton>
      <Popover className="cl-floating cl-menu-popover cl-org-switcher" placement="bottom end" offset={4}>
        <OrgSwitcherPanel {...props} />
      </Popover>
    </MenuTrigger>
  );
}

/**
 * What the switcher shows, without what opens it: under the avatar on the Mac, and under the
 * system's own bar on iOS, where the person's item is the system's (decision 0126). `onClose`
 * is for a popover that the caller opens itself.
 */
export function OrgSwitcherPanel({ person, orgs, current, device, onSwitch, onAdd, onRemove, onReconnect, onSettings, onClose }: OrgSwitcherProps & { readonly onClose?: () => void }): ReactNode {
  const t = useStrings();
  const org = orgs.find((o) => o.id === current) ?? orgs[0];
  if (org === undefined) {
    return null;
  }
  const who = person === "" ? org.name : person;
  return (
    <>
      <div className="cl-org-switcher-who">
        <Avatar name={who} color={org.color} decorative />
        <div className="cl-org-switcher-lines">
          <span className="cl-org-switcher-name">{who}</span>
          <span className="cl-org-switcher-status">
            {t("switcher-who", { org: org.name, status: org.status })}
          </span>
        </div>
      </div>
      <AriaMenu className="cl-menu" {...(onClose === undefined ? {} : { onClose })}>
        <MenuSection
          title={t("switcher-organisations")}
          selectionMode="single"
          selectedKeys={[org.id]}
          onSelectionChange={(key) => {
            if (key !== org.id) onSwitch(String(key));
          }}
        >
          {orgs.map((o) => (
            <MenuItem key={o.id} id={o.id} color={o.color} description={o.status}>
              {o.name}
            </MenuItem>
          ))}
        </MenuSection>
        {onReconnect === undefined ? null : (
          <MenuItem id="reconnect" onAction={onReconnect}>
            {t("switcher-connect-now")}
          </MenuItem>
        )}
        {onSettings === undefined ? null : (
          <MenuItem id="settings" onAction={onSettings}>
            {t("switcher-settings")}
          </MenuItem>
        )}
        <MenuItem id="add" onAction={onAdd}>
          {t("switcher-add")}
        </MenuItem>
        <MenuItem id="remove" variant="danger" onAction={() => onRemove(org.id)}>
          {t("switcher-remove", { org: org.name, device })}
        </MenuItem>
      </AriaMenu>
    </>
  );
}
