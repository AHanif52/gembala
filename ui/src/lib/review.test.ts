// @ts-nocheck -- run by `npm test` (node --test), not part of the app build
import test from "node:test";
import assert from "node:assert/strict";
import { next, noteText, split } from "./review.ts";

const row = (id, end, done = null, host = "") => ({ id, host, end, done });

test("waiting rows oldest first, only today's checked rows, newest first", () => {
  const now = new Date(2027, 0, 2, 14).getTime();
  const s = now / 1000;
  const { open, today } = split([row(1, 20), row(2, 10), row(3, 5, s - 60), row(4, 5, s - 30), row(5, 5, s - 20 * 3600)], now);
  assert.deepEqual([open.map((i) => i.id), today.map((i) => i.id)], [[2, 1], [4, 3]]);
});

test("the next row goes round and is none when nothing else waits; the same id on another machine is another row", () => {
  const q = [row(1, 1), row(1, 2, null, "vps"), row(2, 3)];
  assert.equal(next(q, q[0]), q[1]);
  assert.equal(next(q, q[2]), q[0]);
  assert.equal(next([q[0]], q[0]), undefined);
  assert.equal(next(q, row(9, 9)), q[0], "a checked row: back to the first one");
});

test("notes become one message, empty ones left out", () => {
  const n = (line, text) => ({ file: "a.ts", line, side: "new", quote: "  let x = 1;", text });
  assert.equal(noteText([n(4, " ganti "), n(9, "  ")], "Catatan:", (x) => `${x.file} baris ${x.line}`), "Catatan:\n\na.ts baris 4\n> let x = 1;\nganti");
});
