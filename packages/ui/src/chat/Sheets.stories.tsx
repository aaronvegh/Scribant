import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent, within } from "storybook/test";

import { ChannelDetailsSheet } from "./ChannelDetails.tsx";
import { at, JONAS, LENA, MAYA, people, platformDev, SAM, withChat } from "./fixtures.tsx";
import { LinkPreviewCard } from "./LinkPreview.tsx";
import { NewChannelSheet } from "./NewChannel.tsx";
import { NewMessageSheet } from "./NewMessage.tsx";
import { WhenDialog } from "./WhenDialog.tsx";

const meta = {
  title: "Chat/Sheets",
  decorators: [withChat],
  parameters: { overlay: true },
} satisfies Meta;

export default meta;
type Story = StoryObj<typeof meta>;

const levelChanged = fn();

const spaces = [
  { id: "s1", name: "Platform" },
  { id: "s2", name: "Website" },
];

/** A new channel: its space, name, kind (fixed once made) and topic. */
export const NewChannel: Story = {
  render: () => <NewChannelSheet isOpen onOpenChange={fn()} spaces={spaces} onCreate={fn()} onNewSpace={() => Promise.resolve("s3")} />,
  play: async () => {
    const sheet = within(document.body).getByRole("dialog", { name: "New channel" });
    const create = within(sheet).getByRole("button", { name: "Create" });
    await expect(create).toBeDisabled();
    await userEvent.type(within(sheet).getByRole("textbox", { name: "Name" }), "launch");
    await userEvent.click(within(sheet).getByRole("radio", { name: /Private/ }));
    await expect(create).toBeEnabled();
  },
};

/** No space yet: a space is made first, open by default, and chosen for the channel. */
export const NewChannelMakingASpace: Story = {
  render: () => <NewChannelSheet isOpen onOpenChange={fn()} spaces={[]} onCreate={fn()} onNewSpace={() => Promise.resolve("s3")} />,
  play: async () => {
    const body = within(document.body);
    await userEvent.click(within(body.getByRole("dialog", { name: "New channel" })).getByRole("button", { name: "New space…" }));
    const sheet = body.getByRole("dialog", { name: "New space" });
    await expect(within(sheet).getByRole("radio", { name: /Open/ })).toBeChecked();
    const create = within(sheet).getByRole("button", { name: "Create space" });
    await expect(create).toBeDisabled();
    await userEvent.type(within(sheet).getByRole("textbox", { name: "Name" }), "Design");
    await userEvent.click(create);
    // Back to the channel, in the new space.
    const channel = body.getByRole("dialog", { name: "New channel" });
    await expect(within(channel).getByRole("button", { name: /Design/ })).toBeInTheDocument();
  },
};

/** The New space form, filled in, as it looks before it is made. */
export const NewSpaceForm: Story = {
  render: () => <NewChannelSheet isOpen onOpenChange={fn()} spaces={spaces} onCreate={fn()} onNewSpace={() => Promise.resolve("s3")} />,
  play: async () => {
    const body = within(document.body);
    await userEvent.click(within(body.getByRole("dialog", { name: "New channel" })).getByRole("button", { name: "New space…" }));
    const sheet = body.getByRole("dialog", { name: "New space" });
    await userEvent.type(within(sheet).getByRole("textbox", { name: "Name" }), "Design");
    await userEvent.click(within(sheet).getByRole("radio", { name: /Restricted/ }));
    await expect(within(sheet).getByRole("button", { name: "Create space" })).toBeEnabled();
  },
};

/** A new message: choose people. */
export const NewMessage: Story = {
  render: () => <NewMessageSheet isOpen onOpenChange={fn()} people={people} onOpen={fn()} />,
  play: async () => {
    const sheet = within(document.body).getByRole("dialog", { name: "New message" });
    await userEvent.click(within(sheet).getByRole("option", { name: "Maya Chen" }));
    await userEvent.click(within(sheet).getByRole("option", { name: "Priya Nair" }));
    await expect(within(sheet).getByText("2 people chosen")).toBeInTheDocument();
    // The user is not offered.
    await expect(within(sheet).queryByRole("option", { name: "Sam Ortiz" })).toBeNull();
  },
};

/** A private channel's details, for someone who manages it. */
export const ChannelDetails: Story = {
  render: () => (
    <ChannelDetailsSheet
      isOpen
      onOpenChange={fn()}
      conversation={{ ...platformDev, kind: "private" }}
      description="Where the platform team works."
      mentionAll={false}
      members={[SAM, JONAS, MAYA]}
      canEdit
      canShare
      addable={people}
      onSave={fn()}
      onArchive={fn()}
      onLeave={fn()}
      onAdd={fn()}
      onRemove={fn()}
      notifications={{ level: null, inherited: "mentions", onLevel: levelChanged }}
    />
  ),
  play: async () => {
    const body = within(document.body);
    const sheet = body.getByRole("dialog", { name: "#platform-dev" });
    await expect(within(sheet).getByText("Sam Ortiz (you)")).toBeInTheDocument();
    await expect(within(sheet).getByRole("button", { name: "Remove Jonas Weber" })).toBeInTheDocument();
    await expect(within(sheet).getByRole("button", { name: "Save changes" })).toBeDisabled();
    // It follows the level above, which it names; choosing its own says so (decision 0078).
    const level = within(sheet).getByRole("button", { name: /^As set above: Mentions and direct messages/ });
    await userEvent.click(level);
    await userEvent.click(body.getByRole("option", { name: "Nothing" }));
    await expect(levelChanged).toHaveBeenLastCalledWith("nothing");
  },
};

