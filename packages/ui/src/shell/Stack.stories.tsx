import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState, type ReactNode } from "react";
import { expect, fn, userEvent, waitFor } from "storybook/test";

import { Button } from "../button/Button.tsx";
import { Stack, StackBar, type StackScreen } from "./Stack.tsx";

const went = fn();

/** Three screens, each opened from the one before, held here as an app holds them. */
function Demo({ depth: start }: { readonly depth: number }): ReactNode {
  const [depth, setDepth] = useState(start);
  const back = (): void => {
    went();
    setDepth((now) => Math.max(1, now - 1));
  };
  const all: readonly StackScreen[] = [
    {
      id: "list",
      content: (
        <>
          <StackBar title="Folders" />
          <div style={{ padding: "1em" }}>
            <Button onPress={() => setDepth(2)}>Open Releases</Button>
          </div>
        </>
      ),
    },
    {
      id: "folder",
      content: (
        <>
          <StackBar title="Releases" onBack={back} />
          <div style={{ padding: "1em" }}>
            <Button onPress={() => setDepth(3)}>Open the plan</Button>
          </div>
        </>
      ),
    },
    {
      id: "file",
      content: (
        <>
          <StackBar title="Release 0.3 plan" onBack={back} />
          <p style={{ padding: "1em", margin: 0 }}>The plan.</p>
        </>
      ),
    },
  ];
  return (
    <div style={{ blockSize: "100vh" }}>
      <Stack screens={all.slice(0, depth)} onBack={back} />
    </div>
  );
}

const meta = {
  title: "Shell/Stack",
  component: Demo,
  parameters: { frame: false, sizeClasses: ["iphone"], playSize: "iphone" },
  args: { depth: 2 },
  beforeEach: () => {
    went.mockClear();
  },
} satisfies Meta<typeof Demo>;

export default meta;
type Story = StoryObj<typeof meta>;

/** A finger drawn across the stack from its starting edge, in steps, as a touch reports it. */
async function swipe(stack: Element, to: number, { letGo = true, pause = 16 }: { letGo?: boolean; pause?: number } = {}): Promise<void> {
  const box = stack.getBoundingClientRect();
  const y = box.top + box.height / 2;
  const at = (type: string, x: number): void => {
    stack.dispatchEvent(new PointerEvent(type, { bubbles: true, pointerId: 7, pointerType: "touch", isPrimary: true, button: 0, clientX: box.left + x, clientY: y }));
  };
  at("pointerdown", 6);
  for (let step = 1; step <= 8; step += 1) {
    at("pointermove", 6 + ((to - 6) * step) / 8);
    await new Promise((done) => setTimeout(done, pause));
  }
  if (letGo) at("pointerup", to);
}

function top(canvasElement: HTMLElement): HTMLElement {
  const screens = canvasElement.querySelectorAll<HTMLElement>(".cl-stack-screen:not([data-place='leaving'])");
  const last = screens[screens.length - 1];
  if (last === undefined) throw new Error("no screen");
  return last;
}

/** A screen over the one it was opened from, with the way back in its bar. */
export const Screen: Story = {
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("heading", { name: "Releases" })).toBeVisible();
    await expect(canvas.getByRole("button", { name: "Back" })).toBeVisible();
    // The screen underneath is still there, and out of reach.
    await expect(canvas.getByText("Folders").closest(".cl-stack-screen")).toHaveAttribute("inert");
  },
};

/** The first screen has nowhere to go back to, and a swipe does nothing. */
export const First: Story = {
  args: { depth: 1 },
  play: async ({ canvas, canvasElement }) => {
    await expect(canvas.queryByRole("button", { name: "Back" })).toBeNull();
    const stack = canvasElement.querySelector(".cl-stack");
    if (stack === null) throw new Error("no stack");
    await swipe(stack, 320);
    await expect(went).not.toHaveBeenCalled();
  },
};

/** Opening comes in over, and the button goes back. */
export const OpenAndBack: Story = {
  play: async ({ canvas }) => {
    await userEvent.click(canvas.getByRole("button", { name: "Open the plan" }));
    await expect(await canvas.findByRole("heading", { name: "Release 0.3 plan" })).toBeVisible();
    await userEvent.click(canvas.getByRole("button", { name: "Back" }));
    await waitFor(() => expect(canvas.queryByRole("heading", { name: "Release 0.3 plan" })).toBeNull());
    await expect(canvas.getByRole("button", { name: "Open the plan" })).toBeVisible();
    await expect(went).toHaveBeenCalledTimes(1);
    // The screens have settled before the picture is taken.
    await new Promise((done) => setTimeout(done, 500));
  },
};

/** Half way through a swipe back: the screen is under the finger, and the one beneath is coming forward. */
export const SwipingBack: Story = {
  play: async ({ canvasElement }) => {
    const stack = canvasElement.querySelector(".cl-stack");
    if (stack === null) throw new Error("no stack");
    await swipe(stack, 207, { letGo: false });
    const moved = top(canvasElement).getBoundingClientRect().left - stack.getBoundingClientRect().left;
    await expect(Math.round(moved)).toBe(201);
    await expect(went).not.toHaveBeenCalled();
  },
};

/** Let go past half way, and it goes back. */
export const SwipedBack: Story = {
  play: async ({ canvas, canvasElement }) => {
    const stack = canvasElement.querySelector(".cl-stack");
    if (stack === null) throw new Error("no stack");
    await swipe(stack, 300, { pause: 60 });
    await waitFor(() => expect(went).toHaveBeenCalledTimes(1));
    await waitFor(() => expect(canvas.queryByRole("heading", { name: "Releases" })).toBeNull());
    await expect(canvas.getByRole("button", { name: "Open Releases" })).toBeVisible();
  },
};

/** A short, quick flick goes back too. */
export const Flicked: Story = {
  play: async ({ canvasElement }) => {
    const stack = canvasElement.querySelector(".cl-stack");
    if (stack === null) throw new Error("no stack");
    await swipe(stack, 120, { pause: 4 });
    await waitFor(() => expect(went).toHaveBeenCalledTimes(1));
  },
};

/** Let go before half way, slowly, and the screen returns. */
export const LetGoEarly: Story = {
  play: async ({ canvas, canvasElement }) => {
    const stack = canvasElement.querySelector(".cl-stack");
    if (stack === null) throw new Error("no stack");
    await swipe(stack, 110, { pause: 60 });
    await new Promise((done) => setTimeout(done, 500));
    await expect(went).not.toHaveBeenCalled();
    await expect(canvas.getByRole("heading", { name: "Releases" })).toBeVisible();
    await expect(Math.round(top(canvasElement).getBoundingClientRect().left - stack.getBoundingClientRect().left)).toBe(0);
  },
};
