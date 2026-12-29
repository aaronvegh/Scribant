import assert from "node:assert/strict";
import { test } from "node:test";

import { PresenceWatches, type PresenceBridge } from "./presence.ts";

/** A bridge that answers each call only when the test says, as calls to the core may cross. */
class FakeBridge implements PresenceBridge {
  readonly calls: string[] = [];
  private readonly waiting: (() => void)[] = [];

  private call(name: string): Promise<null> {
    this.calls.push(name);
    return new Promise((resolve) => this.waiting.push(() => resolve(null)));
  }

  watchPresence(_account: string, container: string): Promise<null> {
    return this.call(`watch ${container}`);
  }

  unwatchPresence(_account: string, container: string): Promise<null> {
    return this.call(`unwatch ${container}`);
  }

  /** Answers every call made by now, and lets what waited on them run. */
  async answer(): Promise<void> {
    await turn();
    for (const done of this.waiting.splice(0)) done();
    await turn();
  }
}

/** Lets what is ready to run, run. */
function turn(): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, 0));
}

test("a watch let go and taken again at once stays a watch", async () => {
  const bridge = new FakeBridge();
  const watches = new PresenceWatches(bridge);
  const first = watches.watch("a", "room");
  await bridge.answer();
  await first.watched;
  // The list changed order: its effect lets every watch go, and takes them again.
  first.release();
  const second = watches.watch("a", "room");
  await bridge.answer();
  await second.watched;
  assert.deepEqual(bridge.calls, ["watch room"]);
});

test("one container watched from two places is unwatched when both let go", async () => {
  const bridge = new FakeBridge();
  const watches = new PresenceWatches(bridge);
  const list = watches.watch("a", "doc");
  const editor = watches.watch("a", "doc");
  await bridge.answer();
  editor.release();
  editor.release();
  await bridge.answer();
  assert.deepEqual(bridge.calls, ["watch doc"]);
  list.release();
  await bridge.answer();
  assert.deepEqual(bridge.calls, ["watch doc", "unwatch doc"]);
});

test("an unwatch still on its way is answered before the next watch is asked", async () => {
  const bridge = new FakeBridge();
  const watches = new PresenceWatches(bridge);
  const first = watches.watch("a", "room");
  await bridge.answer();
  first.release();
  // Let the unwatch be asked, but not answered, before the room is opened again.
  await turn();
  assert.deepEqual(bridge.calls, ["watch room", "unwatch room"]);
  const again = watches.watch("a", "room");
  await turn();
  assert.deepEqual(bridge.calls, ["watch room", "unwatch room"], "the watch waits for the unwatch");
  await bridge.answer();
  await bridge.answer();
  await again.watched;
  assert.deepEqual(bridge.calls, ["watch room", "unwatch room", "watch room"]);
});

test("a watch the core refuses is asked for again by the next to want it", async () => {
  const bridge = new FakeBridge();
  bridge.watchPresence = (_account, container) => {
    bridge.calls.push(`watch ${container}`);
    return Promise.reject(new Error("refused"));
  };
  const watches = new PresenceWatches(bridge);
  const first = watches.watch("a", "room");
  await first.watched;
  first.release();
  await turn();
  assert.deepEqual(bridge.calls, ["watch room"], "nothing to unwatch");
  const second = watches.watch("a", "room");
  await second.watched;
  assert.deepEqual(bridge.calls, ["watch room", "watch room"]);
});
