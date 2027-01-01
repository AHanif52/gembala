import { test } from "node:test";
import assert from "node:assert/strict";
import { quickOf } from "./quick.ts";

const no = { key: "esc", label: "Tolak" };
const d = (first: string, more = {}) => ({ ask: "npm test", options: [{ key: "1", label: first }, { key: "2", label: "2. Izinkan terus" }, no], ...more });

test("quick answer only for a plain one-time permission", () => {
  assert.deepEqual(quickOf(d("1. Izinkan"), true), { yes: "1", no: "esc" });
  assert.deepEqual(quickOf(d("1. Allow"), true), { yes: "1", no: "esc" });
  assert.equal(quickOf(d("1. Izinkan terus"), true), null, "always");
  assert.equal(quickOf(d("1. Pakai branch baru"), true), null, "raw agent text");
  assert.equal(quickOf(d("1. Izinkan", { ask: "rm -rf /tmp/a…" }), true), null, "cut command");
  assert.equal(quickOf(d("1. Izinkan", { password: true }), true), null, "password");
  assert.equal(quickOf({ ask: "npm test", options: [{ key: "1", label: "1. Izinkan" }] }, true), null, "no esc");
  assert.equal(quickOf(d("1. Izinkan", { ask: "", question: "Di mana?" }), true), null, "question");
  assert.equal(quickOf(d("1. Izinkan"), false), null, "view only");
});
