import type { GlyphColor } from "@scribant/tokens";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent, within } from "storybook/test";

import { Avatar } from "../avatar/Avatar.tsx";
import { Option } from "../option-list/OptionList.tsx";
import { ComboBox } from "./ComboBox.tsx";

interface Person {
  readonly id: string;
  readonly name: string;
  readonly role: string;
  readonly color: GlyphColor;
}

const people: readonly Person[] = [
  { id: "sam", name: "Sam Ortiz", role: "Engineering lead", color: "blue" },
  { id: "jonas", name: "Jonas Weber", role: "Platform", color: "teal" },
  { id: "priya", name: "Priya Raman", role: "Design", color: "violet" },
  { id: "jamal", name: "Jamal Okafor", role: "Support", color: "orange" },
  { id: "lena", name: "Lena Fischer", role: "Platform", color: "green" },
];

const meta: Meta<typeof ComboBox<Person>> = {
  title: "Components/ComboBox",
  component: ComboBox<Person>,
  args: {
    label: "Assignee",
    placeholder: "Search people",
    defaultItems: people,
    onSelectionChange: fn(),
    children: (person: Person) => (
      <Option id={person.id} description={person.role} leading={<Avatar name={person.name} color={person.color} size="small" decorative />}>
        {person.name}
      </Option>
    ),
  },
  decorators: [
    (Story) => (
      <div style={{ maxInlineSize: "22em" }}>
        <Story />
      </div>
    ),
  ],
};

export default meta;
type Story = StoryObj<typeof meta>;

export const Empty: Story = {};

export const Chosen: Story = {
  args: { defaultSelectedKey: "priya" },
};

/** Typing narrows the list to matching people: the base of the principal picker (spec 7.5). */
export const Filtering: Story = {
  parameters: { overlay: true },
  play: async ({ canvas }) => {
    await userEvent.type(canvas.getByRole("combobox", { name: "Assignee" }), "ja");
    const list = within(document.body).getByRole("listbox");
    const options = within(list).getAllByRole("option");
    await expect(options).toHaveLength(1);
    // The hidden comma is a separate box, so the computed name has a space before it; it is
    // spoken the same.
    await expect(options[0]).toHaveAccessibleName(/^Jamal Okafor ?, Support$/);
  },
};

/** Arrow keys move through the list, Enter chooses, and the field shows the name. */
export const Chooses: Story = {
  parameters: { screenshots: false },
  play: async ({ args, canvas }) => {
    const field = canvas.getByRole("combobox", { name: "Assignee" });
    await userEvent.type(field, "jo");
    await userEvent.keyboard("{ArrowDown}{Enter}");
    await expect(field).toHaveValue("Jonas Weber");
    await expect(args.onSelectionChange).toHaveBeenLastCalledWith("jonas");
  },
};

/** The button opens the whole list. */
export const Open: Story = {
  parameters: { overlay: true },
  play: async ({ canvas }) => {
    await userEvent.click(canvas.getByRole("button", { name: /Assignee/ }));
    await expect(within(within(document.body).getByRole("listbox")).getAllByRole("option")).toHaveLength(people.length);
  },
};

export const Invalid: Story = {
  args: { isInvalid: true, errorMessage: "Choose someone in this space." },
};
