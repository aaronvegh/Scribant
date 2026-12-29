/**
 * The Mac menu bar (spec 9.2, decision 0047), described from what the app shows: the apps in
 * the bar, the layout, and the orgs. The app sends it to the core again whenever any of these
 * change, and acts on the items chosen, which come back by id.
 *
 * The shortcuts are Safari's, for tabs: ⌘1 to ⌘9 go to an app, ⇧⌘[ and ⇧⌘] to the one before
 * and after, ⌘W closes the focused app (or the window, with none open). ⌥⌘1 and ⌥⌘2 choose
 * Focus or Split, and ⌃⌘1 to ⌃⌘9 switch org. ⌘K, Go To…, opens the quick switcher.
 *
 * The focused app adds its own commands (decision 0074): to the File menu, such as New Message,
 * and in a menu of its own after View, such as Mail's Message menu. Their shortcuts are Apple
 * Mail's where Mail has one, so they act on the app in front.
 */

import type { MenuBar, MenuEntry, ShellCommandItem, ShellMainMenu, StandardItem } from "@scribant/bridge";
import type { Mode, Translate } from "@scribant/ui";

import { title } from "./system/chrome.ts";

/** A command the focused app offers in the menu bar. */
export interface AppCommand {
  /** Unique within the app. */
  readonly id: string;
  readonly label: string;
  /** In the `aria-keyshortcuts` form, such as `Shift+Meta+F`. */
  readonly shortcut: string | null;
  readonly enabled: boolean;
  readonly run: () => void;
}

/** What the focused app adds to the menu bar. */
export interface AppCommands {
  /** At the top of the File menu. */
  readonly file: readonly AppCommand[];
  /** A menu of the app's own after View; `null` in it is a separator. */
  readonly menu: { readonly label: string; readonly items: readonly (AppCommand | null)[] } | null;
}

export interface MenuInput {
  /** The apps in the bar, in its order, with their names. */
  readonly apps: readonly { readonly id: string; readonly name: string }[];
  /** Open apps, in column order. */
  readonly columns: readonly string[];
  readonly focused: string | null;
  readonly mode: Mode;
  /** Every org on this device, named as the switcher names them. */
  readonly orgs: readonly { readonly id: string; readonly name: string }[];
  readonly currentOrg: string | null;
  /** The focused app's commands, if it has any. */
  readonly commands: AppCommands | null;
  /** Whether an org's apps are showing, so the quick switcher can open (decision 0078). */
  readonly canGoTo: boolean;
}

/** What a chosen item asks for. */
export type MenuAction =
  | { readonly kind: "settings" }
  | { readonly kind: "checkUpdates" }
  | { readonly kind: "addOrg" }
  | { readonly kind: "goTo" }
  | { readonly kind: "org"; readonly id: string }
  | { readonly kind: "close" }
  | { readonly kind: "mode"; readonly mode: Mode }
  | { readonly kind: "app"; readonly id: string }
  | { readonly kind: "step"; readonly by: 1 | -1 }
  | { readonly kind: "command"; readonly id: string };

const APP = "app:";
const ORG = "org:";
const COMMAND = "cmd:";
/** As many as have a digit. */
const NUMBERED = 9;

/** The action an item's id names, or none for an id this build did not give. */
export function menuAction(id: string): MenuAction | null {
  switch (id) {
    case "settings":
      return { kind: "settings" };
    case "check-updates":
      return { kind: "checkUpdates" };
    case "add-org":
      return { kind: "addOrg" };
    case "go-to":
      return { kind: "goTo" };
    case "close":
      return { kind: "close" };
    case "mode-focus":
      return { kind: "mode", mode: "focus" };
    case "mode-split":
      return { kind: "mode", mode: "split" };
    case "next-app":
      return { kind: "step", by: 1 };
    case "previous-app":
      return { kind: "step", by: -1 };
  }
  if (id.startsWith(APP) && id.length > APP.length) {
    return { kind: "app", id: id.slice(APP.length) };
  }
  if (id.startsWith(ORG) && id.length > ORG.length) {
    return { kind: "org", id: id.slice(ORG.length) };
  }
  if (id.startsWith(COMMAND) && id.length > COMMAND.length) {
    return { kind: "command", id: id.slice(COMMAND.length) };
  }
  return null;
}

