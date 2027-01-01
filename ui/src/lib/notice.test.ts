// @ts-nocheck -- run by `npm test` (node --test), not part of the app build
import { test } from "node:test";
import assert from "node:assert/strict";
import { KINDS, popGone, appendDraft, fixPane, lastLines, retryable, popStack, trayRest, awayLanes, bannerApp, deliver, blockedKind, clear, enabled, newState, noteGroups, placeOf, plan, popChoices, popQuick, popReady, rowMark, stillOpen, settle, soundOn, where } from "./notice.ts";

const ev = (pane, kind, now, over = {}) => ({
  pane,
  kind,
  now,
  title: `p${pane} · Codex`,
  body: `${kind} · ws`,
  sound: true,
  merged: (n) => ({ title: `${n} done`, body: "ws" }),
  ...over,
});

test("urgensi per jenis", () => {
  for (const k of ["permission", "answer", "password"]) assert.deepEqual([KINDS[k].bounce, KINDS[k].loud], [true, true], k);
  for (const k of ["limit", "failed", "approve"]) assert.deepEqual([KINDS[k].bounce, KINDS[k].loud], [false, true], k);
  assert.deepEqual([KINDS.done.bounce, KINDS.done.loud], [false, false]);
  assert.equal(KINDS.permission.act, "answer");
  assert.equal(KINDS.failed.act, "open");
});

test("jenis dari alasan blocked: hanya 'input' yang nunggu jawaban", () => {
  assert.equal(blockedKind("reason.input"), "answer");
  for (const r of ["reason.permission", "reason.dialog", "reason.trust", "reason.worker", "reason.sandbox", undefined]) assert.equal(blockedKind(r), "permission");
});

test("saklar: on_blocked induk tiga jenis, kunci lama tetap terbaca", () => {
  const old = { on_blocked: true, on_done: true, sound: true }; // config from before FR-87
  for (const k of Object.keys(KINDS)) assert.equal(enabled(k, old), true, k);
  assert.equal(enabled("password", { on_blocked: false }), false);
  assert.equal(enabled("failed", { on_blocked: false }), true);
  assert.equal(enabled("answer", { on_answer: false }), false);
  assert.equal(enabled("permission", { on_answer: false }), true);
  assert.equal(enabled("done", { on_done: false }), false);
  assert.equal(enabled("limit", { on_limit: false }), false);
});

test("suara: mendesak ikut sound, selesai hanya sound_done", () => {
  assert.equal(soundOn("permission", { sound: true }), true);
  assert.equal(soundOn("failed", { sound: false }), false);
  assert.equal(soundOn("done", { sound: true }), false);
  assert.equal(soundOn("done", { sound: true, sound_done: true }), true);
});

test("tab otomatis (label tugas) tidak ikut: tanpa nama tab = hanya workspace", () => {
  assert.equal(where("kantor", ""), "kantor");
  assert.equal(where("kantor", "api"), "kantor › api");
  assert.equal(where("", ""), "");
});

test("satu banner per pane: kejadian baru menarik yang lama", () => {
  const st = newState();
  const a = plan(st, ev(5, "answer", 0));
  assert.deepEqual([a.remove, a.show.title, a.show.bounce], [[], "p5 · Codex", true]);
  const b = plan(st, ev(5, "failed", 70_000));
  assert.deepEqual([b.remove, b.show.bounce], [["p5 · Codex"], false]);
});

test("kejadian sama dalam 60 dtk tidak bunyi lagi, sesudahnya bunyi", () => {
  const st = newState();
  assert.ok(plan(st, ev(5, "permission", 0)).show);
  assert.deepEqual(plan(st, ev(5, "permission", 59_000)), { remove: [] });
  assert.ok(plan(st, ev(5, "permission", 61_000)).show);
  // another pane is its own count
  assert.ok(plan(st, ev(6, "permission", 1_000)).show);
});

test("dijawab = banner ditarik, kejadian sama bunyi lagi; selesai tidak ditarik per pane", () => {
  const st = newState();
  plan(st, ev(5, "permission", 0));
  assert.deepEqual(settle(st, 5), ["p5 · Codex"]);
  assert.deepEqual(settle(st, 5), []);
  assert.ok(plan(st, ev(5, "permission", 10_000)).show);
  plan(st, ev(7, "done", 0));
  assert.deepEqual(settle(st, 7), []);
});

