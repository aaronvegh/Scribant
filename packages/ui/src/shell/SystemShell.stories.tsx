import type { Meta, StoryObj } from "@storybook/react-vite";
import { Search } from "lucide-react";
import { useCallback, useEffect, useMemo, useState, type ReactNode } from "react";
import { expect, fn, userEvent, waitFor, within } from "storybook/test";

import { Button } from "../button/Button.tsx";
import { sampleApps, samplePlace, sampleSwitcher, renderSampleApp } from "./fixtures.tsx";
import { OrgProgress } from "./OrgProgress.tsx";
import { Shell, useShellState, type AppLevel, type AppView } from "./Shell.tsx";
import type { SystemChrome, SystemStack, SystemTabs } from "./system.ts";
import type { ShellApp } from "./types.ts";

/** The org's apps as iOS's tab bar holds them, and Search, which Ask opens and is no tab. */
const apps: readonly ShellApp[] = [
  ...sampleApps.filter((app) => ["home", "chat", "mail", "docs", "projects"].includes(app.id)),
  { id: "search", name: "Search", icon: Search, color: "violet" },
];
const pinned = ["home", "chat", "mail", "docs", "projects"];

/** Where the system's bars stand: along the top and bottom, down the trailing side, or at the top alone. */
type Bars = "bottom" | "side" | "top";

interface DemoProps {
  readonly bars: Bars;
  readonly open: string;
  /** An app opened once `open` has been in front: Search, as Ask opens it. */
  readonly also?: string;
  readonly counts: Readonly<Record<string, number>>;
  /** Whether there is an Ask box, as there is in the app. */
  readonly ask: boolean;
  readonly onAsk: () => void;
  /** Hears every description the shell gives the system. */
  readonly onTabs: (tabs: SystemTabs) => void;
  readonly onStack: (stack: SystemStack) => void;
  readonly onCover: (tab: string) => void;
  readonly onAdd: () => void;
  /** How many columns the room allows, as the system says (decision 0128). */
  readonly columns?: 1 | 2;
  /** What shows under the system's navigation bar. */
  readonly notices?: ReactNode;
}

/** Where a sample app is: which of its places is open, and which line of it. */
interface Where {
  readonly place: string | null;
  readonly line: number | null;
}

/**
 * The sample apps with levels, as the real apps have (decision 0127): their places; a place,
 * with its lines; and a line, opened. Mail opens on its first place, as Apple's Mail opens on
 * the inbox; the others on their places. Home has no places, and is one screen.
 */
function useSampleLevels(): (app: ShellApp) => AppView {
  const [where, setWhere] = useState<Readonly<Record<string, Where>>>({});
  const go = useCallback((app: string, to: Where) => setWhere((now) => ({ ...now, [app]: to })), []);
  return (app) => {
    const view = renderSampleApp(app);
    const sample = samplePlace(app.id);
    if (sample === undefined || sample.list.length === 0) return view;
    const here = where[app.id] ?? { place: app.id === "mail" ? (sample.list[0] ?? null) : null, line: null };
    const levels: AppLevel[] = [
      {
        id: "places",
        title: app.name,
        content: (
          <ul className="story-app-nav">
            {sample.list.map((place) => (
              <li key={place}>
                <Button variant="quiet" onPress={() => go(app.id, { place, line: null })}>
                  {place}
                </Button>
              </li>
            ))}
          </ul>
        ),
      },
    ];
    if (here.place !== null) {
      const place = here.place;
      levels.push({
        id: "list",
        title: place,
        content: (
          <ul className="story-app-nav" aria-label={place}>
            {sample.body.map((line, index) => (
              <li key={line}>
                <Button variant="quiet" onPress={() => go(app.id, { place, line: index })}>
                  {line}
                </Button>
              </li>
            ))}
          </ul>
        ),
      });
      const line = here.line === null ? undefined : sample.body[here.line];
      if (line !== undefined) {
        levels.push({ id: `item.${here.line ?? 0}`, title: line.split(":")[0] ?? line, content: <p className="story-app-main">{line}</p>, task: true });
      }
    }
    return {
      ...view,
      title: levels.at(-1)?.title ?? view.title,
      levels: {
        levels,
        back: (depth) => go(app.id, { place: depth < 2 ? null : here.place, line: depth < 3 ? null : here.line }),
        // Where the app is, for the other page of two columns (decision 0128).
        location: JSON.stringify(here),
        go: (to) => go(app.id, JSON.parse(to) as Where),
        nothing: "Nothing chosen",
      },
    };
  };
}

