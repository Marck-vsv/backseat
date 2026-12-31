import assert from "node:assert/strict";
import { test } from "node:test";

import { isReload } from "./no-reload.ts";

test("knows the keys that reload a page", () => {
  for (const keys of [
    { key: "F5", ctrlKey: false },
    { key: "F5", ctrlKey: true },
    { key: "r", ctrlKey: true },
    { key: "R", ctrlKey: true },
  ]) {
    assert.ok(isReload(keys), JSON.stringify(keys));
  }
  assert.ok(!isReload({ key: "r", ctrlKey: false }));
  assert.ok(!isReload({ key: "c", ctrlKey: true }));
});