/** The open app `by` places after the focused one, wrapping round; none with fewer than two. */
export function stepApp(columns: readonly string[], focused: string | null, by: 1 | -1): string | null {
  if (columns.length < 2) {
    return null;
  }
  const at = focused === null ? -1 : columns.indexOf(focused);
  const next = at === -1 ? (by === 1 ? 0 : columns.length - 1) : (at + by + columns.length) % columns.length;
  return columns[next] ?? null;
}

const item = (id: string, label: string, shortcut: string | null, enabled = true, checked: boolean | null = null): MenuEntry => ({
  kind: "item",
  id,
  label,
  shortcut,
  enabled,
  checked,
});
const standard = (which: StandardItem, label: string): MenuEntry => ({ kind: "standard", item: which, label });
const separator: MenuEntry = { kind: "separator" };

export function menuBar(input: MenuInput, t: Translate): MenuBar {
  const focusedName = input.apps.find((a) => a.id === input.focused)?.name;
  const orgs: MenuEntry[] = input.orgs.map((org, i) =>
    item(`${ORG}${org.id}`, org.name, i < NUMBERED ? `Control+Meta+${i + 1}` : null, true, org.id === input.currentOrg),
  );
  const apps: MenuEntry[] =
    input.apps.length === 0
      ? [item("no-apps", t("menu-no-apps"), null, false)]
      : input.apps.map((app, i) => item(`${APP}${app.id}`, app.name, i < NUMBERED ? `Meta+${i + 1}` : null, true, app.id === input.focused));
  const canStep = input.columns.length > 1;
  const command = (c: AppCommand): MenuEntry => item(`${COMMAND}${c.id}`, c.label, c.shortcut, c.enabled);
  const fileCommands = input.commands?.file ?? [];
  const appMenu = input.commands?.menu ?? null;

  return {
    menus: [
      {
        label: t("menu-app"),
        windowMenu: false,
        entries: [
          standard("about", t("menu-about")),
          item("check-updates", t("menu-check-updates"), null),
          separator,
          item("settings", t("menu-settings"), "Meta+,"),
          separator,
          standard("services", t("menu-services")),
          separator,
          standard("hide", t("menu-hide")),
          standard("hideOthers", t("menu-hide-others")),
          standard("showAll", t("menu-show-all")),
          separator,
          standard("quit", t("menu-quit")),
        ],
      },
      {
        label: t("menu-file"),
        windowMenu: false,
        entries: [
          ...fileCommands.map(command),
          ...(fileCommands.length === 0 ? [] : [separator]),
          item("add-org", t("menu-add-org"), null),
          ...(orgs.length === 0 ? [] : [{ kind: "submenu", label: t("menu-orgs"), entries: orgs } satisfies MenuEntry]),
          separator,
          item("close", focusedName === undefined ? t("menu-close-window") : t("menu-close-app", { app: focusedName }), "Meta+W"),
        ],
      },
      {
        label: t("menu-edit"),
        windowMenu: false,
        entries: [
          standard("undo", t("menu-undo")),
          standard("redo", t("menu-redo")),
          separator,
          standard("cut", t("menu-cut")),
          standard("copy", t("menu-copy")),
          standard("paste", t("menu-paste")),
          standard("selectAll", t("menu-select-all")),
        ],
      },
      {
        label: t("menu-view"),
        windowMenu: false,
        entries: [
          item("mode-focus", t("menu-focus"), "Alt+Meta+1", true, input.mode === "focus"),
          item("mode-split", t("menu-split"), "Alt+Meta+2", true, input.mode === "split"),
          separator,
          standard("fullscreen", t("menu-full-screen")),
        ],
      },
      ...(appMenu === null ? [] : [{ label: appMenu.label, windowMenu: false, entries: appMenu.items.map((c) => (c === null ? separator : command(c))) }]),
      {
        label: t("menu-apps"),
        windowMenu: false,
        entries: [
          item("go-to", t("menu-go-to"), "Meta+K", input.canGoTo),
          separator,
          ...apps,
          separator,
          item("previous-app", t("menu-previous-app"), "Shift+Meta+[", canStep),
          item("next-app", t("menu-next-app"), "Shift+Meta+]", canStep),
        ],
      },
      {
        label: t("menu-window"),
        windowMenu: true,
        entries: [standard("minimize", t("menu-minimize")), standard("zoom", t("menu-zoom")), separator, standard("bringAllToFront", t("menu-bring-all-to-front"))],
      },
    ],
  };
}