/** An announcement channel's posters, for someone who may name them but not change the channel. */
export const AnnouncementDetails: Story = {
  render: () => (
    <ChannelDetailsSheet
      isOpen
      onOpenChange={fn()}
      conversation={{ ...platformDev, name: "announcements", kind: "announcement", topic: "News for everyone" }}
      description={null}
      mentionAll={false}
      members={[SAM, JONAS, MAYA, LENA]}
      posters={[JONAS]}
      canEdit={false}
      canShare
      addable={people}
      onSave={fn()}
      onArchive={fn()}
      onLeave={fn()}
      onAdd={fn()}
      onRemove={fn()}
    />
  ),
  play: async () => {
    const sheet = within(document.body).getByRole("dialog", { name: "#announcements" });
    await expect(within(sheet).getByText("1 poster")).toBeInTheDocument();
    await expect(within(sheet).getByRole("button", { name: "Stop Jonas Weber posting" })).toBeInTheDocument();
    await expect(within(sheet).getByRole("combobox", { name: "Name a poster" })).toBeInTheDocument();
    // Without `edit`, the channel's own fields are read-only and it cannot be archived.
    await expect(within(sheet).getByRole("textbox", { name: "Name" })).toHaveAttribute("readonly");
    await expect(within(sheet).queryByRole("button", { name: "Archive" })).toBeNull();
  },
};

const onLeave = fn();

/** Leaving a private channel gives up the place, so it is asked first (decision 0062). */
export const LeavingAPrivateChannel: Story = {
  render: () => (
    <ChannelDetailsSheet
      isOpen
      onOpenChange={fn()}
      conversation={{ ...platformDev, kind: "private" }}
      description={null}
      mentionAll={false}
      members={[SAM, JONAS, MAYA]}
      canEdit={false}
      canShare={false}
      onSave={fn()}
      onArchive={fn()}
      onLeave={onLeave}
      onAdd={fn()}
      onRemove={fn()}
    />
  ),
  play: async () => {
    const body = within(document.body);
    const sheet = body.getByRole("dialog", { name: "#platform-dev" });
    await userEvent.click(within(sheet).getByRole("button", { name: "Leave" }));
    const ask = body.getByRole("alertdialog", { name: "Leave this private channel?" });
    await expect(within(ask).getByText(/lose access/)).toBeInTheDocument();
    await expect(onLeave).not.toHaveBeenCalled();
  },
};

/** The org's #home: everyone is in it, so it is neither left nor archived, even by its owner. */
export const HomeDetails: Story = {
  render: () => (
    <ChannelDetailsSheet
      isOpen
      onOpenChange={fn()}
      conversation={{ ...platformDev, name: "home", topic: null, spaceName: "Acme" }}
      description={null}
      mentionAll={false}
      members={[SAM, JONAS, MAYA, LENA]}
      canEdit
      canShare
      home
      onSave={fn()}
      onArchive={fn()}
      onLeave={fn()}
      onAdd={fn()}
      onRemove={fn()}
    />
  ),
  play: async () => {
    const sheet = within(document.body).getByRole("dialog", { name: "#home" });
    await expect(within(sheet).getByText(/Everyone in the org is in this channel/)).toBeInTheDocument();
    await expect(within(sheet).queryByRole("button", { name: "Leave" })).toBeNull();
    await expect(within(sheet).queryByRole("button", { name: "Archive" })).toBeNull();
    // Its name and topic can still be changed.
    await expect(within(sheet).getByRole("textbox", { name: "Name" })).not.toHaveAttribute("readonly");
  },
};

/** A direct conversation's people, who are fixed. */
export const DirectDetails: Story = {
  render: () => (
    <ChannelDetailsSheet
      isOpen
      onOpenChange={fn()}
      conversation={{ ...platformDev, kind: "direct", name: null, topic: null, spaceName: null, participants: [LENA, MAYA] }}
      description={null}
      mentionAll={false}
      members={[]}
      canEdit={false}
      canShare={false}
      onSave={fn()}
      onArchive={fn()}
      onLeave={fn()}
      onAdd={fn()}
      onRemove={fn()}
    />
  ),
  play: async () => {
    const sheet = within(document.body).getByRole("dialog");
    await expect(within(sheet).getByText("3 people")).toBeInTheDocument();
    await expect(within(sheet).queryByRole("button", { name: "Leave" })).toBeNull();
  },
};

/** A chosen time, at most a year ahead. */
export const ChooseATime: Story = {
  render: () => (
    <WhenDialog title="Send later" confirm="Schedule" isOpen onOpenChange={fn()} initial={new Date(at(9, 0, 1))} now={new Date(2026, 10, 18, 14, 6)} onChoose={fn()} />
  ),
  play: async () => {
    const dialog = within(document.body).getByRole("alertdialog", { name: "Send later" });
    await expect(within(dialog).getByRole("button", { name: "Schedule" })).toBeEnabled();
  },
};

/** Link previews: something in Scribant, and a page outside. */
export const LinkPreviews: Story = {
  parameters: { overlay: false, surface: "tile" },
  render: () => (
    <div style={{ display: "grid", gap: "8px" }}>
      <LinkPreviewCard kind="object" href="coldline:0196a1e0-0000-7000-8000-000000000099" title="Release 0.3 plan" place="Docs · Platform" />
      <LinkPreviewCard kind="external" href="https://example.com/post" siteName="Example" title="Why we ship on Mondays" description="A short essay on freezes, trains and the weekend." image={null} />
    </div>
  ),
  play: async ({ canvas }) => {
    await userEvent.click(canvas.getByRole("button", { name: /Release 0\.3 plan/ }));
  },
};
