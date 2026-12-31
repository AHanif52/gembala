<script lang="ts">
  // FR-24, FR-25 (Harness 3b, B2 + B3): the card builder. It is another way to write the same recipe file: the UI keeps
  // the recipe as the daemon's JSON, `recipe.render` turns it into text + problems (nothing is written), and Simpan sends
  // only the hash of the text the user reviewed (`recipe.save`, SEC-27). Layout follows pen 86/122/123 (rework, the
  // user's pick over 72): stage cards with their agent and model, "+" and drag-in slots between them, a "what if" row that
  // replays a limit or a failed check on the cards, the step library and rules below, "Cek resep" on the right.
  import { untrack } from "svelte";
  import { call } from "./daemon";
  import { lineDiff } from "./diff";
  import { errText, t, tOr } from "./i18n/state.svelte";
  import RecipeSummary from "./RecipeSummary.svelte";
  import {
    MAX_CHAIN, NAME_MAX, PASSES, addAgent, customStep, formErrors, addStep, canAddAgent, canMove, diagsFor, diagsRecipe, dropIndex, modelOf, moveAgent, moveStep, removeAgent, removeStep, same,
    setModel, setPrimary, simulate, skipped, slugId, used, type BRecipe, type BStep, type Diag, type LibAgent, type StepForm,
  } from "./recipe-builder";

  let { id, tpl = "", names = {}, simple = false, profiles = [], active = true, onclose, onstate = () => {}, onformulate = async () => null, onopenpane = () => {}, onduplicate = () => {} }: {
    /// recipe id (file name); ignored for a new recipe
    id: string;
    /// template id from `recipe.library`: a new recipe (not a file yet)
    tpl?: string;
    /// agent kind -> "✳ Claude Code"
    names?: Record<string, string>;
    /// FR-97: the file under "Lihat file" starts folded
    simple?: boolean;
    /// agent profiles that can formulate a custom stage (no shell)
    profiles?: { id: string; name: string; agent: string }[];
    /// B4: open the "Rumuskan tahap" tab with the brief; the page keeps this builder on screen. null = it failed
    onformulate?: (profile: string, need: string, model: string, effort: string) => Promise<{ draft: string; pane: number; who: string; at: string; brief: string } | null>;
    onopenpane?: (pane: number) => void;
    /// Duplikat: the id of the copy, to open in a new tab
    onduplicate?: (rid: string) => void;
    /// shown in the main area; a tab behind another one keeps its state but ignores keys
    active?: boolean;
    onclose: () => void;
    /// sidebar row of the tab: name, saved id (a new recipe gets one on save) and state
    onstate?: (s: { name: string; rid: string; st: string }) => void;
  } = $props();

  type Lib = { steps: BStep[]; templates: { id: string; recipe: BRecipe }[]; agents: LibAgent[] };
  type Prev = { text: string; hash: string; base: string };

  // svelte-ignore state_referenced_locally
  let curId = $state(id);
  // svelte-ignore state_referenced_locally
  let fresh = $state(!!tpl);
  // svelte-ignore state_referenced_locally
  let tplId = $state(tpl);
  let lib = $state<Lib | null>(null);
  let rec = $state<BRecipe | null>(null);
  let base = $state("");
  let status = $state("");
  let taken = $state<string[]>([]);
  let broken = $state<Diag[] | null>(null);
  let diags = $state<Diag[]>([]);
  let warns = $state<Diag[]>([]);
  let prev = $state<Prev | null>(null);
  let mode = $state<"edit" | "review">("edit");
  let compact = $state(false);
  /// the stage whose full settings are open (backups with their models, time, gate, instruction): from the card's ⋯
  let sel = $state<string | null>(null);
  /// pen 86 "Gimana kalau": all fine, the first work agent at its limit, or a check that fails
  let scenario = $state<"ok" | "limit" | "fail">("ok");
  /// the "+" slot between two cards a library click fills; null = before Ship
  let insertAt = $state<number | null>(null);
  let menu = $state<string | null>(null);
  let tplMenu = $state(false);
  let leaving = $state(false);
  // FR-99 P3: the TOML of the review is behind "Lihat file"; open from the start in the full mode
  let showFile = $state(false);
  let fail = $state("");
  let busy = $state(false);
  let saved = $state(false);

  const KEY = "gembala.builder.compact";
  try {
    compact = localStorage.getItem(KEY) === "1";
  } catch {}
  function setCompact(v: boolean) {
    compact = v;
    try {
      localStorage.setItem(KEY, v ? "1" : "0");
    } catch {}
  }

  const label = (a: string) => names[a] ?? a;
  const glyph = (a: string) => (names[a] ?? a).split(" ")[0];
  const short = (a: string) => label(a).replace(/^\S+ /, "");
  const flags = (a: string) => lib?.agents.find((x) => x.agent === a)?.flags ?? { model: false, effort: false, cost: false };
  const installed = $derived((lib?.agents ?? []).filter((a) => a.installed));
  const dirty = $derived(fresh || (!!rec && base !== "" && !same(rec, JSON.parse(base))));
  // a new recipe is validated under a throwaway id; the real one (from the name) is only used when it goes to review
  const liveId = $derived(fresh ? "tmp-new" : curId);
  const fileId = $derived(fresh ? slugId(rec?.name ?? "", taken) : curId);
  const stepName = (s: BStep) => s.name || s.id;
  const kindOf = (s: BStep) => (s.human ? "gate" : s.shell ? "shell" : s.kind === "check" ? "check" : "work");
  const diagText = (d: Diag) => errText(d.code, d.args);

  async function load() {
    try {
      lib = (await call("recipe.library")) as Lib;
      if (tpl) {
        const tp = lib.templates.find((x) => x.id === tpl);
        rec = tp ? JSON.parse(JSON.stringify(tp.recipe)) : null;
        taken = ((await call("recipe.list")) as { id: string }[]).map((r) => r.id);
      } else {
        const r = await call("recipe.get", { id });
        if (r.error) fail = errText(r.error, r.args);
        else if (!r.full) broken = r.errors ?? [];
        else (rec = r.full), (base = JSON.stringify(r.full)), (status = r.status);
      }
    } catch (e) {
      fail = errText(e);
    }
  }
  load();

  /// "Templat: X" on a new recipe: only the starting cards change, the name the user typed stays
  function applyTemplate(tid: string) {
    const tp = lib?.templates.find((x) => x.id === tid);
    if (!tp || !rec) return;
    const name = rec.name;
    rec = { ...JSON.parse(JSON.stringify(tp.recipe)), name };
    tplId = tid;
    tplMenu = false;
    sel = null;
  }

  // problems follow the cards a beat after the last change (nothing is written by a render)
  let gen = 0;
  $effect(() => {
    if (!rec || mode !== "edit") return;
    JSON.stringify(rec);
    const rid = liveId;
    const h = setTimeout(async () => {
      const my = ++gen;
      const r = await call("recipe.render", { id: rid, recipe: $state.snapshot(rec) }).catch((e) => ({ error: String(e) }));
      if (my !== gen) return;
      if (r.error) return void (fail = errText(r.error, r.args));
      fail = "";
      diags = r.errors ?? [];
      warns = r.warnings ?? [];
    }, 350);
    return () => clearTimeout(h);
  });

  /// Duplikat: the saved file under a free id, named "<name> salinan"; it opens as its own tab, not approved
  async function duplicate() {
    if (!rec || busy || fresh || dirty) return;
    busy = true;
    const name = rec.name.slice(0, 60 - t("rb.dupSuffix").length) + t("rb.dupSuffix");
    try {
      // another copy made a moment ago takes the id first: ask again with the fresh list
      for (let n = 0; n < 3; n++) {
        const to = slugId(name, ((await call("recipe.list")) as { id: string }[]).map((r) => r.id));
        const r = await call("recipe.duplicate", { id: curId, to, name });
        if (!r.error) return void onduplicate(to);
        if (r.error !== "recipe_exists") return void (fail = errText(r.error, r.args));
      }
      fail = errText("recipe_exists");
    } catch (e) {
      fail = errText(e);
    } finally {
      busy = false;
    }
  }

  async function review() {
    if (!rec || busy) return;
    busy = true;
    const r = await call("recipe.render", { id: fileId, recipe: $state.snapshot(rec) }).catch((e) => ({ error: String(e) }));
    busy = false;
    if (r.error) return void (fail = errText(r.error, r.args));
    fail = "";
    diags = r.errors ?? [];
    warns = r.warnings ?? [];
    prev = { text: r.text, hash: r.hash, base: r.diff_base ?? "" };
    showFile = !simple;
    mode = "review";
  }

  async function save() {
    if (!prev || !rec || busy || diags.length) return;
    busy = true;
    const r = await call("recipe.save", { id: fileId, hash: prev.hash }).catch((e) => ({ error: String(e) }));
    busy = false;
    if (r?.error) {
      fail = errText(r.error, r.args);
      // the file moved under us: show the diff against what is there now
      if (r.error === "recipe_changed") await review();
      return;
    }
    fail = "";
    curId = fileId;
    fresh = false;
    base = JSON.stringify($state.snapshot(rec));
    status = "approved";
    saved = true;
    mode = "edit";
  }

  export function leave() {
    if (dirty && !saved) leaving = true;
    else onclose();
  }
  $effect(() => {
    if (saved && rec && !same(rec, JSON.parse(base))) saved = false;
  });

  $effect(() => {
    if (!rec) return;
    const x = { name: rec.name, rid: fresh ? "" : curId, st: fresh ? "unsaved" : dirty ? "dirty" : status };
    untrack(() => onstate(x)); // the parent reads its own tab list in there; that must not become a dependency of this effect
  });

  const lines = $derived(prev ? lineDiff(prev.base, prev.text) : []);

  // ---- B4: Tahap kustom (pen 181, 182). The need goes to an agent tab; its draft file shows up as this form ----
  type Cust = { need: string; profile: string; agent: string; model: string; effort: string; draft: string; pane: number; who: string; at: string; brief: string; errors: Diag[]; f: StepForm | null; busy: boolean; fail: boolean };
  const blank = (): StepForm => ({ name: "", kind: "work", instruction: "", output: "", pass: "reply" });
  let cust = $state<Cust | null>(null);
  function openCustom() {
    const p = profiles.find((x) => x.agent === "claude") ?? profiles[0];
    cust = { need: "", profile: p?.id ?? "", agent: p?.agent ?? installed[0]?.agent ?? "claude", model: "", effort: "", draft: "", pane: 0, who: "", at: "", brief: "", errors: [], f: p ? null : blank(), busy: false, fail: false };
  }
  /// "Dirumusin pakai": the models the agent offers (models.list), for the picked profile's agent
  const custAgent = $derived(profiles.find((x) => x.id === cust?.profile)?.agent ?? "");
  let custModels = $state<{ id: string; label: string }[]>([]);
  $effect(() => {
    const a = custAgent;
    custModels = [];
    if (a && flags(a).model) call("models.list", { agent: a }).then((r) => a === custAgent && (custModels = Array.isArray(r?.models) ? r.models : []), () => {});
  });
  async function formulate() {
    const c = cust;
    if (!c || c.busy || !c.need.trim() || !c.profile) return;
    c.busy = true;
    c.fail = false;
    c.agent = profiles.find((x) => x.id === c.profile)?.agent ?? c.agent;
    const r = await onformulate(c.profile, c.need.trim(), flags(c.agent).model ? c.model : "", flags(c.agent).effort ? c.effort : "").catch(() => null);
    c.busy = false;
    if (!r) return void (c.fail = true);
    Object.assign(c, { draft: r.draft, pane: r.pane, who: r.who, at: r.at, brief: r.brief, errors: [] });
  }
  /// "Rumusin ulang": drop the draft and send the (maybe edited) need again, to a new agent tab
  function reformulate() {
    if (!cust) return;
    Object.assign(cust, { draft: "", f: null, errors: [], brief: "" });
    void formulate();
  }
  // the draft file is read every 2 s until it passes the daemon's schema check; a half-written file only shows its errors
  $effect(() => {
    const d = cust?.draft;
    if (!d || cust?.f) return;
    const h = setInterval(async () => {
      const r = await call("recipe.step_draft_get", { draft: d }).catch(() => null);
      if (!cust || cust.draft !== d || cust.f || !r?.exists) return;
      if (r.step) Object.assign(cust, { f: { ...r.step }, errors: [] });
      else cust.errors = r.errors ?? [];
    }, 2000);
    return () => clearInterval(h);
  });
  const custErrs = $derived(cust?.f ? formErrors(cust.f) : []);
  function addCustom() {
    if (!cust?.f || !rec || custErrs.length) return;
    rec.steps = addStep($state.snapshot(rec.steps) as BStep[], customStep($state.snapshot(cust.f) as StepForm, cust.need, cust.agent, rec.steps.map((x) => x.id)));
    cust = null;
  }

  // ---- editing helpers ----
  const patch = (i: number, f: (s: BStep) => BStep) => rec && (rec.steps[i] = f($state.snapshot(rec.steps[i]) as BStep));
  const idxOf = (sid: string) => rec?.steps.findIndex((s) => s.id === sid) ?? -1;
  const mins = (secs: number) => t("rb.mins", { n: Math.round(secs / 60) });
  const timeouts = (cur: number) => [...new Set([300, 600, 900, 1500, 2400, 3600, cur])].sort((a, b) => a - b);
  const EFFORTS = ["low", "medium", "high", "max"];
  const toggleFallback = (k: string) => rec && (rec.fallback_on = rec.fallback_on.includes(k) ? rec.fallback_on.filter((x) => x !== k) : [...rec.fallback_on, k]);
  const remove = (sid: string) => {
    if (!rec) return;
    rec.steps = removeStep($state.snapshot(rec.steps) as BStep[], sid);
    menu = null;
  };

  // ---- drag (pointer events: HTML5 drag-and-drop does not fire `drop` reliably in WKWebView) ----
  type Drag = { scope: "flow" | "chain"; from: number; slot: number; ok: boolean };
  let drag = $state<Drag | null>(null);
  let cardEls = $state<HTMLElement[]>([]);
  let rowEls = $state<HTMLElement[]>([]);

  /// cards run left to right, chain rows top to bottom
  function track(e: PointerEvent, scope: Drag["scope"], from: number, els: () => HTMLElement[], test: (to: number) => boolean, apply: (to: number) => void) {
    e.preventDefault();
    const grip = e.currentTarget as HTMLElement;
    grip.setPointerCapture(e.pointerId);
    const across = scope === "flow";
    // a press without a move is a click (a library card's click adds it), not a drop
    const [x0, y0] = [e.clientX, e.clientY];
    const target = (ev: PointerEvent) => {
      const mids = els().filter(Boolean).map((el) => {
        const r = el.getBoundingClientRect();
        return across ? r.left + r.width / 2 : r.top + r.height / 2;
      });
      const slot = dropIndex(mids, across ? ev.clientX : ev.clientY);
      return { slot, to: slot > from ? slot - 1 : slot };
    };
    drag = { scope, from, slot: from, ok: false };
    const move = (ev: PointerEvent) => {
      const { slot, to } = target(ev);
      drag = { scope, from, slot, ok: test(to) };
    };
    const end = (ev: PointerEvent) => {
      grip.removeEventListener("pointermove", move);
      grip.removeEventListener("pointerup", end);
      grip.removeEventListener("pointercancel", end);
      if (ev.type === "pointerup" && Math.hypot(ev.clientX - x0, ev.clientY - y0) > 6) {
        const { to } = target(ev);
        if (test(to)) apply(to);
      }
      drag = null;
    };
    grip.addEventListener("pointermove", move);
    grip.addEventListener("pointerup", end);
    grip.addEventListener("pointercancel", end);
  }
  const dragStep = (e: PointerEvent, from: number) =>
    rec && !rec.steps[from].human && track(e, "flow", from, () => cardEls, (to) => canMove(rec!.steps, from, to), (to) => (rec!.steps = moveStep($state.snapshot(rec!.steps) as BStep[], from, to)));
  const dragAgent = (e: PointerEvent, i: number, from: number) =>
    track(e, "chain", from, () => rowEls, (to) => to !== from && to >= 0, (to) => patch(i, (s) => moveAgent(s, from, to)));

  let libEl = $state<HTMLElement>();

  function onkey(e: KeyboardEvent) {
    if (!active || e.key !== "Escape") return;
    const typing = document.activeElement instanceof HTMLInputElement || document.activeElement instanceof HTMLTextAreaElement;
    if (typing) return;
    e.preventDefault();
    if (cust) cust = null;
    else if (leaving) leaving = false;
    else if (menu || tplMenu) (menu = null), (tplMenu = false);
    else if (insertAt != null) insertAt = null;
    else if (sel) sel = null;
    else if (mode === "review") mode = "edit";
    else leave();
  }
  $effect(() => {
    if (rec && sel && !rec.steps.some((s) => s.id === sel)) sel = null;
  });
  /// the agent the "limit" scenario takes out: Execute's first (else the first agent of the first stage that has one)
  const limited = $derived(rec ? ((rec.steps.find((s) => s.id === "execute") ?? rec.steps.find((s) => s.agents.length))?.agents[0] ?? null) : null);
  const limitStep = $derived(rec?.steps.find((s) => s.id === "execute" && s.agents[0] === limited) ?? rec?.steps.find((s) => s.agents[0] === limited && !s.human));
  const sim = $derived(rec ? simulate(rec.steps, scenario === "limit" ? limited : null) : []);
  const movedN = $derived(sim.filter((r) => r.moved).length);
  /// who does Execute in the "limit" case: a check that had that agent moves off it
  const simWorker = $derived(rec?.steps.find((s) => s.id === "execute")?.agents.find((a) => a !== limited) ?? "");
  const execName = $derived(rec ? stepName(rec.steps.find((s) => s.id === "execute") ?? rec.steps[0]) : "");
  const gates = $derived(rec ? rec.steps.filter((s) => s.gate || s.human) : []);
  // pen 86 "Cek resep": what can be read off the recipe itself; a line shows only when it holds
  const checkSteps = $derived(rec ? rec.steps.filter((s) => s.kind === "check" && !s.human && !s.shell) : []);
  const worker0 = $derived(rec?.steps.find((s) => s.id === "execute")?.agents[0] ?? "");
  /// with the first work agent at its limit, check stages left with one agent: if that one fails too, the run stops
  const lone = $derived(limited ? checkSteps.filter((s) => s.agents.filter((a) => a !== worker0).length > 1 && s.agents.filter((a) => a !== limited && a !== simWorker).length === 1) : []);
  const spare = $derived(lone.length ? installed.find((a) => ![limited, worker0, simWorker].includes(a.agent) && lone.every((s) => canAddAgent(s, a.agent, lib?.agents ?? []))) ?? null : null);
  function addSpare() {
    if (!rec || !spare) return;
    const ids = new Set(lone.map((s) => s.id));
    rec.steps = rec.steps.map((s) => (ids.has(s.id) ? addAgent($state.snapshot(s) as BStep, spare.agent, lib?.agents ?? []) : s));
  }
  const oks = $derived(rec ? [
    checkSteps.length > 0 && checkSteps.every((s) => s.agents.some((a) => a !== worker0)) && "rb.ok.differ",
    rec.steps.every((s) => s.agents.every((a) => installed.some((x) => x.agent === a))) && "rb.ok.installed",
    !diags.some((d) => d.code === "input_missing") && "rb.ok.files",
    rec.steps.slice(0, Math.max(0, rec.steps.findIndex((s) => s.kind === "work" && !s.human))).some((s) => s.gate) && "rb.ok.gateFirst",
  ].filter((k): k is "rb.ok.differ" => !!k) : []);
  /// a library card into slot `at` (between cards), or before Ship; a slot after Ship is refused like a drag there
  function addAt(c: BStep, at: number | null) {
    if (!rec) return;
    let next = addStep($state.snapshot(rec.steps) as BStep[], c);
    const from = next.findIndex((x) => x.id === c.id);
    if (at != null && from >= 0 && at !== from) next = moveStep(next, from, at);
    rec.steps = next;
    insertAt = null;
  }
  /// pen 123: a library card dragged onto a slot between the cards
  const dragLib = (e: PointerEvent, c: BStep) =>
    rec && !used(rec.steps, c.id) && track(e, "flow", rec.steps.length, () => cardEls, (to) => {
      const ship = rec!.steps.findIndex((x) => x.human);
      return ship < 0 || to <= ship;
    }, (to) => addAt(c, to));
  const chainIdx = $derived(sel ? idxOf(sel) : -1);
  const chainStep = $derived(chainIdx >= 0 ? rec?.steps[chainIdx] : undefined);
