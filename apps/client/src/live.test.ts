import assert from "node:assert/strict";
import { test } from "node:test";

import type { Change, LiveQuery, LiveResult, Watched } from "@scribant/bridge";

import { LiveQueries, type LiveBridge } from "./live.ts";

/** A bridge whose watches return when the test says, and whose changes the test sends. */
class FakeBridge implements LiveBridge {
  handler: ((change: Change) => void) | null = null;
  listens = 0;
  watches: { account: string; query: LiveQuery; resolve: (w: Watched) => void; reject: (e: unknown) => void }[] = [];
  unwatched: string[] = [];
  private next = 0;

  onChange(handler: (change: Change) => void): Promise<() => void> {
    this.listens += 1;
    this.handler = handler;
    return Promise.resolve(() => {});
  }

  watch(account: string, query: LiveQuery): Promise<Watched> {
    return new Promise((resolve, reject) => this.watches.push({ account, query, resolve, reject }));
  }

  unwatch(account: string, watch: string): Promise<unknown> {
    this.unwatched.push(`${account}/${watch}`);
    return Promise.resolve(null);
  }

  /** Returns the oldest watch not yet returned, with `result`. */
  answer(result: LiveResult): string {
    const pending = this.watches.shift();
    assert.ok(pending, "no watch is waiting");
    this.next += 1;
    const id = `w${this.next}`;
    pending.resolve({ id, result });
    return id;
  }

  send(change: Change): void {
    assert.ok(this.handler, "nothing is listening");
    this.handler(change);
  }
}

const settle = () => new Promise<void>((resolve) => setImmediate(resolve));
const outbox = (n: number): LiveResult => ({ kind: "outbox", value: Array.from({ length: n }, () => ({}) as never) });
const sizes = (results: LiveResult[]) => results.map((r) => (r.kind === "outbox" ? r.value.length : -1));

test("a subscriber hears the first result and each change, until it stops", async () => {
  const bridge = new FakeBridge();
  const live = new LiveQueries(bridge);
  const heard: LiveResult[] = [];
  const stop = live.subscribe("a", { kind: "outbox" }, (r) => heard.push(r));
  await settle();
  const id = bridge.answer(outbox(0));
  await settle();
  bridge.send({ kind: "live", account: "a", watch: id, result: outbox(1) });
  bridge.send({ kind: "live", account: "b", watch: id, result: outbox(9) });
  bridge.send({ kind: "live", account: "a", watch: "w99", result: outbox(9) });
  assert.deepEqual(sizes(heard), [0, 1]);
  stop();
  await settle();
  assert.deepEqual(bridge.unwatched, [`a/${id}`]);
  bridge.send({ kind: "live", account: "a", watch: id, result: outbox(2) });
  assert.deepEqual(sizes(heard), [0, 1]);
});

test("a change that arrives before the watch returns is not lost", async () => {
  const bridge = new FakeBridge();
  const live = new LiveQueries(bridge);
  const heard: LiveResult[] = [];
  live.subscribe("a", { kind: "outbox" }, (r) => heard.push(r));
  await settle();
  assert.equal(bridge.listens, 1, "the listener starts before the watch");
  // The core sends a change for w1 before the UI has heard w1 is its watch.
  bridge.send({ kind: "live", account: "a", watch: "w1", result: outbox(3) });
  bridge.answer(outbox(2));
  await settle();
  assert.deepEqual(sizes(heard), [3]);
});

test("screens watching the same query share one watch", async () => {
  const bridge = new FakeBridge();
  const live = new LiveQueries(bridge);
  const first: LiveResult[] = [];
  const second: LiveResult[] = [];
  const stopFirst = live.subscribe("a", { kind: "outbox" }, (r) => first.push(r));
  live.subscribe("a", { kind: "outbox" }, (r) => second.push(r));
  await settle();
  assert.equal(bridge.watches.length, 1);
  const id = bridge.answer(outbox(1));
  await settle();
  // A third, after the result is known, hears it at once.
  const third: LiveResult[] = [];
  live.subscribe("a", { kind: "outbox" }, (r) => third.push(r));
  assert.deepEqual(sizes(third), [1]);
  stopFirst();
  await settle();
  assert.deepEqual(bridge.unwatched, [], "others still watch it");
  bridge.send({ kind: "live", account: "a", watch: id, result: outbox(2) });
  assert.deepEqual([sizes(first), sizes(second), sizes(third)], [[1], [1, 2], [1, 2]]);
  // Other accounts and other queries are watches of their own.
  live.subscribe("b", { kind: "outbox" }, () => {});
  live.subscribe("a", { kind: "children", parent: "p", includeTrashed: false }, () => {});
  await settle();
  assert.equal(bridge.watches.length, 2);
});

test("a query taken over in the same task keeps its watch, and its result is heard at once", async () => {
  const bridge = new FakeBridge();
  const live = new LiveQueries(bridge);
  const stop = live.subscribe("a", { kind: "outbox" }, () => {});
  await settle();
  const id = bridge.answer(outbox(2));
  await settle();
  // As a screen gone back to takes over the list of the one it was under: one stops, and
  // another starts, in the same update.
  stop();
  const heard: LiveResult[] = [];
  live.subscribe("a", { kind: "outbox" }, (r) => heard.push(r));
  assert.deepEqual(sizes(heard), [2]);
  await settle();
  assert.deepEqual(bridge.unwatched, []);
  bridge.send({ kind: "live", account: "a", watch: id, result: outbox(3) });
  assert.deepEqual(sizes(heard), [2, 3]);
});

test("a watch stopped before it returns is unwatched when it does", async () => {
  const bridge = new FakeBridge();
  const live = new LiveQueries(bridge);
  const heard: LiveResult[] = [];
  const stop = live.subscribe("a", { kind: "outbox" }, (r) => heard.push(r));
  stop();
  stop();
  await settle();
  const id = bridge.answer(outbox(0));
  await settle();
  assert.deepEqual(heard, []);
  assert.deepEqual(bridge.unwatched, [`a/${id}`]);
});

test("a watch that cannot start is reported, and the next subscriber tries again", async () => {
  const bridge = new FakeBridge();
  const live = new LiveQueries(bridge);
  const errors: unknown[] = [];
  live.subscribe("a", { kind: "object", id: "nope" }, () => {}, (e) => errors.push(e));
  await settle();
  bridge.watches.shift()?.reject(new Error("not an object id"));
  await settle();
  assert.equal(errors.length, 1);
  live.subscribe("a", { kind: "object", id: "nope" }, () => {});
  await settle();
  assert.equal(bridge.watches.length, 1);
});

test("an account's watches go with it", async () => {
  const bridge = new FakeBridge();
  const live = new LiveQueries(bridge);
  const heard: LiveResult[] = [];
  const stop = live.subscribe("a", { kind: "outbox" }, (r) => heard.push(r));
  await settle();
  const id = bridge.answer(outbox(0));
  await settle();
  bridge.send({ kind: "accountRemoved", account: "a", reason: "removed" });
  bridge.send({ kind: "live", account: "a", watch: id, result: outbox(1) });
  stop();
  await settle();
  assert.deepEqual(sizes(heard), [0]);
  assert.deepEqual(bridge.unwatched, [], "the core dropped them already");
});
