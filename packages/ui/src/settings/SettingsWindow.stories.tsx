import { useState, type ReactNode } from "react";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { builtInFamilies, defaultFamily } from "@scribant/tokens";
import { Bell, Palette } from "lucide-react";
import { expect, userEvent } from "storybook/test";

import { AppearanceSettings } from "../appearance/AppearanceSettings.tsx";
import type { AppearanceChoice } from "../appearance/appearance.ts";
import { SettingsWindow } from "./SettingsWindow.tsx";

const initial: AppearanceChoice = { theme: "fjord", mode: "auto", density: "comfortable", accent: null };

/** The window as the app fills it, with a second section to show moving between them. */
function Demo({ withSecond }: { withSecond: boolean }): ReactNode {
  const [section, setSection] = useState("appearance");
  const [choice, setChoice] = useState(initial);
  const appearance = {
    id: "appearance",
    label: "Appearance",
    icon: Palette,
    content: <AppearanceSettings value={choice} onChange={setChoice} themes={builtInFamilies} system="light" fallback={defaultFamily} />,
  };
  const second = { id: "notifications", label: "Notifications", icon: Bell, content: <p>Quiet hours and alerts.</p> };
  return <SettingsWindow sections={withSecond ? [appearance, second] : [appearance]} selected={section} onSelect={setSection} />;
}

const meta = {
  title: "Settings/Window",
  component: Demo,
  args: { withSecond: false },
  parameters: { frame: false },
} satisfies Meta<typeof Demo>;

export default meta;
type Story = StoryObj<typeof meta>;

/** As it is now: Appearance its only section. */
export const Appearance: Story = {
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("tablist", { name: "Settings sections" })).toBeVisible();
    await expect(canvas.getByRole("tab", { name: "Appearance" })).toHaveAttribute("aria-selected", "true");
    await expect(canvas.getByRole("heading", { level: 1, name: "Appearance" })).toBeVisible();
  },
};

/** The arrow keys move between sections, and each shows under its own name. */
export const MovingBetweenSections: Story = {
  args: { withSecond: true },
  play: async ({ canvas }) => {
    await userEvent.click(canvas.getByRole("tab", { name: "Appearance" }));
    await userEvent.keyboard("{ArrowDown}");
    await expect(canvas.getByRole("tab", { name: "Notifications" })).toHaveFocus();
    await expect(canvas.getByRole("heading", { level: 1, name: "Notifications" })).toBeVisible();
  },
};
