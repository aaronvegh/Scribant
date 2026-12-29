import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent, within } from "storybook/test";

import { contract, uploading } from "../attachments/fixtures.ts";
import type { Attached } from "../attachments/types.ts";
import { ChatEnvironmentProvider } from "../chat/environment.tsx";
import { environment, withChat } from "../chat/fixtures.tsx";
import { candidates, LENA, MAYA, mine, settings, support, text } from "./fixtures.tsx";
import { MailCompose } from "./MailCompose.tsx";
import { emptyMail } from "./types.ts";

/** Mail's compose window (decision 0075), filling the window as it does on the Mac. */
const meta = {
  title: "Mail/Compose window",
  decorators: [
    withChat,
    (Story) => (
      <div style={{ blockSize: "100vh" }}>
        <Story />
      </div>
    ),
  ],
  parameters: { frame: false, sizeClasses: ["mac"] },
} satisfies Meta;

export default meta;
type Story = StoryObj<typeof meta>;

/** New mail: Send waits for a recipient and a subject or words; ⌘Return sends from any line. */
const sentNew = fn();

export const NewMessage: Story = {
  render: () => (
    <MailCompose
      title="New Message"
      initial={emptyMail()}
      sendAt={null}
      mailboxes={[mine, support]}
      candidates={candidates}
      templates={settings.templates}
      onDraft={fn()}
      onSend={sentNew}
      onScheduled={fn()}
    />
  ),
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("heading", { name: "New Message" })).toBeInTheDocument();
    const send = canvas.getByRole("button", { name: "Send" });
    await expect(send).toBeDisabled();
    await userEvent.type(canvas.getByRole("combobox", { name: "To" }), "Lena");
    await userEvent.click(within(document.body).getByRole("option", { name: /Lena Marsh/ }));
    await expect(canvas.getByRole("row", { name: /Lena Marsh/ })).toBeInTheDocument();
    await expect(canvas.getByRole("combobox", { name: "Add to To" })).toHaveFocus();
    await userEvent.keyboard("{Escape}");
    await userEvent.type(canvas.getByRole("textbox", { name: "Subject" }), "Invoice 2026-118");
    await expect(send).toBeEnabled();
    await userEvent.keyboard("{Meta>}{Enter}{/Meta}");
    // The subject names the window.
    await expect(canvas.getByRole("heading", { name: "Invoice 2026-118" })).toBeInTheDocument();
    await expect(sentNew).toHaveBeenCalledWith(expect.objectContaining({ subject: "Invoice 2026-118", to: [LENA], from: mine.id }));
  },
};

/**
 * On iOS, a sheet of the system's (decision 0129): its bar holds the title and Cancel, so the
 * toolbar has neither the window's controls nor a title, only the tools and Send.
 */
export const InASheet: Story = {
  parameters: { sizeClasses: ["iphone"] },
  render: () => (
    <MailCompose
      title="New Message"
      windowControls={false}
      titled={false}
      initial={emptyMail()}
      sendAt={null}
      mailboxes={[mine, support]}
      candidates={candidates}
      templates={settings.templates}
      onDraft={fn()}
      onSend={fn()}
      onScheduled={fn()}
    />
  ),
  play: async ({ canvas }) => {
    await expect(canvas.queryByRole("heading", { name: "New Message" })).not.toBeInTheDocument();
    await expect(canvas.getByRole("button", { name: "Send" })).toBeDisabled();
  },
};

/**
 * Sent with words in it: the words clear as it goes, and nothing more is kept, so what was sent
 * never comes back as a draft when the window closes.
 */
const keptAfter = fn();
const sentWithWords = fn();

export const SentIsNotKept: Story = {
  render: () => (
    <MailCompose
      title="Reply"
      initial={{ ...emptyMail(), to: [MAYA], subject: "Re: Contract renewal: two clauses to settle", body: text("Approved.") }}
      sendAt={null}
      mailboxes={[mine]}
      candidates={candidates}
      templates={[]}
      onDraft={keptAfter}
      onSend={sentWithWords}
      onScheduled={fn()}
    />
  ),
  play: async ({ canvas }) => {
    keptAfter.mockClear();
    await userEvent.click(canvas.getByText("Approved."));
    await userEvent.keyboard("{Meta>}{Enter}{/Meta}");
    await expect(sentWithWords).toHaveBeenCalledOnce();
    await new Promise((done) => setTimeout(done, 1200));
    await expect(keptAfter).not.toHaveBeenCalled();
  },
};

/** A reply, with Cc shown and its options set: the Options button shows they are. */
const sentReply = fn();