test("beberapa selesai dalam 5 dtk digabung; yang pertama tetap langsung", () => {
  const st = newState();
  const one = plan(st, ev(1, "done", 0));
  assert.equal(one.show.title, "p1 · Codex");
  const two = plan(st, ev(2, "done", 2_000));
  assert.deepEqual([two.show.title, two.show.pane, two.remove], ["2 done", 2, ["p1 · Codex"]]);
  const three = plan(st, ev(3, "done", 4_000));
  assert.deepEqual([three.show.title, three.show.pane], ["3 done", 3]);
  assert.deepEqual(three.remove.sort(), ["2 done"]);
  // the window moves with each addition; 6 s after the last one is a fresh single
  const later = plan(st, ev(4, "done", 10_001));
  assert.equal(later.show.title, "p4 · Codex");
  // a merged banner never bounces, a permission between them is untouched
  assert.equal(three.show.bounce, false);
});

test("jendela dilihat: semua banner ditarik dan mulai segar", () => {
  const st = newState();
  plan(st, ev(1, "done", 0));
  plan(st, ev(2, "done", 1_000));
  plan(st, ev(3, "permission", 1_500));
  assert.deepEqual(clear(st).sort(), ["2 done", "p3 · Codex"]);
  assert.ok(plan(st, ev(3, "permission", 2_000)).show);
  assert.equal(plan(st, ev(9, "done", 2_100)).show.title, "p9 · Codex");
});

test("one app posts the banner: the chosen or last app, else the one running", () => {
  assert.equal(bannerApp("last", "chat", ["chat", "terminal"]), "chat");
  assert.equal(bannerApp("last", "terminal", ["chat", "terminal"]), "terminal");
  assert.equal(bannerApp("last", undefined, ["chat", "terminal"]), "terminal");
  assert.equal(bannerApp("chat", "terminal", ["chat", "terminal"]), "chat");
  assert.equal(bannerApp("chat", "chat", ["terminal"]), "terminal"); // Chat closed: Terminal posts, the click starts Chat
  assert.equal(bannerApp("terminal", "terminal", ["chat"]), "chat");
  assert.equal(bannerApp("last", "terminal", []), "terminal"); // an older daemon reports no apps
  assert.equal(bannerApp("chat", undefined, []), "terminal");
});

test("pen 190: history groups are not seen yet, then today, yesterday and older by local day", () => {
  const now = new Date(2027, 0, 2, 10, 0).getTime();
  const at = (d: number, h: number) => new Date(2027, 0, d, h, 0).getTime() / 1000;
  const rows = [
    { id: 5, seen: false, at: at(2, 9) },
    { id: 4, seen: true, at: at(2, 1) },
    { id: 3, seen: false, at: at(1, 23) },
    { id: 2, seen: true, at: at(1, 8) },
    { id: 1, seen: true, at: at(30, 8) - 86400 * 31 },
  ];
  assert.deepEqual(noteGroups(rows, now).map((x) => [x.g, x.rows.map((r) => r.id)]), [["unseen", [5, 3]], ["today", [4]], ["yesterday", [2]], ["older", [1]]]);
  assert.deepEqual(noteGroups([], now), []);
});

test("FR-128: only a pane's newest row can still wait; its older permission was answered", () => {
  const rows = [
    { id: 4, key: "a", kind: "permission" },
    { id: 3, key: "b", kind: "done" },
    { id: 2, key: "a", kind: "permission" },
    { id: 1, key: "b", kind: "permission" },
  ];
  assert.deepEqual([...stillOpen(rows, (k) => k === "a" || k === "b")], [4]);
  assert.deepEqual([...stillOpen(rows, () => false)], []);
});

test("pen 189: the sidebar mark is the pane's newest unseen done/failed, only while the pane is quiet", () => {
  const done = [{ id: 2, key: "a", kind: "done", seen: false }];
  const quiet = { status: "idle", limit: false };
  assert.equal(rowMark(done, "a", quiet)?.id, 2);
  assert.equal(rowMark(done, "a", { status: "", limit: false })?.id, 2);
  for (const status of ["working", "blocked", "approve"]) assert.equal(rowMark(done, "a", { status, limit: false }), null, status);
  assert.equal(rowMark(done, "a", { status: "idle", limit: true }), null);
  // failed, then done: done; a newer permission (even answered) hides the older done; seen = none
  assert.equal(rowMark([...done, { id: 1, key: "a", kind: "failed", seen: false }], "a", quiet)?.kind, "done");
  assert.equal(rowMark([{ id: 3, key: "a", kind: "permission", seen: false }, ...done], "a", quiet), null);
  assert.equal(rowMark([{ ...done[0], seen: true }], "a", quiet), null);
  assert.equal(rowMark(done, "b", quiet), null);
});

