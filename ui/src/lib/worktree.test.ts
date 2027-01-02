// @ts-nocheck -- run by `npm test` (node --test), not part of the app build
import test from "node:test";
import assert from "node:assert/strict";
import { addPath, planOf, runOf } from "./worktree.ts";

const files = [{ path: ".env", dir: false, size: 12, on: true }, { path: "ui/node_modules", dir: true, size: null, on: false }];

test("FR-133: without a remembered choice the daemon's defaults stand and nothing runs", () => {
  const p = planOf({ files, more: 3, saved: null });
  assert.deepEqual(p.files.map((f) => f.on), [true, false]);
  assert.deepEqual([p.more, p.cmd, p.keep], [3, "", false]);
  assert.deepEqual(planOf({ error: "x" }), { files: [], more: 0, cmd: "", keep: false });
});

test("FR-133: a remembered choice replaces the defaults and keeps files git doesn't ignore", () => {
  const p = planOf({ files, more: 0, saved: { copy: ["ui/node_modules", "notes.txt"], cmd: "npm ci" } });
  assert.deepEqual(p.files.map((f) => [f.path, f.on]), [[".env", false], ["ui/node_modules", true], ["notes.txt", true]]);
  assert.deepEqual([p.cmd, p.keep], ["npm ci", true]);
});

test("FR-133: a typed path is added once", () => {
  const off = [{ path: "a/b", dir: true, size: null, on: false }];
  assert.deepEqual(addPath(off, " ./a/b/ "), [{ ...off[0], on: true }]);
  assert.deepEqual(addPath(off, "  "), off);
  assert.equal(addPath(off, "c.txt").length, 2);
});

test("FR-133: the agent waits only for a command or after a failed copy", () => {
  const r = { dir: "/r.a", branch: "gembala/a", copy: [".env"], kept: [], add_ms: 400, copy_ms: 1 };
  assert.equal(runOf({ ...r, cmd: "" }, 5), null);
  assert.deepEqual([runOf({ ...r, cmd: "npm ci" }, 5).state, runOf({ ...r, cmd: "npm ci" }, 5).at], ["run", 5]);
  const bad = runOf({ ...r, cmd: "npm ci", failed: { code: "copy_outside", path: "x" } }, 5);
  assert.deepEqual([bad.state, bad.copyFailed.path], ["failed", "x"]);
});