export const Reply: Story = {
  render: () => (
    <MailCompose
      title="Reply"
      initial={{
        ...emptyMail(),
        to: [MAYA],
        cc: [LENA],
        subject: "Re: Contract renewal: two clauses to settle",
        body: text("Approved, with one change to the notice period."),
        importance: "high",
        respondBy: new Date(2026, 10, 20, 17, 0).toISOString(),
        approval: true,
      }}
      sendAt={null}
      mailboxes={[mine]}
      candidates={candidates}
      templates={[]}
      onDraft={fn()}
      onSend={sentReply}
      onScheduled={fn()}
    />
  ),
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("row", { name: /Lena Marsh/ })).toBeInTheDocument();
    await userEvent.click(canvas.getByRole("button", { name: "Options" }));
    const options = within(document.body).getByRole("dialog", { name: "Options" });
    await expect(within(options).getByRole("checkbox", { name: "Ask recipients to approve or decline" })).toBeChecked();
    await userEvent.keyboard("{Escape}");
    // Mail names the mailbox it is sent from by its id, not its audience.
    await userEvent.click(canvas.getByRole("button", { name: "Send" }));
    await expect(sentReply).toHaveBeenCalledWith(expect.objectContaining({ from: mine.id, to: [MAYA], approval: true }));
  },
};

/** A customer outside the org, as the sender a reply answers: known by contact, not offered. */
const OUTSIDE = "contact-ines";
const withContact = {
  ...environment,
  person: (id: string) => (id === OUTSIDE ? { name: "Inés Calvo", address: "ines@calvo.example", outside: true, color: "teal" as const } : environment.person(id)),
};

/** A reply to someone outside names them, not "Someone" (Aaron, 2026-11-26). */
export const ReplyToOutside: Story = {
  render: () => (
    <ChatEnvironmentProvider value={withContact}>
      <MailCompose
        title="Reply"
        initial={{ ...emptyMail(), to: [OUTSIDE], subject: "Re: Our order", replyTo: "mail-1" }}
        sendAt={null}
        mailboxes={[mine]}
        candidates={candidates}
        templates={[]}
        onDraft={fn()}
        onSend={fn()}
        onScheduled={fn()}
      />
    </ChatEnvironmentProvider>
  ),
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("row", { name: /Inés Calvo/ })).toBeInTheDocument();
    await expect(canvas.queryByText("Someone")).not.toBeInTheDocument();
  },
};

/** A scheduled draft: when it sends, and Send now. */
export const Scheduled: Story = {
  render: () => (
    <MailCompose
      title="Draft"
      initial={{ ...emptyMail(), to: [MAYA], subject: "Monday plan", body: text("Here's the plan for Monday.") }}
      sendAt={new Date(2026, 10, 23, 9, 0).toISOString()}
      mailboxes={[mine]}
      candidates={candidates}
      templates={[]}
      onDraft={fn()}
      onSend={fn()}
      onScheduled={fn()}
    />
  ),
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("button", { name: "Send now" })).toBeInTheDocument();
    await expect(canvas.getByRole("status")).toHaveTextContent(/Sends/);
  },
};

/**
 * Files attached: the paperclip and ⇧⌘A show the system's panel. An image goes in the words at
 * the caret, as in Mac mail; other files sit in a row under the fields.
 */
const attachedFiles = [contract, uploading];
const chose = fn(async (): Promise<readonly Attached[]> => [{ id: "0196a1e0-6000-7000-8000-000000000002", name: "Whiteboard.png", mediaType: "image/png" }]);

export const WithFiles: Story = {
  render: () => (
    <MailCompose
      title="New Message"
      initial={{ ...emptyMail(), to: [MAYA], subject: "Site visit", body: text("Notes and the survey attached."), attachments: attachedFiles.map((f) => f.id) }}
      sendAt={null}
      mailboxes={[mine]}
      candidates={candidates}
      templates={[]}
      onDraft={fn()}
      onSend={fn()}
      onScheduled={fn()}
      files={(ids) => attachedFiles.filter((f) => ids.includes(f.id))}
      onAttach={chose}
      onRemoved={fn()}
    />
  ),
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("group", { name: "Attachments" })).toBeInTheDocument();
    await userEvent.click(canvas.getByRole("textbox", { name: "Write your message" }));
    await userEvent.keyboard("{Shift>}{Meta>}a{/Meta}{/Shift}");
    await expect(chose).toHaveBeenCalled();
    await expect(await canvas.findByRole("img", { name: "Whiteboard.png" })).toBeInTheDocument();
  },
};

/** Files dragged over the window: it shows it will take them. */
export const Dropping: Story = {
  render: () => (
    <MailCompose
      title="New Message"
      initial={emptyMail()}
      sendAt={null}
      mailboxes={[mine]}
      candidates={candidates}
      templates={[]}
      onDraft={fn()}
      onSend={fn()}
      onScheduled={fn()}
      onAttach={chose}
      dropping
    />
  ),
};
