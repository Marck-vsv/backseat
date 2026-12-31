import assert from "node:assert/strict";
import { test } from "node:test";

import { type UpdateEngine, Updates } from "./updates.ts";

function setUp(engine: Partial<UpdateEngine> = {}) {
  const calls: string[] = [];
  const air = { transmitting: false };
  const updates = new Updates(
    {
      find: async () => "0.2.0",
      download: async () => !!calls.push("download"),
      install: async () => void calls.push("install"),
      ...engine,
    },
    {
      isTransmitting: () => air.transmitting,
      beforeInstall: async () => void calls.push("leave"),
    },
  );
  return { updates, calls, air };
}

test("finds a version and leaves the room before installing it", async () => {
  const { updates, calls } = setUp();
  await updates.searchQuietly();
  assert.deepEqual(updates.getState(), { step: "found", version: "0.2.0" });
  await updates.install();
  assert.deepEqual(calls, ["download", "leave", "install"]);
});

test("never interrupts a transmission", async () => {
  const { updates, calls, air } = setUp({
    download: async () => {
      calls.push("download");
      air.transmitting = true;
      return true;
    },
  });
  await updates.search();
  air.transmitting = true;
  await updates.install();
  assert.deepEqual(calls, []);
  // This one starts during the download.
  air.transmitting = false;
  await updates.install();
  assert.deepEqual(calls, ["download"]);
  assert.deepEqual(updates.getState(), { step: "found", version: "0.2.0" });
});

test("waits when the engine is the one that knows about the transmission", async () => {
  const { updates } = setUp({ install: () => Promise.reject("transmitting") });
  await updates.search();
  await updates.install();
  assert.deepEqual(updates.getState(), { step: "found", version: "0.2.0" });
});

test("a version held after it was found is not installed", async () => {
  const { updates, calls } = setUp({ download: async () => false });
  await updates.search();
  await updates.install();
  assert.deepEqual(calls, []);
  assert.equal(updates.getState().step, "newest");
});

test("only says that it failed to whoever asked", async () => {
  const { updates } = setUp({ find: () => Promise.reject("unreachable") });
  await updates.searchQuietly();
  assert.equal(updates.getState().step, "idle");
  await updates.search();
  assert.equal(updates.getState().step, "unreachable");
});

test("keeps looking: shows what comes out later, and hides what was held", async () => {
  const answers = [null, "0.2.0", "0.3.0", undefined, null];
  const seen: (string | undefined)[] = [];
  const { updates } = setUp({
    find: async () => {
      const answer = answers.shift();
      if (answer === undefined) throw "unreachable";
      return answer;
    },
  });
  while (answers.length) {
    await updates.searchQuietly();
    seen.push(updates.getState().version);
  }
  // Being offline for a moment changes nothing.
  assert.deepEqual(seen, [undefined, "0.2.0", "0.3.0", "0.3.0", undefined]);
  assert.equal(updates.getState().step, "idle");
});

test("looking quietly does not get in the way of a download", async () => {
  let finish = (_: boolean) => {};
  const { updates } = setUp({ download: () => new Promise((resolve) => (finish = resolve)) });
  await updates.search();
  const installing = updates.install();
  await updates.searchQuietly();
  assert.equal(updates.getState().step, "downloading");
  finish(true);
  await installing;
});

test("says when the update was refused, and lets the person search again", async () => {
  const { updates } = setUp({ download: () => Promise.reject("refused") });
  await updates.search();
  await updates.install();
  assert.equal(updates.getState().step, "refused");
  await updates.search();
  assert.equal(updates.getState().step, "found");
});
