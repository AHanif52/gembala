// Harness UI helpers (FR-26, FR-73). Pure: the daemon decides, these only shape what the screens show.

export type HStep = {
  id: string; name: string; kind: string; human: boolean; shell: boolean; gate: boolean; agents: string[]; output: string; inputs?: string[];
  pane: number | null; pane_name: string | null; pane_agent: string | null; message: string | null;
};
export type Snap = {
  run: string; recipe: string; name: string; workspace: string; cwd: string; started_at: number; saver: boolean;
  state: "idle" | "running" | "gate" | "waiting_reset" | "taken_over" | "done" | "halted";
  gate: number | null; current: number | null; halt: string | null; halt_step: number | null;
  /// FR-25: while `waiting_reset`, the agent's own reset time (unix seconds) when it named one
  reset_at?: number | null; reset_known?: boolean;
  round: number; max_rounds: number; steps: HStep[]; trace: { at: number; code: string; step: number | null; agent: string | null }[];
  /// every pane the run opened, fallbacks' replaced ones too (FR-86)
  panes?: number[];
  /// FR-94: the task's criteria and what proves each (daemon-computed)
  criteria?: Criterion[];
  /// FR-120: back at the gate after a revision with the same file; stages let through unpassed, and the code changed since
  plan_unchanged?: boolean; accepted?: string[]; accepted_stale?: boolean;
  /// the run's test command (TECH 77.3: a failed shell stage's pop up names it)
  test?: string;
};
export type View = "done" | "now" | "gate" | "failed" | "todo" | "skipped";

/// FR-73 / P4: the test command is the `Test:` line of the workspace brief; the brief stays the single source
export function testCommand(brief?: string | null): string {
  const m = /^[ \t]*Test:[ \t]*(\S.*)$/im.exec(brief ?? "");
  return m ? m[1].trim().slice(0, 500) : "";
}

export const live = (s?: Snap | null) => !!s && s.state !== "done" && s.state !== "halted";

/// where each stage stands on the flow view
export function stepView(s: Snap, i: number): View {
  // FR-120: let through by the user, never shown as passed
  if (s.accepted?.includes(s.steps[i]?.id)) return "skipped";
  if (s.state === "done") return "done";
  if (s.state === "gate") return i < (s.gate ?? 0) ? "done" : i === s.gate ? "gate" : "todo";
  if (s.state === "halted") {
    // a stage that never got a step recorded (stopped before any) fails at the first one
    const at = s.halt_step ?? Math.max(0, ...s.trace.map((e) => e.step ?? 0));
    return i < at ? "done" : i === at ? "failed" : "todo";
  }
  const cur = s.current ?? 0;
  return i < cur ? "done" : i === cur ? "now" : "todo";
}

/// FR-99 P3: the stage a stopped run is stuck at: the daemon's `halt_step`, else the last check that did not pass
export function stuckStep(s: Snap): number | null {
  if (s.halt_step != null) return s.halt_step;
  const e = [...s.trace].reverse().find((x) => (x.code === "fail" || x.code === "shell_fail") && x.step != null);
  return e?.step ?? null;
}

/// the file with what that stage found ("Lihat temuan"): a test stage's log, else the stage's own output; none = no button
export function findingFile(s: Snap): string | null {
  const i = stuckStep(s);
  const st = i == null ? undefined : s.steps[i];
  return !st || st.human ? null : st.shell ? "test.log" : st.output || null;
}

/// "Jalanin ulang" can begin at any stage but Ship; the default is Execute (else the first)
export const restartStages = (s: Snap) => s.steps.flatMap((st, i) => (st.human ? [] : [i]));
export const restartDefault = (s: Snap) => {
  const i = s.steps.findIndex((st) => st.id === "execute");
  return i >= 0 ? i : (restartStages(s)[0] ?? 0);
};

/// stages that have a pane, in recipe order; the tab shows these
export const stagePanes = (s: Snap) => s.steps.flatMap((st, i) => (st.pane == null ? [] : [{ pane: st.pane, step: i, name: st.pane_name ?? "", agent: st.pane_agent ?? "" }]));

export const canStart = (items?: { ok: boolean; blocking: boolean }[]) => !!items && items.every((i) => i.ok || !i.blocking);

/// "m:ss" since the run started, from trace seconds
export const clock = (secs: number) => `${Math.floor(secs / 60)}:${String(Math.floor(secs % 60)).padStart(2, "0")}`;

