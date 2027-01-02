import { test } from "node:test";
import assert from "node:assert/strict";
import { due } from "./lock.ts";

test("the app locks only after its time in the background", () => {
  const t = 1_800_000_000_000;
  assert.equal(due(t, 5, t + 299_999), false, "back in time");
  assert.equal(due(t, 5, t + 300_000), true, "too long");
  assert.equal(due(t, 0, t + 9e9), false, "off");
  assert.equal(due(0, 5, t), false, "never left");
  assert.equal(due(t, 5, t - 1000), true, "clock set back");
});
