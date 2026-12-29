/**
 * A column of the workspace: one app, full height (spec 9.6).
 *
 * A slim one-line header (decision 0083) shows the app's glyph and name, the app's title for what
 * it shows, where it came from, and a close button. In a column narrower than 900 px, the title is the app's
 * navigator: it opens a panel over this column only, with whatever navigation the app gives it.
 * In a wider column the app shows its navigation as a pane instead, so it reads the column's
 * width through [`useColumn`].
 */

import { ChevronDown, Link2, X } from "lucide-react";
import { createContext, useCallback, useContext, useEffect, useId, useMemo, useRef, useState, type ReactNode } from "react";
import { FocusScope, useInteractOutside } from "react-aria";
import { Button as AriaButton } from "react-aria-components";

import { AppGlyph } from "../glyph/AppGlyph.tsx";
import { useStrings } from "../l10n/Strings.tsx";
import { NARROW_COLUMN } from "./model.ts";
import type { ShellApp } from "./types.ts";
import { useWidth } from "./useWidth.ts";

import "./column.css";

export interface ColumnInfo {
  /** The column's width in CSS pixels. */
  readonly width: number;
  /** Narrower than 900 px: navigation belongs in the title's panel, not a pane. */
  readonly narrow: boolean;
  /**
   * Two panes and no more: what the app lists beside what is chosen, with its places in the
   * title's panel. An iPhone wide enough for the iPad's layout, the open Duo turned sideways
   * (decision 0123). `narrow` is true with it.
   */
  readonly pair: boolean;
  /** On the iPhone, without the column's header: the app draws its own bar, with its screens in a stack. */
  readonly phone: boolean;
  /**
   * Inside iOS's own navigation stack (decision 0127): each of the app's levels is a screen of
   * the system's, with its title and its way back in the system's bar. The app draws no title
   * or back button of its own for them. `narrow` is true with it.
   */
  readonly stacked: boolean;
  /**
   * In two columns (decision 0128): what is chosen in the list shows in the column beside it,
   * so a tap on an item chooses it, and only a place to go into, such as a folder, is opened.
   */
  readonly beside: boolean;
  /** Closes the navigator panel, for the app to call once the person has chosen. */
  readonly closeNavigator: () => void;
}

const ColumnContext = createContext<ColumnInfo | null>(null);

/** The column an app is shown in. */
export function useColumn(): ColumnInfo {
  const column = useContext(ColumnContext);
  if (column === null) {
    throw new Error("useColumn is only for content inside a Column");
  }
  return column;
}

/**
 * Whether this is one of an app's levels inside iOS's own navigation stack (decision 0127),
 * where the system's bar gives the title and the way back. False outside a column, as in a
 * story of one pane.
 */
export function useStacked(): boolean {
  return useContext(ColumnContext)?.stacked ?? false;
}

/** Whether what is chosen shows in the column beside the list (decision 0128). */
export function useBeside(): boolean {
  return useContext(ColumnContext)?.beside ?? false;
}

export interface ColumnProps {
  readonly app: ShellApp;
  /** What the app shows: a channel, a folder, a record. */
  readonly title: string;
  /** The app's navigation, shown from the title in a narrow column. */
  readonly navigator?: ReactNode;
  /** The app this column was opened beside, if any. */
  readonly from?: string;
  /** The column last worked in, outlined when several are on screen. */
  readonly focused: boolean;
  /** Whether other columns are on screen beside it. */
  readonly split: boolean;
  /** The width below which the navigation is the title's panel: 900 px unless the app shows its
   * pane in less. */
  readonly navigatorBelow?: number;
  /** Without the header: on the iPhone, for an app that draws its own bar. */
  readonly bare?: boolean;
  /** Two panes and no more, whatever the width: see [`ColumnInfo.pair`]. */
  readonly pair?: boolean;
  /**
   * Under iOS's own bars (decisions 0126 and 0127): the column has no header, since the
   * system's navigation bar shows its title, and no navigator's panel, since the app's places
   * are the first screen of the system's stack.
   */
  readonly system?: ColumnSystem;
  readonly onFocus: () => void;
  readonly onClose: () => void;
  readonly children: ReactNode;
}

/** A column inside iOS's own shell. */
export interface ColumnSystem {
  /** Whether the app's levels are the screens of the system's stack. */
  readonly stacked: boolean;
  /** Whether what is chosen shows in a column beside the list (decision 0128). */
  readonly beside?: boolean;
}

