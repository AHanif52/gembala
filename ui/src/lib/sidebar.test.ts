// @ts-nocheck -- run by `npm test` (node --test), not part of the app build
import test from "node:test";
import assert from "node:assert/strict";
import { agentTabs, initials, belowOf, keepTab, muted, muteEnd, paneState, shown, sideOf, stageBar, statusCounts } from "./sidebar.ts";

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

test("FR-129 sidebar size and what it shows: saved values, anything else = defaults", () => {
  assert.deepEqual(sideOf({}), { size: "full", show: { load: true, model: true, quota: true } });
  assert.deepEqual(sideOf({ side_size: "compact", side_show: { model: false } }), { size: "compact", show: { load: true, model: false, quota: true } });
  assert.deepEqual(sideOf({ side_size: "tiny", side_show: "x" }), { size: "full", show: { load: true, model: true, quota: true } });
});

test("FR-129 'Yang butuh lu aja': a waiting pane or helper keeps its tab, the open tab always stays", () => {
  const tab = (id, ...ps) => ({ id, title: id, focus: ps[0], tree: ps.length > 1 ? { dir: "row", a: { pane: ps[0] }, b: { pane: ps[1] }, ratio: 0.5 } : { pane: ps[0] } });
  const need = new Set([2, 7]);
  assert.equal(keepTab(tab("a", 1), [], need, undefined), false);
  assert.equal(keepTab(tab("b", 1, 2), [], need, undefined), true, "the second pane of a split waits");
  assert.equal(keepTab(tab("c", 3), [tab("h", 7)], need, undefined), true, "a helper under it waits");
  assert.equal(keepTab(tab("d", 4), [], need, "d"), true, "the tab on screen");
});

test("FR-129: pinned tabs come first, each group keeps its array order", () => {
  const tabs = [{ id: "a" }, { id: "b", pinned: true }, { id: "c" }, { id: "d", pinned: true }];
  assert.deepEqual(shown(tabs).map((t) => t.id), ["b", "d", "a", "c"]);
  assert.deepEqual(tabs.map((t) => t.id), ["a", "b", "c", "d"]);
});

test("FR-129: quiet for an hour, until tomorrow 08.00, until turned on", () => {
  const night = new Date(2027, 0, 1, 23, 30).getTime();
  assert.equal(muteEnd("hour", night), night + 3_600_000);
  assert.equal(muteEnd("morning", night), new Date(2027, 0, 2, 8, 0).getTime());
  const early = new Date(2027, 0, 1, 6, 0).getTime();
  assert.equal(muteEnd("morning", early), new Date(2027, 0, 1, 8, 0).getTime());
  assert.equal(muteEnd("on", night), -1);
  assert.equal(muted({ mute: -1 }, night), true);
  assert.equal(muted({ mute: night + 1 }, night), true);
  assert.equal(muted({ mute: night }, night), false);
  assert.equal(muted({}, night), false);
});

test("FR-129: the tabs below follow the visible order, never a helper shown above", () => {
  const A = { id: "a" }, P = { id: "p", pinned: true }, h = { id: "h", parent: "p" }, B = { id: "b" };
  const tabs = [A, P, h, B];
  assert.deepEqual(belowOf(tabs, A).map((t) => t.id), ["b"]);
  assert.deepEqual(belowOf(tabs, P).map((t) => t.id), ["a", "b"]);
  assert.deepEqual(belowOf(tabs, h).map((t) => t.id), ["a", "b"]);
  assert.deepEqual(belowOf(tabs, B), []);
});
