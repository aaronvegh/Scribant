import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { expect, userEvent, within } from "storybook/test";

import { DateField } from "./DateTimeField.tsx";

const meta = {
  title: "Components/Date field",
  component: DateField,
  parameters: { surface: "tile" },
  args: { label: "Due", value: "2026-12-04", onChange: () => {} },
  render: function Render(args) {
    const [value, setValue] = useState<string | null>(args.value);
    return (
      <>
        <DateField {...args} value={value} onChange={setValue} />
        <output data-testid="value">{value ?? "none"}</output>
      </>
    );
  },
} satisfies Meta<typeof DateField>;

export default meta;
type Story = StoryObj<typeof meta>;

/** A day alone, with no time; each part is typed or stepped with the arrow keys. */
export const Default: Story = {
  play: async ({ canvas }) => {
    const group = canvas.getByRole("group", { name: "Due" });
    const dayPart = within(group).getByRole("spinbutton", { name: /day/i });
    await userEvent.click(dayPart);
    await userEvent.keyboard("{ArrowUp}");
    await expect(canvas.getByTestId("value")).toHaveTextContent("2026-12-05");
  },
};

/** Empty, until a day is chosen. */
export const Empty: Story = {
  args: { value: null },
};
