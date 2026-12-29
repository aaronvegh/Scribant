/**
 * The app bar (spec 9.6): the app's mark, a tab per pinned or open app, + for every app, the
 * Focus/Split switch, the Ask box (⌘K) and the account.
 *
 * A tab whose app is on screen joins the workspace below it; the focused app's tab carries the
 * accent strip. Open apps off screen are bright, pinned apps that are not open are dimmed, and in
 * Split each joined tab shows its column number. Assistive technology hears each tab's state with
 * its name: "Docs (column 2, focused)". Tabs reorder by dragging, or from the keyboard with
 * React Aria's drag and drop.
 *
 * In a narrow window nothing is cut off part-way: tabs give way to glyphs, then to the » menu,
 * in the order `fitTabs` sets, and the Ask box keeps its width.
 *
 * On iPhone the bar sits at the bottom: the current app's tab shows its name, other open apps
 * show as icons, then + and the assistant.
 */

import { ChevronsRight, Plus, Sparkles } from "lucide-react";
import { useEffect, useLayoutEffect, useRef, useState, type ReactNode, type RefObject } from "react";
import { VisuallyHidden } from "react-aria";
import {
  Button as AriaButton,
  ListBox,
  ListBoxItem,
  Menu,
  MenuItem,
  MenuTrigger,
  Popover,
  Text,
  ToggleButton,
  ToggleButtonGroup,
  useDragAndDrop,
  type Key,
} from "react-aria-components";

import { AppGlyph } from "../glyph/AppGlyph.tsx";
import { useStrings } from "../l10n/Strings.tsx";
import { msg, type Message } from "../l10n/strings.ts";
import { formatShortcut } from "../menu/shortcut.ts";
import { dropMove, type Mode, type ShellAction, type ShellState } from "./model.ts";
import { Mark } from "./Mark.tsx";
import { fitTabs, type TabFit, type TabSize } from "./tabFit.ts";
import { OrgSwitcher, type OrgSwitcherProps } from "./OrgSwitcher.tsx";
import type { Device, ShellApp } from "./types.ts";
import { useWidth } from "./useWidth.ts";

import "./app-bar.css";
import "../switcher/quick-switcher.css";

export interface AppBarProps {
  /** Every app the person can open, built in or the team's own. */
  readonly apps: readonly ShellApp[];
  readonly state: ShellState;
  /** The apps on screen, in column order. */
  readonly onScreen: readonly string[];
  readonly onAction: (action: ShellAction) => void;
  /** The person and their orgs, for the switcher under the avatar (spec 9.4). */
  readonly switcher: Omit<OrgSwitcherProps, "device">;
  readonly device: Device;
  /**
   * Opens the Ask box: the assistant and jump-to-anything (spec 8.9), also on ⌘K. Without it the
   * bar has no Ask box, until the app has one to open.
   */
  readonly onAsk?: () => void;
  /** What the Ask box shows while open, in a popover under it: the quick switcher (decision 0078). */
  readonly askPanel?: AskPanel;
  /**
   * On the Mac, whether the window's controls are drawn over the bar's start, which then makes
   * room for them: so in a window, not in full screen, where macOS hides them.
   */
  readonly windowControls?: boolean;
}

/** What the Ask box shows, and whether it is open. */
export interface AskPanel {
  readonly isOpen: boolean;
  readonly onClose: () => void;
  readonly content: ReactNode;
}

/** The Ask box's popover, under its button; Escape or a click outside closes it. */
export function AskPopover({ panel, trigger, placement, label }: { readonly panel: AskPanel | undefined; readonly trigger: RefObject<HTMLElement | null>; readonly placement: "bottom end" | "top end"; /** Its name, where no button of the page's opens it: under iOS's own bar. */ readonly label?: string }): ReactNode {
  if (panel === undefined) return null;
  return (
    <Popover
      className="cl-switcher-popover"
      {...(label === undefined ? {} : { "aria-label": label })}
      triggerRef={trigger}
      placement={placement}
      isOpen={panel.isOpen}
      onOpenChange={(open) => {
        if (!open) panel.onClose();
      }}
    >
      {panel.content}
    </Popover>
  );
}

