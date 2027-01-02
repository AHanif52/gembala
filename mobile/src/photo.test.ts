// @ts-nocheck -- run by `npm test` (node --test), not part of the app build
import { test } from "node:test";
import assert from "node:assert/strict";
import { fit, parts, upload } from "./photo.ts";

test("a tall screenshot keeps its width, a wide photo is cut to 2048", () => {
  assert.equal(fit(1080, 8000), 1);
  assert.equal(fit(4096, 3072), 0.5);
  assert.ok(1080 * fit(1080, 40000) * 40000 * fit(1080, 40000) <= 16e6 + 1);
});

test("parts go in order, whole, and only the last one says so", async () => {
  const bytes = Uint8Array.from({ length: 50_000 }, (_, i) => i % 251);
  const got = [];
  const id = await upload(async (m, p) => got.push(p), { bytes, thumb: "" });
  assert.deepEqual(got.map((p) => [p.id === id, p.part, p.last]), [[true, 0, false], [true, 1, false], [true, 2, true]]);
  assert.deepEqual(Buffer.concat(got.map((p) => Buffer.from(p.data, "base64"))), Buffer.from(bytes));
  assert.equal(parts(bytes).length, 3);
  await assert.rejects(upload(async (m, p) => { if (p.part === 1) throw new Error("offline"); }, { bytes, thumb: "" }), /offline/);
});