/**
 * The shell with a stand-in for iOS's own bars. The page draws none of them: in the app the
 * system does, over the page, and they are Liquid Glass. The stand-in is plain boxes in the
 * same places, so that a story shows what the page leaves clear and its tests can choose a tab,
 * an item or the way back as a person would.
 */
function Demo({ bars, open, also, counts, ask, onAsk, onTabs, onStack, onCover, onAdd, columns, notices }: DemoProps): ReactNode {
  const [state, dispatch] = useShellState(pinned, [open]);
  useEffect(() => {
    if (also !== undefined) dispatch({ type: "open", app: also });
  }, [also, dispatch]);
  const renderApp = useSampleLevels();
  const [tabs, setTabs] = useState<SystemTabs>({ tabs: [], front: null });
  const [stacks, setStacks] = useState<Readonly<Record<string, SystemStack>>>({});
  const chrome = useMemo(() => {
    const tabHandlers = new Set<(id: string) => void>();
    const itemHandlers = new Set<(id: string) => void>();
    const backHandlers = new Set<(tab: string, depth: number) => void>();
    const listen = <T,>(handlers: Set<T>, handler: T): (() => void) => {
      handlers.add(handler);
      return () => void handlers.delete(handler);
    };
    const system: SystemChrome = {
      tabs: (next) => {
        onTabs(next);
        setTabs(next);
      },
      stack: (next) => {
        onStack(next);
        setStacks((now) => ({ ...now, [next.tab]: next }));
      },
      cover: (tab) => {
        onCover(tab);
        return Promise.resolve();
      },
      onTab: (handler) => listen(tabHandlers, handler),
      onItem: (handler) => listen(itemHandlers, handler),
      onBack: (handler) => listen(backHandlers, handler),
      onPeek: () => () => {},
    };
    return {
      system,
      choose: (id: string) => tabHandlers.forEach((h) => h(id)),
      press: (id: string) => itemHandlers.forEach((h) => h(id)),
      back: (tab: string, depth: number) => backHandlers.forEach((h) => h(tab, depth)),
    };
  }, [onTabs, onStack, onCover]);
  const system = useMemo(() => ({ chrome: chrome.system, counts, ...(columns === undefined ? {} : { columns }) }), [chrome, counts, columns]);
  const stack = tabs.front === null ? undefined : stacks[tabs.front];
  const top = stack?.levels.at(-1);
  const under = stack?.levels.at(-2);
  return (
    <div className="story-system" data-bars={bars} data-columns={columns}>
      <Shell
        apps={apps}
        state={state}
        onAction={dispatch}
        switcher={{ ...sampleSwitcher, onSwitch: () => {}, onAdd, onRemove: () => {} }}
        device="iphone"
        system={system}
        {...(ask ? { onAsk } : {})}
        renderApp={renderApp}
        {...(notices === undefined ? {} : { notices })}
      />
      <div className="story-system-bars" role="group" aria-label="The system's bars (a stand-in)">
        <div className="story-system-navigation">
          {stack !== undefined && under !== undefined && (
            <button type="button" className="story-system-item" onClick={() => chrome.back(stack.tab, stack.levels.length - 1)}>
              {`‹ ${under.title}`}
            </button>
          )}
          <span className="story-system-title">{top?.title}</span>
          {top?.items.map((item) => (
            <button key={item.id} type="button" className="story-system-item" onClick={() => chrome.press(item.id)}>
              {item.title}
            </button>
          ))}
        </div>
        <div className="story-system-tabs" role="tablist">
          {tabs.tabs.map((tab) => (
            <button
              key={tab.id}
              type="button"
              role="tab"
              aria-selected={tab.id === tabs.front}
              className="story-system-tab"
              onClick={() => chrome.choose(tab.id)}
            >
              {tab.title}
              {tab.count === null ? null : <span className="story-system-count">{tab.count}</span>}
            </button>
          ))}
        </div>
      </div>
    </div>
  );
}

