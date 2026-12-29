import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState, type ReactNode } from "react";
import { expect, fn, userEvent, within } from "storybook/test";

import { withChat } from "../chat/fixtures.tsx";
import { recent } from "../search/fixtures.ts";
import { matches, placeName, placeOf } from "./fixtures.ts";
import { QuickSwitcher, type QuickSwitcherProps } from "./QuickSwitcher.tsx";

/** The switcher as the bar's popover holds it, with its words kept here. */
function Demo({ text: initial, ...props }: QuickSwitcherProps): ReactNode {
  const [text, setText] = useState(initial);
  return (
    <div className="cl-switcher-popover">
      <QuickSwitcher
        {...props}
        text={text}
        onText={(next) => {
          setText(next);
          props.onText(next);
        }}
      />
    </div>
  );
}

const meta = {
  title: "Search/Quick switcher",
  component: Demo,
  decorators: [withChat],
  args: {
    text: "pla",
    onText: fn(),
    items: matches,
    recent,
    placeOf,
    placeName,
    onOpen: fn(),
    onRecent: fn(),
    onSearch: fn(),
  },
} satisfies Meta<typeof Demo>;

export default meta;
type Story = StoryObj<typeof meta>;

/** What "pla" matches: channels with their space, a person, a saved search, mail, a direct conversation; then search everything. */
export const Matches: Story = {
  play: async ({ canvas }) => {
    const list = canvas.getByRole("listbox", { name: "Matches" });
    await expect(within(list).getAllByRole("option")).toHaveLength(7);
    await expect(within(list).getByRole("option", { name: /^#platform-dev\s*Engineering$/ })).toBeInTheDocument();
    await expect(within(list).getByRole("option", { name: "Search everything for “pla”" })).toBeInTheDocument();
  },
};

/** Nothing typed: recent searches, then Search. */
export const Recent: Story = {
  args: { text: "" },
  play: async ({ canvas }) => {
    const list = canvas.getByRole("listbox", { name: "Matches" });
    await expect(within(list).getByRole("option", { name: "harbour" })).toBeInTheDocument();
    await expect(within(list).getByRole("option", { name: "from Jonas Weber · Has attachments" })).toBeInTheDocument();
    await expect(within(list).getByRole("option", { name: "Open Search" })).toBeInTheDocument();
  },
};

/** The core is still looking: the last row says so, and is the default until matches come. */
export const Finding: Story = {
  args: { items: null },
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("progressbar", { name: "Finding more" })).toBeInTheDocument();
  },
};

/** Focus stays in the field. Return opens the first match, the default; the arrows mark another. */
export const Keyboard: Story = {
  parameters: { screenshots: false },
  play: async ({ canvas, args }) => {
    const field = canvas.getByRole("searchbox", { name: "Go to or search" });
    await expect(field).toHaveFocus();
    await userEvent.type(field, "t");
    await expect(args.onText).toHaveBeenLastCalledWith("plat");
    await userEvent.keyboard("{Enter}");
    await expect(args.onOpen).toHaveBeenLastCalledWith(expect.objectContaining({ name: "platform-dev" }));
    await userEvent.keyboard("{ArrowDown}{ArrowDown}{Enter}");
    await expect(args.onOpen).toHaveBeenLastCalledWith(expect.objectContaining({ name: "platform-alerts" }));
    await expect(field).toHaveFocus();
    await userEvent.click(canvas.getByRole("option", { name: "Search everything for “plat”" }));
    await expect(args.onSearch).toHaveBeenCalledWith("plat");
  },
};

/** A recent search is chosen to run it again. */
export const ChooseRecent: Story = {
  args: { text: "" },
  parameters: { screenshots: false },
  play: async ({ canvas, args }) => {
    await userEvent.click(canvas.getByRole("option", { name: "harbour" }));
    await expect(args.onRecent).toHaveBeenCalledWith(expect.objectContaining({ text: "harbour" }));
  },
};
