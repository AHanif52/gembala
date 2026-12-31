// @ts-nocheck -- run by `npm test` (node --test), not part of the app build
import { strict as assert } from "node:assert";
import { test } from "node:test";
import { cleanGrid, crossLink, gridInsert, gridLines, gridMove, gridRects, ownerDot, relCount, relRows, splitRows, subtabRows } from "./subtabs.ts";

const kinds = (rows) => rows.map((r) => `${r.kind}:${r.tab.id}`);
const none = () => false;
const ids = (row) => row.children.map((t) => t.id);

test("helpers live in one rail under their owner, a single helper too, never as rows of their own", () => {
  const tabs = [{ id: "other" }, { id: "owner", helpersOpen: true }, { id: "h1", parent: "owner" }];
  const rows = subtabRows(tabs, none);
  assert.deepEqual(kinds(rows), ["tab:other", "tab:owner", "rel:owner"]);
  assert.deepEqual(ids(rows[2]), ["h1"]);
  assert.deepEqual(rows.slice(0, 2).map((r) => [r.count, r.open]), [[0, false], [1, true]]);
});

test("the rail opens on its own when a helper needs a look; a manual open or close wins", () => {
  const mk = (helpersOpen) => [{ id: "owner", helpersOpen }, { id: "w", parent: "owner" }, { id: "x", parent: "owner" }];
  const w = (t) => t.id === "w";
  assert.deepEqual(kinds(subtabRows(mk(undefined), none)), ["tab:owner"]);
  assert.deepEqual(kinds(subtabRows(mk(undefined), w)), ["tab:owner", "rel:owner"]);
  assert.deepEqual(kinds(subtabRows(mk(false), w)), ["tab:owner"]);
  assert.deepEqual(kinds(subtabRows(mk(true), none)), ["tab:owner", "rel:owner"]);
  assert.equal(subtabRows(mk(false), w)[0].count, 2); // the chip still counts while folded
});

test("subagents only: a chip and a rail without helpers, also under their own split pane", () => {
  const one = subtabRows([{ id: "o", helpersOpen: true }], none, () => 2);
  assert.deepEqual(one.map((r) => [r.kind, r.count, r.subagents]), [["tab", 1, undefined], ["rel", undefined, 2]]);
  const split = subtabRows([{ id: "o", helpersOpen: true }], none, (t, pane) => (pane === 41 ? 3 : 0), sp([41, 45]));
  assert.deepEqual(split.map((r) => `${r.kind}:${r.pane ?? ""}`), ["tab:", "pane:41", "rel:41", "pane:45"]);
  assert.equal(split[0].count, 1);
});

test("relCount: helpers plus one line per pane with subagents", () => {
  assert.equal(relCount(0, []), 0);
  assert.equal(relCount(4, [2]), 5);
  assert.equal(relCount(1, [0, 3, 1]), 3);
});

test("relRows: who needs the user first, then working, done, idle; opening order inside a group", () => {
  const kids = ["i1", "d1", "w1", "a1", "b1", "w2", "i2"].map((id) => ({ id }));
  const info = (t) => ({ dot: { i: "idle", d: "done", w: "working", a: "approve", b: "blocked" }[t.id[0]], word: t.id });
  const rows = relRows(kids, 2, info);
  assert.deepEqual(rows[0], { kind: "relHead", count: 7, needs: 2 });
  assert.deepEqual(rows.slice(1, -1).map((r) => r.word), ["b1", "a1", "w1", "w2", "d1", "i1", "i2"]);
  assert.deepEqual(rows.at(-1), { kind: "relOther", subagents: 2 });
  assert.deepEqual(relRows(kids.slice(0, 1), 0, info).map((r) => r.kind), ["relHead", "rel"]);
  assert.deepEqual(relRows([], 1, info).map((r) => r.kind), ["relOther"]);
});

test("ownerDot: one helper that needs the user is enough; the owner's own status counts too", () => {
  assert.equal(ownerDot("done", ["idle", "blocked", "working"]), "blocked");
  assert.equal(ownerDot("idle", ["done", "working"]), "working");
  assert.equal(ownerDot("blocked", ["working"]), "blocked");
  assert.equal(ownerDot("done", []), "done");
});

