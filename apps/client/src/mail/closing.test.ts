import { strict as assert } from "node:assert";
import { test } from "node:test";

import { composeAddress, onClose } from "./closing.ts";

test("written or changed mail is asked about, unless it was emptied", () => {
  assert.equal(onClose({ changed: true, hasContent: true, fresh: true }), "ask");
  assert.equal(onClose({ changed: true, hasContent: true, fresh: false }), "ask");
  assert.equal(onClose({ changed: true, hasContent: false, fresh: false }), "drop");
  assert.equal(onClose({ changed: true, hasContent: false, fresh: true }), "drop");
});

test("mail left as it opened goes with a window made for it, and stays a draft otherwise", () => {
  // A reply opened and closed at once: its prefilled recipients are not kept.
  assert.equal(onClose({ changed: false, hasContent: true, fresh: true }), "drop");
  assert.equal(onClose({ changed: false, hasContent: true, fresh: false }), "keep");
  assert.equal(onClose({ changed: false, hasContent: false, fresh: false }), "keep");
});

test("the window's address names its account and draft", () => {
  const account = "0196a1e0-2000-7000-8000-000000000001";
  const draft = "0196a1e0-2000-7000-8000-000000000003";
  assert.deepEqual(composeAddress(`#account=${account}&draft=${draft}&fresh`), { account, draft, fresh: true });
  assert.deepEqual(composeAddress(`#account=${account}&draft=${draft}`), { account, draft, fresh: false });
  assert.equal(composeAddress(`#account=${account}`), null);
  assert.equal(composeAddress(""), null);
});
