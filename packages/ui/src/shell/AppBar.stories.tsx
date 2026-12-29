import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent, within } from "storybook/test";

import { AppBar } from "./AppBar.tsx";
import { sampleApps, samplePinned, sampleSwitcher } from "./fixtures.tsx";
import { initialShell } from "./model.ts";

const meta = {
  title: "Shell/App bar",
  component: AppBar,
  // The Mac bar never meets an iPhone-width window: the Mac app has a minimum width, and a
  // compact iPad uses the iPhone bar. The iPad width stands in for a narrow Mac window.
  // The page's own shell, which iOS never draws (decision 0126): Dynamic Type's 200% is checked
  // in the system shell's stories, which are what iOS shows (decision 0155).
  parameters: { frame: false, largeText: false, sizeClasses: ["ipad", "mac"] },
  args: {
    apps: sampleApps,
    switcher: { ...sampleSwitcher, onSwitch: fn(), onAdd: fn(), onRemove: fn() },
    device: "mac",
    onAction: fn(),
    onAsk: fn(),
    state: initialShell(samplePinned, ["home"]),
    onScreen: ["home"],
  },
} satisfies Meta<typeof AppBar>;

export default meta;
type Story = StoryObj<typeof meta>;

/** Focus: the focused app's tab joins the workspace and carries the accent strip; open apps are bright, pinned ones dimmed. */
export const Focus: Story = {
  args: { state: { ...initialShell(samplePinned, ["chat", "docs", "home"]), focused: "home" }, onScreen: ["home"] },
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("option", { name: "Home (on screen, focused)" })).toBeVisible();
    await expect(canvas.getByRole("option", { name: "Chat (open)" })).toBeVisible();
    await expect(canvas.getByRole("option", { name: "Mail (pinned)" })).toBeVisible();
    await expect(canvas.getByRole("radio", { name: "Focus" })).toBeChecked();
  },
};

/** The Mac in full screen: macOS hides the window controls, so the bar starts with the mark. */
export const MacFullScreen: Story = {
  args: { windowControls: false },
  parameters: { sizeClasses: ["mac"] },
  play: async ({ canvasElement }) => {
    await expect(canvasElement.querySelector(".cl-bar-window-controls")).toBeNull();
  },
};

/** Split: each joined tab shows its column number; a team's own app sits after the pinned ones. */
export const Split: Story = {
  args: {
    state: { ...initialShell(samplePinned, ["chat", "docs", "bugs"], "split"), focused: "docs" },
    onScreen: ["chat", "docs", "bugs"],
  },
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("option", { name: "Docs (column 2, focused)" })).toBeVisible();
    await expect(canvas.getByRole("option", { name: "Bug triage (column 3)" })).toBeVisible();
    await expect(canvas.getByRole("radio", { name: "Split" })).toBeChecked();
  },
};

/**
 * More tabs than fit: tabs not on screen give way to glyphs, then to the » menu, and the Ask box
 * keeps its width. Nothing is cut off part-way.
 */
export const Crowded: Story = {
  args: {
    state: { ...initialShell(samplePinned, ["chat", "docs", "bugs", "hiring", "incidents"], "split"), focused: "docs" },
    onScreen: ["chat", "docs", "bugs"],
  },
  parameters: { playSize: "ipad" },
  play: async ({ args, canvas, canvasElement }) => {
    const docs = canvas.getByRole("option", { name: "Docs (column 2, focused)" });
    await expect(docs).toHaveTextContent("Docs");
    const more = canvas.getByRole("button", { name: /more apps$/ });
    await userEvent.click(more);
    const menu = await within(canvasElement.ownerDocument.body).findByRole("menu", { name: /more apps$/ });
    const items = within(menu).getAllByRole("menuitem");
    await expect(items.length).toBeGreaterThan(0);
    await userEvent.click(items[0] as HTMLElement);
    await expect(args.onAction).toHaveBeenCalledWith(expect.objectContaining({ type: "focus" }));
    for (const tab of canvas.getAllByRole("option")) {
      const box = tab.getBoundingClientRect();
      const row = tab.closest(".cl-bar-tab-row")?.getBoundingClientRect();
      await expect(row !== undefined && box.right <= row.right + 0.5).toBe(true);
    }
  },
};

/** On iPad there are no window controls in the bar. */
export const IPad: Story = {
  args: { device: "ipad", state: initialShell(samplePinned, ["chat", "home"]), onScreen: ["home"] },
  parameters: { sizeClasses: ["ipad"] },
};

/** On iPhone: the current app by name, other open apps as icons, then + and the assistant. */
export const IPhone: Story = {
  args: { device: "iphone", state: initialShell(samplePinned, ["chat", "docs", "home"]), onScreen: ["home"] },
  parameters: { sizeClasses: ["iphone"], playSize: "iphone" },
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("option", { name: "Home (on screen)" })).toBeVisible();
    await expect(canvas.getByRole("option", { name: "Docs (open)" })).toBeVisible();
    await expect(canvas.getByRole("button", { name: "Assistant" })).toBeVisible();
  },
};

/**
 * On iPhone with more apps open than the bar is wide: the tabs scroll, and Open and the
 * assistant keep their place, clear of the bar's top and its far edge.
 */
export const IPhoneManyOpen: Story = {
  args: { device: "iphone", state: initialShell(samplePinned, [...sampleApps.map((app) => app.id), "home"]), onScreen: ["home"] },
  parameters: { sizeClasses: ["iphone"], playSize: "iphone" },
  decorators: [(Story) => <div style={{ inlineSize: "16rem" }}><Story /></div>],
  play: async ({ canvas, canvasElement }) => {
    const bar = canvasElement.querySelector(".cl-bar")?.getBoundingClientRect();
    const ask = canvas.getByRole("button", { name: "Assistant" }).getBoundingClientRect();
    if (bar === undefined) throw new Error("no bar");
    await expect(bar.right - ask.right).toBeGreaterThanOrEqual(8);
    await expect(ask.top - bar.top).toBeGreaterThanOrEqual(3);
    await expect(bar.bottom - ask.bottom).toBeGreaterThanOrEqual(3);
  },
};
