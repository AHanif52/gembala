// @ts-nocheck -- run by `npm test` (node --test), not part of the app build
import { test } from "node:test";
import assert from "node:assert/strict";
import { agentFits, cleanConsoles, evaluateHostFlow, hostQuiet, installCmd, sshTarget, hostNameOk, needsInteractiveSsh, parseHostVersion, ramLine, shortFp } from "./hosts.ts";

test("hostNameOk rejects invalid and reserved names", () => {
  assert.equal(hostNameOk("devbox"), true);
  assert.equal(hostNameOk("aufa@10.0.4.12"), true);
  for (const bad of ["", "   ", "local", "-oProxyCommand=id", "dev box", "a\nb"]) {
    assert.equal(hostNameOk(bad), false, bad);
  }
});

test("parseHostVersion and shortFp", () => {
  assert.equal(parseHostVersion("gembala 0.1.18"), "0.1.18");
  assert.equal(parseHostVersion("v0.2.0"), "0.2.0");
  assert.equal(parseHostVersion(""), "");
  assert.equal(shortFp("deadbeef0123456789"), "deadbeef");
});

test("SSH interactive failure offers terminal command `ssh <name> true`", () => {
  assert.equal(needsInteractiveSsh("Host key verification failed."), true);
  assert.equal(needsInteractiveSsh("Permission denied (publickey,password)."), true);
  assert.equal(needsInteractiveSsh("BatchMode enabled, cannot prompt"), true);
  assert.equal(needsInteractiveSsh("ssh: Could not resolve hostname nope"), false);

  const v = evaluateHostFlow({ name: "devbox", appVer: "0.1.18", checkError: "Host key verification failed.\n" });
  assert.equal(v.card, "ssh_interactive");
  assert.equal(v.terminalCmd, "ssh devbox true");
  assert.equal(v.steps[0].state, "fail");
  assert.equal(v.canAdd, false);
  assert.equal(v.canRetry, true);

  const dns = evaluateHostFlow({ name: "nope", appVer: "0.1.18", checkError: "Could not resolve hostname nope" });
  assert.equal(dns.card, "ssh_error");
  assert.equal(dns.terminalCmd, undefined);
});

test("missing gembala shows install card; older version or host_outdated shows outdated card", () => {
  const missing = evaluateHostFlow({
    name: "devbox",
    appVer: "0.1.18",
    check: { ssh: true, gembala: "", version: "", linger: "yes", os: "Linux" },
  });
  assert.equal(missing.card, "install");
  assert.equal(missing.steps[0].state, "ok");
  assert.equal(missing.steps[1].state, "fail");
  assert.equal(missing.canAdd, false);

  const oldVer = evaluateHostFlow({
    name: "devbox",
    appVer: "0.1.18",
    check: { ssh: true, gembala: "/usr/local/bin/gembala", version: "gembala 0.1.17", linger: "yes", os: "Linux" },
  });
  assert.equal(oldVer.card, "outdated");
  assert.equal(oldVer.steps[1].state, "fail");
  assert.equal(oldVer.bin, "/usr/local/bin/gembala");

  const outdatedConnect = evaluateHostFlow({
    name: "devbox",
    appVer: "0.1.18",
    check: { ssh: true, gembala: "/usr/local/bin/gembala", version: "", linger: "yes", os: "Linux" },
    pairError: "host_outdated",
  });
  assert.equal(outdatedConnect.card, "outdated");
  assert.equal(outdatedConnect.steps[1].state, "fail");
});

test("linger=no warns but still allows pairing and adding", () => {
  const v = evaluateHostFlow({
    name: "devbox",
    appVer: "0.1.18",
    check: { ssh: true, gembala: "/home/u/.local/bin/gembala", version: "0.1.18", linger: "no", os: "Linux" },
    pairStatus: "paired",
  });
  assert.equal(v.steps[2].state, "warn");
  assert.equal(v.steps[3].state, "ok");
  assert.equal(v.card, "linger");
  assert.equal(v.canAdd, true);
  assert.equal(v.bin, "/home/u/.local/bin/gembala");
});

test("pending and paired flows", () => {
  const pending = evaluateHostFlow({
    name: "devbox",
    appVer: "0.1.18",
    check: { ssh: true, gembala: "/usr/local/bin/gembala", version: "0.1.18", linger: "yes", os: "Linux" },
    pairStatus: "pending",
  });
  assert.equal(pending.card, "pair_pending");
  assert.equal(pending.steps[3].state, "warn");
  assert.equal(pending.canAdd, false);
  assert.equal(pending.canRetry, true);

  const ok = evaluateHostFlow({
    name: "devbox",
    appVer: "0.1.18",
    check: { ssh: true, gembala: "/usr/local/bin/gembala", version: "0.1.18", linger: "unknown", os: "Linux" },
    pairStatus: "paired",
  });
  assert.equal(ok.card, "paired");
  assert.equal(ok.steps.every((s) => s.state === "ok"), true);
  assert.equal(ok.canAdd, true);
});

