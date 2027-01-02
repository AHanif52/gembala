// @ts-nocheck -- run by `npm test` (node --test), not part of the app build
import test from "node:test";
import assert from "node:assert/strict";
import { gb, gbWhole, loadOf, others, portText, sum } from "./load.ts";

const G = 1024 ** 3;
const at = (t, busy, total, panes, daemon = 0) => ({
  ram: { total: 16 * G, available: 5 * G }, cpu: { busy, total }, cores: 4, at: t, daemon: { rss: 0.1 * G, cpu_ms: daemon },
  panes: Object.entries(panes).map(([pane, cpu_ms]) => ({ pane: +pane, rss: G, cpu_ms })),
});

test("load: the first answer has memory but no CPU; the second gives shares of the whole machine", () => {
  const a = at(1000, 100, 1000, { 6: 0, 7: 500 });
  assert.equal(loadOf(null, a).cpu, null);
  assert.equal(loadOf(null, a).used, 11 * G);
  assert.equal(loadOf(null, a).panes[6].cpu, null);
  // 5 s on 4 cores = 20000 ms of CPU time
  const l = loadOf(a, at(6000, 600, 2000, { 6: 10_000, 7: 500, 8: 90 }, 400));
  assert.deepEqual([l.cpu, l.panes[6].cpu, l.panes[7].cpu, l.panes[8].cpu, l.daemon.cpu], [50, 50, 0, null, 2]);
});

test("load: a child that ended or a daemon that restarted never gives a negative or huge share", () => {
  assert.equal(loadOf(at(1000, 1, 2, { 6: 900 }), at(6000, 2, 4, { 6: 100 })).panes[6].cpu, 0);
  const l = loadOf(at(9000, 500, 900, { 6: 900 }), at(10, 600, 1000, { 6: 1000 }));
  assert.deepEqual([l.cpu, l.panes[6].cpu], [null, null]);
});

test("load: an older daemon without counters still shows memory", () => {
  const l = loadOf(at(1, 1, 1, {}), { ram: { total: 2 * G, available: G }, panes: [{ pane: 1, rss: G }] });
  assert.deepEqual([l.cpu, l.used, l.panes[1]], [null, G, { rss: G, cpu: null }]);
});

test("load: other apps = the machine minus what is known, never below zero", () => {
  const l = { cpu: 40, used: 10 * G, total: 16 * G, panes: {}, daemon: { rss: 0, cpu: 0 } };
  assert.deepEqual(others(l, [{ cpu: 30, rss: 4 * G }, { cpu: null, rss: G }]), { cpu: 10, rss: 5 * G });
  assert.deepEqual(others(l, [{ cpu: 90, rss: 40 * G }]), { cpu: 0, rss: 0 });
  assert.equal(sum([{ cpu: null, rss: 1 }]).cpu, null);
});

test("load: sizes", () => {
  assert.equal(gb(0.74 * G, "id"), "0,7 GB");
  assert.equal(gb(11.2 * G, "en"), "11.2 GB");
  assert.equal(gbWhole(953 * 1024 ** 2), "1 GB");
});

test("FR-134: the port chip names the lowest port and counts the rest once", () => {
  const p = (port, pid = 1) => ({ pane: 1, pid, name: "node", port, open: false });
  assert.equal(portText([]), "");
  assert.equal(portText([p(5173)]), "5173");
  assert.equal(portText([p(8080), p(3000), p(3000, 2)]), "3000 +1");
});