test("crossLink: nothing in the same workspace and host, otherwise names what differs", () => {
  const at = (ws, host) => ({ ws, host });
  assert.equal(crossLink(at("a", "mac"), at("a", "mac")), null);
  assert.deepEqual(crossLink(at("a", "mac"), at("b", "mac")), { from: "a", to: "b", host: false });
  assert.deepEqual(crossLink(at("a", "mac"), at("a", "devbox")), { from: "mac", to: "devbox", host: true });
});

test("harness stages sit in their owner's rail, one without an owner is a normal tab", () => {
  const tabs = [{ id: "owner", helpersOpen: true }, { id: "stage-work", parent: "owner" }, { id: "stage-review", parent: "owner" }, { id: "unowned-stage" }];
  const rows = subtabRows(tabs, none);
  assert.deepEqual(kinds(rows), ["tab:owner", "rel:owner", "tab:unowned-stage"]);
  assert.deepEqual(ids(rows[1]), ["stage-work", "stage-review"]);
});

const owner = { id: "o" };
const kids = [{ id: "a", parent: "o" }, { id: "b", parent: "o" }, { id: "c", parent: "o" }, { id: "d", parent: "o" }, { id: "x", parent: "other" }];
const all = [owner, ...kids];

test("cleanGrid drops missing, foreign and duplicate ids, keeps the owner, caps at 4, <2 = none", () => {
  assert.equal(cleanGrid({ id: "o" }, all), undefined);
  assert.deepEqual(cleanGrid({ id: "o", grid: ["o", "a", "gone", "x", "a", "b"] }, all), ["o", "a", "b"]);
  assert.deepEqual(cleanGrid({ id: "o", grid: ["a", "b"] }, all), ["o", "a", "b"]);
  assert.deepEqual(cleanGrid({ id: "o", grid: ["a", "b", "c", "d", "o"] }, all), ["a", "b", "c", "o"]);
  assert.equal(cleanGrid({ id: "o", grid: ["o", "gone"] }, all), undefined);
  assert.equal(cleanGrid({ id: "o", grid: ["o"] }, all), undefined);
});

const area = (rs) => rs.reduce((s, r) => s + r.w * r.h, 0);

test("gridRects: 2/3/4 panes, columns and rows, ratio, always fills the box", () => {
  assert.deepEqual(gridRects(2), [{ x: 0, y: 0, w: 0.5, h: 1 }, { x: 0.5, y: 0, w: 0.5, h: 1 }]);
  assert.deepEqual(gridRects(2, true, { y: 0.25 }), [{ x: 0, y: 0, w: 1, h: 0.25 }, { x: 0, y: 0.25, w: 1, h: 0.75 }]);
  assert.deepEqual(gridRects(3, false, { x: 0.75, y: 0.25 }), [{ x: 0, y: 0, w: 0.75, h: 1 }, { x: 0.75, y: 0, w: 0.25, h: 0.25 }, { x: 0.75, y: 0.25, w: 0.25, h: 0.75 }]);
  assert.deepEqual(gridRects(3, true)[0], { x: 0, y: 0, w: 1, h: 0.5 });
  assert.equal(gridRects(3, true).length, 3);
  assert.deepEqual(gridRects(4, false, { x: 0.25, y: 0.75 })[3], { x: 0.25, y: 0.75, w: 0.75, h: 0.25 });
  for (const n of [2, 3, 4]) for (const rows of [false, true]) assert.ok(Math.abs(area(gridRects(n, rows, { x: 0.37, y: 0.64 })) - 1) < 1e-9);
  // out of range or junk ratios are clamped to 0.2..0.8
  assert.equal(gridRects(2, false, { x: 0.01 })[0].w, 0.2);
  assert.equal(gridRects(2, false, { x: 5 })[0].w, 0.8);
  assert.equal(gridRects(2, false, { x: NaN })[0].w, 0.5);
});

