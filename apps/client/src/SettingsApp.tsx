import { useEffect, useState, type ReactNode } from "react";
import * as bridge from "@scribant/bridge";
import { AppearanceSettings, Banner, Button, DevicesSettings, Dialog, NotificationSettings, SettingsWindow, UpdateSettings, useStrings } from "@scribant/ui";
import { builtInFamilies, defaultFamily } from "@scribant/tokens";
import { Bell, Download, MonitorSmartphone, Palette } from "lucide-react";

import { useAppearance } from "./useAppearance.ts";
import { titleWindow } from "./sheet.ts";
import { useContextMenu } from "./useContextMenu.ts";
import { useDevices } from "./useDevices.ts";
import { SettingsSheet } from "./SettingsSheet.tsx";
import { usePlatform } from "./system/useIosShell.ts";
import { useNotificationSettings } from "./useNotificationSettings.ts";
import { useUpdates } from "./useUpdates.ts";

const SECTIONS = ["appearance", "notifications", "devices", "updates"] as const;

/** The section the window was opened on (`settings.html#updates`), or Appearance. */
function opened(): string {
  const asked = window.location.hash.slice(1);
  // On iOS, the list of sections (decision 0137).
  if (asked === "list") return asked;
  return SECTIONS.find((s) => s === asked) ?? "appearance";
}

/**
 * The Settings window (decision 0047), opened by Scribant ▸ Settings… (⌘,) on Appearance, or by
 * Check for Updates… on Updates (decision 0050). Its sections are in a sidebar. The window is
 * titled with the section it shows, as Mac settings windows are.
 */
export function SettingsApp(): ReactNode {
  const t = useStrings();
  useContextMenu();
  const appearance = useAppearance();
  const updates = useUpdates();
  const notifications = useNotificationSettings();
  const devices = useDevices({
    lastUsed: (when) => t("settings-devices-last-used", { when }),
    neverUsed: t("settings-devices-never-used"),
  });
  const [section, setSection] = useState(opened);
  const platform = usePlatform();
  // Signing another device out, once the person has confirmed it.
  const signOut = (
    <Dialog
      title={t("settings-devices-sign-out-title", { device: devices.signingOut?.name ?? "" })}
      isOpen={devices.signingOut !== null}
      onOpenChange={(open) => {
        if (!open) devices.keep();
      }}
      actions={(close) => (
        <>
          <Button variant="secondary" onPress={close}>
            {t("settings-devices-keep")}
          </Button>
          <Button variant="danger" onPress={devices.signOut}>
            {t("settings-devices-sign-out")}
          </Button>
        </>
      )}
    >
      <p>{t("settings-devices-sign-out-body")}</p>
    </Dialog>
  );

  // Asked for again while open: Check for Updates… with the window on Appearance.
  useEffect(() => {
    const stop = bridge.onSettingsSection((asked) => {
      if (SECTIONS.some((s) => s === asked)) {
        setSection(asked);
      }
    });
    return () => {
      void stop.then((unlisten) => unlisten());
    };
  }, []);

  const sections = [
    {
      id: "appearance",
      label: t("settings-appearance"),
      icon: Palette,
      content: (
        <>
          {appearance.failure !== null && (
            <Banner tone="danger" title={t("appearance-not-saved")} onDismiss={appearance.dismiss}>
              {t(appearance.failure)}
            </Banner>
          )}
          <AppearanceSettings
            value={appearance.choice}
            onChange={appearance.change}
            themes={builtInFamilies}
            system={appearance.system}
            fallback={defaultFamily}
          />
        </>
      ),
    },
    {
      id: "notifications",
      label: t("settings-notifications"),
      icon: Bell,
      content: (
        <>
          {notifications.failure !== null && (
            <Banner tone="danger" title={t(notifications.failure)} onDismiss={notifications.dismiss} />
          )}
          {notifications.none && <p>{t("notifications-no-org")}</p>}
          {notifications.ready && notifications.preferences !== null && (
            <NotificationSettings
              orgs={notifications.orgs}
              org={notifications.org}
              onOrg={notifications.choose}
              level={notifications.level}
              onLevel={notifications.setLevel}
              preferences={notifications.preferences}
              onPreferences={notifications.setPreferences}
              timeZones={notifications.timeZones}
              macTimeZone={notifications.macTimeZone}
              device={devices.devices?.find((d) => d.current)?.kind ?? "mac"}
            />
          )}
        </>
      ),
    },
    {
      id: "devices",
      label: t("settings-devices"),
      icon: MonitorSmartphone,
      content: (
        <>
          {devices.failure !== null && <Banner tone="danger" title={t(devices.failure)} onDismiss={devices.dismiss} />}
          {devices.none && <p>{t("settings-devices-no-org")}</p>}
          {devices.devices !== null && (
            <DevicesSettings
              orgs={devices.orgs}
              org={devices.org}
              onOrg={devices.choose}
              devices={devices.devices}
              offer={devices.offer}
              onAdd={devices.add}
              onDone={devices.done}
              onSignOut={devices.askToSignOut}
            />
          )}
          {signOut}
        </>
      ),
    },
    {
      id: "updates",
      label: t("settings-updates"),
      icon: Download,
      content: (
        <>
          {updates.failure !== null && (
            <Banner tone="danger" title={t(updates.failure)} onDismiss={updates.dismiss} />
          )}
          {updates.view !== null && (
            <UpdateSettings
              available={updates.view.available}
              version={updates.view.version}
              build={updates.view.build}
              channel={updates.view.channel}
              status={updates.view.status}
              lastChecked={updates.view.lastChecked}
              onChannelChange={updates.choose}
              onCheck={updates.check}
              onRestart={updates.restart}
            />
          )}
        </>
      ),
    },
  ];
  const title = sections.find((s) => s.id === section)?.label;

  useEffect(() => {
    if (title !== undefined) titleWindow(title);
  }, [title]);

  if (platform === null) return null;
  // On iOS, Settings is a sheet of the system's with screens of its own (decision 0137).
  if (platform === "ios") {
    return <SettingsSheet sections={sections} opened={section} devices={devices} signOut={signOut} />;
  }
  return <SettingsWindow sections={sections} selected={section} onSelect={setSection} />;
}
