import assert from "node:assert/strict";
import { test } from "node:test";
import { gbTotal, gbUsed, loadOf, mb, parts, upFor } from "./mesin.ts";

const G = 1024 ** 3, M = 1024 ** 2;

test("RAM bar: agents, Gembala and the rest of the machine; CPU needs two answers", () => {
  const a = { ram: { total: G, available: 0.4 * G }, cpu: { busy: 100, total: 1000 }, at: 1000, cores: 1, daemon: { rss: 30 * M, cpu_ms: 0 }, panes: [{ pane: 1, rss: 350 * M, cpu_ms: 0 }] };
  const b = { ...a, cpu: { busy: 220, total: 2000 }, at: 2000 };
  assert.equal(loadOf(null, a).cpu, null);
  assert.equal(Math.round(loadOf(a, b).cpu!), 12);
  const p = parts(loadOf(a, b));
  assert.deepEqual([mb(p.agents), mb(p.gembala), Math.round(p.system / M)], [350, 30, 234]);
  // shared memory can make the parts bigger than the whole: the rest never goes below zero
  assert.equal(parts(loadOf(null, { ...a, ram: { total: G, available: 0.9 * G } })).system, 0);
});

test("sizes and uptime read like the screen", () => {
  assert.equal(gbUsed(0.62 * G, "id-ID"), "0,6");
  assert.equal(gbUsed(12.4 * G, "en"), "12");
  assert.equal(gbTotal(953 * M), "1");
  assert.deepEqual([upFor(5 * 60000), upFor(3 * 3600000), upFor(9 * 86400000)], [{ n: 5, unit: "m" }, { n: 3, unit: "h" }, { n: 9, unit: "d" }]);
});