const meta = {
  title: "Shell/Inside iOS's shell",
  component: Demo,
  parameters: { frame: false },
  args: { bars: "bottom", open: "chat", counts: { chat: 5, mail: 2 }, ask: true, onAsk: fn(), onTabs: fn(), onStack: fn(), onCover: fn(), onAdd: fn() },
} satisfies Meta<typeof Demo>;

export default meta;
type Story = StoryObj<typeof meta>;

/**
 * An iPhone (decision 0126): the page draws no bar and no header of its own. The app fills the
 * screen behind the system's bars and keeps clear of them.
 */
export const OnAnIPhone: Story = {
  parameters: { sizeClasses: ["iphone"], playSize: "iphone" },
  play: async ({ canvas, args }) => {
    // One app, and nothing of the page's own bar or the column's header.
    await expect(canvas.getAllByRole("region")).toHaveLength(1);
    await expect(canvas.getByRole("region", { name: "Chat" })).toBeVisible();
    await expect(canvas.queryByRole("navigation", { name: "Apps" })).toBeNull();
    await expect(canvas.queryByRole("button", { name: "Close Chat" })).toBeNull();
    // The system was told its tabs, in the bar's order, with what is unread.
    await waitFor(() =>
      expect(args.onTabs).toHaveBeenLastCalledWith({
        tabs: [
          { id: "home", title: "Home", count: null },
          { id: "chat", title: "Chat", count: 5 },
          { id: "mail", title: "Mail", count: 2 },
          { id: "docs", title: "Docs", count: null },
          { id: "projects", title: "Projects", count: null },
        ],
        front: "chat",
      }),
    );
    // And the stack of the app in front: Chat opens on its places, whose bar has Ask and the
    // person. The page draws them, with no panel of its own for them.
    await waitFor(() =>
      expect(args.onStack).toHaveBeenLastCalledWith({
        tab: "chat",
        levels: [
          {
            id: "chat:places",
            title: "Chat",
            items: [
              { id: "ask", title: "Ask" },
              { id: "account", title: "Sam Ortiz" },
            ],
            task: false,
          },
        ],
        detail: null,
        nothing: "Nothing chosen",
        chosen: 0,
        sidebar: "Show Sidebar",
      }),
    );
    await expect(canvas.getByRole("button", { name: "#support" })).toBeVisible();
  },
};

/** The iPhone Duo closed: the system stands its bars down the trailing side, and the page keeps clear of that side. */
export const OnTheDuoClosed: Story = {
  args: { bars: "side" },
  parameters: { sizeClasses: ["duo-closed"], playSize: "duo-closed" },
};

/** The Duo's inner display, upright: bars along the top and bottom again, and one pane. */
export const OnTheDuoOpen: Story = {
  parameters: { sizeClasses: ["duo-open"], playSize: "duo-open" },
};

/**
 * The Duo opened like a book: the bars down the side, and two columns (decision 0128). This
 * page draws Mail's list; what is chosen in it is the detail column's page's to draw, and this
 * page says where that column starts.
 */
