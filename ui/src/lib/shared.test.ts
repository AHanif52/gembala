// @ts-nocheck -- run by `npm test` (node --test), not part of the app build
import test from "node:test";
import assert from "node:assert/strict";
import { byPane, count, rows, spans } from "./shared.ts";

const claim = (pane, ...ranges) => ({ pane, sure: true, ranges, at: 1 });

test("each pane gets its shared files, clashing ones first, across machines", () => {
  const calm = { path: "a", overlap: [], who: [claim(1, [1, 2]), claim(2, [9, 9])] };
  const hot = { path: "b", overlap: [[5, 5]], who: [claim(1, [5, 5]), claim(3, [5, 5])] };
  const far = { path: "a", overlap: [], who: [claim(1_000_001, [1, 1]), claim(1_000_002, [2, 2])] };
  const got = byPane({ "": { "/r": [calm, hot] }, vps: { "/r": [far] } });
  assert.deepEqual(got[1].map((f) => f.path), ["b", "a"]);
  assert.deepEqual([got[2].length, got[3].length, got[1_000_001].length, got[4]], [1, 1, 1, undefined]);
});

test("line runs in words", () => {
  assert.equal(spans([[402, 431]], "sampai"), "402 sampai 431");
  assert.equal(spans([[5, 5], [10, 12]], "to"), "5, 10 to 12");
  assert.equal(spans([[1, 1], [3, 3], [5, 5], [7, 7]], "to"), "1, 3, 5, …");
  assert.equal(count([[402, 431], [5, 5]]), 31);
});

test("a diff line names whoever changed it, and nobody when it was there before", () => {
  const diff = ["diff --git a/x b/x", "--- a/x", "+++ b/x", "@@ -402,3 +402,4 @@ .tahap {", " atas", "+satu", "-lama", "+dua", "+dulu", " bawah", "@@ -500 +501 @@", "-a", "+-- b"].join("\n");
  const got = rows(diff, [claim(1, [403, 403]), claim(2, [404, 404], [501, 501])]);
  assert.deepEqual(got.map((r) => [r.n, r.t, r.by]), [[402, " ", []], [403, "+", [0]], [403, "-", [1]], [404, "+", [1]], [405, "+", []], [406, " ", []], [0, "@", []], [500, "-", [1]], [501, "+", [1]]]);
  assert.equal(got.at(-1).s, "-- b");
  assert.deepEqual(rows("", []), []);
});