</script>

<svelte:window onkeydown={onkey} onpointerdown={(e) => (e.target as HTMLElement).closest?.(".menu, .mbtn, .tplbtn") || ((menu = null), (tplMenu = false))} />

{#snippet card(s: BStep, i: number)}
  {@const errs = diagsFor(diags, s.id)}
  {@const a0 = s.agents[0]}
  {@const r = sim[i]}
  {@const ship = s.human && i === (rec?.steps.length ?? 0) - 1}
  <!-- pen 86: a stage card with its agent and model; the "what if" row marks the cards that change agent -->
  <div class="scard" class:ship class:err={errs.length > 0} class:moved={r?.moved} class:lifted={drag?.scope === "flow" && drag.from === i} class:open={sel === s.id} bind:this={cardEls[i]}>
    <div class="top">
      {#if ship}
        <span class="lockt">🔒 {t("rb.alwaysLast")}</span>
      {:else}
        <span class="grip" onpointerdown={(e) => dragStep(e, i)} role="button" tabindex="-1" aria-label={t("rb.grip")}>⠿</span>
        <span class="num">{t("rb.stepN", { n: i + 1 })}</span>
      {/if}
      <span class="grow"></span>
      {#if errs.length}<span class="pill bad">{errs.length}</span>{/if}
      {#if !ship}<button class="mbtn" aria-label={t("rb.more")} onclick={() => (menu = menu === s.id ? null : s.id)}>⋯</button>{/if}
      {#if menu === s.id}<div class="menu" role="menu">
        {#if !s.shell && !s.human}<button role="menuitem" onclick={() => ((sel = s.id), (menu = null))}>{t("rb.setMore")}</button>{/if}
        <button class="danger" role="menuitem" onclick={() => remove(s.id)}>{t("rb.remove")}</button></div>{/if}
    </div>
    <b class="ttl">{stepName(s)}</b>
    {#if s.human}
      <!-- a human stage in the middle is a stop, not Ship: only the last one is locked there -->
      <span class="who1">{t("rb.you")}</span>
      <small class="note">{ship ? t("rb.shipCard") : t("rb.humanStop")}</small>
      {#if !ship}<div class="foot"><span class="grow"></span><span class="wait">✋ {t("rb.waitsYou")}</span></div>{/if}
    {:else}
      <small class="kindw">{s.shell ? t("rb.kindw.shell") : s.kind === "check" ? t("rb.kindw.check") : t("rb.kindw.work")}</small>
      {#if s.shell}
        <small class="note">{t("rb.noAgent")}</small>
      {:else}
        <select class="pick" value={a0} aria-label={t("rb.agent")} onchange={(e) => patch(i, (x) => setPrimary(x, e.currentTarget.value))}>
          {#each [...new Set([...installed.map((a) => a.agent), ...s.agents])] as a}<option value={a}>{label(a)}</option>{/each}</select>
        <span class="pair">
          <!-- pen 86: model and effort read as one picker; it opens the stage settings where both are set -->
          {#if flags(a0).model || flags(a0).effort}<button class="pick pbtn" aria-label={t("rb.setTitle", { name: stepName(s) })} onclick={() => (sel = sel === s.id ? null : s.id)}>
            <span class="grow">{[flags(a0).model ? s.model || t("rb.default") : "", flags(a0).effort ? s.effort || t("rb.default") : ""].filter(Boolean).join(", ")}</span>▾</button>{/if}
        </span>
        {#if r?.moved}
          <span class="mv">→ {r.agent ? label(r.agent) : t("rb.sim.nobody")}</span>
          <small class="mv">{r.why === "worker" ? t("rb.sim.worker", { agent: short(simWorker), step: execName }) : r.agent ? (s.agents.indexOf(r.agent) === 1 ? t("rb.sim.first") : t("rb.sim.next")) : t("rb.sim.stops")}</small>
        {:else}
          <small class="note">{s.agents.length > 1 ? t("rb.backups", { list: s.agents.slice(1).map(short).join(", ") }) : t("rb.noBackup")}</small>
        {/if}
      {/if}
      <div class="foot">
        {#if s.output || s.kind === "work"}<span class="out">{s.output || t("rb.diff")}</span>{/if}
        <span class="grow"></span>
        {#if s.gate}<span class="wait">✋ {t("rb.waitsYou")}</span>{:else}<small>{t("rb.maxMins", { n: Math.round(s.timeout_secs / 60) })}</small>{/if}
      </div>
    {/if}
  </div>
{/snippet}

<div class="rb" role="region" aria-label={t("rb.title")}>
    {#if !rec && !broken}
      <div class="pad">{fail || t("common.loading")}
        <div class="acts"><button class="mini" onclick={onclose}>{t("common.close")}</button></div></div>
    {:else if broken}
      <!-- TOML that does not parse: the builder refuses to open it and never rewrites it (decision d) -->
      <div class="pad">
        <button class="back" onclick={onclose}>← {t("rb.back")}</button>
        <h3>{id}</h3>
        <div class="errs" role="alert">
          <b>{t("rb.broken")}</b>
          {#each broken as d}<span>{diagText(d)}</span>{/each}
        </div>
        <p class="hint">{t("rb.brokenHint", { file: `recipes/${id}.toml` })}</p>
        <div class="acts"><button class="mini" onclick={onclose}>{t("common.close")}</button></div>
      </div>
    {:else if rec && mode === "review" && prev}
      <div class="pad col">
        <button class="back" onclick={() => (mode = "edit")}>← {t("rb.toBuilder")}</button>
        <div class="head"><b>{t("hn.sumTitle", { name: rec.name })}</b>
          <span class="pill">{prev.base ? t("rb.changed") : t("rb.newFile")}</span><span class="grow"></span></div>
        <small>{t("hn.sumSub")}</small>
        <RecipeSummary recipe={rec} {names} />
        <div class="head"><button class="mini" aria-expanded={showFile} onclick={() => (showFile = !showFile)}>{showFile ? "▾ " + t("hn.sumFileHide") : "▸ " + t("hn.sumFile")}</button>
          <span class="fid">recipes/{fileId}.toml</span></div>
        {#if showFile}
          <div class="diff">
            {#each lines as l}<div class="dl {l.t === '+' ? 'a' : l.t === '-' ? 'r' : ''}">{l.t}{l.s}</div>{/each}
          </div>
        {/if}
        {#if diags.length}
          <section class="diag" role="alert">
            <div class="row"><span class="pill bad">{t("rb.errCount", { n: diags.length })}</span></div>
            {#each diags as d}
              {@const sid = /^step\.([^.]+)/.exec(d.args?.at ?? "")?.[1]}
              <div class="row"><span class="grow">{#if sid}<b>{stepName(rec.steps[idxOf(sid)] ?? ({ id: sid, name: "" } as BStep))}</b>: {/if}{diagText(d)}</span>
                {#if sid && idxOf(sid) >= 0}<button class="mini" onclick={() => (mode = "edit")}>{t("rb.seeCard")}</button>{/if}</div>
            {/each}
          </section>
        {/if}
        {#each warns as w}<div class="warn">{diagText(w)}</div>{/each}
        {#if fail}<div class="bad" role="alert">{fail}</div>{/if}
        <div class="acts">
          <small class="grow">{diags.length ? t("rb.fixFirst") : t("rb.saveNote")}</small>
          <button class="mini" onclick={() => (mode = "edit")}>{t("rb.back2")}</button>
          <button class="mini pri" disabled={busy || diags.length > 0} onclick={save}>{t("rb.approveSave")}</button>
        </div>
      </div>
    {:else if rec}
      <div class="pad col">
        <div class="head">
          <div class="who">
            <button class="back" onclick={leave}>← {t("rb.crumb")}</button>
            <input class="name" bind:value={rec.name} aria-label={t("rb.name")} maxlength="60" />
            <span class="fid">recipes/{fileId}.toml</span>
            <small>{t("rb.sub")}</small>
          </div>
          <span class="grow"></span>
          {#if diags.length}<span class="pill bad">{t("rb.errCount", { n: diags.length })}</span>{/if}
          <span class="pill {fresh || dirty ? 'chg' : status}">{fresh ? t("rb.unsaved") : dirty ? t("rb.dirty") : tOr(`hn.set.st.${status}`, status)}</span>
          <span class="seg" role="group" aria-label={t("rb.view")}>
            <button class:on={!compact} onclick={() => setCompact(false)}>{t("rb.detail")}</button>
            <button class:on={compact} onclick={() => setCompact(true)}>{t("rb.compact")}</button>
          </span>
          {#if fresh && lib}
            <span class="tplwrap"><button class="mini tplbtn" onclick={() => (tplMenu = !tplMenu)}>{t("rb.tpl", { name: lib.templates.find((x) => x.id === tplId)?.recipe.name ?? "…" })}</button>
              {#if tplMenu}<div class="menu left" role="menu">{#each lib.templates as tp (tp.id)}<button role="menuitem" onclick={() => applyTemplate(tp.id)}>{tp.recipe.name}</button>{/each}</div>{/if}</span>
          {/if}
          {#if !fresh}<button class="mini" disabled={busy || dirty} title={dirty ? t("rb.dupHint") : ""} onclick={duplicate}>{t("rb.dup")}</button>{/if}
          <button class="mini pri" disabled={busy} onclick={review}>✓ {t("rb.review")}</button>
        </div>
        {#if leaving}
          <div class="warn" role="alertdialog">{t("rb.leaveAsk")}
            <span class="acts"><button class="mini" onclick={() => (leaving = false)}>{t("rb.stay")}</button>
              <button class="mini danger" onclick={onclose}>{t("rb.discard")}</button></span></div>
        {/if}
        {#if saved}<div class="ok" role="status">{t("rb.savedOk")}</div>{/if}
        {#if fail}<div class="bad" role="alert">{fail}</div>{/if}
        {#each diagsRecipe(diags) as d}<div class="warn" role="alert">{diagText(d)}</div>{/each}

        <section class="alur">
          {#if !compact}
            <div class="what" role="group" aria-label={t("rb.sim.title")}>
              <b>{t("rb.sim.title")}</b>
              <span class="seg">
                <button class:on={scenario === "ok"} onclick={() => (scenario = "ok")}>{t("rb.sim.ok")}</button>
                {#if limited}<button class:on={scenario === "limit"} onclick={() => (scenario = "limit")}>{t("rb.sim.limit", { agent: short(limited), step: limitStep ? stepName(limitStep) : "" })}</button>{/if}
                <button class:on={scenario === "fail"} onclick={() => (scenario = "fail")}>{t("rb.sim.fail")}</button>
              </span>
              {#if scenario === "limit"}<span class="mvn">{movedN ? t("rb.sim.moved", { n: movedN }) : t("rb.sim.none")}</span>{/if}
            </div>
          {/if}
          {#if compact}
            <div class="rtab">
              <div class="rh"><span></span><span>#</span><span>{t("rb.col.step")}</span><span>{t("rb.col.chain")}</span><span>{t("rb.col.model")}</span><span>{t("rb.col.time")}</span><span>{t("rb.col.gate")}</span></div>
              {#each rec.steps as s, i (s.id)}
                <div class="rr" class:ship={s.human} class:err={diagsFor(diags, s.id).length > 0}>
                  <span class="grip" class:lock={s.human}>{s.human ? "" : "⠿"}</span>
                  <span class="num">{String(i + 1).padStart(2, "0")}</span>
                  <span><span class="kind {kindOf(s)}">{t(`rb.kind.${kindOf(s)}`)}</span> <b>{stepName(s)}</b></span>
                  <span class="chainic">
                    {#if s.human}<small>{t("rb.shipHuman")}</small>
                    {:else if s.shell}<small>{t("rb.noAgent")}</small>
                    {:else}{#each s.agents as a, j}{#if j}<u>›</u>{/if}<i title={label(a)}>{glyph(a)}</i>{/each}{/if}
                  </span>
                  <span class="mono">{s.human || s.shell ? "—" : `${s.model || t("rb.default")}${s.effort ? ` · ${s.effort}` : ""}`}</span>
                  <span>{s.human ? "—" : mins(s.timeout_secs)}</span>
                  <span>{s.human ? "🔒" : s.gate ? "●" : ""}</span>
                </div>
              {/each}
            </div>
            <small class="legend">{installed.map((a) => label(a.agent)).join(" · ")} · {t("rb.legend")}</small>
          {:else}
            <div class="cards" class:dragging={!!drag}>
              {#each rec.steps as s, i (s.id)}
                {#if drag?.scope === "flow" && drag.ok && drag.slot === i}<div class="dropv" aria-hidden="true"><span>＋ {t("rb.stepN", { n: i + 1 })}</span></div>{/if}
                {@render card(s, i)}
                {#if i < rec.steps.length - 1}
                  <button class="ins" class:on={insertAt === i + 1} aria-pressed={insertAt === i + 1} title={t("rb.insertHere")} aria-label={t("rb.insertHere")}
                    onclick={() => (insertAt = insertAt === i + 1 ? null : i + 1)}>+</button>
                {/if}
              {/each}
              {#if drag?.scope === "flow" && drag.ok && drag.slot === rec.steps.length}<div class="dropv" aria-hidden="true"><span>{t("rb.drop")}</span></div>{/if}
            </div>
          {/if}
          <p class="rule" class:hot={scenario === "fail"}>↻ {scenario === "fail" ? t("rb.sim.failText", { n: rec.max_rounds, step: execName }) : (checkSteps.length ? t("rb.rule", { n: rec.max_rounds, step: execName, from: stepName(checkSteps[0]) }) : t("rb.ruleNoCheck"))}</p>
        </section>

        {#if chainStep}
          {@const s = chainStep}
          {@const i = chainIdx}
          {@const errs = diagsFor(diags, s.id)}
          <!-- the card's ⋯ "Atur cadangan dan instruksi": its backups with their models, time, gate and instruction -->
          <section class="panel set" aria-label={t("rb.setTitle", { name: stepName(s) })}>
            <div class="sethead">
              <b>{t("rb.setTitle", { name: stepName(s) })}</b>
              {#if s.need}<small class="grow">{s.need}</small>{:else}<span class="grow"></span>{/if}
              <button class="x" aria-label={t("common.close")} onclick={() => (sel = null)}>×</button>
            </div>
            {#each errs as d}<div class="errmsg">{diagText(d)}</div>{/each}
            <h4>{t("rb.whoWorks")} <small>{t("rb.chainCount", { n: s.agents.length, max: MAX_CHAIN })}</small></h4>
            <div class="chainlist">
              {#each s.agents as a, j (a)}
                <div class="crow" bind:this={rowEls[j]} class:lifted={drag?.scope === "chain" && drag.from === j} class:target={drag?.scope === "chain" && drag.from !== j && drag.slot === j}>
                  <span class="grip" onpointerdown={(e) => dragAgent(e, i, j)} role="button" tabindex="-1" aria-label={t("rb.grip")}>⠿</span>
                  <span class="who2"><b>{label(a)}</b> <small>{j === 0 ? t("rb.primaryLong") : t("rb.backupLong", { first: short(s.agents[0]) })}</small></span>
                  {#if flags(a).model}
                    <input class="mi" value={modelOf(s, a)} placeholder={t("rb.defaultAgent")} aria-label={t("rb.model")} onchange={(e) => patch(i, (x) => setModel(x, a, e.currentTarget.value))} />
                  {:else}<span></span>{/if}
                  {#if flags(a).effort && j === 0}
                    <select value={s.effort} aria-label={t("rb.effort")} onchange={(e) => patch(i, (x) => ({ ...x, effort: e.currentTarget.value }))}>
                      <option value="">{t("rb.effortDefault")}</option>{#each EFFORTS as ef}<option value={ef}>{t("rb.effortOf", { e: ef })}</option>{/each}</select>
                  {:else}<span></span>{/if}
                  <button class="x" disabled={s.agents.length < 2} aria-label={t("rb.removeAgent")} onclick={() => patch(i, (x) => removeAgent(x, a))}>×</button>
                  {#if flags(a).cost}<div class="extra">{t("rb.cost")}
                    <input class="mi sm" inputmode="decimal" value={s.max_cost ?? ""} placeholder={t("rb.noCap")}
                      onchange={(e) => patch(i, (x) => ({ ...x, max_cost: e.currentTarget.value.trim() === "" || !(+e.currentTarget.value > 0) ? null : +e.currentTarget.value }))} />
                    <small>{t("rb.costNote")}</small></div>{/if}
                  {#if skipped(rec.steps, i).includes(a)}<div class="flag">⤳ {t("rb.skipped")}</div>{/if}
                </div>
              {/each}
              <div class="addrow">
                <span class="lbl">＋ {t("rb.addBackup")}</span>
                {#each (lib?.agents ?? []).filter((x) => !s.agents.includes(x.agent)) as x (x.agent)}
                  <button class="mini" disabled={!canAddAgent(s, x.agent, lib?.agents ?? [])} title={!x.installed ? t("rb.notInstalled") : s.agents.length >= MAX_CHAIN ? t("rb.chainFull") : ""}
                    onclick={() => patch(i, (y) => addAgent(y, x.agent, lib?.agents ?? []))}>{label(x.agent)}</button>
                {/each}
              </div>
            </div>
            <small class="hint">{s.kind === "check" ? t("rb.chainCheck") : t("rb.chainWork")} {t("rb.c9")}</small>
            <div class="rows">
              <div class="prow"><span class="grow">{t("rb.timeout")}</span>
                <select value={s.timeout_secs} aria-label={t("rb.timeout")} onchange={(e) => patch(i, (x) => ({ ...x, timeout_secs: +e.currentTarget.value }))}>
                  {#each timeouts(s.timeout_secs) as n}<option value={n}>{mins(n)}</option>{/each}</select></div>
              <div class="prow"><span class="grow">{t("rb.stopAfter")}<small>{t("rb.stopAfterSub")}</small></span>
                <input type="checkbox" role="switch" checked={s.gate} aria-label={t("rb.stopAfter")} onchange={(e) => patch(i, (x) => ({ ...x, gate: e.currentTarget.checked }))} /></div>
              {#if s.output && !simple}<div class="prow"><span class="grow">{t("rb.outFile")}</span><span class="out" title={tOr(`rb.pass.${s.pass || "reply"}`, s.pass)}>{s.pass === "first_line_pass" ? "PASS · " : ""}{s.output}</span></div>{/if}
            </div>
            <h4>{t("rb.instr")}</h4>
            <textarea class="instr" rows="5" value={s.instruction} aria-label={t("rb.instr")} onchange={(e) => patch(i, (x) => ({ ...x, instruction: e.currentTarget.value }))}></textarea>
          </section>
        {/if}

        <div class="below">
          <div class="side">
            <section class="panel" bind:this={libEl}>
              <h4>{t("rb.library")}{#if insertAt != null} <small>· {t("rb.insertAt", { n: insertAt + 1 })}</small>{/if}</h4>
              <div class="libgrid">
                {#each lib?.steps ?? [] as c (c.id)}
                  <button class="li" disabled={used(rec.steps, c.id)} onpointerdown={(e) => dragLib(e, c)} onclick={() => addAt(c, insertAt)}>
                    <span class="grow"><b>{c.name || c.id}</b>
                    <small>{used(rec.steps, c.id) ? t("rb.inFlow") : c.human ? t("rb.kind.gate") : c.shell ? t("rb.kindw.shell") : c.kind === "check" ? t("rb.kindw.check") : t("rb.kindw.work")}</small></span>
                    {#if !used(rec.steps, c.id)}<span class="plus" aria-hidden="true">+</span>{/if}</button>
                {/each}
                <button class="li cust" onclick={openCustom}><span class="grow"><b>✦ {t("rb.custom")}</b><small>{t("rb.customSub")}</small></span><span class="plus" aria-hidden="true">+</span></button>
              </div>
            </section>

            <div class="two">
              <section class="panel">
                <div class="prow"><span class="grow">{t("rb.rounds")}</span>
                  <select value={rec.max_rounds} aria-label={t("rb.rounds")} onchange={(e) => rec && (rec.max_rounds = +e.currentTarget.value)}>{#each [0, 1, 2, 3] as n}<option value={n}>{t("rb.roundsOf", { n })}</option>{/each}</select></div>
                <div class="prow"><span class="grow">{t("rb.total")}</span>
                  <select value={rec.total_secs} aria-label={t("rb.total")} onchange={(e) => rec && (rec.total_secs = +e.currentTarget.value)}>
                    {#each [...new Set([1800, 3600, 5400, 7200, rec.total_secs])].sort((a, b) => a - b) as n}<option value={n}>{n < 3600 ? t("hn.set.mins", { n: n / 60 }) : t("hn.set.hours", { n: n / 3600 })}</option>{/each}</select></div>
              </section>
              <section class="panel">
                <div class="prow"><span class="grow">{t("rb.onLimit")}</span>
                  <select value={rec.on_limit} aria-label={t("rb.onLimit")} onchange={(e) => rec && (rec.on_limit = e.currentTarget.value)}>
                    <option value="fallback">{t("rb.onLimitFallback")}</option>
                    <option value="wait">{t("rb.onLimitWait")}</option>
                  </select></div>
                <div class="prow"><span class="grow">{t("rb.saver")}</span>
                  <input type="checkbox" role="switch" checked={rec.token_saver} aria-label={t("rb.saver")} onchange={(e) => rec && (rec.token_saver = e.currentTarget.checked)} /></div>
              </section>
            </div>

            <section class="panel">
              <h4>{t("rb.trigger")}</h4>
              <div class="prow col">
                <div class="chips">
                  {#each ["exit", "timeout", "unknown", "limit"] as k}
                    <button class="chip" class:off={!rec.fallback_on.includes(k)} aria-pressed={rec.fallback_on.includes(k)} onclick={() => toggleFallback(k)}>{rec.fallback_on.includes(k) ? "✓ " : ""}{tOr(`rb.fb.${k}`, k)}</button>
                  {/each}
                </div>
                <small>{t("rb.triggerNote")} {t("rb.onLimitNote")}</small></div>
            </section>
          </div>

          <!-- pen 86 "Cek resep": what recipe.render found, then the gates; only what the daemon checks, nothing claimed past it -->
          <section class="panel check" aria-label={t("rb.check")}>
            <div class="chk-head"><h4>{t("rb.check")}</h4><span class="grow"></span>
              <span class={diags.length ? "bad" : "okv"}>{diags.length ? t("rb.errCount", { n: diags.length }) : t("rb.canSave")}</span></div>
            {#each diags as d}
              {@const sid = /^step\.([^.]+)/.exec(d.args?.at ?? "")?.[1]}
              <div class="ck bad"><span aria-hidden="true">✕</span><span class="grow">{#if sid}<b>{stepName(rec.steps[idxOf(sid)] ?? ({ id: sid, name: sid } as BStep))}</b>: {/if}{diagText(d)}</span></div>
            {/each}
            {#each warns as w}<div class="ck warnc"><span aria-hidden="true">⚠</span><span class="grow">{diagText(w)}</span></div>{/each}
            {#each lone as s (s.id)}
              {@const one = s.agents.find((a) => a !== limited && a !== simWorker) ?? ""}
              <div class="ck warnc"><span aria-hidden="true">⚠</span><span class="grow">{t("rb.lone", { agent: label(one), limited: label(limited ?? ""), step: stepName(s) })}<small>{t("rb.loneSub", { agent: label(one) })}</small></span></div>
            {/each}
            {#if spare}<button class="mini spare" onclick={addSpare}>＋ {t("rb.addSpare", { agent: label(spare.agent) })}</button>{/if}
            {#each oks as k}<div class="ck okc"><span aria-hidden="true">✓</span><span class="grow">{t(k)}</span></div>{/each}
            <div class="ck gate sep"><span aria-hidden="true">✋</span><span class="grow">{t("rb.gatesN", { n: gates.length })}<small>{gates.map((g, k) => (g.human && k === gates.length - 1 && g === rec?.steps.at(-1) ? t("rb.beforeCommit") : g.human ? stepName(g) : t("rb.afterStep", { step: stepName(g) }))).join(", ")}</small></span></div>
          </section>
        </div>
      </div>
    {/if}
    {#if cust && rec}
      {@const c = cust}
      <div class="cveil" role="presentation">
        <div class="cdlg" role="dialog" aria-label={t("rb.cu.title")}>
          <div class="chead"><span class="grow"><b class="ctitle">{t("rb.cu.title")}</b><small>{t("rb.cu.sub", { agent: label(c.agent) })}</small></span>
            <button class="x" aria-label={t("rb.cu.close")} onclick={() => (cust = null)}>×</button></div>
          <div class="ccols">
            <div class="cleft">
              <b>{t("rb.cu.s1")}</b>
              <small>{t("rb.cu.need")}</small>
              <textarea class="cneed" rows="8" bind:value={c.need} aria-label={t("rb.cu.s1")}></textarea>
              {#if profiles.length}
                <b class="mt">{t("rb.cu.with")}</b>
                <div class="cpick">
                  <select bind:value={c.profile} aria-label={t("rb.cu.with")} onchange={() => Object.assign(c, { agent: profiles.find((x) => x.id === c.profile)?.agent ?? c.agent, model: "", effort: "" })}>
                    {#each profiles as p (p.id)}<option value={p.id}>{p.name}</option>{/each}</select>
                  {#if flags(c.agent).model}<select bind:value={c.model} aria-label={t("rb.model")}><option value="">{t("rb.modelDefault")}</option>
                    {#each custModels as m (m.id)}<option value={m.id}>{m.label}</option>{/each}</select>{/if}
                  {#if flags(c.agent).effort}<select bind:value={c.effort} aria-label={t("rb.effort")}><option value="">{t("rb.effortDefault")}</option>
                    {#each EFFORTS as ef}<option value={ef}>{t("rb.effortOf", { e: ef })}</option>{/each}</select>{/if}
                </div>
                {#if c.fail}<div class="bad" role="alert">{t("rb.cu.askFail")}</div>{/if}
                {#if !c.draft}
                  <div class="acts"><button class="mini pri" disabled={c.busy || !c.need.trim() || !c.profile} onclick={formulate}>✦ {c.busy ? t("rb.cu.going") : t("rb.cu.go")}</button>
                    {#if !c.f}<button class="mini" onclick={() => (c.f = blank())}>{t("rb.cu.manual")}</button>{/if}</div>
                {:else if c.f}
                  <div class="acts start"><button class="mini" disabled={c.busy || !c.need.trim()} onclick={reformulate}>↻ {t("rb.cu.again")}</button></div>
                {/if}
              {:else}<small>{t("rb.cu.noAgent")}</small>{/if}
            </div>
            <div class="cright">
              {#if c.f}
                {@const f = c.f}
                <div class="chead2"><b class="okt">✓ {c.draft ? t("rb.cu.ready") : t("rb.cu.own")}</b><span class="grow"></span>
                  {#if c.draft}<small class="amb">{t("rb.cu.proposal")}</small>{/if}</div>
                <label class="cf"><b>{t("rb.cu.name")}</b>
                  <input bind:value={f.name} class:badf={custErrs.includes("name")} maxlength={NAME_MAX} aria-label={t("rb.cu.name")} /></label>
                <div class="crow2">
                  <label class="cf"><b>{t("rb.cu.kind")}</b>
                    <select bind:value={f.kind} aria-label={t("rb.cu.kind")}><option value="work">{t("rb.cu.kindWork")}</option><option value="check">{t("rb.cu.kindCheck")}</option></select></label>
                  <label class="cf"><b>{t("rb.cu.out")}</b>
                    <input class="mono" bind:value={f.output} class:badf={custErrs.includes("output")} placeholder={t("rb.cu.noOut")} aria-label={t("rb.cu.out")} /></label>
                </div>
                <label class="cf"><b>{t("rb.cu.instr")}</b>
                  <textarea rows="5" bind:value={f.instruction} class:badf={custErrs.includes("instruction")} aria-label={t("rb.cu.instr")}></textarea></label>
                <label class="cf"><b>{t("rb.cu.pass")}</b>
                  <select bind:value={f.pass} class:badf={custErrs.includes("pass")} aria-label={t("rb.cu.pass")}>{#each PASSES as p}<option value={p}>{tOr(`rb.pass.${p}`, p)}</option>{/each}</select></label>
              {:else if c.draft}
                <div class="cwho"><span class="spin" aria-hidden="true"></span><b class="grow">{t("rb.cu.wait", { who: c.who, at: c.at })}</b>
                  <button class="mini" onclick={() => onopenpane(c.pane)}>↗ {t("rb.cu.openPane")}</button></div>
                <small>{t("rb.cu.waitSub")}</small>
                {#each c.errors as d}<div class="warn">{diagText(d)}</div>{/each}
                {#if c.brief}<b class="mt">{t("rb.cu.sent", { who: c.who })}</b><pre class="brief">{c.brief}</pre>{/if}
              {:else}
                <small>{t("rb.cu.idleSub")}</small>
              {/if}
            </div>
          </div>
          <div class="cfoot">
            <small class="grow">ⓘ {t("rb.cu.foot")}</small>
            <button class="mini" onclick={() => (cust = null)}>{t("common.cancel")}</button>
            <button class="mini pri" disabled={!c.f || custErrs.length > 0} onclick={addCustom}>＋ {t("rb.cu.add")}</button>
          </div>
        </div>
      </div>
    {/if}
</div>

<style>
  .rb {
    width: 100%;
    height: 100%;
    background: var(--card);
    color: var(--fg);
    font: 13px system-ui, -apple-system, sans-serif;
    overflow: auto;
  }
  .pad {
    padding: 14px 18px 18px;
  }
  .col {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .grow {
    flex: 1;
    min-width: 0;
  }
  small,
  .hint {
    color: var(--muted);
    font-size: 12px;
  }
  .hint {
    margin: 0;
  }
  .mono,
  .fid {
    font: 11.5px "SF Mono", Menlo, monospace;
  }
  .back {
    align-self: flex-start;
    padding: 2px 0;
    border: 0;
    background: none;
    color: var(--muted);
    font: inherit;
    cursor: pointer;
  }
  .back:hover {
    color: var(--fg);
  }
  select,
  input:not([type="checkbox"]),
  .mini,
  .seg button {
    padding: 4px 8px;
    border: 1px solid var(--line);
    border-radius: 8px;
    background: var(--bg);
    color: var(--fg);
    font: inherit;
  }
  /* Saran style (BRD FR-119, 31 Dec evening): the main button is solid blue, no tint */
  .mini.pri {
    border-color: var(--pri-line);
    background: var(--pri-line); /* #1d4ed8 dark / #1d5290 light: white text stays above 4.5:1 */
    color: #fff;
  }
  .mini.danger,
  .danger {
    color: var(--tx-red);
  }
  .mini:disabled,
  .li:disabled {
    opacity: 0.55;
  }
  .seg {
    display: flex;
  }
  .seg button {
    border-radius: 0;
  }
  .seg button:first-child {
    border-radius: 4px 0 0 4px;
  }
  .seg button:last-child {
    border-radius: 0 4px 4px 0;
  }
  .seg button.on {
    background: var(--line);
  }
  input[role="switch"] {
    flex: none;
    width: 28px;
    height: 16px;
    margin: 0;
    border: 0;
    border-radius: 999px;
    background-color: var(--line);
    background-image: radial-gradient(circle 6px, #ffffff 99%, transparent 100%);
    background-repeat: no-repeat;
    background-position: 2px center;
    background-size: 12px 12px;
    appearance: none;
  }
  input[role="switch"]:checked {
    background-color: var(--accent);
    background-position: right 2px center;
  }
  .head {
    display: flex;
    align-items: flex-start;
    gap: 10px;
  }
  .head > :not(.who):not(.grow) {
    margin-top: 18px;
  }
  .who {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  input.name {
    width: 300px;
    padding: 2px 6px;
    margin-left: -6px;
    border-color: transparent;
    background: transparent;
    font-size: 20px;
    font-weight: 600;
  }
  input.name:hover,
  input.name:focus {
    border-color: var(--line);
    background: var(--bg);
  }
  .fid {
    color: var(--muted);
  }
  .pill {
    padding: 2px 8px;
    border: 1px solid var(--line);
    border-radius: 999px;
    color: var(--muted);
    font-size: 11px;
    white-space: nowrap;
  }
  .pill.approved {
    color: var(--tx-green);
  }
  .pill.chg,
  .pill.changed,
  .pill.needs_approval {
    color: var(--tx-amber);
  }
  .pill.bad {
    color: var(--tx-red);
    border-color: var(--tx-red);
  }
  .tplwrap {
    position: relative;
  }
  .menu {
    position: absolute;
    right: 0;
    top: 100%;
    z-index: 6;
    display: flex;
    flex-direction: column;
    min-width: 150px;
    padding: 4px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--card);
    box-shadow: 0 8px 20px rgba(0, 0, 0, 0.4);
  }
  .menu button {
    padding: 6px 10px;
    border: 0;
    border-radius: 4px;
    background: none;
    color: var(--fg);
    font: inherit;
    text-align: left;
  }
  .menu button:hover {
    background: var(--line);
  }
  .menu.left {
    right: auto;
    left: 0;
  }

  /* ALUR panel: cards side by side, scrolls sideways when 6+ stages do not fit (Gembala.pen 23) */
  .alur {
    position: relative;
    padding: 14px 16px 12px;
    border: 1px solid var(--line);
    border-radius: 10px;
    background: var(--bg);
  }
  .cards {
    display: flex;
    align-items: stretch;
    padding: 4px 2px 12px;
    overflow-x: auto;
  }
  .cards.dragging {
    user-select: none;
    cursor: grabbing;
  }
  .wire {
    flex: none;
    align-self: center;
    width: 22px;
    text-align: center;
    font-style: normal;
    color: var(--muted);
  }
  .scard {
    position: relative;
    flex: 1 1 0; /* pen 86: five cards share the row; more than fit scroll sideways */
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 168px;
    max-width: 240px;
    min-height: 120px;
    padding: 10px 12px;
    border: 1px solid var(--line);
    border-radius: 10px;
    background: var(--card);
    cursor: pointer;
  }
  .scard.open {
    border-color: var(--tx-blue);
    background: color-mix(in srgb, var(--tx-blue) 8%, var(--card));
  }
  .scard.ship {
    cursor: default;
  }
  .scard.moved {
    border-color: var(--need-btn);
    background: var(--need-bg);
  }
  .kindw {
    color: var(--muted);
    font-size: 12px;
  }
  .pick {
    width: 100%;
    box-sizing: border-box;
    min-width: 0;
    padding: 5px 8px;
    border: 1px solid var(--line);
    border-radius: 7px;
    background: var(--bg);
    color: var(--fg);
    font: 12.5px system-ui, -apple-system, sans-serif;
  }
  .pair {
    display: flex;
    gap: 6px;
  }
  .pbtn {
    display: flex;
    align-items: center;
    gap: 6px;
    text-align: left;
    cursor: pointer;
  }
  .spare {
    align-self: flex-start;
    margin-left: 22px;
  }
  .ck.sep {
    margin-top: 6px;
    padding-top: 12px;
    border-top: 1px solid var(--line);
  }
  .mv {
    color: var(--tx-amber);
    font-size: 12px;
  }
  span.mv {
    font-weight: 600;
  }
  .foot {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-top: auto;
    padding-top: 6px;
    color: var(--muted);
  }
  .wait {
    color: var(--tx-amber);
    font-size: 12px;
  }
  .ins {
    flex: none;
    align-self: center;
    width: 20px;
    height: 20px;
    margin: 0 3px;
    padding: 0;
    border: 1px solid var(--line);
    border-radius: 50%;
    background: var(--card);
    color: var(--muted);
    line-height: 1;
  }
  .ins.on {
    border-color: var(--tx-blue);
    color: var(--tx-blue);
  }
  .what {
    display: flex;
    align-items: center;
    gap: 12px;
    margin-bottom: 12px;
  }
  .mvn {
    color: var(--tx-amber);
  }
  .rule.hot {
    color: var(--tx-amber);
  }
  .two {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 16px;
  }
  .check {
    display: grid;
    gap: 10px;
    padding: 12px 14px 14px;
  }
  .chk-head {
    display: flex;
    align-items: center;
  }
  .check .chk-head h4 {
    margin: 0;
    padding: 0;
  }
  .okv {
    color: var(--tx-green);
    font-size: 12px;
  }
  .ck {
    display: flex;
    gap: 10px;
    font-size: 12.5px;
  }
  .ck small {
    display: block;
    color: var(--muted);
  }
  .ck.bad > span:first-child {
    color: var(--tx-red);
  }
  .ck.warnc > span:first-child,
  .ck.gate > span:first-child {
    color: var(--tx-amber);
  }
  .ck.okc > span:first-child {
    color: var(--tx-green);
  }
  .lockt {
    color: var(--muted);
    font-size: 12px;
  }
  .who1 {
    font-size: 13px;
  }
  .scard.err,
  .rr.err {
    border-color: var(--tx-red);
  }
  .lifted {
    opacity: 0.4;
  }
  .top {
    position: relative;
    display: flex;
    align-items: center;
    gap: 6px;
    color: var(--muted);
  }
  .grip {
    flex: none;
    width: 14px;
    color: var(--muted);
    cursor: grab;
    touch-action: none;
    user-select: none;
  }
  .grip.lock {
    cursor: default;
  }
  .num {
    font: 11px "SF Mono", Menlo, monospace;
  }
  .kind {
    padding: 1px 6px;
    border-radius: 4px;
    font: 10px "SF Mono", Menlo, monospace;
    letter-spacing: 0.06em;
    background: var(--line);
    color: var(--fg);
  }
  .mbtn {
    padding: 0 4px;
    border: 0;
    background: none;
    color: var(--muted);
    font-size: 16px;
    line-height: 1;
  }
  .ttl {
    font-size: 16px;
  }
  .note {
    margin: 0;
    color: var(--muted);
    font-size: 12px;
    line-height: 1.4;
  }
  .out {
    overflow: hidden;
    text-overflow: ellipsis;
    max-width: 100%;
    white-space: nowrap;
    text-transform: none;
  }
  .plus {
    display: grid;
    place-items: center;
    width: 30px;
    height: 30px;
    border: 1px solid var(--line);
    border-radius: 50%;
    font-size: 18px;
  }
  .dropv {
    flex: none;
    display: flex;
    align-items: center;
    justify-content: center;
    width: 64px;
    padding: 0 4px;
    margin: 0 4px;
    overflow: hidden;
    border: 1.5px dashed var(--accent);
    border-radius: 10px;
    color: var(--tx-blue);
    font-size: 11px;
    text-align: center;
  }
  .rule {
    margin: 0;
    color: var(--muted);
    font-size: 12.5px;
    text-align: center;
  }
  .errmsg,
  .warn,
  .ok {
    padding: 6px 8px;
    border-radius: 5px;
    font-size: 12px;
  }
  .errmsg {
    background: rgba(185, 28, 28, 0.15);
    color: var(--tx-red);
  }
  .warn {
    display: flex;
    align-items: center;
    gap: 8px;
    background: rgba(217, 119, 6, 0.15);
    color: var(--tx-amber);
  }
  .ok {
    background: rgba(22, 163, 74, 0.15);
    color: var(--tx-green);
  }
  .bad {
    color: var(--tx-red);
  }

  /* fallback chain editor: under its card, over the panels below (Gembala.pen 24) */
  .lbl {
    color: var(--muted);
    font-size: 12px;
  }
  .crow {
    display: grid;
    grid-template-columns: 16px minmax(0, 1fr) minmax(90px, 140px) minmax(90px, 140px) 22px;
    gap: 8px;
    align-items: center;
    padding: 8px 10px;
  }
  .crow + .crow,
  .addrow {
    border-top: 1px solid var(--line);
  }
  .crow.target {
    border-top: 2px solid var(--accent);
  }
  .mi {
    min-width: 0;
    font: 12px "SF Mono", Menlo, monospace;
  }
  .mi.sm {
    width: 80px;
  }
  .who2 small {
    margin-left: 4px;
  }
  .x {
    width: 22px;
    height: 22px;
    border: 0;
    border-radius: 5px;
    background: none;
    color: var(--muted);
    font-size: 14px;
  }
  .x:hover:not(:disabled) {
    background: var(--line);
    color: var(--fg);
  }
  .x:disabled {
    opacity: 0.4;
  }
  .extra,
  .flag {
    grid-column: 2 / 5;
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 11.5px;
    color: var(--muted);
  }
  .flag {
    padding: 4px 8px;
    border-radius: 5px;
    background: rgba(217, 119, 6, 0.15);
    color: var(--tx-amber);
  }
  .addrow {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    padding: 8px 10px;
  }
  .addrow .lbl {
    text-transform: none;
    letter-spacing: 0;
    font: 12px system-ui, -apple-system, sans-serif;
    color: var(--fg);
  }
  .acts {
    display: flex;
    gap: 8px;
    align-items: center;
    justify-content: flex-end;
  }

  .below {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(300px, 380px);
    gap: 16px;
    align-items: start;
  }
  @media (max-width: 1000px) {
    .below {
      grid-template-columns: 1fr;
    }
  }
  .side {
    display: grid;
    gap: 16px;
  }
  .set {
    display: grid;
    gap: 10px;
    padding: 14px 16px 16px;
    background: var(--card);
  }
  .set h4,
  .panel h4 {
    padding: 0;
  }
  .sethead {
    display: flex;
    align-items: baseline;
    gap: 10px;
  }
  .sethead b {
    font-size: 15px;
  }
  .sethead small {
    color: var(--muted);
  }
  .mini.ghost {
    border-color: transparent;
    background: none;
    color: var(--muted);
  }
  .chainlist,
  .rows {
    border: 1px solid var(--line);
    border-radius: 8px;
    background: var(--bg);
  }
  .rows .prow + .prow {
    border-top: 1px solid var(--line);
  }
  .rows .prow small {
    display: block;
    color: var(--muted);
  }
  .instr {
    width: 100%;
    box-sizing: border-box;
    resize: vertical;
    padding: 10px 12px;
    border: 1px solid var(--line);
    border-radius: 8px;
    background: var(--bg);
    color: var(--fg);
    font: 13px/1.6 system-ui, -apple-system, sans-serif;
  }
  .panel {
    border: 1px solid var(--line);
    border-radius: 10px;
    background: var(--bg);
  }
  .panel h4 {
    margin: 0;
    padding: 12px 14px 8px;
    font: 600 13px system-ui, -apple-system, sans-serif;
  }
  .panel h4 small {
    font-weight: 400;
    color: var(--muted);
  }
  .libgrid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(160px, 1fr));
    gap: 8px;
    padding: 0 14px 14px;
  }
  .li {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 9px 11px;
    border: 1px solid var(--line);
    border-radius: 8px;
    background: var(--card);
    color: var(--fg);
    font: inherit;
    text-align: left;
  }
  .li small {
    display: block;
    color: var(--muted);
    font-size: 11.5px;
  }
  .li .plus {
    width: auto;
    height: auto;
    border: 0;
    color: var(--muted);
  }
  .li {
    touch-action: none;
  }
  .cveil {
    position: absolute; /* over the builder only (its .rpane is fixed), the sidebar stays usable */
    inset: 0;
    z-index: 8;
    display: grid;
    place-items: center;
    background: rgba(0, 0, 0, 0.5);
  }
  .cdlg {
    display: flex;
    flex-direction: column;
    gap: 16px;
    width: min(920px, calc(100vw - 48px));
    max-height: calc(100vh - 64px);
    overflow: auto;
    padding: 20px 24px;
    border: 1px solid var(--line);
    border-radius: 14px;
    background: var(--card);
    color: var(--fg);
  }
  .chead,
  .chead2,
  .cfoot,
  .cwho {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .chead {
    align-items: flex-start;
  }
  .chead > .grow {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .ctitle {
    font-size: 18px;
  }
  .chead .x {
    width: 28px;
    height: 28px;
    border: 1px solid var(--line);
    border-radius: 8px;
    background: var(--bg);
    color: var(--muted);
    font-size: 16px;
    cursor: pointer;
  }
  .mt {
    margin-top: 8px;
  }
  .acts.start {
    justify-content: flex-start;
  }
  .cpick {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .okt {
    color: var(--tx-green);
  }
  .amb {
    color: var(--tx-amber);
  }
  .spin {
    width: 12px;
    height: 12px;
    border: 2px solid var(--tx-blue);
    border-right-color: transparent;
    border-radius: 50%;
    animation: spin 0.9s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .spin {
      animation: none;
    }
  }
  .brief {
    max-height: 220px;
    margin: 0;
    overflow: auto;
    padding: 10px 12px;
    border: 1px solid var(--line);
    border-radius: 8px;
    background: var(--bg);
    color: var(--muted);
    font: 11.5px "SF Mono", Menlo, monospace;
    white-space: pre-wrap;
  }
  .ccols {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 16px;
    align-items: start;
  }
  .cleft,
  .cright {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .cright {
    padding: 16px;
    border: 1px solid var(--line);
    border-radius: 10px;
    background: var(--bg);
  }
  .cneed,
  .cf textarea {
    padding: 8px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--bg);
    color: var(--fg);
    font: inherit;
    resize: vertical;
  }
  .cf {
    display: flex;
    flex-direction: column;
    gap: 4px;
    flex: 1;
    min-width: 0;
  }
  .crow2 {
    display: flex;
    gap: 10px;
  }
  .badf {
    border-color: var(--tx-red) !important;
  }
  .cfoot {
    padding-top: 4px;
  }
  .prow {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 14px;
  }
  .prow.col {
    flex-direction: column;
    align-items: stretch;
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
  }
  .chip {
    padding: 3px 10px;
    border: 1px solid var(--tx-blue);
    border-radius: 999px;
    background: color-mix(in srgb, var(--tx-blue) 10%, transparent);
    color: var(--fg);
    font: 12px system-ui, -apple-system, sans-serif;
  }
  .chip.off {
    border-color: var(--line);
    color: var(--muted);
  }
  .chip.dead {
    border-style: dashed;
  }
  .hard {
    padding: 8px 14px 12px;
    color: var(--muted);
    font-size: 11px;
  }

  .rtab {
    border: 1px solid var(--line);
    border-radius: 8px;
    overflow: hidden;
  }
  .rh,
  .rr {
    display: grid;
    grid-template-columns: 16px 24px 190px 1fr 140px 70px 40px;
    gap: 8px;
    align-items: center;
    padding: 7px 10px;
  }
  .rh {
    color: var(--muted);
    font-size: 12px;
    border-bottom: 1px solid var(--line);
  }
  .rr + .rr {
    border-top: 1px solid var(--line);
  }
  .rr.ship {
    background: rgba(217, 119, 6, 0.08);
  }
  .chainic i {
    font-style: normal;
    font-size: 14px;
  }
  .chainic u {
    text-decoration: none;
    color: var(--muted);
    margin: 0 3px;
  }
  .legend {
    display: block;
    margin-top: 6px;
  }
  .errs {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 10px 12px;
    border: 1px solid var(--tx-amber);
    border-radius: 6px;
    font: 12px "SF Mono", Menlo, monospace;
  }
  .diff {
    border: 1px solid var(--line);
    border-radius: 8px;
    background: var(--bg);
    overflow: auto;
    max-height: 46vh;
    font: 12px/1.55 "SF Mono", Menlo, monospace;
    white-space: pre;
  }
  .dl {
    padding: 0 12px;
    color: var(--muted);
  }
  .dl.a {
    background: rgba(22, 163, 74, 0.18);
    color: var(--tx-green);
  }
  .dl.r {
    background: rgba(185, 28, 28, 0.18);
    color: var(--tx-red);
  }
  .diag {
    border: 1px solid var(--line);
    border-radius: 8px;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 7px 12px;
  }
  .row + .row {
    border-top: 1px solid var(--line);
  }
</style>