test("gridLines: one divider for 2, two for 3 and 4", () => {
  assert.deepEqual(gridLines(2), [{ axis: "x", x: 0.5, y: 0, len: 1 }]);
  assert.deepEqual(gridLines(2, true), [{ axis: "y", x: 0, y: 0.5, len: 1 }]);
  assert.equal(gridLines(3).length, 2);
  assert.deepEqual(gridLines(3)[1], { axis: "y", x: 0.5, y: 0.5, len: 0.5 });
  assert.equal(gridLines(4).length, 2);
  assert.equal(gridLines(1).length, 0);
});

test("gridInsert: into a slot, new grid from owner, full = refused, foreign helper refused", () => {
  assert.deepEqual(gridInsert(owner, all, "a", 1), ["o", "a"]);
  assert.deepEqual(gridInsert(owner, all, "a", 0), ["a", "o"]);
  assert.deepEqual(gridInsert({ id: "o", grid: ["o", "a"] }, all, "b", 1), ["o", "b", "a"]);
  assert.equal(gridInsert({ id: "o", grid: ["o", "a", "b", "c"] }, all, "d", 2), null);
  assert.equal(gridInsert(owner, all, "x", 1), null);
  assert.deepEqual(gridInsert({ id: "o", grid: ["o", "a"] }, all, "a", 0), ["o", "a"]);
});

test("gridMove: swap two slots, or reorder like a chip drag", () => {
  assert.deepEqual(gridMove(["o", "a", "b"], 0, 2, true), ["b", "a", "o"]);
  assert.deepEqual(gridMove(["o", "a", "b"], 2, 0, false), ["b", "o", "a"]);
  assert.deepEqual(gridMove(["o", "a"], 1, 1, true), ["o", "a"]);
  assert.deepEqual(gridMove(["o", "a"], 0, 5, true), ["o", "a"]);
});

test("split tab: agents get rows, idle shells fold, only-shells stays one row", () => {
  const agent = (p) => p === 1 || p === 7;
  const busy = (p) => p === 9;
  assert.deepEqual(splitRows([1, 6], agent, busy), { rows: [1], folded: [6] });
  assert.deepEqual(splitRows([1, 9, 6, 7], agent, busy), { rows: [1, 9, 7], folded: [6] });
  assert.deepEqual(splitRows([6, 9], agent, busy), { rows: [6, 9], folded: [] }); // only shells: one row per pane, nothing to fold into
  assert.equal(splitRows([1], agent, busy), null);
});

const sp = (rows, folded = []) => () => ({ rows, folded });

test("split tab: a rail hangs under the pane that opened its helpers, unclaimed ones follow, +N shell comes last", () => {
  const tabs = [{ id: "o", helpersOpen: true }, { id: "h", parent: "o", opener: 41 }, { id: "x", parent: "o" }];
  const key = (r) => `${r.kind}:${r.pane ?? ""}:${r.children?.map((t) => t.id) ?? ""}`;
  const rows = subtabRows(tabs, none, undefined, sp([41, 45], [46]));
  assert.deepEqual(rows.map(key), ["tab::", "pane:41:", "rel:41:h", "pane:45:", "rel::x", "fold::"]);
  assert.equal(rows[0].count, 2);
});

test("a helper whose opener is gone from the tab, or that has none, is not lost", () => {
  const tabs = [{ id: "o", helpersOpen: true }, { id: "gone", parent: "o", opener: 99 }, { id: "none", parent: "o" }];
  const rows = subtabRows(tabs, none, undefined, sp([41, 45]));
  assert.deepEqual(kinds(rows), ["tab:o", "pane:o", "pane:o", "rel:o"]);
  assert.deepEqual(ids(rows.at(-1)), ["gone", "none"]);
});

test("an opened shell fold lists the folded panes as rows and still offers the fold button", () => {
  const tabs = [{ id: "o", shellsOpen: true }];
  assert.deepEqual(subtabRows(tabs, none, undefined, sp([41], [46])).map((r) => `${r.kind}:${r.pane ?? ""}`), ["tab:", "pane:41", "pane:46", "fold:"]);
});
