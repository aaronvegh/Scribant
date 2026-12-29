import { getSchema, type JSONContent } from "@tiptap/core";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { Paperclip } from "lucide-react";
import { expect, fn, userEvent, waitFor, within } from "storybook/test";

import { Button } from "../button/Button.tsx";
import { Tooltip } from "../tooltip/Tooltip.tsx";
import { Composer, type MentionCandidate } from "./Composer.tsx";
import { sendable } from "./count.ts";
import { ADA, DESIGNERS, DOCUMENTS } from "./fixtures.ts";
import { richTextExtensions } from "./schema.ts";

/** A fixture by name; a name that is not one fails the story. */
function fixture(name: string): JSONContent {
  const doc = DOCUMENTS[name];
  if (doc === undefined) throw new Error(`no fixture ${name}`);
  return doc;
}

const schema = getSchema(richTextExtensions());

/** A fixture in canonical form, as the editor sends it and the validator accepts it. */
const canonical = (doc: JSONContent): unknown => schema.nodeFromJSON(doc).toJSON();

/**
 * The key ProseMirror reads as "Mod": ⌘ on Apple platforms, and Control in the Linux container
 * the story tests run in.
 */
const MOD = /Mac|iPhone|iPad/.test(navigator.platform) ? "Meta" : "Control";

const PEOPLE: readonly MentionCandidate[] = [
  { kind: "user", id: ADA, label: "Ada", detail: "Platform lead" },
  { kind: "user", id: "019a0000-0000-7000-8000-000000000005", label: "Adrian", detail: "Designer" },
  { kind: "group", id: DESIGNERS, label: "designers", detail: "6 members" },
  { kind: "here", id: null, label: "here", detail: "Everyone online in the channel" },
];

const mentions = (query: string) => PEOPLE.filter((p) => p.label.toLowerCase().startsWith(query.toLowerCase()));

const attach = (
  <Tooltip content="Attach">
    <Button variant="quiet" icon={Paperclip} aria-label="Attach" />
  </Tooltip>
);

const meta = {
  title: "Components/Composer",
  component: Composer,
  args: {
    placeholder: "Message #platform-dev",
    sendKey: "enter",
    onSend: fn(),
    mentions,
    actions: attach,
  },
  parameters: { surface: "tile" },
} satisfies Meta<typeof Composer>;

export default meta;
type Story = StoryObj<typeof meta>;

type Sent = ReturnType<typeof fn<(doc: JSONContent) => boolean | void>>;
const sent = (onSend: unknown): Sent => onSend as Sent;

const textbox = (canvas: ReturnType<typeof within>) => canvas.getByRole("textbox", { name: "Message #platform-dev" });

/** Empty, as Chat shows it: the placeholder, Attach, the "Aa" toggle and Send, off until there is text. */
export const Empty: Story = {
  play: async ({ canvas }) => {
    await expect(textbox(canvas)).toHaveAttribute("aria-multiline", "true");
    await expect(canvas.getByRole("button", { name: "Send" })).toBeDisabled();
    await expect(canvas.getByRole("button", { name: "Formatting" })).toHaveAttribute("aria-pressed", "false");
  },
};

/** In Chat, Enter sends and the composer empties; Shift+Enter breaks the line first. */
export const EnterSends: Story = {
  parameters: { screenshots: false },
  play: async ({ args, canvas }) => {
    await userEvent.click(textbox(canvas));
    await userEvent.keyboard("line one{Shift>}{Enter}{/Shift}line two{Enter}");
    await expect(sent(args.onSend).mock.lastCall?.[0]).toEqual(canonical(fixture("hard break")));
    await waitFor(() => expect(canvas.getByRole("button", { name: "Send" })).toBeDisabled());
    await expect(textbox(canvas)).toHaveTextContent("");
  },
};