export function AppBar(props: AppBarProps): ReactNode {
  const { onAsk } = props;
  useEffect(() => {
    if (onAsk === undefined) {
      return;
    }
    const onKey = (event: KeyboardEvent): void => {
      if (event.key.toLowerCase() === "k" && (event.metaKey || event.ctrlKey) && !event.altKey && !event.shiftKey) {
        event.preventDefault();
        onAsk();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onAsk]);

  return props.device === "iphone" ? <PhoneBar {...props} /> : <WideBar {...props} />;
}

function WideBar({ apps, state, onScreen, onAction, switcher, device, onAsk, askPanel, windowControls = true }: AppBarProps): ReactNode {
  const t = useStrings();
  const ask = useRef<HTMLButtonElement>(null);
  return (
    <header className="cl-bar" data-device={device} data-tauri-drag-region>
      <div className="cl-bar-group cl-bar-start" data-tauri-drag-region>
        {device === "mac" && windowControls && <span className="cl-bar-window-controls" data-tauri-drag-region />}
        <BarMark />
      </div>
      <TabRow apps={apps} state={state} onScreen={onScreen} onAction={onAction} />
      <div className="cl-bar-group cl-bar-end">
        <ToggleButtonGroup
          className="cl-bar-mode"
          aria-label={t("bar-layout")}
          selectionMode="single"
          disallowEmptySelection
          selectedKeys={[state.mode]}
          onSelectionChange={(keys) => {
            const [mode] = [...keys];
            if (mode === "focus" || mode === "split") {
              onAction({ type: "mode", mode: mode satisfies Mode });
            }
          }}
        >
          <ToggleButton id="focus" className="cl-bar-mode-option">
            {t("bar-focus")}
          </ToggleButton>
          <ToggleButton id="split" className="cl-bar-mode-option">
            {t("bar-split")}
          </ToggleButton>
        </ToggleButtonGroup>
        {onAsk !== undefined && (
          <AriaButton ref={ask} className="cl-bar-ask" onPress={onAsk} aria-keyshortcuts="Meta+K" {...(askPanel === undefined ? {} : { "aria-expanded": askPanel.isOpen })}>
            <Sparkles className="cl-bar-ask-icon" aria-hidden="true" focusable="false" />
            <span className="cl-bar-ask-label">{t("bar-ask")}</span>
            <kbd className="cl-bar-ask-key" aria-hidden="true">
              {formatShortcut("Meta+K")}
            </kbd>
          </AriaButton>
        )}
        <AskPopover panel={askPanel} trigger={ask} placement="bottom end" />
        <OrgSwitcher {...switcher} device={device} />
      </div>
    </header>
  );
}

/** Scribant's mark beside the tabs (decision 0165). */
function BarMark(): ReactNode {
  return (
    <span className="cl-bar-mark" data-tauri-drag-region>
      <Mark />
    </span>
  );
}

interface TabState {
  readonly joined: boolean;
  readonly focused: boolean;
  readonly open: boolean;
  readonly column: number | undefined;
  /** What assistive technology hears after the app's name. */
  readonly status: Message;
}

/** A tab's state, which sets how it looks and what assistive technology hears. */
function tabState(app: string, state: ShellState, onScreen: readonly string[]): TabState {
  const open = state.columns.includes(app);
  const joined = onScreen.includes(app);
  const focused = joined && state.focused === app;
  const column = state.mode === "split" && joined && onScreen.length > 1 ? onScreen.indexOf(app) + 1 : undefined;
  const status =
    column === undefined
      ? focused
        ? msg("tab-on-screen-focused")
        : joined
          ? msg("tab-on-screen")
          : open
            ? msg("tab-open")
            : msg("tab-pinned")
      : focused
        ? msg("tab-column-focused", { column })
        : msg("tab-column", { column });
  return { joined, focused, open, column, status };
}

interface TabRowProps {
  readonly apps: readonly ShellApp[];
  readonly state: ShellState;
  readonly onScreen: readonly string[];
  readonly onAction: (action: ShellAction) => void;
}

interface Measured {
  readonly tabs: ReadonlyMap<string, { readonly full: number; readonly glyph: number }>;
  readonly gap: number;
  readonly more: number;
  readonly add: number;
}

/**
 * The tabs, the » menu for tabs that do not fit, and +. A hidden copy of every tab, with and
 * without its name, measures the widths that decide which form each tab takes.
 */
function TabRow({ apps, state, onScreen, onAction }: TabRowProps): ReactNode {
  const t = useStrings();
  const byId = new Map(apps.map((app) => [app.id, app]));
  const tabApps = state.tabs.flatMap((id) => {
    const app = byId.get(id);
    return app === undefined ? [] : [app];
  });
  const states = new Map(tabApps.map((app) => [app.id, tabState(app.id, state, onScreen)]));

  const row = useRef<HTMLDivElement>(null);
  const measurer = useRef<HTMLDivElement>(null);
  const width = useWidth(row);
  const [measured, setMeasured] = useState<Measured | null>(null);

  // Measure after every change that can move a tab's width: the tabs, their states, and the
  // fonts loading.
  const signature = tabApps.map((app) => `${app.id}:${JSON.stringify(states.get(app.id)?.status ?? null)}`).join("|");
  useLayoutEffect(() => {
    const element = measurer.current;
    if (element === null) {
      return undefined;
    }
    const measure = (): void => {
      const tabs = new Map<string, { full: number; glyph: number }>();
      for (const node of element.querySelectorAll<HTMLElement>("[data-measure-id]")) {
        const id = node.dataset["measureId"] ?? "";
        const entry = tabs.get(id) ?? { full: 0, glyph: 0 };
        entry[node.dataset["measureForm"] === "glyph" ? "glyph" : "full"] = node.getBoundingClientRect().width;
        tabs.set(id, entry);
      }
      const size = (name: string): number => element.querySelector(`[data-measure-control="${name}"]`)?.getBoundingClientRect().width ?? 0;
      const gap = Number.parseFloat(getComputedStyle(element).columnGap) || 0;
      setMeasured({ tabs, gap, more: size("more"), add: size("add") });
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    void document.fonts.ready.then(measure);
    return () => observer.disconnect();
  }, [signature]);

  let fit = new Map<string, TabFit>();
  if (measured !== null && width > 0) {
    const sizes: TabSize[] = tabApps.map((app) => {
      const tab = states.get(app.id);
      const size = measured.tabs.get(app.id) ?? { full: 0, glyph: 0 };
      return { id: app.id, ...size, open: tab?.open ?? false, joined: tab?.joined ?? false, focused: tab?.focused ?? false };
    });
    // A pixel spare for sub-pixel rounding.
    fit = fitTabs(sizes, width - measured.add - measured.gap - 1, measured.gap, measured.more);
  }
  const shown = tabApps.filter((app) => fit.get(app.id) !== "overflow");
  const hidden = tabApps.filter((app) => fit.get(app.id) === "overflow");

  const { dragAndDropHooks } = useDragAndDrop({
    getItems: (keys) => [...keys].map((key) => ({ "text/plain": byId.get(String(key))?.name ?? String(key) })),
    onReorder: (event) => {
      const [moved] = [...event.keys];
      if (moved !== undefined) {
        onAction(dropMove(state.tabs, String(moved), String(event.target.key), event.target.dropPosition));
      }
    },
  });

  return (
    <div ref={row} className="cl-bar-tab-row" data-tauri-drag-region>
      <ListBox
        className="cl-bar-tabs"
        aria-label={t("bar-apps")}
        orientation="horizontal"
        selectionMode="none"
        items={shown}
        // A tab's look depends on the shell's state and the window's width, not only on its app.
        dependencies={[signature, fit]}
        dragAndDropHooks={dragAndDropHooks}
        onAction={(key: Key) => onAction({ type: "focus", app: String(key) })}
      >
        {(app) => {
          const tab = states.get(app.id);
          const glyph = fit.get(app.id) === "glyph";
          return (
            <ListBoxItem
              id={app.id}
              textValue={app.name}
              className="cl-bar-tab"
              data-joined={tab?.joined || undefined}
              data-active={tab?.focused || undefined}
              data-open={tab?.open || undefined}
              data-glyph={glyph || undefined}
              data-column={tab?.column}
              {...(glyph ? { title: app.name } : {})}
            >
              <AppGlyph icon={app.icon} color={app.color} size="small" />
              <Text slot="label" className="cl-bar-tab-label">
                {glyph ? <VisuallyHidden>{app.name}</VisuallyHidden> : <span className="cl-bar-tab-name">{app.name}</span>}
                {tab !== undefined && <VisuallyHidden>({t(tab.status)})</VisuallyHidden>}
              </Text>
            </ListBoxItem>
          );
        }}
      </ListBox>
      {hidden.length > 0 && <MoreApps apps={hidden} states={states} onAction={onAction} />}
      <OpenApp apps={apps} onAction={onAction} />
      <div ref={measurer} className="cl-bar-measure" aria-hidden="true" inert>
        {tabApps.flatMap((app) => {
          const tab = states.get(app.id);
          const attributes = {
            className: "cl-bar-tab",
            "data-joined": tab?.joined || undefined,
            "data-open": tab?.open || undefined,
            "data-column": tab?.column,
          };
          return [
            <span key={`${app.id}-full`} {...attributes} data-measure-id={app.id} data-measure-form="full">
              <AppGlyph icon={app.icon} color={app.color} size="small" />
              <span className="cl-bar-tab-label">
                <span className="cl-bar-tab-name">{app.name}</span>
              </span>
            </span>,
            <span key={`${app.id}-glyph`} {...attributes} data-glyph data-measure-id={app.id} data-measure-form="glyph">
              <AppGlyph icon={app.icon} color={app.color} size="small" />
              <span className="cl-bar-tab-label" />
            </span>,
          ];
        })}
        <span className="cl-bar-icon-button" data-measure-control="more">
          <ChevronsRight className="cl-bar-icon" />
        </span>
        <span className="cl-bar-icon-button" data-measure-control="add">
          <Plus className="cl-bar-icon" />
        </span>
      </div>
    </div>
  );
}

interface MoreAppsProps {
  readonly apps: readonly ShellApp[];
  readonly states: ReadonlyMap<string, TabState>;
  readonly onAction: (action: ShellAction) => void;
}

/** The » menu: tabs that do not fit the bar. */
function MoreApps({ apps, states, onAction }: MoreAppsProps): ReactNode {
  const t = useStrings();
  return (
    <MenuTrigger>
      <AriaButton className="cl-bar-icon-button" aria-label={t("bar-more-apps", { count: apps.length })}>
        <ChevronsRight className="cl-bar-icon" aria-hidden="true" focusable="false" />
      </AriaButton>
      <Popover className="cl-bar-menu-popover" placement="bottom start">
        <Menu className="cl-bar-menu" aria-label={t("bar-more-apps-menu")} items={apps} onAction={(key) => onAction({ type: "focus", app: String(key) })}>
          {(app) => (
            <MenuItem id={app.id} textValue={app.name} className="cl-bar-menu-item" data-open={states.get(app.id)?.open || undefined}>
              <AppGlyph icon={app.icon} color={app.color} size="small" />
              <Text slot="label">{app.name}</Text>
              <Text slot="description" className="cl-bar-menu-note">
                {t(states.get(app.id)?.status ?? msg("tab-pinned"))}
              </Text>
            </MenuItem>
          )}
        </Menu>
      </Popover>
    </MenuTrigger>
  );
}

function OpenApp({ apps, onAction }: { readonly apps: readonly ShellApp[]; readonly onAction: (action: ShellAction) => void }): ReactNode {
  const t = useStrings();
  return (
    <MenuTrigger>
      <AriaButton className="cl-bar-icon-button" aria-label={t("bar-open-an-app")}>
        <Plus className="cl-bar-icon" aria-hidden="true" focusable="false" />
      </AriaButton>
      <Popover className="cl-bar-menu-popover" placement="bottom start">
        <Menu
          className="cl-bar-menu"
          aria-label={t("bar-apps")}
          items={apps}
          onAction={(key) => onAction({ type: "open", app: String(key) })}
          renderEmptyState={() => <p className="cl-bar-menu-empty">{t("bar-no-apps")}</p>}
        >
          {(app) => (
            <MenuItem id={app.id} textValue={app.name} className="cl-bar-menu-item">
              <AppGlyph icon={app.icon} color={app.color} size="small" />
              {app.name}
            </MenuItem>
          )}
        </Menu>
      </Popover>
    </MenuTrigger>
  );
}

function PhoneBar({ apps, state, onAction, onAsk, askPanel }: AppBarProps): ReactNode {
  const t = useStrings();
  const ask = useRef<HTMLButtonElement>(null);
  const tabs = useRef<HTMLDivElement>(null);
  // Whether tabs lie past the far end of the row, out of sight: the row then fades there.
  const [more, setMore] = useState(false);
  const byId = new Map(apps.map((app) => [app.id, app]));
  const items = state.columns.flatMap((id) => {
    const app = byId.get(id);
    return app === undefined ? [] : [app];
  });
  useLayoutEffect(() => {
    const row = tabs.current;
    if (row === null) return;
    const measure = () => setMore(Math.abs(row.scrollLeft) + row.clientWidth < row.scrollWidth - 1);
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(row);
    row.addEventListener("scroll", measure, { passive: true });
    return () => {
      observer.disconnect();
      row.removeEventListener("scroll", measure);
    };
  }, [items.length, state.focused]);
  return (
    <nav className="cl-bar" data-device="iphone" aria-label={t("bar-apps")}>
      <div className="cl-bar-tab-scroll" data-more={more || undefined}>
      <ListBox
        ref={tabs}
        className="cl-bar-tabs"
        aria-label={t("bar-open-apps")}
        orientation="horizontal"
        selectionMode="none"
        items={items}
        dependencies={[state.focused]}
        onAction={(key) => onAction({ type: "focus", app: String(key) })}
      >
        {(app) => {
          const current = app.id === state.focused;
          return (
            <ListBoxItem
              id={app.id}
              textValue={app.name}
              className="cl-bar-tab"
              data-joined={current || undefined}
              data-active={current || undefined}
              data-glyph={!current || undefined}
            >
              <AppGlyph icon={app.icon} color={app.color} size="small" />
              <Text slot="label" className="cl-bar-tab-label">
                {current ? <span className="cl-bar-tab-name">{app.name}</span> : <VisuallyHidden>{app.name}</VisuallyHidden>}
                <VisuallyHidden>({t(current ? "tab-on-screen" : "tab-open")})</VisuallyHidden>
              </Text>
            </ListBoxItem>
          );
        }}
      </ListBox>
      </div>
      <span className="cl-bar-spacer" />
      <div className="cl-bar-group">
        <OpenApp apps={apps} onAction={onAction} />
        {onAsk !== undefined && (
          <AriaButton ref={ask} className="cl-bar-assistant" onPress={onAsk} aria-label={t("bar-assistant")} {...(askPanel === undefined ? {} : { "aria-expanded": askPanel.isOpen })}>
            <Sparkles className="cl-bar-assistant-icon" aria-hidden="true" focusable="false" />
          </AriaButton>
        )}
        <AskPopover panel={askPanel} trigger={ask} placement="top end" />
      </div>
    </nav>
  );
}
