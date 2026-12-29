import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState, type ReactNode } from "react";
import { expect, fn, userEvent, waitFor, within } from "storybook/test";

import { sampleApps, samplePinned, sampleSwitcher, renderSampleApp } from "./fixtures.tsx";
import type { Mode } from "./model.ts";
import { withChat } from "../chat/fixtures.tsx";
import { recent } from "../search/fixtures.ts";
import { matches, placeName, placeOf } from "../switcher/fixtures.ts";
import { QuickSwitcher } from "../switcher/QuickSwitcher.tsx";
import { OrgProgress } from "./OrgProgress.tsx";
import { Shell, useShellState } from "./Shell.tsx";
import type { Device, ShellApp } from "./types.ts";

interface DemoProps {
  readonly device: Device;
  readonly open: readonly string[];
  readonly mode: Mode;
  /** Left out, the bar has no Ask box, as in the app before step 17. */
  readonly onAsk?: (() => void) | undefined;
  readonly onSwitch: (org: string) => void;
  readonly onAdd: () => void;
  readonly onRemove: (org: string) => void;
  readonly apps?: readonly ShellApp[];
  /** Whether the Ask box opens the quick switcher, held here. */
  readonly goTo?: boolean;
  /** What shows under the app bar. */
  readonly notices?: ReactNode;
}

/** The quick switcher with its words held here, as the app holds them. */
function Switcher(): ReactNode {
  const [text, setText] = useState("pla");
  return (
    <QuickSwitcher
      text={text}
      onText={setText}
      items={matches}
      recent={recent}
      placeOf={placeOf}
      placeName={placeName}
      onOpen={fn()}
      onRecent={fn()}
      onSearch={fn()}
    />
  );
}

/** The shell with its state held in React, as the app holds it. */
function Demo({ device, open, mode, onAsk, onSwitch, onAdd, onRemove, apps = sampleApps, goTo = false, notices }: DemoProps): ReactNode {
  const [asking, setAsking] = useState(false);
  const [state, dispatch] = useShellState(
    samplePinned.filter((id) => apps.some((app) => app.id === id)),
    open.filter((id) => apps.some((app) => app.id === id)),
    mode,
  );
  return (
    <Shell
      apps={apps}
      state={state}
      onAction={dispatch}
      switcher={{ ...sampleSwitcher, onSwitch, onAdd, onRemove }}
      device={device}
      {...(onAsk === undefined
        ? {}
        : {
            onAsk: () => {
              onAsk();
              if (goTo) setAsking((now) => !now);
            },
          })}
      {...(goTo ? { askPanel: { isOpen: asking, onClose: () => setAsking(false), content: <Switcher /> } } : {})}
      renderApp={renderSampleApp}
      {...(notices === undefined ? {} : { notices })}
    />
  );
}

const meta = {
  title: "Shell/Shell",
  component: Demo,
  // The page's own shell, which iOS never draws (decision 0126): Dynamic Type's 200% is checked
  // in the system shell's stories, which are what iOS shows (decision 0155).
  parameters: { frame: false, largeText: false, sizeClasses: ["ipad", "mac"], everyMode: true },
  args: { device: "mac", open: ["home"], mode: "focus", onAsk: fn(), onSwitch: fn(), onAdd: fn(), onRemove: fn() },
} satisfies Meta<typeof Demo>;

export default meta;
type Story = StoryObj<typeof meta>;

/** One app, full width and height; the other open apps stay in the bar. */
export const Focus: Story = {
  args: { open: ["chat", "docs", "home"] },
  play: async ({ canvas }) => {
    await expect(canvas.getAllByRole("region")).toHaveLength(1);
    await expect(canvas.getByRole("region", { name: "Home" })).toBeVisible();
    await userEvent.click(canvas.getByRole("option", { name: "Chat (open)" }));
    await expect(canvas.getByRole("region", { name: "Chat" })).toBeVisible();
    await expect(canvas.queryByRole("region", { name: "Home" })).toBeNull();
  },
};

/** Open apps side by side: three columns fit a 1440 px window, two about 1024, and below about 900 px Split shows one. */
export const Split: Story = {
  args: { open: ["chat", "docs", "bugs"], mode: "split" },
  play: async ({ canvas }) => {
    await waitFor(() => expect(canvas.getAllByRole("region")).toHaveLength(3));
    await expect(canvas.getByRole("option", { name: "Docs (column 2)" })).toBeVisible();
    await expect(canvas.getByRole("option", { name: "Bug triage (column 3, focused)" })).toBeVisible();
  },
};

/** More open apps than fit: the rest scroll sideways, and focusing a tab brings its column on screen. */
export const SplitOverflow: Story = {
  args: { open: ["home", "chat", "mail", "docs", "calls"], mode: "split" },
  play: async ({ canvas }) => {
    const tab = (name: string): HTMLElement => canvas.getByRole("option", { name });
    await waitFor(() => expect(tab("Calls (column 3, focused)")).toBeVisible());
    await userEvent.click(tab("Home (open)"));
    await waitFor(() => expect(tab("Home (column 1, focused)")).toBeVisible());
    await expect(tab("Calls (open)")).toBeVisible();
  },
};

