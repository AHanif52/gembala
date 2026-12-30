// @ts-nocheck -- run by `npm test` (node --test), not part of the app build
import { test } from "node:test";
import assert from "node:assert/strict";
import { cleanHosts, hostNameOk, isHostCut, nextRetry, nextSlot, retryIn, slotOf } from "./remote.ts";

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

test("FR-114: failed retries step up backoff, manual retry resets it to 5s", () => {
  const t0 = 1_000_000;
  const r0 = nextRetry(undefined, t0, "timeout");
  assert.deepEqual(r0, { n: 0, at: t0 + 5_000, why: "timeout" });
  const r1 = nextRetry(r0, t0 + 5_000, "timeout");
  assert.deepEqual(r1, { n: 1, at: t0 + 15_000, why: "timeout" });
  const r2 = nextRetry(r1, t0 + 15_000, "refused");
  assert.deepEqual(r2, { n: 2, at: t0 + 35_000, why: "refused" });
  // user clicked "Connect now": backoff restarts from attempt 0 (5s)
  const reset = nextRetry(r2, t0 + 16_000, "still down", true);
  assert.deepEqual(reset, { n: 0, at: t0 + 21_000, why: "still down" });
});

test("FR-114: isHostCut is true only while disconnected or reconnecting", () => {
  assert.equal(isHostCut("lost"), true);
  assert.equal(isHostCut("connecting"), true);
  assert.equal(isHostCut(undefined), true);
  assert.equal(isHostCut("ok"), false);
  assert.equal(isHostCut("outdated"), false);
});
