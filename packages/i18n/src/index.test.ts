import assert from "node:assert/strict";
import { test } from "node:test";

import { en } from "./en.ts";
import { detectLocale, translator } from "./index.ts";
import { ptBR } from "./pt-BR.ts";

test("both languages have the same holes to fill", () => {
  const holes = (text: string) => (text.match(/\{\w+\}/g) ?? []).sort();
  for (const [key, text] of Object.entries(en)) {
    assert.deepEqual(holes(ptBR[key as keyof typeof en]), holes(text), key);
  }
});

test("picks the first language it knows", () => {
  assert.equal(detectLocale(["pt-PT", "en"]), "pt-BR");
  assert.equal(detectLocale(["fr", "en-GB", "pt"]), "en");
  assert.equal(detectLocale(["fr"]), "en");
});

test("fills holes without touching what looks like a pattern", () => {
  assert.equal(translator("en")("stream_of", { name: "$& {x}" }), "$& {x}'s screen");
});
