/**
 * Home, search and Settings on iOS, as the touch idiom draws them (decision 0132), after Chat's
 * approved mockups: Home's first screen, Search as Go To's Open Search leaves it (decision 0135),
 * and Settings' Appearance and Notifications as screens of the system's sheet (decision 0129);
 * its list and Devices are in Mockups/Adding a device. The page is the real shell inside the
 * system's, with the real parts in their touch forms; the bars round it are a stand-in for the
 * system's (`system-frame/fixtures.tsx`). Invented people and work, at Chat's fixed time.
 */

import { builtInFamilies, defaultFamily } from "@scribant/tokens";
import { Search as SearchIcon } from "lucide-react";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { useEffect, useMemo, useState, type ReactNode } from "react";
import { expect, fn } from "storybook/test";

import type { AppearanceChoice } from "../appearance/appearance.ts";
import { AppearanceSettings } from "../appearance/AppearanceSettings.tsx";
import { NOW, people } from "../chat/fixtures.tsx";
import { apps as homeApps, data } from "../home/fixtures.tsx";
import { HomePage } from "../home/HomePage.tsx";
import { NotificationSettings, type NotificationPreferences } from "../notifications/NotificationSettings.tsx";
import { harbour, hits, placeOf, places, recent, saved } from "../search/fixtures.ts";
import { SearchLayout } from "../search/SearchLayout.tsx";
import { SearchResults } from "../search/SearchResults.tsx";
import { SearchSidebar } from "../search/SearchSidebar.tsx";
import type { SearchQuery } from "../search/types.ts";
import { renderSampleApp, sampleSwitcher } from "../shell/fixtures.tsx";
import { Shell, useShellState, type AppView } from "../shell/Shell.tsx";
import type { SystemChrome } from "../shell/system.ts";
import type { Device, ShellApp } from "../shell/types.ts";
import { SystemFrame, SystemSheet, useStandIn, type FrameBars } from "../system-frame/fixtures.tsx";
import { apps, unread, withPeople } from "./fixtures.tsx";

/** Search, as it is open once Go To's Open Search has opened it: an app with no tab (decision 0135). */
const searchApp: ShellApp = { id: "search", name: "Search", icon: SearchIcon, color: "violet" };

type Shown = "home" | "search";

/**
 * Search in iOS's stack (decisions 0139 and 0152): what is searched for, and where, is its first
 * screen, as the Mac's sidebar; the results are pushed over it, titled with the words. On a wide
 * screen the two stand side by side.
 */
function SearchScreens({ results }: { readonly results: boolean }): AppView {
  const [query, setQuery] = useState<SearchQuery>(harbour);
  const side = <SearchSidebar query={query} onQuery={setQuery} places={places} people={people} saved={saved} recent={recent} onSave={fn()} onDeleteSaved={fn()} />;
  const found = <SearchResults hits={hits} asked error={null} order={query.order} onOrder={(order) => setQuery({ ...query, order })} more={false} onMore={fn()} loadingMore={false} placeOf={placeOf} selected={null} onOpen={fn()} />;
  return {
    title: "Search",
    content: <SearchLayout sidebar={side} results={found} />,
    levels: {
      levels: [{ id: "query", title: "Search", content: side }, ...(results ? [{ id: "results", title: `“${query.text}”`, content: found, task: true }] : [])],
      back: fn(),
      location: results ? "results" : "query",
      go: fn(),
      nothing: "",
    },
  };
}

function view(shown: Shown, search: AppView): AppView {
  return shown === "home" ? { title: "Home", content: <HomePage name="Sam Ortiz" now={NOW} data={data} apps={homeApps} onOpen={fn()} /> } : search;
}

function Page({ chrome, device, shown, search }: { readonly chrome: SystemChrome; readonly device: Device; readonly shown: Shown; readonly search: AppView }): ReactNode {
  const all = shown === "search" ? [...apps, searchApp] : apps;
  const [state, dispatch] = useShellState(
    apps.map((app) => app.id),
    ["home"],
  );
  // Search is opened from Go To, over the tab in front, as in the app: it is no tab of its own.
  useEffect(() => {
    if (shown === "search") dispatch({ type: "open", app: "search" });
  }, [shown, dispatch]);
  const system = useMemo(() => ({ chrome, counts: unread, columns: 1 as const, role: "main" as const }), [chrome]);
  const renderApp = (app: ShellApp): AppView => (app.id === "home" ? view("home", search) : app.id === "search" ? search : renderSampleApp(app));
  return <Shell apps={all} state={state} onAction={dispatch} switcher={{ ...sampleSwitcher, onSwitch: fn(), onAdd: fn(), onRemove: fn() }} device={device} system={system} onAsk={fn()} renderApp={renderApp} />;
}

