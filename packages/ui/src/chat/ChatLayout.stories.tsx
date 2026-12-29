import type { Meta, StoryObj } from "@storybook/react-vite";
import { MessageCircle } from "lucide-react";
import { expect, fn, within } from "storybook/test";

import { Button } from "../button/Button.tsx";
import { Column } from "../shell/Column.tsx";
import { ChatComposer } from "./ChatComposer.tsx";
import { CHAT_NAV_PANE, ChatLayout, ChatPlaceholder, ConversationPane, PostingBar } from "./ChatLayout.tsx";
import { ConversationHeader } from "./ConversationHeader.tsx";
import { ConversationNav } from "./ConversationNav.tsx";
import { MessageList } from "./MessageList.tsx";
import { MessageRow } from "./MessageRow.tsx";
import { ThreadPane } from "./ThreadPane.tsx";
import { at, conversation, everything, handlers, JONAS, list, MAYA, message, people, platformDev, SAM, text, withChat } from "./fixtures.tsx";

const chat = { id: "chat", name: "Chat", icon: MessageCircle, color: "teal" } as const;
const on = handlers();
const nav = (
  <ConversationNav list={list} selected="c1" onSelect={fn()} people={people} onMessagePerson={fn()} onNewChannel={fn()} onNewMessage={fn()} online={new Set([JONAS])} />
);
const messages = (
  <MessageList
    label="Messages in #platform-dev"
    messages={conversation}
    atStart
    start="This is the start of #platform-dev."
    readThrough={conversation[1]?.id ?? null}
    renderMessage={(m, grouped) => <MessageRow key={m.id} message={m} grouped={grouped} can={everything} on={on} />}
  />
);
const composer = <ChatComposer placeholder="Message #platform-dev" draft={null} onDraft={fn()} onSend={fn()} onSchedule={fn()} />;
const root = conversation[1];
const thread =
  root === undefined ? undefined : (
    <ThreadPane
      root={<MessageRow message={root} inThread can={everything} on={on} />}
      replyCount={2}
      replies={[
        message({ author: SAM, createdAt: at(9, 14), body: text("Looking now.") }),
        message({ author: MAYA, createdAt: at(9, 26), body: text("If this merges by Friday I'll keep the Monday freeze.") }),
      ].map((m) => (
        <MessageRow key={m.id} message={m} inThread can={everything} on={on} />
      ))}
      composer={<ChatComposer placeholder="Reply…" draft={null} onDraft={fn()} onSend={fn()} onSchedule={fn()} alsoTo="#platform-dev" />}
      onClose={fn()}
    />
  );

const meta = {
  title: "Chat/Screen",
  component: ChatLayout,
  decorators: [
    withChat,
    (Story, { parameters }) => (
      <div style={{ display: "grid", gridTemplateColumns: "minmax(0, 1fr)", blockSize: typeof parameters["windowHeight"] === "string" ? parameters["windowHeight"] : "100vh", padding: "12px", boxSizing: "border-box" }}>
        <Column app={chat} title="#platform-dev" navigator={nav} navigatorBelow={CHAT_NAV_PANE} focused split={false} onFocus={fn()} onClose={fn()}>
          <Story />
        </Column>
      </div>
    ),
  ],
  parameters: { frame: false },
  args: {
    nav,
    conversation: (
      <ConversationPane header={<ConversationHeader conversation={platformDev} people={9} onStar={fn()} onDetails={fn()} />} messages={messages} composer={composer} typing={["Jonas Weber"]} />
    ),
  },
} satisfies Meta<typeof ChatLayout>;

export default meta;
type Story = StoryObj<typeof meta>;

/** As in `focus-chat.png`: navigation, the conversation, and a thread. Narrow, the conversation alone. */
export const Focus: Story = {
  args: { thread },
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("feed", { name: "Messages in #platform-dev" })).toBeInTheDocument();
    await expect(within(canvas.getByRole("region", { name: "Chat" })).getByRole("region", { name: "Thread" })).toBeInTheDocument();
  },
};

/** Without a thread. */
export const Conversation: Story = {
  play: async ({ canvas }) => {
    await expect(canvas.queryByRole("region", { name: "Thread" })).toBeNull();
    await expect(canvas.getByText("Jonas Weber is typing…")).toBeInTheDocument();
  },
};

/** A channel the user has not joined: Join in the composer's place. */
export const NotJoined: Story = {
  args: {
    conversation: (
      <ConversationPane
        header={<ConversationHeader conversation={{ ...platformDev, joined: false, starred: false }} onStar={fn()} onDetails={fn()} />}
        messages={messages}
        composer={<PostingBar action={<Button variant="primary">Join</Button>}>You’re reading #platform-dev.</PostingBar>}
      />
    ),
  },
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("button", { name: "Join" })).toBeInTheDocument();
  },
};

/** Nothing chosen yet. */
export const Nothing: Story = {
  args: { conversation: <ChatPlaceholder>Choose a conversation.</ChatPlaceholder> },
};

/**
 * A window too short for the lists: they scroll inside, and the column itself never does, so
 * no gap opens under the screen.
 */
export const ShortWindow: Story = {
  parameters: { windowHeight: "360px" },
  play: async ({ canvasElement }) => {
    const body = canvasElement.querySelector(".cl-column-body");
    await expect(body).not.toBeNull();
    if (body !== null) await expect(body.scrollHeight).toBeLessThanOrEqual(body.clientHeight);
  },
};
