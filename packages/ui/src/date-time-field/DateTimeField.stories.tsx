import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { expect, userEvent, within } from "storybook/test";

import { DateTimeField } from "./DateTimeField.tsx";

const meta = {
  title: "Components/Date and time field",
  component: DateTimeField,
  parameters: { surface: "tile" },
  args: { label: "Date and time", value: new Date(2026, 10, 19, 9, 0), onChange: () => {} },
  render: function Render(args) {
    const [value, setValue] = useState<Date | null>(args.value);
    return <DateTimeField {...args} value={value} onChange={setValue} />;
  },
} satisfies Meta<typeof DateTimeField>;

export default meta;
type Story = StoryObj<typeof meta>;

/** Each part is typed or stepped with the arrow keys. */
export const Default: Story = {
  play: async ({ canvas }) => {
    const group = canvas.getByRole("group", { name: "Date and time" });
    const hour = within(group).getByRole("spinbutton", { name: /hour/i });
    await userEvent.click(hour);
    await userEvent.keyboard("{ArrowUp}");
    await expect(hour).toHaveAttribute("aria-valuenow", "10");
  },
};

/** The calendar, from the button. */
export const Calendar: Story = {
  parameters: { overlay: true },
  play: async ({ canvas }) => {
    await userEvent.click(canvas.getByRole("button", { name: /Choose a date/ }));
    const calendar = await within(document.body).findByRole("application");
    await expect(within(calendar).getByRole("grid")).toBeInTheDocument();
  },
};

/** Past the limit, it says why. */
export const Invalid: Story = {
  args: { isInvalid: true, errorMessage: "Choose a time from now to a year ahead." },
  play: async ({ canvas }) => {
    await expect(canvas.getByText("Choose a time from now to a year ahead.")).toBeInTheDocument();
  },
};