test("FR-125: a host's RAM line reads like its plan", () => {
  const MB = 1024 ** 2;
  assert.deepEqual(ramLine({ ram: { total: 953 * MB, available: 340 * MB } }), { used: "0.6", total: "1" });
  assert.deepEqual(ramLine({ ram: { total: 1953 * MB, available: 1953 * MB } }), { used: "0.0", total: "2" });
  assert.deepEqual(ramLine({ ram: { total: 64000 * MB, available: 20000 * MB } }), { used: "43", total: "63" });
  assert.deepEqual(ramLine({ ram: { total: 300 * MB, available: 400 * MB } }), { used: "0.0", total: "1" });
});

test("FR-127: a host's console state is cleaned, an older host has none", () => {
  assert.equal(cleanConsoles(null), null);
  assert.equal(cleanConsoles({ error: "unknown_method" }), null);
  const c = cleanConsoles({ on: true, fp: "ab", sessions: [{ id: 3, from: "10.0.0.9", since: 5, pane: 1000002, size: { rows: 23, cols: 80 } }, { id: 4, size: { rows: 0, cols: 80 } }, { from: "x" }, null] });
  assert.deepEqual(c, {
    on: true, fp: "ab", locked: false,
    sessions: [
      { id: 3, from: "10.0.0.9", since: 5, pane: 1000002, size: { rows: 23, cols: 80 } },
      { id: 4, from: "", since: 0, pane: null, size: null },
    ],
  });
});

test("FR-114: an update that waits for quiet doesn't run over a working agent or shell", () => {
  assert.equal(hostQuiet([]), true);
  assert.equal(hostQuiet([{ status: "idle", busy: "claude" }, { status: "done", busy: "codex" }, { status: "", busy: null }]), true);
  assert.equal(hostQuiet([{ status: "working", busy: "claude" }]), false);
  assert.equal(hostQuiet([{ status: "blocked", busy: "claude" }]), false);
  assert.equal(hostQuiet([{ status: "", busy: "npm" }]), false);
  assert.equal(hostQuiet([null]), false);
});

test("FR-114: what an ssh config entry and the install command say", () => {
  assert.equal(sshTarget({ name: "devbox", user: "aufa", addr: "10.0.4.12", via: "" }), "aufa@10.0.4.12");
  assert.equal(sshTarget({ name: "nas", user: "aufa", addr: "", via: "" }), "aufa@nas");
  assert.equal(sshTarget({ name: "nas", user: "", addr: "", via: "" }), "");
  assert.match(installCmd("devbox", "0.1.19"), /^ssh devbox '[^']*v0\.1\.19\/gembala-0\.1\.19-linux-\$\(uname -m\)\.tar\.gz[^']*'$/);
});

test("FR-125: an agent is only installed where it leaves a gigabyte free", () => {
  assert.equal(agentFits("claude", { available: 2 * 1024 ** 3 }), true);
  assert.equal(agentFits("claude", { available: 1.5 * 1024 ** 3 }), false);
  assert.equal(agentFits("claude", null), true);
});

test("tailnet rows, target and user (pen 148)", async () => {
  const { tsRows, tsTarget, tsUserOk } = await import("./hosts.ts");
  const peers = [
    { name: "devbox", os: "linux", ip: "100.64.0.2", online: true },
    { name: "nas", os: "linux", ip: "100.64.0.3", online: false },
    { name: "mac", os: "macOS", ip: "100.64.0.4", online: true },
    { name: "phone", os: "android", ip: null, online: true },
    { name: "vps", os: "linux", ip: "100.64.0.5", online: true },
  ];
  const r = tsRows(peers, ["raka@100.64.0.5", "devbox-old"]);
  assert.deepEqual(r.map((p) => [p.name, p.pick]), [["devbox", true], ["nas", false], ["mac", false]]);
  // added earlier through an ~/.ssh/config alias: its HostName is an IP or a MagicDNS name (short or full)
  const ts = [
    { name: "devbox", os: "linux", ip: "100.64.0.2", online: true, dns: "devbox.x.ts.net" },
    { name: "nas", os: "linux", ip: "100.64.0.3", online: true, dns: "nas.x.ts.net" },
    { name: "box3", os: "linux", ip: "100.64.0.7", online: true, dns: "box3.x.ts.net" },
    { name: "free", os: "linux", ip: "100.64.0.8", online: true, dns: "free.x.ts.net" },
  ];
  assert.deepEqual(tsRows(ts, ["kantor", "100.64.0.2", "NAS.x.ts.net", "box3"]).map((p) => p.name), ["free"]);
  assert.equal(tsTarget("100.64.0.2", "raka"), "raka@100.64.0.2");
  assert.equal(tsTarget("100.64.0.2", ""), "100.64.0.2");
  for (const ok of ["", "raka", "a.b-c_d"]) assert.equal(tsUserOk(ok), true, ok);
  for (const bad of ["-oProxyCommand=x", "a b", "a@b", "a\nb"]) assert.equal(tsUserOk(bad), false, bad);
});
