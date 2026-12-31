// @ts-nocheck -- run by `npm test` (node --test), not part of the app build
import { test } from "node:test";
import assert from "node:assert/strict";
import { acceptable, planIntro, stepSecs, canStart, clock, findingFile, live, noCheckerFor, planSteps, restartDefault, restartStages, stagePanes, stepView, testCommand, stuckStep, tryAgents, withCriteria, criteriaCount } from "./harness.ts";

const step = (id, pane = null) => ({ id, name: id, kind: "work", human: false, shell: false, gate: false, agents: [], output: "", pane, pane_name: pane ? `p${pane}` : null, pane_agent: pane ? "claude" : null, message: null });
const snap = (over) => ({ run: "r", recipe: "t", name: "T", workspace: "w", cwd: "/x", started_at: 0, state: "running", gate: null, current: 0, halt: null, halt_step: null, round: 0, max_rounds: 2, steps: [step("a", 1), step("b"), step("c")], trace: [], ...over });

test("Test: line of the workspace brief", () => {
  assert.equal(testCommand("Goal: x\nTest: npm test -- --run\nOther"), "npm test -- --run");
  assert.equal(testCommand("  test:   cargo test  "), "cargo test");
  assert.equal(testCommand("Test:"), "");
  assert.equal(testCommand("run the Test: later"), "");
  assert.equal(testCommand(undefined), "");
  assert.equal(testCommand("Test: " + "x".repeat(900)).length, 500);
});

test("stage views follow the run state", () => {
  const v = (s) => s.steps.map((_, i) => stepView(s, i));
  assert.deepEqual(v(snap({ current: 1 })), ["done", "now", "todo"]);
  assert.deepEqual(v(snap({ state: "gate", gate: 1, current: null })), ["done", "gate", "todo"]);
  assert.deepEqual(v(snap({ state: "done", current: null })), ["done", "done", "done"]);
  assert.deepEqual(v(snap({ state: "halted", halt: "exhausted", halt_step: 1, current: null })), ["done", "failed", "todo"]);
  // stopped with no step recorded: the furthest stage in the trail
  assert.deepEqual(v(snap({ state: "halted", halt: "stopped", current: null, trace: [{ at: 0, code: "send", step: 2, agent: "claude" }] })), ["done", "done", "failed"]);
  assert.deepEqual(v(snap({ state: "halted", halt: "stopped", current: null })), ["failed", "todo", "todo"]);
});

test("panes of a run and who may start", () => {
  assert.deepEqual(stagePanes(snap({})), [{ pane: 1, step: 0, name: "p1", agent: "claude" }]);
  assert.equal(live(snap({})), true);
  assert.equal(live(snap({ state: "done" })), false);
  assert.equal(live(null), false);
  assert.equal(canStart([{ ok: true, blocking: true }, { ok: false, blocking: false }]), true);
  assert.equal(canStart([{ ok: false, blocking: true }]), false);
  assert.equal(canStart(undefined), false);
  assert.equal(clock(65), "1:05");
});

test("stopped run: where it is stuck, what to read, where a restart may begin", () => {
  const steps = [step("plan"), { ...step("execute"), output: "" }, { ...step("test"), kind: "check", shell: true }, { ...step("scan"), kind: "check", output: "scan.md" }, { ...step("ship"), human: true }];
  const halted = (o) => snap({ state: "halted", steps, ...o });
  assert.equal(stuckStep(halted({ halt_step: 3 })), 3);
  // max rounds has no halt_step: the last check that failed
  const trace = [{ at: 1, code: "fail", step: 3, agent: "omp" }, { at: 2, code: "fix", step: 3, agent: "claude" }, { at: 3, code: "shell_fail", step: 2, agent: null }];
  assert.equal(stuckStep(halted({ halt: "max_rounds", trace })), 2);
  assert.equal(stuckStep(halted({ trace: [] })), null);
  assert.equal(findingFile(halted({ halt_step: 3 })), "scan.md");
  assert.equal(findingFile(halted({ halt_step: 2 })), "test.log", "a test stage's findings are the log");
  assert.equal(findingFile(halted({ halt_step: 1 })), null, "a stage with no output file has nothing to read");
  assert.equal(findingFile(halted({ halt_step: 4 })), null, "Ship");
  assert.equal(findingFile(halted({ trace: [] })), null);
  assert.deepEqual(restartStages(halted({})), [0, 1, 2, 3], "Ship is never a place to begin");
  assert.equal(restartDefault(halted({})), 1, "Execute");
  assert.equal(restartDefault(halted({ steps: [step("a"), step("b")] })), 0, "no Execute = the first");
});

