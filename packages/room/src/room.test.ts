import assert from "node:assert/strict";
import { test } from "node:test";

import { formatCode, isComplete, readCode } from "./code.ts";
import { loadVolume, saveVolume } from "./volume.ts";

test("formats the code while it is typed", () => {
  assert.equal(formatCode("k7m"), "K7M");
  assert.equal(formatCode("k7m2q"), "K7M2-Q");
  assert.equal(formatCode(" k7m2 - qp9x zz"), "K7M2-QP9X");
  assert.ok(isComplete("K7M2-QP9X"));
  assert.ok(!isComplete("K7M2-QP9"));
});

test("takes the code out of a pasted link", () => {
  for (const text of [
    "https://backseat.example/K7M2-QP9X",
    "https://backseat.example/k7m2qp9x/?a=1",
    "backseat://K7M2-QP9X",
    "K7M2-QP9X",
  ]) {
    assert.equal(readCode(text), "K7M2-QP9X", text);
  }
});

test("remembers the volume of each person", () => {
  const saved = new Map<string, string>();
  const store = {
    getItem: (key: string) => saved.get(key) ?? null,
    setItem: (key: string, value: string) => void saved.set(key, value),
  };
  saveVolume("ana", { level: 30, muted: false }, store);
  saveVolume("__proto__", { level: 5, muted: true }, store);
  assert.deepEqual(loadVolume("ana", store), { level: 30, muted: false });
  assert.deepEqual(loadVolume("__proto__", store), { level: 5, muted: true });
  for (const name of ["bia", "toString"]) {
    assert.deepEqual(loadVolume(name, store), { level: 100, muted: false }, name);
  }
  for (const broken of ["", "null", "[]", '{"ana":{"level":900}}', '{"ana":null}']) {
    saved.set("backseat.volume", broken);
    assert.equal(loadVolume("ana", store).level, 100, broken);
  }
});