export function Column({ app, title, navigator, from, focused, split, navigatorBelow, bare = false, pair = false, system, onFocus, onClose, children }: ColumnProps): ReactNode {
  const t = useStrings();
  const ref = useRef<HTMLElement>(null);
  const width = useWidth(ref);
  const narrow = width > 0 && (pair || width < NARROW_COLUMN);
  const [navigating, setNavigating] = useState(false);
  const stacked = system?.stacked ?? false;
  const titleRef = useRef<HTMLButtonElement>(null);
  // Closing the panel with Escape or by choosing something returns focus to the title, which
  // opened it. (WebKit does not focus a button when it is clicked, so focus has to be put back.)
  // It is put back after the panel has gone: while the panel is there, its focus scope would
  // take focus back inside it.
  const returnFocus = useRef(false);
  const closeNavigator = useCallback(() => {
    returnFocus.current = true;
    setNavigating(false);
  }, []);
  useEffect(() => {
    if (!navigating && returnFocus.current) {
      returnFocus.current = false;
      titleRef.current?.focus();
    }
  }, [navigating]);
  const dismissNavigator = useCallback(() => setNavigating(false), []);
  const beside = system?.beside ?? false;
  const info = useMemo(() => ({ width, narrow: narrow || stacked, pair, phone: bare, stacked, beside, closeNavigator }), [width, narrow, pair, bare, stacked, beside, closeNavigator]);
  // An app that names a width shows its navigation as a pane from there, in a pair too: Chat's
  // conversations beside the one open. The others keep theirs in the title while in a pair.
  const showNavigator = width > 0 && navigator !== undefined && (navigatorBelow === undefined ? narrow : width < navigatorBelow);
  const panelId = useId();
  const headless = bare || system !== undefined;

  return (
    <section
      ref={ref}
      className="cl-column"
      aria-label={app.name}
      data-focused={(split && focused) || undefined}
      data-bare={headless || undefined}
      onPointerDownCapture={onFocus}
      onFocusCapture={onFocus}
    >
      <header className="cl-column-header" hidden={headless}>
        <AppGlyph icon={app.icon} color={app.color} size="small" />
        <div className="cl-column-heading">
          <span className="cl-column-app">{app.name}</span>
          <h2 className="cl-column-title">
            {showNavigator ? (
              <AriaButton
                ref={titleRef}
                className="cl-column-navigate"
                aria-expanded={navigating}
                {...(navigating ? { "aria-controls": panelId } : {})}
                onPress={() => setNavigating((open) => !open)}
              >
                <span className="cl-column-title-text">{title}</span>
                <ChevronDown className="cl-column-title-chevron" aria-hidden="true" focusable="false" />
              </AriaButton>
            ) : (
              <span className="cl-column-title-text">{title}</span>
            )}
          </h2>
        </div>
        {from !== undefined && (
          <span className="cl-column-from">
            <Link2 className="cl-column-from-icon" aria-hidden="true" focusable="false" />
            {t("column-from", { app: from })}
          </span>
        )}
        <AriaButton className="cl-column-close" aria-label={t("column-close", { app: app.name })} onPress={onClose}>
          <X className="cl-column-close-icon" aria-hidden="true" focusable="false" />
        </AriaButton>
      </header>
      <div className="cl-column-body">
        <ColumnContext.Provider value={info}>
          {children}
          {showNavigator && navigating && system === undefined && (
            <NavigatorPanel id={panelId} label={t("column-navigation", { app: app.name })} onClose={closeNavigator} onDismiss={dismissNavigator}>
              {navigator}
            </NavigatorPanel>
          )}
        </ColumnContext.Provider>
      </div>
    </section>
  );
}

interface NavigatorPanelProps {
  readonly id: string;
  readonly label: string;
  /** Escape: close, and return focus to the title. */
  readonly onClose: () => void;
  /** A press outside: close, leaving focus where the press put it. */
  readonly onDismiss: () => void;
  readonly children: ReactNode;
}

/** The navigator's panel: over this column only, focus kept inside, Escape or a press outside closes it. */
function NavigatorPanel({ id, label, onClose, onDismiss, children }: NavigatorPanelProps): ReactNode {
  const ref = useRef<HTMLDivElement>(null);
  useInteractOutside({ ref, onInteractOutside: onDismiss });
  return (
    <div className="cl-column-navigator-backdrop">
      <FocusScope contain autoFocus>
        <div
          ref={ref}
          id={id}
          className="cl-column-navigator"
          role="dialog"
          aria-label={label}
          onKeyDown={(event) => {
            if (event.key === "Escape") {
              event.stopPropagation();
              onClose();
            }
          }}
        >
          {children}
        </div>
      </FocusScope>
    </div>
  );
}
