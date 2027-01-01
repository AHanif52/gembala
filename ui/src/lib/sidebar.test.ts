// @ts-nocheck -- run by `npm test` (node --test), not part of the app build
import test from "node:test";
import assert from "node:assert/strict";
import { agentTabs, initials, paneState, stageBar, statusCounts } from "./sidebar.ts";

const p = (status, more = {}) => paneState({ status, limit: false, cut: false, ...more });

test("pane state: a cut host hides the last status, waiting for the user goes before a limit", () => {
  assert.equal(p("blocked", { cut: true }), "cut");
  assert.equal(p("blocked", { limit: true }), "need");
  assert.equal(p("", { limit: true }), "stuck");
  assert.deepEqual(["working", "done", "approve", ""].map((s) => p(s)), ["work", "done", "approve", "idle"]);
});

test("status head: one bar per pane, approve counts as needs you, zero words left out", () => {
  const r = statusCounts(["idle", "work", "approve", "need", "work", "stuck"]);
  assert.deepEqual(r.bars, ["need", "approve", "work", "work", "stuck", "idle"]);
  assert.deepEqual(r.counts, [{ word: "need", n: 2 }, { word: "work", n: 2 }, { word: "stuck", n: 1 }, { word: "idle", n: 1 }]);
  assert.deepEqual(statusCounts([]), { bars: [], counts: [] });
});

test("folded rail: initials of a name", () => {
  const names = ["Issue Prod", "gembala", "BRD", "POC Reboundary 2", "api-server", "UI", "x", "~", "Élan vital", "日本語"];
  assert.deepEqual(names.map(initials), ["IP", "GE", "BRD", "PR", "AS", "UI", "X", "", "ÉV", "日本語"]);
});

test("harness row: the gate is the current stage; a finished run has every stage done", () => {
  const steps = [1, 2, 3];
  assert.deepEqual(stageBar({ state: "gate", current: 2, gate: 1, steps }), { at: 2, marks: ["done", "now", "todo"] });
  assert.deepEqual(stageBar({ state: "idle", current: null, gate: null, steps }), { at: 1, marks: ["now", "todo", "todo"] });
  assert.deepEqual(stageBar({ state: "done", current: null, gate: null, steps }), { at: 3, marks: ["done", "done", "done"] });
});

test("Chat: only agent tabs, a split keeps its agent, an owner stays for its agent helper", () => {
  const tabs = [
    { id: "sh", tree: { pane: 1 } },
    { id: "ag", tree: { pane: 2 } },
    { id: "split", tree: { dir: "row", ratio: 0.5, a: { pane: 3 }, b: { pane: 4 } } },
    { id: "own", tree: { pane: 5 } },
    { id: "kid", parent: "own", tree: { pane: 6 } },
    { id: "shkid", parent: "ag", tree: { pane: 7 } },
  ];
  const agents = new Set([2, 4, 6]);
  assert.deepEqual(agentTabs(tabs, (p) => agents.has(p)).map((t) => t.id), ["ag", "split", "own", "kid"]);
  assert.deepEqual(agentTabs(tabs, () => false), []);
});