/// FR-77 (H5): an Atur pakai AI draft the page started; `ready` = the agent wrote the file
export type AiDraft = { kind: "recipe" | "config"; draft: string; id: string; ask: string; pane: number; who: string; ready?: boolean };
/// what "Rumuskan" asks the page to start: a recipe or config.toml draft, or an AGENTS.md/CLAUDE.md edit by the agent itself
export type AiAsk = { target: "recipe" | "config" | "agent"; id: string; ask: string; profile: string; model?: string; section: string; file: string };

/// FR-94 (TECH 47.2): the task text with its criteria as the bullets the daemon reads under a "Kriteria" heading. A criterion
/// that talks about tests names `test.log` as its proof; any other has none yet, so it shows "untested" until it has one.
export function withCriteria(task: string, criteria: string[]): string {
  const items = criteria.map((c) => c.replace(/\s+/g, " ").trim()).filter(Boolean).slice(0, 20);
  if (!items.length) return task;
  const line = (c: string) => `- ${c.replace(/\[bukti:/gi, "(bukti:")}${/\b(tes|test|lulus)\b/i.test(c) ? " [bukti: test.log]" : ""}`;
  return `${task.trimEnd()}\n\n## Kriteria\n${items.map(line).join("\n")}\n`;
}

export type Criterion = { text: string; proof: string[]; status: "proven" | "failed" | "untested" };
/// counts for the report header: "1 proven · 1 failed · 2 untested"
export const criteriaCount = (c: Criterion[]) => ({ proven: c.filter((x) => x.status === "proven").length, failed: c.filter((x) => x.status === "failed").length, untested: c.filter((x) => x.status === "untested").length });

/// FR-120 (TECH 68 butir 1): plan.md split into its steps so each can carry a note: a top-level numbered list, else
/// `##`/`###` headings. Fewer than two = `null`, and the screen shows the plan as text with one general note.
export type PlanStep = { n: number; title: string; body: string };
export function planSteps(text: string): PlanStep[] | null {
  const lines = text.split("\n");
  const split = (re: RegExp) => {
    const out: PlanStep[] = [];
    for (const l of lines) {
      const m = re.exec(l);
      if (m) out.push({ n: out.length + 1, title: m[1].trim(), body: "" });
      else if (out.length && !/^#\s/.test(l)) out[out.length - 1].body += (out[out.length - 1].body ? "\n" : "") + l;
    }
    out.forEach((x) => (x.body = x.body.trim()));
    return out.length >= 2 ? out : null;
  };
  return split(/^ {0,3}\d{1,3}[.)]\s+(\S.*)$/) ?? split(/^#{2,3}\s+(\S.*)$/);
}

/// pen 82: the plan's opening line(s) before its first numbered step (the "why"), headings dropped; "" = none
export function planIntro(text: string): string {
  const lines = text.split("\n");
  const first = lines.findIndex((l) => /^ {0,3}\d{1,3}[.)]\s+\S/.test(l));
  return first < 0 ? "" : lines.slice(0, first).filter((l) => !/^#/.test(l)).join("\n").trim();
}

/// FR-120 (3): "Lanjut walau belum lulus" only for a check that ran out of fix rounds or had nobody to fix it, and not the
/// last stage. The daemon checks the same from its own record; this only decides whether the button shows.
export function acceptable(s: Snap): boolean {
  if (s.state !== "halted") return false;
  const i = stuckStep(s);
  if (i == null || i + 1 >= s.steps.length) return false;
  return s.halt === "max_rounds" || (s.halt === "step_failed" && s.halt_step === i && s.steps[i]?.kind === "check");
}

/// FR-120 (2): "Coba sekali lagi" with `agent` leaves some check without anyone but that agent (BRD 8 rule 4) = the
/// name of the first such stage, shown as the reason the button is off; `null` = fine
export function noCheckerFor(s: Snap, agent: string): string | null {
  const from = restartDefault(s);
  const bad = s.steps.slice(from + 1).find((st) => st.kind === "check" && !st.shell && !s.accepted?.includes(st.id) && st.agents.length > 0 && st.agents.every((a) => a === agent));
  return bad?.name ?? null;
}

/// agents a guided try can pick: every agent the recipe names, Execute's own first
export function tryAgents(s: Snap): string[] {
  const exec = s.steps[restartDefault(s)];
  return [...new Set([...(exec?.pane_agent ? [exec.pane_agent] : []), ...(exec?.agents ?? []), ...s.steps.flatMap((st) => st.agents)])];
}

/// pen 71: how long a finished stage took, from its first to its last trace entry (seconds); `null` = not enough record
export function stepSecs(s: Snap, i: number): number | null {
  const at = s.trace.filter((e) => e.step === i).map((e) => e.at);
  return at.length >= 2 ? Math.max(...at) - Math.min(...at) : null;
}
