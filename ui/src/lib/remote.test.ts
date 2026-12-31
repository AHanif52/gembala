// @ts-nocheck -- run by `npm test` (node --test), not part of the app build
import { test } from "node:test";
import assert from "node:assert/strict";
import { cleanHosts, cleanSleepers, hostNameOk, nextSlot, placeSleepers, retryIn, slotOf } from "./remote.ts";

test("FR-114: host pane id carries its slot; local and dead (negative) ids have none", () => {
  assert.equal(slotOf(3_000_007), 3);
  assert.equal(slotOf(7), 0);
  assert.equal(slotOf(-4), 0);
  assert.equal(nextSlot([]), 1);
  assert.equal(nextSlot([{ name: "a", slot: 1 }, { name: "b", slot: 4 }]), 5);
});

test("FR-114: hosts from layout.json drop ssh options, bad paths, and repeats", () => {
  assert.ok(hostNameOk("devbox") && hostNameOk("me@10.0.0.2"));
  for (const bad of ["", "local", "-oProxyCommand=x", "a b", "a\nb"]) assert.ok(!hostNameOk(bad), bad);
  const raw = [
    { name: "devbox", slot: 1, bin: "/home/u/.local/bin/gembala" },
    { name: "devbox", slot: 2 },
    { name: "vps", slot: 1 },
    { name: "-oX", slot: 3 },
    { name: "vps", slot: 3, bin: "gembala; rm -rf ~" },
    { name: "big", slot: 1_000_000 },
  ];
  assert.deepEqual(cleanHosts(raw), [{ name: "devbox", slot: 1, bin: "/home/u/.local/bin/gembala" }, { name: "vps", slot: 3 }]);
  assert.deepEqual(cleanHosts("x"), []);
});

test("FR-114: reconnect waits grow to a minute", () => {
  assert.deepEqual([0, 1, 2, 3, 4, 9].map(retryIn), [5, 10, 20, 40, 60, 60]);
});

test("FR-125: sleeping panes of a host keep their tab, get one, or close", () => {
  const raw = [
    { key: "00000000000000a1", state: "tidur", name: "claude-1", agent: "claude", cwd: "/srv/app", session: "s-1", born: { profile: "claude" } },
    { key: "00000000000000b2", state: "keputus", name: "codex-1", agent: "codex", cwd: null, since: 1798700000, born: { profile: "codex" } },
    { key: "00000000000000c3", state: "aneh", name: 7, born: {} },
    { key: "00000000000000a1", name: "kembar" },
    { key: "../x" },
    null,
  ];
  const s = cleanSleepers(raw);
  assert.deepEqual(s.map((x) => [x.key.slice(-2), x.state, x.name, x.agent, x.profile, x.cwd, x.session]), [
    ["a1", "tidur", "claude-1", "claude", "claude", "/srv/app", "s-1"],
    ["b2", "keputus", "codex-1", "codex", "codex", null, undefined],
    ["c3", "tidur", "", "shell", "shell", null, undefined],
  ]);
  assert.deepEqual(s.map((x) => x.since), [0, 1798700000, 0]);
  assert.deepEqual(cleanSleepers("x"), []);
  const mine = [
    { pane: 3_000_001, hist: "00000000000000a1" }, // asleep on the host: stays
    { pane: 3_000_002, hist: "00000000000000ff" }, // the host forgot it: closes
    { pane: 3_000_003, hist: "00000000000000b2" }, // still running: untouched, so its key's sleeper is a stale one
    { pane: 3_000_004 }, // no key (old layout): closes
    { pane: 3_999_999, hist: "00000000000000ee" }, // an earlier placeholder whose sleeper is gone
  ];
  const r = placeSleepers(3, mine, [3_000_003], s);
  assert.deepEqual(r.keep.map((k) => [k.pane, k.rec.name]), [[3_000_001, "claude-1"]]);
  assert.deepEqual(r.gone, [3_000_002, 3_000_004, 3_999_999]);
  // ids from the top of the slot, skipping one this window already uses
  assert.deepEqual(r.extra.map((e) => [e.pane, e.rec.key.slice(-2)]), [[3_999_998, "b2"], [3_999_997, "c3"]]);
  assert.ok(r.extra.every((e) => slotOf(e.pane) === 3));
});

test("FR-114: a host keeps its shown name and its switch", () => {
  assert.deepEqual(cleanHosts([{ name: "agent", slot: 1, label: " VPS\n kantor ", off: true }, { name: "b", slot: 2, label: "b", off: "yes" }]), [
    { name: "agent", slot: 1, label: "VPS  kantor", off: true },
    { name: "b", slot: 2 },
  ]);
});