test("FR-128 where(): banner when away, nothing on screen, the sidebar row when it is open, else a pop up", () => {
  const at = (seen, visible, sidebar, chat) => placeOf({ seen, visible, sidebar, chat });
  assert.equal(at(false, false, true, false), "banner");
  assert.equal(at(false, true, true, false), "banner");
  assert.equal(at(true, true, false, true), "none");
  assert.equal(at(true, false, true, false), "mark");
  assert.equal(at(true, false, false, false), "popup");
  assert.equal(at(true, false, true, true), "popup");
});

test("FR-128 item 3: a pop up answers a permission only when its whole command shows (quickOf's rule)", () => {
  const opts = [{ key: "1", label: "1. Izinkan sekali" }, { key: "2", label: "Izinkan terus" }, { key: "esc", label: "Tolak" }];
  assert.deepEqual(popQuick({ ask: "npm test", options: opts }), { yes: "1", no: "esc" });
  assert.equal(popQuick({ ask: "rm -rf build/ && make …", options: opts }), null);
  assert.equal(popQuick({ ask: "sudo x", password: true, options: opts }), null);
  assert.equal(popQuick({ ask: "npm test", options: [opts[1], opts[0], opts[2]] }), null);
  assert.equal(popQuick({ ask: "npm test", options: opts.slice(0, 2) }), null);
  assert.equal(popQuick({ ask: "", options: opts }), null);
  assert.equal(popQuick(undefined), null);
  assert.deepEqual(popChoices({ question: "Session atau JWT?", options: opts.slice(0, 1) }), opts.slice(0, 1));
  assert.equal(popChoices({ question: "Pilih yang mana dari …", options: opts }), null);
  assert.equal(popChoices({ question: "Q?", options: [] }), null);
});

test("FR-128: answer buttons wait 500 ms after the stack moved", () => {
  assert.equal(popReady(1000, 1499), false);
  assert.equal(popReady(1000, 1500), true);
});

test("FR-128 pen 194: away lanes per agent, coloured by how the work ended", () => {
  const r = (key, status, at) => ({ key, pane: 1, agent: "claude", status, at });
  const rows = [
    r("a", "working", 900), r("a", "blocked", 1500),
    r("b", "working", 1100), r("b", "done", 1400),
    r("c", "working", 1200), r("c", "done", 1300), r("c", "working", 1600),
    r("d", "idle", 500),
  ];
  const lanes = awayLanes(rows, [{ key: "e", pane: 5, agent: "", at: 1250 }], 1000, 2000);
  assert.deepEqual(lanes.map((l) => [l.key, l.end.tone]), [["a", "wait"], ["e", "failed"], ["b", "done"], ["c", "work"]]);
  assert.deepEqual(lanes[0].segs, [{ from: 1000, to: 1500, tone: "work" }, { from: 1500, to: 2000, tone: "wait" }]);
  assert.deepEqual(lanes[1].segs, [{ from: 1250, to: 1250, tone: "failed" }]);
  assert.deepEqual(lanes[2].segs, [{ from: 1100, to: 1400, tone: "done" }]);
  assert.deepEqual(lanes[3].segs, [{ from: 1200, to: 1300, tone: "done" }, { from: 1600, to: 2000, tone: "work" }]);
  const failed = awayLanes([r("f", "working", 1100), r("f", "done", 1300)], [{ key: "f", pane: 1, at: 1290 }], 1000, 2000);
  assert.deepEqual(failed[0].segs, [{ from: 1100, to: 1300, tone: "failed" }]);
  assert.equal(failed[0].end.tone, "done");
  // the failure and the status change that follows it land seconds apart: still a failed end
  assert.equal(awayLanes([r("f", "working", 1100), r("f", "done", 1300)], [{ key: "f", pane: 1, at: 1297 }], 1000, 2000)[0].end.tone, "failed");
  assert.deepEqual(awayLanes([r("d", "idle", 500)], [], 1000, 2000), []);
  // notes.list comes newest first: the end is still the latest failure
  const two = awayLanes([], [{ key: "g", pane: 2, at: 1800 }, { key: "g", pane: 2, at: 1200 }], 1000, 2000);
  assert.deepEqual(two[0].end, { tone: "failed", at: 1800 });
});

