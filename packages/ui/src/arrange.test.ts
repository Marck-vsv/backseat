import assert from "node:assert/strict";
import { test } from "node:test";

import { arrange, type Box } from "./arrange.ts";

const overlap = (a: Box, b: Box) =>
  a.left < b.left + b.width && b.left < a.left + a.width && a.top < b.top + b.height && b.top < a.top + a.height;

test("nothing overlaps or leaves the space, whatever the size and the number of pictures", () => {
  for (const width of [340, 366, 599, 600, 900, 1236, 1640, 3200]) {
    for (const height of [0, 300, 620, 900, 1400]) {
      for (let big = 1; big <= 9; big++) {
        for (const small of [0, 1, 4, 9]) {
          const { boxes, minHeight } = arrange({ width, height }, big, small);
          const label = JSON.stringify({ width, height, big, small });
          assert.equal(boxes.length, big + small, label);
          for (const [at, box] of boxes.entries()) {
            assert.ok(box.width >= 160, `${label}: ${box.width} px`);
            assert.ok(box.left >= 0 && box.left + box.width <= width, label);
            assert.ok(box.top >= 0 && box.top + box.height <= Math.max(height, minHeight) + 1, label);
            assert.ok(!boxes.slice(at + 1).some((other) => overlap(box, other)), label);
          }
        }
      }
    }
  }
});

test("uses the space it has", () => {
  const space = { width: 1600, height: 900 };
  const columns = (count: number) => new Set(arrange(space, count, 0).boxes.map(({ left }) => left)).size;
  assert.equal(arrange(space, 1, 0).boxes[0]?.width, 1600);
  assert.equal(columns(4), 2);
  assert.equal(columns(9), 3);
  assert.ok(arrange(space, 4, 0).minHeight < 900);
  assert.equal(arrange(space, 1, 0, 790).boxes[0]?.width, 790);
});

test("the minimum does not depend on the height, or it would never shrink back", () => {
  for (const height of [0, 500, 5000]) assert.equal(arrange({ width: 366, height }, 4, 2).minHeight, 979);
});
