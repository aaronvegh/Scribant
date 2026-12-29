import { useEffect, useRef, useState, type ReactNode } from "react";
import * as bridge from "@scribant/bridge";
import { Banner, DeviceList, OfferCode, OrgChoice, SettingsList, useStrings, type SettingsSection } from "@scribant/ui";

import { titleWindow } from "./sheet.ts";
import type { useDevices } from "./useDevices.ts";

/** The screen that shows the code for the next device, within Devices. */
const ADDING = "devices.add";

interface Props {
  readonly sections: readonly SettingsSection[];
  /** The section Settings was opened on, or `list` for the list of them. */
  readonly opened: string;
  readonly devices: ReturnType<typeof useDevices>;
  /** The question before another device is signed out. */
  readonly signOut: ReactNode;
}

/**
 * Settings on iOS and iPadOS (decisions 0129 and 0137): a sheet of the system's whose first
 * screen lists the sections, each pushed as a screen of the sheet's own, with the system's back
 * button and edge swipe. In Devices, Add a device pushes the code for the next device. The page
 * draws the screen in front; before it draws another, the sheet lays a picture of this one over
 * it, so the screen sliding away keeps what it showed.
 */
export function SettingsSheet({ sections, opened, devices, signOut }: Props): ReactNode {
  const t = useStrings();
  const [path, setPath] = useState<readonly string[]>(() => (sections.some((s) => s.id === opened) ? [opened] : []));
  const title = (id: string): string => (id === ADDING ? t("settings-devices-add") : (sections.find((s) => s.id === id)?.label ?? id));

  // Going back, by the back button or the edge swipe: the screens left, the list's counted.
  useEffect(() => {
    bridge.shellSheetWatch((event) => {
      if (event.kind === "back") setPath((now) => now.slice(0, Math.max(0, event.depth - 1)));
    }).catch((error: unknown) => console.error("watching the Settings sheet", error));
  }, []);

  // The sheet's screens, as the page has drawn them.
  const levels = JSON.stringify([{ id: "settings", title: t("settings-title") }, ...path.map((id) => ({ id, title: title(id) }))]);
  useEffect(() => {
    bridge.shellSheetStack({ levels: JSON.parse(levels) as { id: string; title: string }[] }).catch((error: unknown) => console.error("telling the Settings sheet its screens", error));
  }, [levels]);
  const front = path.at(-1);
  useEffect(() => {
    titleWindow(front === undefined ? t("settings-title") : title(front));
  });

  /** Goes on to `next`, once the sheet has a picture of what is shown now. */
  const go = (next: readonly string[]): void => {
    bridge
      .shellSheetCover({})
      .catch((error: unknown) => console.error("covering the Settings sheet", error))
      .finally(() => setPath(next));
  };

  // Adding a device: a code is offered as its screen comes, and once the new device has joined
  // with it, the screen goes back to the list, which has the new device.
  const { add, offer } = devices;
  const adding = front === ADDING;
  const offered = useRef(false);
  useEffect(() => {
    if (adding && !offered.current) {
      offered.current = true;
      add();
    }
    if (!adding) offered.current = false;
  }, [adding, add]);
  const had = useRef(false);
  useEffect(() => {
    if (!adding) {
      had.current = false;
    } else if (offer !== null) {
      had.current = true;
    } else if (had.current) {
      had.current = false;
      go(["devices"]);
    }
    // `go` is made anew each render; this follows the offer alone.
  }, [adding, offer]);

  const failure = devices.failure !== null && <Banner tone="danger" title={t(devices.failure)} onDismiss={devices.dismiss} />;

  if (front === undefined) {
    return <SettingsList sections={sections} onOpen={(id) => go([id])} />;
  }
  if (front === "devices") {
    return (
      <div className="settings-sheet-screen">
        {failure}
        {devices.none && <p>{t("settings-devices-no-org")}</p>}
        <OrgChoice orgs={devices.orgs} org={devices.org} onOrg={devices.choose} />
        {devices.devices !== null && <DeviceList devices={devices.devices} onAdd={() => go(["devices", ADDING])} onSignOut={devices.askToSignOut} />}
        {signOut}
      </div>
    );
  }
  if (adding) {
    return (
      <div className="settings-sheet-screen">
        {failure}
        {offer !== null && <OfferCode offer={offer} />}
      </div>
    );
  }
  return <div className="settings-sheet-screen settings-sheet-padded">{sections.find((s) => s.id === front)?.content}</div>;
}
