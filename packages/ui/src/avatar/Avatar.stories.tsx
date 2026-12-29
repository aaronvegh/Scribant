import { GLYPH_COLORS } from "@scribant/tokens";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect } from "storybook/test";

import { Avatar } from "./Avatar.tsx";

const people = ["Sam Ortiz", "Jonas Weber", "Maya Chen", "Priya Nair", "Lena Marsh", "Ola", "Tom Ito", "Ana Rey"];

const meta = {
  title: "Components/Avatar",
  component: Avatar,
  args: { name: "Sam Ortiz", color: "blue" },
} satisfies Meta<typeof Avatar>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Default: Story = {
  play: async ({ canvas }) => {
    // Named by its label; the initials are drawn, not written, so they are never read.
    const avatar = canvas.getByRole("img", { name: "Sam Ortiz" });
    await expect(avatar).toHaveAttribute("data-initials", "SO");
    await expect(avatar).toHaveTextContent("");
    await expect(getComputedStyle(avatar, "::before").content).toBe('"SO"');
  },
};

/** Initials on every glyph colour, in both sizes. */
export const Colors: Story = {
  render: () => (
    <div style={{ display: "grid", gap: "1em" }}>
      {(["small", "medium"] as const).map((size) => (
        <div key={size} style={{ display: "flex", flexWrap: "wrap", gap: "0.6em" }}>
          {GLYPH_COLORS.map((color, index) => (
            <Avatar key={color} name={people[index] ?? color} color={color} size={size} />
          ))}
        </div>
      ))}
    </div>
  ),
};
