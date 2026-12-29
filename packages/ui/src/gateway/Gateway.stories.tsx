import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { expect, fn, userEvent, waitFor, within } from "storybook/test";

import { RecipientField } from "../mail/RecipientField.tsx";
import { at, recipients, withPeople } from "../mockups/fixtures.tsx";
import { DeliveryNotes, MailHtml, QuarantineMark, QuarantineReader } from "./Gateway.tsx";

const meta = {
  title: "Mail/Gateway",
  decorators: [withPeople],
  parameters: { surface: "tile" },
} satisfies Meta;

export default meta;
type Story = StoryObj<typeof meta>;

const html = [
  `<p style="font-weight: bold">Thanks for the walkthrough.</p>`,
  `<p>We'll have four people on Tuesday's call. The agenda is <a href="https://northwind.example/agenda">on our site</a>.</p>`,
  `<p><img src="coldline-remote:https://images.northwind.example/logo.png" alt="Northwind logo"></p>`,
  `<p onclick="steal()">Best,<br>Dana</p><script>steal()</script>`,
].join("");

/**
 * Mail from outside as its sender wrote it: styled, a link that opens outside the app, its
 * remote image held back, and anything that would run dropped.
 */
export const Html: Story = {
  render: () => {
    const onLink = fn();
    return <MailHtml html={html} image={() => null} onLink={onLink} />;
  },
  play: async ({ canvasElement }) => {
    const host = canvasElement.querySelector(".cl-gateway-html");
    const root = host?.shadowRoot ?? null;
    await waitFor(() => expect(root?.textContent).toContain("Thanks for the walkthrough."));
    await expect(root?.querySelector("script")).toBeNull();
    await expect(root?.querySelector("[onclick]")).toBeNull();
    await expect(root?.querySelector("img")?.getAttribute("src")).toBeNull();
    await expect(root?.querySelector("a")?.getAttribute("href")).toBe("https://northwind.example/agenda");
  },
};

/** Sent outside, and wrong: one address not reached, with its server's words; one still trying. */
export const Delivery: Story = {
  render: () => (
    <DeliveryNotes
      delivery={[
        { contact: "a", status: "failed", at: at(9, 32), reply: "550 5.1.1 <dana@northwind.example>: No such user", next: null },
        { contact: "b", status: "waiting", at: at(9, 33), reply: "451 4.7.1 Try again later", next: at(10, 14) },
        { contact: "c", status: "sent", at: at(9, 32), reply: "250 2.0.0 Ok", next: null },
        { contact: "d", status: "failed", at: at(9, 31), reply: null, next: null },
      ]}
      address={(contact) => ({ a: "dana@northwind.example", b: "marco@kestrel.example", c: "ines@okafor.example", d: "tom@fernwood.example" })[contact] ?? contact}
    />
  ),
  play: async ({ canvas }) => {
    await expect(canvas.getByText("Not delivered to dana@northwind.example.")).toBeInTheDocument();
    await expect(canvas.getByText(/No such user/u)).toBeInTheDocument();
    await expect(canvas.getByText(/Still sending to marco@kestrel.example; trying again at/u)).toBeInTheDocument();
    await expect(canvas.queryByText(/ines@okafor.example/u)).toBeNull();
    await expect(canvas.getByText(/bounced again and again/u)).toBeInTheDocument();
  },
};

/** Held because its checks could not run: no score, and every check none. */
export const QuarantineUnchecked: Story = {
  render: () => (
    <div style={{ blockSize: "520px", display: "grid", gridTemplateColumns: "minmax(0, 1fr)" }}>
      <QuarantineReader
        mail={{
          id: "q2",
          name: "Accounts",
          address: "accounts@fernwood-supply.example",
          subject: "Remittance advice",
          at: at(18, 40, -1),
          text: "Please find the remittance advice attached.",
          reason: { kind: "failed" },
          checks: { spf: "none", dkim: "none", dmarc: "none" },
          score: null,
          attachments: ["Remittance.pdf"],
        }}
        onRelease={fn()}
        onDelete={fn()}
      />
    </div>
  ),
  play: async ({ canvas }) => {
    await expect(canvas.getByText(/its sender could not be checked/u)).toBeInTheDocument();
    await expect(canvas.queryByText(/Spam score/u)).toBeNull();
  },
};

/** Each reason's mark in the Quarantine's list. */
export const QuarantineMarks: Story = {
  render: () => (
    <div style={{ display: "flex", gap: "8px" }}>
      <QuarantineMark reason={{ kind: "forged", domain: "hetzner.com" }} />
      <QuarantineMark reason={{ kind: "spam" }} />
      <QuarantineMark reason={{ kind: "failed" }} />
    </div>
  ),
};

/** Typing an address offers it as someone outside; chosen, it is added, and marked so. */
export const TypedAddress: Story = {
  render: function Render() {
    const [value, setValue] = useState<readonly string[]>(["lee@kestrel.example"]);
    return <RecipientField addresses label="To" value={value} onChange={setValue} candidates={recipients} />;
  },
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("row", { name: "lee@kestrel.example, outside your team" })).toBeInTheDocument();
    await userEvent.type(canvas.getByRole("combobox"), "sam@northwind.example");
    await userEvent.click(await within(document.body).findByRole("option", { name: /sam@northwind.example/u }, { timeout: 10_000 }));
    await expect(await canvas.findByRole("row", { name: "sam@northwind.example, outside your team" })).toBeInTheDocument();
    await waitFor(() => expect(within(document.body).queryByRole("listbox")).toBeNull());
  },
};