export const OnTheDuoSideways: Story = {
  args: { bars: "side", open: "mail", columns: 2 },
  parameters: { sizeClasses: ["duo-sideways"], playSize: "duo-sideways" },
  play: async ({ canvas, args }) => {
    // Nothing chosen: the detail column starts past both levels, and says so.
    await waitFor(() => expect(args.onStack).toHaveBeenLastCalledWith(expect.objectContaining({ tab: "mail", levels: [expect.objectContaining({ id: "mail:places" }), expect.objectContaining({ id: "mail:list" })], detail: 2, nothing: "Nothing chosen" })));
    // A line chosen is the detail column's: described, with no items of the bar, and not drawn here.
    const line = within(canvas.getByRole("list", { name: "Inbox" })).getAllByRole("button")[0];
    if (line === undefined) throw new Error("the inbox has no lines");
    const words = line.textContent ?? "";
    await userEvent.click(line);
    await waitFor(() => expect(args.onStack).toHaveBeenLastCalledWith(expect.objectContaining({ levels: [expect.anything(), expect.anything(), expect.objectContaining({ id: "mail:item.0", items: [], task: true })], detail: 2 })));
    await expect(canvas.queryByText(words, { selector: "p" })).toBeNull();
    // The list stays in sight beside it.
    await expect(line).toBeVisible();
  },
};

/** An iPad: the system's tab bar floats at the top. */
export const OnAnIPad: Story = {
  args: { bars: "top", open: "docs" },
  parameters: { sizeClasses: ["ipad"], playSize: "ipad" },
};

/** A tab chosen in the system's bar shows that app, and the shell says so to the system. */
export const ATabChosen: Story = {
  parameters: { screenshots: false, playSize: "iphone" },
  play: async ({ canvas, args }) => {
    await userEvent.click(canvas.getByRole("tab", { name: /^Mail/ }));
    await expect(canvas.getByRole("region", { name: "Mail" })).toBeVisible();
    await expect(canvas.queryByRole("region", { name: "Chat" })).toBeNull();
    await waitFor(() => expect(args.onTabs).toHaveBeenLastCalledWith(expect.objectContaining({ front: "mail" })));
    // Mail opens on its inbox, with its mailboxes one back.
    await waitFor(() => expect(args.onStack).toHaveBeenLastCalledWith(expect.objectContaining({ tab: "mail", levels: [expect.objectContaining({ id: "mail:places", title: "Mail" }), expect.objectContaining({ id: "mail:list", title: "Inbox" })] })));
    // Home has no places: it is one screen.
    await userEvent.click(canvas.getByRole("tab", { name: "Home" }));
    await waitFor(() =>
      expect(args.onStack).toHaveBeenLastCalledWith({
        tab: "home",
        levels: [
          {
            id: "app.home",
            title: "Good morning, Sam",
            items: [
              { id: "ask", title: "Ask" },
              { id: "account", title: "Sam Ortiz" },
            ],
            task: false,
          },
        ],
        detail: null,
        nothing: "",
        chosen: 0,
        sidebar: "Show Sidebar",
      }),
    );
  },
};

/**
 * Into a place and an item, and back by the system's back button (decision 0127). Before the
 * page shows another level it asks the system to cover it; once drawn, it tells the system the
 * levels, and the system pushes or pops. Each level stays drawn under the one in front.
 */