function Screen({ bars, shown, results = true, device = "iphone" }: { readonly bars: FrameBars; readonly shown: Shown; readonly results?: boolean; readonly device?: Device }): ReactNode {
  const standIn = useStandIn();
  const search = SearchScreens({ results });
  return (
    <SystemFrame standIn={standIn} bars={bars} apps={apps}>
      <Page chrome={standIn.chrome} device={device} shown={shown} search={search} />
    </SystemFrame>
  );
}

const meta = {
  title: "Mockups/iOS Home, search and Settings",
  component: Screen,
  decorators: [withPeople],
  parameters: { frame: false, sizeClasses: ["iphone"], playSize: "iphone", everyMode: true },
  args: { bars: "bottom", shown: "home" },
} satisfies Meta<typeof Screen>;

export default meta;
type Story = StoryObj<typeof meta>;

/** Home's first screen: the greeting, what needs the person, then the lists, at the layout margin. */
export const Home: Story = {
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("heading", { level: 1, name: "Good afternoon, Sam." })).toBeVisible();
  },
};

/** The iPhone Duo closed: Home, with the system's bars down the trailing side. */
export const HomeDuoClosed: Story = {
  args: { bars: "side" },
  parameters: { sizeClasses: ["duo-closed"], playSize: "duo-closed" },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("heading", { level: 1, name: "Good afternoon, Sam." })).toBeVisible();
  },
};

/** The iPad: Home across the width, with the tab bar at the top. */
export const HomeIPad: Story = {
  args: { bars: "top", device: "ipad" },
  parameters: { sizeClasses: ["ipad"], playSize: "ipad" },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("heading", { level: 1, name: "Good afternoon, Sam." })).toBeVisible();
  },
};

/**
 * Search, as Go To's search of everything leaves it: the results for the words, pushed over what
 * is searched for, which the bar's back button returns to (decision 0152).
 */
export const SearchResultsScreen: Story = {
  name: "Search",
  args: { shown: "search" },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("region", { name: "Results" })).toBeVisible();
    await expect(await canvas.findByRole("button", { name: "Back to Search" })).toBeVisible();
  },
};

/** What is searched for, and where: the Mac's sidebar, as Search's first screen. */
export const SearchFor: Story = {
  args: { shown: "search", results: false },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("searchbox", { name: "Search for" })).toBeVisible();
  },
};

/** A screen of the Settings sheet as the app pads it (`app.css`, `.settings-sheet-padded`). */
function Padded({ children }: { readonly children: ReactNode }): ReactNode {
  return <div style={{ padding: "calc(var(--cl-gap) * 1.6) var(--cl-margin) calc(var(--cl-gap) * 2)" }}>{children}</div>;
}

const appearance: AppearanceChoice = { theme: "fjord", mode: "auto", density: "comfortable", accent: null };

function Appearance(): ReactNode {
  const [value, setValue] = useState(appearance);
  return <AppearanceSettings value={value} onChange={setValue} themes={builtInFamilies} system="light" fallback={defaultFamily} />;
}

/** Settings' Appearance, a screen of the system's sheet: the themes, the mode and the density. */
export const SettingsAppearance: Story = {
  render: () => (
    <SystemSheet title="Appearance" back="Settings" done="Done" under>
      <Padded>
        <Appearance />
      </Padded>
    </SystemSheet>
  ),
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("radio", { name: "Fjord" })).toBeChecked();
  },
};

function Notifications(): ReactNode {
  const [level, setLevel] = useState<"everything" | "mentions" | "nothing">("mentions");
  const [preferences, setPreferences] = useState<NotificationPreferences>({ quietFrom: "21:30", quietTo: "06:45", timeZone: "America/Toronto", thisDeviceMuted: false });
  return (
    <NotificationSettings
      orgs={[{ id: "a1", name: "Northwind" }]}
      org="a1"
      onOrg={fn()}
      level={level}
      onLevel={setLevel}
      preferences={preferences}
      onPreferences={setPreferences}
      timeZones={["America/Toronto", "Europe/London", "UTC"]}
      macTimeZone="America/Toronto"
      device="iphone"
    />
  );
}

/** Settings' Notifications, a screen of the system's sheet: what to be told of, and the quiet hours. */
export const SettingsNotifications: Story = {
  render: () => (
    <SystemSheet title="Notifications" back="Settings" done="Done" under>
      <Padded>
        <Notifications />
      </Padded>
    </SystemSheet>
  ),
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("radio", { name: /Mentions/ })).toBeChecked();
  },
};