/** Switching layout, closing a column, and ⌘K for the Ask box. */
export const Interactions: Story = {
  args: { open: ["chat", "docs"], mode: "focus" },
  parameters: { screenshots: false },
  play: async ({ args, canvas }) => {
    await userEvent.click(canvas.getByRole("radio", { name: "Split" }));
    await waitFor(() => expect(canvas.getAllByRole("region")).toHaveLength(2));

    const docs = canvas.getByRole("region", { name: "Docs" });
    await userEvent.click(within(docs).getByRole("button", { name: "Close Docs" }));
    await expect(canvas.queryByRole("region", { name: "Docs" })).toBeNull();
    await expect(canvas.getByRole("option", { name: "Docs (pinned)" })).toBeVisible();

    await userEvent.keyboard("{Meta>}k{/Meta}");
    await expect(args.onAsk).toHaveBeenCalledOnce();
    await userEvent.click(canvas.getByRole("button", { name: "Sam Ortiz Northwind Labs" }));
    const menu = within(document.body).getByRole("menu", { name: "Sam Ortiz Northwind Labs" });
    await userEvent.click(within(menu).getByRole("menuitemradio", { name: /^Fjordsoft/ }));
    await expect(args.onSwitch).toHaveBeenCalledWith("fjordsoft");
  },
};

/**
 * Before any app is installed, as the app is until Chat arrives: the bar holds + and the
 * switcher, with no Ask box until there is something for it to open, and the workspace says so.
 */
export const NoAppsInstalled: Story = {
  args: { apps: [], open: [] },
  render: (args) => <Demo {...args} onAsk={undefined} />,
  play: async ({ canvas }) => {
    await expect(canvas.getByText("No apps are installed yet.")).toBeVisible();
    await expect(canvas.queryByRole("button", { name: /Ask or jump/ })).toBeNull();
    await userEvent.click(canvas.getByRole("button", { name: "Open an app" }));
    await expect(within(document.body).getByRole("menu", { name: "Open an app" })).toHaveTextContent("No apps are installed yet.");
    await userEvent.keyboard("{Escape}");
    await userEvent.click(canvas.getByText("No apps are installed yet."));
  },
};

/** + lists every app; choosing one that is not pinned adds its tab at the end. */
export const OpenAnApp: Story = {
  args: { open: ["chat"], mode: "focus" },
  parameters: { screenshots: false },
  play: async ({ canvas, canvasElement }) => {
    await userEvent.click(canvas.getByRole("button", { name: "Open an app" }));
    const menu = await within(canvasElement.ownerDocument.body).findByRole("menu");
    await userEvent.click(within(menu).getByRole("menuitem", { name: "Bug triage" }));
    await expect(canvas.getByRole("region", { name: "Bug triage" })).toBeVisible();
    const tabs = canvas.getAllByRole("option");
    await expect(tabs[tabs.length - 1]).toHaveAccessibleName("Bug triage (on screen, focused)");
  },
};

/** An iPad: the bar on top in a regular window, and the iPhone layout in a compact one (Slide Over). */
export const IPad: Story = {
  args: { device: "ipad", open: ["chat", "docs", "home"], mode: "split" },
  parameters: { sizeClasses: ["iphone", "ipad", "mac"], playSize: "iphone" },
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("navigation", { name: "Apps" })).toBeVisible();
    await expect(canvas.getByRole("button", { name: "Assistant" })).toBeVisible();
  },
};

/** The iPhone: one app, with the bar at the bottom. */
export const IPhone: Story = {
  args: { device: "iphone", open: ["chat", "docs", "home"] },
  parameters: { sizeClasses: ["iphone"], playSize: "iphone" },
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("option", { name: "Home (on screen)" })).toBeVisible();
    await userEvent.click(canvas.getByRole("option", { name: "Chat (open)" }));
    await expect(canvas.getByRole("region", { name: "Chat" })).toBeVisible();
  },
};

/** ⌘K opens the quick switcher under the Ask box (decision 0078); Escape clears its words, then closes it. */
export const GoTo: Story = {
  args: { goTo: true },
  decorators: [withChat],
  parameters: { overlay: true, sizeClasses: ["mac"] },
  play: async ({ canvas }) => {
    const ask = canvas.getByRole("button", { name: /Ask or jump/ });
    await userEvent.keyboard("{Meta>}k{/Meta}");
    const dialog = await within(document.body).findByRole("dialog", { name: "Go to" });
    await expect(ask).toHaveAttribute("aria-expanded", "true");
    await expect(within(dialog).getByRole("searchbox", { name: "Go to or search" })).toHaveFocus();
    await expect(within(dialog).getByRole("option", { name: "Search everything for “pla”" })).toBeInTheDocument();
  },
};

/** Escape clears the switcher's words, then closes it. */
export const GoToClosing: Story = {
  args: { goTo: true },
  decorators: [withChat],
  parameters: { screenshots: false, sizeClasses: ["mac"] },
  play: async ({ canvas }) => {
    await userEvent.click(canvas.getByRole("button", { name: /Ask or jump/ }));
    const field = await within(document.body).findByRole("searchbox", { name: "Go to or search" });
    await userEvent.keyboard("{Escape}");
    await expect(field).toHaveValue("");
    await userEvent.keyboard("{Escape}");
    await waitFor(() => expect(within(document.body).queryByRole("dialog", { name: "Go to" })).toBeNull());
  },
};

/**
 * A device getting the org (decision 0172): the bar under the app bar says how much has come,
 * and the apps are usable, filling in underneath, the newest first.
 */
export const GettingTheOrg: Story = {
  args: { open: ["chat"], notices: <OrgProgress org="Northwind" received={12400} total={44000} /> },
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("progressbar", { name: "Getting Northwind…" })).toBeVisible();
    await expect(canvas.getByRole("region", { name: "Chat" })).toBeVisible();
  },
};

