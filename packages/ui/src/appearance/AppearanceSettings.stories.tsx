import { useState, type ReactNode } from "react";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { builtInFamilies, defaultFamily } from "@scribant/tokens";
import { expect, fn, userEvent } from "storybook/test";

import type { AppearanceChoice, Scheme } from "./appearance.ts";
import { AppearanceSettings } from "./AppearanceSettings.tsx";

const changed = fn();

const auto: AppearanceChoice = { theme: "fjord", mode: "auto", density: "comfortable", accent: null };

/** Holds the choice as the app does, so each press shows its result. */
function Demo({ initial, system }: { initial: AppearanceChoice; system: Scheme }): ReactNode {
  const [value, setValue] = useState(initial);
  const props = {
    value,
    onChange: (next: AppearanceChoice) => {
      changed(next);
      setValue(next);
    },
    themes: builtInFamilies,
    system,
    fallback: defaultFamily,
  };
  return <AppearanceSettings {...props} />;
}

const meta = {
  title: "Settings/Appearance",
  component: Demo,
  args: { initial: auto, system: "light" },
  parameters: { surface: "tile", everyMode: true },
  beforeEach: () => {
    changed.mockClear();
  },
} satisfies Meta<typeof Demo>;

export default meta;
type Story = StoryObj<typeof meta>;

/** Following the system by day: the five themes, each pictured in its light mode. */
export const Auto: Story = {
  play: async ({ canvas }) => {
    await expect(canvas.getAllByRole("radio", { name: /^(Fjord|Paper|Plasma|Mac|Classic)$/ })).toHaveLength(5);
    await expect(canvas.getByRole("radio", { name: "Fjord" })).toBeChecked();
    await expect(canvas.getByRole("radio", { name: "Auto" })).toBeChecked();
    await expect(canvas.getByRole("radio", { name: "Teal, the theme’s own" })).toBeChecked();
    await expect(canvas.getByRole("radio", { name: "Comfortable" })).toBeChecked();
    await userEvent.click(canvas.getByRole("radio", { name: "Paper" }));
    await expect(changed).toHaveBeenLastCalledWith({ ...auto, theme: "paper" });
    await expect(canvas.getByRole("radio", { name: "Terracotta, the theme’s own" })).toBeChecked();
  },
};

/** At night the cards picture each theme's dark mode, and the swatches are the dark accents. */
export const AtNight: Story = {
  args: { system: "dark", initial: { ...auto, theme: "plasma" } },
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("radio", { name: "Plasma" })).toBeChecked();
    await expect(canvas.getByRole("radio", { name: "Lime, the theme’s own" })).toBeChecked();
  },
};

/** Dark whatever the system shows: choosing Dark by day turns every card to its dark mode. */
export const ChoosingAMode: Story = {
  args: { initial: { ...auto, theme: "classic" } },
  play: async ({ canvas }) => {
    await userEvent.click(canvas.getByRole("radio", { name: "Dark" }));
    await expect(changed).toHaveBeenLastCalledWith({ ...auto, theme: "classic", mode: "dark" });
    await expect(canvas.getByRole("radio", { name: "Dark" })).toBeChecked();
    await expect(canvas.getByRole("radio", { name: "Classic" })).toBeChecked();
  },
};

/** Choosing an accent puts it on every card; choosing the shown theme's own again takes it off. */
export const ChoosingAnAccent: Story = {
  args: { initial: { ...auto, theme: "mac", mode: "light" } },
  play: async ({ canvas }) => {
    const mac = { ...auto, theme: "mac", mode: "light" };
    await userEvent.click(canvas.getByRole("radio", { name: "Violet" }));
    await expect(changed).toHaveBeenLastCalledWith({ ...mac, accent: "violet" });
    await expect(canvas.getByRole("radio", { name: "Violet" })).toBeChecked();
    await userEvent.click(canvas.getByRole("radio", { name: "Blue, the theme’s own" }));
    await expect(changed).toHaveBeenLastCalledWith({ ...mac, accent: null });
    await userEvent.click(canvas.getByRole("radio", { name: "Violet" }));
  },
};

export const Compact: Story = {
  args: { initial: { ...auto, density: "compact" } },
  play: async ({ canvas }) => {
    await userEvent.click(canvas.getByRole("radio", { name: "Comfortable" }));
    await expect(changed).toHaveBeenLastCalledWith(auto);
  },
};

/** The arrow keys move between the accents, and choose as they go. */
export const Keyboard: Story = {
  play: async ({ canvas }) => {
    canvas.getByRole("radio", { name: "Teal, the theme’s own" }).focus();
    await userEvent.keyboard("{ArrowRight}");
    await expect(canvas.getByRole("radio", { name: "Blue" })).toHaveFocus();
    await expect(changed).toHaveBeenLastCalledWith({ ...auto, accent: "blue" });
  },
};