test("FR-128: two apps, any focus, any notify_opens, whoever notes first: exactly one place", () => {
  const apps = ["terminal", "chat"];
  for (const focus of ["terminal", "chat", null])
    for (const opens of ["last", "terminal", "chat"])
      for (const last of apps)
        // both apps may call notes.add first; deliver never sees `fresh`, so the order can't change the outcome
        for (const first of apps) {
          const at = (me) => deliver({ me, seen: focus === me, focused: focus !== null, visible: false, sidebar: false, opens, last, apps, muted: false });
          const out = (first === "chat" ? ["chat", "terminal"] : apps).map((me) => [me, at(me)]).filter(([, p]) => p !== "none");
          assert.equal(out.length, 1, JSON.stringify({ focus, opens, last, first, out }));
          if (focus) assert.deepEqual(out[0], [focus, "popup"]);
          else assert.equal(out[0][1], "banner");
        }
  const base = { apps, opens: "last", last: "chat", visible: false, muted: false };
  assert.equal(deliver({ ...base, me: "terminal", seen: true, focused: true, sidebar: true }), "mark");
  assert.equal(deliver({ ...base, me: "chat", seen: true, focused: true, sidebar: true }), "popup");
  assert.equal(deliver({ ...base, me: "terminal", seen: true, focused: true, sidebar: false, visible: true }), "none");
  assert.equal(deliver({ ...base, me: "terminal", seen: true, focused: true, sidebar: false, muted: true }), "none");
  assert.equal(deliver({ ...base, me: "terminal", seen: true, focused: true, sidebar: true, muted: true }), "mark");
  assert.equal(deliver({ ...base, me: "chat", seen: false, focused: false, sidebar: false, muted: true }), "none");
});

test("FR-128 pen 195: the tray panel adds up to the icon's number", () => {
  assert.equal(trayRest(8, 5 + 2), 1); // 5 panes and 2 messages answered in the panel, 1 more in Gembala
  assert.equal(trayRest(7, 7), 0);
  assert.equal(trayRest(3, 5), 0); // the icon lags a poll behind: never a negative line
});

test("FR-128 pen 193: done pop ups within 5 s are one card; a lone one and the others stay themselves", () => {
  const d = (id, at) => ({ id, kind: "done", at });
  const w = { id: 9, kind: "permission", at: 500 };
  const out = popStack([d(1, 0), w, d(2, 1000), d(3, 4000), d(4, 9000)], false);
  assert.deepEqual(out, [{ group: [d(1, 0), d(2, 1000), d(3, 4000)] }, w, d(4, 9000)]);
  assert.deepEqual(popStack([d(1, 0), w], false), [d(1, 0), w]);
  assert.equal(popStack([d(1, 0), d(2, 100)], true).length, 2);
});

test("FR-128 pen 193: Ulangi only for a stage that can go again; Suruh benerin writes to the worker, under the draft", () => {
  assert.equal(retryable("step_failed", 2), true);
  assert.equal(retryable("max_rounds", 3), true);
  for (const h of ["stopped", "total", "cost", "no_agent", "no_checker"]) assert.equal(retryable(h, 2), false, h);
  assert.equal(retryable("failed", null), false);
  const st = (kind, pane, o = {}) => ({ kind, pane, shell: false, human: false, ...o });
  const steps = [st("work", 1), st("work", 2), st("check", 3), st("work", 4, { shell: true })];
  assert.equal(fixPane(steps, 3), 2); // the e2e shell stage: the last agent that worked
  assert.equal(fixPane(steps, 0), 1);
  assert.equal(fixPane([st("work", null), st("work", 5, { human: true })], 1), undefined);
  assert.deepEqual(lastLines("a\n2 failed, 14 passed\n\npane.spec.ts:41 timeout  \n\n"), ["2 failed, 14 passed", "pane.spec.ts:41 timeout"]);
  assert.equal(appendDraft("", "fix it"), "fix it");
  assert.equal(appendDraft("  ", "fix it"), "fix it");
  assert.equal(appendDraft("cek juga X\n", "fix it"), "cek juga X\n\nfix it");
});

test("FR-128: a done/failed pop up stays while the cursor, focus or Ulangi holds it, and 5 s after that", () => {
  assert.equal(popGone(0, undefined, false, 4_999), false);
  assert.equal(popGone(0, undefined, false, 5_000), true);
  assert.equal(popGone(0, undefined, true, 60_000), false); // hovered long after its 5 s
  assert.equal(popGone(0, 58_000, false, 60_000), false); // let go 2 s ago
  assert.equal(popGone(0, 58_000, false, 63_000), true);
});
