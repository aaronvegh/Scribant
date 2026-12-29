import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { expect, fn, userEvent, within } from "storybook/test";

import { TimeField } from "./TimeField.tsx";

const changed = fn();

const meta = {
  title: "Components/Time field",
  component: TimeField,
  parameters: { surface: "tile" },
  args: { label: "From", value: "22:00", onChange: () => {} },
  render: function Render(args) {
    const [value, setValue] = useState<string | null>(args.value);
    return (
      <TimeField
        {...args}
        value={value}
        onChange={(next) => {
          changed(next);
          setValue(next);
        }}
      />
    );
  },
  beforeEach: () => {
    changed.mockClear();
  },
} satisfies Meta<typeof TimeField>;

export default meta;
type Story = StoryObj<typeof meta>;

/** Hour and minute are typed or stepped with the arrow keys; the value stays `HH:MM`. */
export const Default: Story = {
  play: async ({ canvas }) => {
    const group = canvas.getByRole("group", { name: "From" });
    const hour = within(group).getByRole("spinbutton", { name: /hour/i });
    await userEvent.click(hour);
    await userEvent.keyboard("{ArrowUp}");
    await expect(changed).toHaveBeenLastCalledWith("23:00");
  },
};

/** Disabled. */
export const Disabled: Story = {
  args: { isDisabled: true },
};
