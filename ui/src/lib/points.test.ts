// @ts-nocheck -- run by `npm test` (node --test), not part of the app build
import { test } from "node:test";
import assert from "node:assert/strict";
import { pointMarks, turnOf } from "./points.ts";

const rows = [{ at: 100 }, { at: 110 }, { at: 130 }];

test("a mark goes after the last row before its turn ended, oldest = 1", () => {
  const m = pointMarks(rows, [{ i: 1, start: 111, end: 120 }, { i: 0, start: 101, end: 105 }]);
  assert.deepEqual([...m.entries()], [[0, [{ n: 1, start: 101, end: 105 }]], [1, [{ n: 2, start: 111, end: 120 }]]]);
});

test("the last turn shows after the last row without a new row; an open or too early turn shows none", () => {
  const m = pointMarks(rows, [{ i: 2, start: 125, end: 140 }, { i: 3, start: 141, end: null }, { i: 0, start: 10, end: 20 }]);
  assert.deepEqual([...m.entries()], [[2, [{ n: 2, start: 125, end: 140 }]]]);
});

test("a click finds its turn by start and end, not by a shifted index", () => {
  const fresh = [{ i: 0, start: 111, end: 120 }, { i: 1, start: 125, end: 140 }];
  assert.equal(turnOf(fresh, { start: 111, end: 120 }), 0);
  assert.equal(turnOf(fresh, { start: 101, end: 105 }), null);
});
