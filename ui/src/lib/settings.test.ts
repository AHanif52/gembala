// @ts-nocheck -- run by `npm test` (node --test), not part of the app build
import test from "node:test";
import assert from "node:assert/strict";
import { GROUPS, INDEX, SECTIONS, find, ramHues, ramParts } from "./settings.ts";
import en from "./i18n/en.ts";
import id from "./i18n/id.ts";

const text = (k, or) => id[k] ?? or;

test("every section is in the menu once, and has its name, description, and searchable settings", () => {
  assert.deepEqual(GROUPS.flatMap((g) => g.items.map(([k]) => k)).sort(), [...SECTIONS].sort());
  for (const g of GROUPS) assert.ok(id[`set.group.${g.id}`]);
  for (const s of SECTIONS) assert.ok(id[`set.nav.${s}`] && id[`set.desc.${s}`] && INDEX[s]?.length, s);
});

test("every searchable label is a real string", () => {
  for (const k of Object.values(INDEX).flat()) assert.ok(id[k] && en[k], k);
});

test("search matches all words in the label or page name, and leads to the right page", () => {
  assert.deepEqual(find("  ", text, false), []);
  const [hit] = find("riwayat LAYAR", text, false);
  assert.deepEqual([hit.sec, hit.sub], ["tampilan", "more"]);
  assert.ok(find("tampilan huruf", text, false).some((h) => h.label === id["set.look.fontAria"]));
  assert.ok(find("diagnostik", text, false).length);
  assert.deepEqual(find("diagnostik", text, true), []);
});

test("RAM bar: 5 heaviest panes of at least 5%, the rest in one stretch, and the stretches add up to the total", () => {
  const pane = (name, rss) => ({ name, rss, cpu: 1 });
  const panes = [pane("a", 900), pane("b", 700), pane("c", 500), pane("d", 400), pane("e", 300), pane("f", 250), pane("tiny", 20), pane("", 10)];
  const self = { rss: 920, cpu: 2 };
  const parts = ramParts(panes, self);
  const total = panes.reduce((s, p) => s + p.rss, 0) + self.rss;
  assert.equal(parts.reduce((s, p) => s + p.rss, 0), total);
  assert.deepEqual(parts.map((p) => p.kind), ["pane", "pane", "pane", "pane", "pane", "rest", "self"]);
  assert.deepEqual(parts.slice(0, 5).map((p) => p.name), ["a", "b", "c", "d", "e"]);
  // the sixth pane is big enough but there are only 5 slots; the small ones never get one
  assert.deepEqual(parts[5].names, ["f", "tiny", ""]);
  assert.equal(parts[5].rss, 280);
  assert.equal(parts[5].cpu, 3);
  // below 5% = no stretch of its own even with slots free; nothing left over = no "rest"
  assert.deepEqual(ramParts([pane("big", 960), pane("small", 40)], { rss: 0, cpu: 0 }).map((p) => [p.kind, p.rss]), [["pane", 960], ["rest", 40], ["self", 0]]);
  assert.deepEqual(ramParts([pane("only", 100)], self).map((p) => p.kind), ["pane", "self"]);
  assert.deepEqual(ramParts([], self).map((p) => p.kind), ["self"]);
});

test("RAM bar: a pane keeps its colour when the order changes", () => {
  const held = new Map();
  assert.deepEqual(ramHues(held, ["a", "b", "c"]), [0, 1, 2]);
  assert.deepEqual(ramHues(held, ["c", "a", "b"]), [2, 0, 1]);
  // b left the bar, d is new: d takes a free slot, never the one a shown pane holds
  assert.deepEqual(ramHues(held, ["c", "d", "a"]), [2, 1, 0]);
  // b comes back while its old slot is taken: two shown panes never share a colour
  const back = ramHues(held, ["a", "b", "c", "d"]);
  assert.equal(new Set(back).size, 4);
});
