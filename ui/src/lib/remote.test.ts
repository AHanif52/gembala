// @ts-nocheck -- run by `npm test` (node --test), not part of the app build
import { test } from "node:test";
import assert from "node:assert/strict";
import { cleanHosts, hostNameOk, nextSlot, retryIn, slotOf } from "./remote.ts";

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