/** In a list, Enter goes on to the next item, as in documents, rather than sending. */
export const EnterContinuesAList: Story = {
  parameters: { screenshots: false },
  play: async ({ args, canvas }) => {
    await userEvent.click(textbox(canvas));
    await userEvent.keyboard("1. first{Enter}second");
    await expect(sent(args.onSend)).not.toHaveBeenCalled();
    await userEvent.keyboard(`{${MOD}>}{Enter}{/${MOD}}`);
    await expect(sent(args.onSend).mock.lastCall?.[0]).toEqual(canonical(fixture("ordered list")));
  },
};

/** In Mail, Enter is a new paragraph and ⌘Enter sends. */
export const ModEnterSends: Story = {
  args: { sendKey: "modEnter", placeholder: "Message #platform-dev" },
  parameters: { screenshots: false },
  play: async ({ args, canvas }) => {
    await userEvent.click(textbox(canvas));
    await userEvent.keyboard("First.{Enter}Second.");
    await expect(sent(args.onSend)).not.toHaveBeenCalled();
    await userEvent.keyboard(`{${MOD}>}{Enter}{/${MOD}}`);
    await expect(sent(args.onSend).mock.lastCall?.[0]).toEqual(canonical(fixture("two paragraphs")));
  },
};

/** Markdown as people type it becomes formatting: a heading, a quote, a rule, a code block. */
export const MarkdownShortcuts: Story = {
  args: { sendKey: "modEnter" },
  parameters: { screenshots: false },
  play: async ({ args, canvas }) => {
    await userEvent.click(textbox(canvas));
    await userEvent.keyboard("> quoted");
    await userEvent.keyboard(`{${MOD}>}{Enter}{/${MOD}}`);
    await expect(sent(args.onSend).mock.lastCall?.[0]).toEqual(canonical({ type: "doc", content: [{ type: "blockquote", content: [{ type: "paragraph", content: [{ type: "text", text: "quoted" }] }] }] }));
    await userEvent.keyboard("```rust ");
    await userEvent.keyboard("fn main() {{}");
    await userEvent.keyboard(`{${MOD}>}{Enter}{/${MOD}}`);
    await expect(sent(args.onSend).mock.lastCall?.[0]).toEqual(canonical(fixture("code block with language")));
  },
};

/** "@" offers people and groups whose names start with what follows; the arrow keys move through them. */
export const Mentioning: Story = {
  parameters: { overlay: true },
  play: async ({ canvas }) => {
    await userEvent.click(textbox(canvas));
    await userEvent.keyboard("Ask @ad");
    const list = await within(document.body).findByRole("listbox", { name: "People and groups" });
    await expect(within(list).getAllByRole("option")).toHaveLength(2);
    await expect(document.activeElement).toHaveAttribute("role", "combobox");
    await expect(document.activeElement).toHaveAttribute("aria-activedescendant", within(list).getByRole("option", { name: /Ada/ }).id);
    await userEvent.keyboard("{ArrowDown}");
    await expect(within(list).getByRole("option", { name: /Adrian/ })).toHaveAttribute("aria-selected", "true");
  },
};

/** Enter chooses the mention rather than sending, and the text box is a text box again. */
export const MentionChosen: Story = {
  parameters: { screenshots: false },
  play: async ({ args, canvas }) => {
    await userEvent.click(textbox(canvas));
    await userEvent.keyboard("Ask @ad");
    await within(document.body).findByRole("listbox", { name: "People and groups" });
    await userEvent.keyboard("{Enter}");
    await waitFor(() => expect(within(document.body).queryByRole("listbox")).toBeNull());
    await expect(sent(args.onSend)).not.toHaveBeenCalled();
    await expect(canvas.getByText("@Ada")).toHaveAttribute("data-id", ADA);
    await expect(textbox(canvas)).not.toHaveAttribute("aria-expanded");
    await expect(textbox(canvas)).toHaveAttribute("aria-multiline", "true");
  },
};

/** The "Aa" toggle shows the formatting bar, its buttons showing what the caret's text has. */
export const Formatting: Story = {
  args: { initialContent: fixture("every mark") },
  play: async ({ canvas }) => {
    await userEvent.click(canvas.getByRole("button", { name: "Formatting" }));
    const bar = canvas.getByRole("toolbar", { name: "Formatting" });
    await userEvent.click(await canvas.findByText("bold"));
    await waitFor(() => expect(within(bar).getByRole("button", { name: "Bold" })).toHaveAttribute("aria-pressed", "true"));
  },
};