export const IntoAPlaceAndBack: Story = {
  parameters: { sizeClasses: ["iphone"], playSize: "iphone" },
  play: async ({ canvas, args }) => {
    await userEvent.click(await canvas.findByRole("button", { name: "#support" }));
    await waitFor(() => expect(args.onCover).toHaveBeenLastCalledWith("chat"));
    await waitFor(() => expect(args.onStack).toHaveBeenLastCalledWith(expect.objectContaining({ tab: "chat", levels: [expect.objectContaining({ id: "chat:places" }), expect.objectContaining({ id: "chat:list", title: "#support" })] })));
    // The places stay drawn, out of sight and out of reach, under the place.
    await expect(canvas.queryByRole("button", { name: "#release-0-3" })).toBeNull();
    await userEvent.click(canvas.getByRole("button", { name: /^Maya Chen/ }));
    await waitFor(() => expect(args.onStack).toHaveBeenLastCalledWith(expect.objectContaining({ levels: [expect.anything(), expect.anything(), expect.objectContaining({ id: "chat:item.1", title: "Maya Chen", task: true })] })));
    // Back to the place, by the system's button, which is named for it.
    await userEvent.click(canvas.getByRole("button", { name: "‹ #support" }));
    await waitFor(() => expect(args.onStack).toHaveBeenLastCalledWith(expect.objectContaining({ levels: [expect.anything(), expect.objectContaining({ id: "chat:list" })] })));
    await expect(canvas.getByRole("button", { name: /^Maya Chen/ })).toBeVisible();
    // And to the places.
    await userEvent.click(canvas.getByRole("button", { name: "‹ Chat" }));
    await waitFor(() => expect(args.onStack).toHaveBeenLastCalledWith(expect.objectContaining({ levels: [expect.objectContaining({ id: "chat:places" })] })));
    await expect(canvas.getByRole("button", { name: "#release-0-3" })).toBeVisible();
    // Left in a place for the picture.
    await userEvent.click(canvas.getByRole("button", { name: "#support" }));
    await expect(await canvas.findByRole("button", { name: /^Jonas Weber/ })).toBeVisible();
  },
};

/** Each tab keeps its levels while another is in front. */
/** A finger's pointer event, as WebKit sends it. */
function finger(target: EventTarget, type: string, clientX: number, clientY: number): void {
  target.dispatchEvent(new PointerEvent(type, { clientX, clientY, bubbles: true, cancelable: true, composed: true, pointerId: 7, pointerType: "touch", isPrimary: true, button: 0, buttons: type === "pointerup" ? 0 : 1 }));
}

/**
 * A finger that moves across a row and lifts inside it is a swipe, not a tap: nothing is pushed
 * (Aaron, 2026-11-26). A tap that stays still pushes as ever.
 */
export const ASwipeIsNoTap: Story = {
  parameters: { sizeClasses: ["iphone"], playSize: "iphone" },
  play: async ({ canvas, args }) => {
    const row = await canvas.findByRole("button", { name: "#support" });
    await waitFor(() => expect(args.onStack).toHaveBeenCalled());
    const box = row.getBoundingClientRect();
    const y = box.top + box.height / 2;
    const x = box.left + box.width * 0.8;
    finger(row, "pointerdown", x, y);
    for (let step = 1; step <= 6; step += 1) {
      finger(row, "pointermove", x - step * 10, y);
      await new Promise((resolve) => requestAnimationFrame(resolve));
    }
    finger(row, "pointerup", x - 60, y);
    await new Promise((resolve) => setTimeout(resolve, 300));
    await expect(args.onCover).not.toHaveBeenCalled();
    await expect(args.onStack).not.toHaveBeenLastCalledWith(expect.objectContaining({ levels: [expect.anything(), expect.objectContaining({ id: "chat:list" })] }));
    // A tap that stays put still pushes.
    finger(row, "pointerdown", x, y);
    finger(row, "pointermove", x + 3, y + 2);
    finger(row, "pointerup", x + 3, y + 2);
    await waitFor(() => expect(args.onStack).toHaveBeenLastCalledWith(expect.objectContaining({ levels: [expect.anything(), expect.objectContaining({ id: "chat:list", title: "#support" })] })));
  },
};

export const EachTabKeepsItsPlace: Story = {
  parameters: { screenshots: false, playSize: "iphone" },
  play: async ({ canvas, args }) => {
    await userEvent.click(await canvas.findByRole("button", { name: "#support" }));
    await userEvent.click(canvas.getByRole("tab", { name: /^Mail/ }));
    await expect(canvas.getByRole("region", { name: "Mail" })).toBeVisible();
    await userEvent.click(canvas.getByRole("tab", { name: /^Chat/ }));
    await waitFor(() => expect(args.onStack).toHaveBeenLastCalledWith(expect.objectContaining({ tab: "chat", levels: [expect.anything(), expect.objectContaining({ title: "#support" })] })));
    await expect(canvas.getByRole("button", { name: /^Jonas Weber/ })).toBeVisible();
  },
};