/**
 * The page's part of the system's menu bar on iOS and iPadOS (decision 0134), from what the Mac's
 * describes, with the same ids and shortcuts. The system keeps its own Edit, View and Window
 * menus, and what the Mac's standard items do. There are no columns to lay out or close, and
 * updates come from the App Store, so Focus, Split, Close and Check for Updates are left out.
 * Settings goes in the app menu, the focused app's commands and the orgs at the top of File, and
 * the focused app's menu and Apps after View. Previous and Next App go round the tabs.
 */
export function mainMenu(input: MenuInput, t: Translate): ShellMainMenu {
  const command = (id: string, label: string, shortcut: string | null, group: string, enabled = true, checked = false, items: ShellCommandItem[] = []): ShellCommandItem => ({
    id,
    title: title(label),
    shortcut,
    group,
    enabled,
    checked,
    inList: false,
    items,
  });
  const appCommand = (c: AppCommand, group: string): ShellCommandItem => command(`${COMMAND}${c.id}`, c.label, c.shortcut, group, c.enabled);
  const orgs = input.orgs.map((org, i) => command(`${ORG}${org.id}`, org.name, i < NUMBERED ? `Control+Meta+${i + 1}` : null, "", true, org.id === input.currentOrg));
  const canStep = input.apps.length > 1;
  const own = input.commands?.menu ?? null;
  // A null in the app's menu is a line: the commands after it are a group of their own.
  let group = 0;
  const ownItems = (own?.items ?? []).flatMap((c) => {
    if (c === null) {
      group += 1;
      return [];
    }
    return [appCommand(c, `g${group}`)];
  });
  return {
    parts: [
      { place: "app", title: "", items: [command("settings", t("menu-settings"), "Meta+,", "")] },
      {
        place: "file",
        title: "",
        items: [
          ...(input.commands?.file ?? []).map((c) => appCommand(c, "app")),
          command("add-org", t("menu-add-org"), null, "orgs"),
          ...(orgs.length === 0 ? [] : [command("orgs", t("menu-orgs"), null, "orgs", true, false, orgs)]),
        ],
      },
      ...(own === null || ownItems.length === 0 ? [] : [{ place: "own" as const, title: title(own.label), items: ownItems }]),
      {
        place: "own",
        title: t("menu-apps"),
        items: [
          // Go To opens from the Ask in the list's bar, so the shell brings the list out for it.
          { ...command("go-to", t("menu-go-to"), "Meta+K", "go", input.canGoTo), inList: true },
          ...input.apps.map((app, i) => command(`${APP}${app.id}`, app.name, i < NUMBERED ? `Meta+${i + 1}` : null, "apps", true, app.id === input.focused)),
          command("previous-app", t("menu-previous-app"), "Shift+Meta+[", "step", canStep),
          command("next-app", t("menu-next-app"), "Shift+Meta+]", "step", canStep),
        ],
      },
    ],
  };
}