/** Selecting text shows the small bar above it: bold, italic, code and link. */
export const SelectionBar: Story = {
  args: { initialContent: fixture("plain") },
  parameters: { overlay: true },
  play: async ({ canvas }) => {
    // The sentence is selected directly: a triple-click selects it only when the clicks land
    // quickly enough, which a busy machine does not promise.
    const sentence = (await canvas.findByText("Ship it on Monday.")).firstChild;
    if (sentence === null) throw new Error("no text");
    await userEvent.click(textbox(canvas));
    const range = document.createRange();
    range.selectNodeContents(sentence);
    document.getSelection()?.removeAllRanges();
    document.getSelection()?.addRange(range);
    const bold = await within(document.body).findByRole("button", { name: "Bold" });
    await userEvent.click(bold);
    await waitFor(() => expect(canvas.getByText("Ship it on Monday.").closest("strong")).not.toBeNull());
  },
};

/** A link is checked as the validator checks it: `javascript:` is refused, with the reason. */
export const LinkRefused: Story = {
  args: { onChange: fn() },
  play: async ({ args, canvas }) => {
    await userEvent.click(textbox(canvas));
    await userEvent.keyboard("Read the notes");
    // Simulated arrow keys do not move a selection in editable text, so select "notes" directly.
    const words = within(textbox(canvas)).getByText("Read the notes").firstChild;
    if (words === null) throw new Error("no text");
    const range = document.createRange();
    range.setStart(words, "Read the ".length);
    range.setEnd(words, "Read the notes".length);
    document.getSelection()?.removeAllRanges();
    document.getSelection()?.addRange(range);
    await within(document.body).findByRole("button", { name: "Bold" });
    await userEvent.keyboard(`{Shift>}{${MOD}>}u{/${MOD}}{/Shift}`);
    const address = await canvas.findByRole("textbox", { name: "Link address" });
    await userEvent.type(address, "javascript:alert(1){Enter}");
    await expect(address).toHaveAttribute("aria-invalid", "true");
    await userEvent.clear(address);
    await userEvent.type(address, "https://scribant.app{Enter}");
    await waitFor(() => expect(canvas.queryByRole("textbox", { name: "Link address" })).toBeNull());
    await expect(canvas.getByRole("link", { name: "notes" })).toHaveAttribute("href", "https://scribant.app");
    await userEvent.keyboard("{ArrowRight} today");
    await expect(textbox(canvas)).toHaveTextContent("Read the notes today");
    // The draft, as `onChange` gives it, with the editor's empty paragraph at its end.
    const draft = sent(args.onChange).mock.lastCall?.[0];
    await expect(draft === undefined ? undefined : sendable(draft)).toEqual(
      canonical({
        type: "doc",
        content: [
          {
            type: "paragraph",
            content: [
              { type: "text", text: "Read the " },
              { type: "text", text: "notes", marks: [{ type: "link", attrs: { href: "https://scribant.app" } }] },
              { type: "text", text: " today" },
            ],
          },
        ],
      }),
    );
  },
};

/** Near the cap the count shows; past it, Send is off and the composer says how far over. */
export const TooLong: Story = {
  args: { max: 20, initialContent: { type: "doc", content: [{ type: "paragraph", content: [{ type: "text", text: "This is far too long to send." }] }] } },
  play: async ({ canvas }) => {
    await expect(await canvas.findByText("10 characters too long")).toBeVisible();
    await expect(canvas.getByRole("button", { name: "Send" })).toBeDisabled();
  },
};

/** Off while there is no connection, or no right to post. */
export const Disabled: Story = {
  args: { isDisabled: true, initialContent: fixture("plain") },
  play: async ({ canvas }) => {
    await expect(textbox(canvas)).toHaveAttribute("contenteditable", "false");
    await expect(canvas.getByRole("button", { name: "Send" })).toBeDisabled();
  },
};