/** The bar's item for the person opens their orgs, as the avatar does on the Mac; a tab chosen closes them. */
export const ThePersonsOrgs: Story = {
  parameters: { overlay: true, sizeClasses: ["iphone"], playSize: "iphone" },
  play: async ({ canvas, canvasElement, args }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(await canvas.findByRole("button", { name: "Sam Ortiz" }));
    await waitFor(() => expect(page.getByRole("menuitemradio", { name: /^Fjordsoft/ })).toBeVisible());
    await userEvent.click(page.getByRole("menuitem", { name: "Add organisation…" }));
    await expect(args.onAdd).toHaveBeenCalled();
    await waitFor(() => expect(page.queryByRole("menu")).toBeNull());
    // Left open for the picture.
    await userEvent.click(canvas.getByRole("button", { name: "Sam Ortiz" }));
    await waitFor(() => expect(page.getByRole("menuitem", { name: "Add organisation…" })).toBeVisible());
  },
};

/**
 * Ask is an item of the bar, since an iPhone's tab bar holds five tabs and the org's apps are
 * five. What it opens, the Search app, is no tab: it shows under the tab that was in front,
 * whose bar it takes, until a tab is chosen.
 */
export const Ask: Story = {
  parameters: { screenshots: false, playSize: "iphone" },
  play: async ({ canvas, args }) => {
    await userEvent.click(await canvas.findByRole("button", { name: "Ask" }));
    await expect(args.onAsk).toHaveBeenCalled();
    await expect(canvas.queryByRole("tab", { name: "Search" })).toBeNull();
    await expect(canvas.queryByRole("tab", { name: "Ask" })).toBeNull();
  },
};

/** An app that is no tab shows under the tab that was in front; choosing that tab again leaves it. */
export const AnAppThatIsNoTab: Story = {
  args: { open: "chat", also: "search" },
  parameters: { screenshots: false, playSize: "iphone" },
  play: async ({ canvas, args }) => {
    await expect(await canvas.findByRole("region", { name: "Search" })).toBeVisible();
    // It is under Chat's tab, which stays the one in front, and has Chat's bar with its own title.
    await waitFor(() => expect(args.onTabs).toHaveBeenLastCalledWith(expect.objectContaining({ front: "chat" })));
    await waitFor(() => expect(args.onStack).toHaveBeenLastCalledWith(expect.objectContaining({ tab: "chat", levels: [expect.objectContaining({ id: "app.search", title: "Search" })] })));
    await expect(canvas.getByRole("tab", { name: /^Chat/ })).toHaveAttribute("aria-selected", "true");
    await userEvent.click(canvas.getByRole("tab", { name: /^Chat/ }));
    await expect(canvas.getByRole("region", { name: "Chat" })).toBeVisible();
    await waitFor(() => expect(args.onStack).toHaveBeenLastCalledWith(expect.objectContaining({ tab: "chat", levels: [expect.objectContaining({ id: "chat:places", title: "Chat" })] })));
  },
};

/** Without an Ask box the bar has no item for it. */
export const WithoutAsk: Story = {
  args: { ask: false },
  parameters: { screenshots: false, playSize: "iphone" },
  play: async ({ canvas, args }) => {
    await waitFor(() => expect(args.onStack).toHaveBeenCalled());
    await expect(canvas.queryByRole("button", { name: "Ask" })).toBeNull();
  },
};

/** A device getting the org (decision 0172): the bar under the system's navigation bar. */
export const GettingTheOrg: Story = {
  args: { notices: <OrgProgress org="Northwind" received={12400} total={44000} /> },
  parameters: { sizeClasses: ["iphone"], playSize: "iphone" },
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("progressbar", { name: "Getting Northwind…" })).toBeVisible();
  },
};