test("FR-94: criteria become the bullets the daemon reads; only a test criterion gets test.log", () => {
  assert.equal(withCriteria("Tambah login", []), "Tambah login");
  assert.equal(withCriteria("Tambah login", ["  ", ""]), "Tambah login");
  const out = withCriteria("Tambah login\n", ["Login jalan", "Semua tes lulus", "Aneh [bukti: x.md]"]);
  assert.equal(out, "Tambah login\n\n## Kriteria\n- Login jalan\n- Semua tes lulus [bukti: test.log]\n- Aneh (bukti: x.md]\n");
  assert.deepEqual(criteriaCount([{ text: "a", proof: [], status: "proven" }, { text: "b", proof: [], status: "failed" }, { text: "c", proof: [], status: "untested" }, { text: "d", proof: [], status: "untested" }]), { proven: 1, failed: 1, untested: 2 });
});

test("FR-120 plan steps: numbered list first, then headings, else plain text", () => {
  const plan = "# Rencana\nDock tetap mantul.\n\n1. Berhentiin pantulan\n   Batalin permintaan.\n2) Cuma buat izin\n\nCara ngecek: cargo test";
  assert.deepEqual(planSteps(plan), [
    { n: 1, title: "Berhentiin pantulan", body: "Batalin permintaan." },
    { n: 2, title: "Cuma buat izin", body: "Cara ngecek: cargo test" },
  ]);
  assert.deepEqual(planSteps("# R\n## Satu\na\n## Dua\nb").map((x) => x.title), ["Satu", "Dua"]);
  assert.equal(planSteps("cuma satu paragraf"), null);
  assert.equal(planSteps("1. satu langkah aja"), null);
});

test("FR-120 accept: only a check out of fix rounds or with nobody to fix it, never the last stage", () => {
  const steps = [step("plan"), step("execute"), { ...step("scan"), kind: "check" }, { ...step("ship"), human: true }];
  const fail = { at: 9, code: "fail", step: 2, agent: "codex" };
  assert.equal(acceptable(snap({ state: "halted", halt: "max_rounds", steps, trace: [fail] })), true);
  assert.equal(acceptable(snap({ state: "halted", halt: "step_failed", halt_step: 2, steps, trace: [fail] })), true);
  assert.equal(acceptable(snap({ state: "halted", halt: "cost", steps, trace: [fail] })), false);
  assert.equal(acceptable(snap({ state: "halted", halt: "step_failed", halt_step: 1, steps })), false, "a work stage is not a check");
  assert.equal(acceptable(snap({ state: "running", halt: "max_rounds", steps, trace: [fail] })), false);
  // a let-through stage shows as skipped, not passed
  assert.equal(stepView(snap({ state: "gate", gate: 3, steps, accepted: ["scan"] }), 2), "skipped");
});

test("FR-120 guided try: a check left with only the trying agent names itself; the picker lists Execute's agents first", () => {
  const steps = [step("plan"), { ...step("execute"), agents: ["claude", "codex"] }, { ...step("scan"), kind: "check", agents: ["codex"] }];
  assert.equal(noCheckerFor(snap({ steps }), "codex"), "scan");
  assert.equal(noCheckerFor(snap({ steps }), "claude"), null);
  assert.equal(noCheckerFor(snap({ steps, accepted: ["scan"] }), "codex"), null);
  assert.deepEqual(tryAgents(snap({ steps })), ["claude", "codex"]);
});

test("stage time spans its own trace entries only", () => {
  const trace = [{ at: 10, code: "start", step: 0 }, { at: 70, code: "gate", step: 0 }, { at: 75, code: "start", step: 1 }];
  assert.equal(stepSecs(snap({ trace }), 0), 60);
  assert.equal(stepSecs(snap({ trace }), 1), null);
});

test("pen 82: plan intro is the text before the first numbered step, without headings", () => {
  assert.equal(planIntro("# Plan\nDock keeps bouncing.\n\n1. Stop it\nbody\n2. Test it"), "Dock keeps bouncing.");
  assert.equal(planIntro("1. Only steps\n2. Here"), "");
  assert.equal(planIntro("no steps at all"), "");
});
