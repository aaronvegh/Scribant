import { GLYPH_COLORS } from "@scribant/tokens";
import { LayoutGrid } from "lucide-react";
import type { Meta, StoryObj } from "@storybook/react-vite";

import { sampleApps } from "../shell/fixtures.tsx";
import { AppGlyph } from "./AppGlyph.tsx";

const meta = {
  title: "Components/App glyph",
  component: AppGlyph,
  args: { icon: LayoutGrid, color: "pink" },
} satisfies Meta<typeof AppGlyph>;

export default meta;
type Story = StoryObj<typeof meta>;

/** Every glyph colour; they are the same in every theme. */
export const Colors: Story = {
  render: (args) => (
    <div style={{ display: "flex", flexWrap: "wrap", gap: "1em" }}>
      {GLYPH_COLORS.map((color) => (
        <AppGlyph key={color} {...args} color={color} size="large" />
      ))}
    </div>
  ),
};

/** The sizes, with the sample apps' glyphs. */
export const Sizes: Story = {
  render: () => (
    <div style={{ display: "grid", gap: "1em" }}>
      {(["small", "medium", "large"] as const).map((size) => (
        <div key={size} style={{ display: "flex", flexWrap: "wrap", alignItems: "center", gap: "0.6em" }}>
          {sampleApps.map((app) => (
            <AppGlyph key={app.id} icon={app.icon} color={app.color} size={size} />
          ))}
        </div>
      ))}
    </div>
  ),
};
