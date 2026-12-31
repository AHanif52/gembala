<script lang="ts">
  // FR-26 (pen 71, 81-85): one harness run as a full page over the panes. Stages as cards with their state, the agent
  // doing each, the fix loop, then what the user can do now on the left and the criteria and the trail on the right.
  // All through the UI channel (SEC-20); the daemon decides what each button means in the current state.
  import { call } from "./daemon";
  import { findingFile, live, restartDefault, restartStages, stagePanes, stepSecs, stepView, stuckStep, criteriaCount, type Snap, type View } from "./harness";
  import { errText, t, tOr } from "./i18n/state.svelte";
  import HarnessGate from "./HarnessGate.svelte";
  import HarnessShip from "./HarnessShip.svelte";
  import HarnessTry from "./HarnessTry.svelte";

  // `has`: the pane is still open (FR-86: a finished run's panes close, a stopped one's stay until the user closes them)
  let { snap, has, onchange, onjump, onchanges, onrecipe = () => {}, onclose, simple = false, agentName = (a: string) => a }: { snap: Snap; has: (pane: number) => boolean; onchange: (s: Snap) => void; onjump: (pane: number) => void; onchanges: (pane: number, draft?: string) => void; onrecipe?: (id: string) => void; onclose: () => void; simple?: boolean; agentName?: (a: string) => string } = $props();

  /// FR-23/FR-26: the Ship card opens the changes panel for the run's work pane (all stage panes share the run folder)
  const lastPane = (s: Snap) => stagePanes(s).at(-1)?.pane ?? null;

  let error = $state("");
  // FR-99 P3: the plan (or any stage file) read as plain text; the stopped run's "run again" with its picked stage
  let reader = $state<{ name: string; title: string; text: string; truncated: boolean } | null>(null);
  let again = $state<number | null>(null);
  const readFile = (name: string, title: string) =>
    call("harness.artifact", { run: snap.run, name })
      .then((r) => (r.error ? (error = errText(r.error, r.args)) : (reader = { name, title, text: r.text, truncated: r.truncated })))
      .catch((e) => (error = errText(e)));
  const rerun = () =>
    call("harness.restart", { run: snap.run, from: again })
      .then((r) => {
        if (!r.error) return ((again = null), onchange(r));
        error = r.error === "preflight" ? tOr(`hn.fix.${r.args?.check}`, tOr(`hn.check.${r.args?.check}`, r.args?.check)) : errText(r.error, r.args);
      })
      .catch((e) => (error = errText(e)));
  const act = (method: string) =>
    call(method, { run: snap.run })
      .then((r) => (r.error ? (error = errText(r.error, r.args)) : onchange(r)))
      .catch((e) => (error = errText(e)));
  /// the workspace's earlier runs, read from disk when the section opens; picking one shows its saved flow here
  let old = $state<{ run: string; name: string; started_at: number; state: string; halt: string | null }[] | null>(null);
  const loadOld = () =>
    call("harness.runs", { workspace: snap.workspace })
      .then((r) => (old = (r.runs ?? []).filter((x: { run: string }) => x.run !== snap.run)))
      .catch(() => (old = []));
  const showOld = (run: string) =>
    call("harness.state", { run })
      .then((r) => (r.error ? (error = errText(r.error, r.args)) : onchange(r)))
      .catch((e) => (error = errText(e)));
  const stepName = (i: number | null) => (i == null ? "" : (snap.steps[i]?.name ?? ""));
  /// finished stages that left a file (plan.md, security.md, laporan.md…): each is one click away, not only at the gate (audit u4 #32)
  const results = $derived(snap.steps.map((s, i) => ({ s, i })).filter(({ s, i }) => s.output && !s.human && !s.shell && stepView(snap, i) === "done"));
  const gateStep = $derived(snap.state === "gate" && snap.gate != null ? snap.steps[snap.gate] : null);
  /// the gate's own output file (plan.md): a Ship gate has none, its door is the changes panel
  const gateFile = $derived(gateStep && !gateStep.human && gateStep.output ? gateStep.output : null);
  const stuck = $derived(snap.state === "halted" ? (stuckStep(snap) ?? snap.current) : null);
  const finding = $derived(snap.state === "halted" ? findingFile(snap) : null);
  const stuckPane = $derived(stuck != null ? (snap.steps[stuck]?.pane ?? null) : null);
  /// the stage running now (running or taken over), shown on the left with its task and its inputs
  const now = $derived(snap.state === "running" || snap.state === "taken_over" ? (snap.current ?? null) : null);
  // pen 81: the running stage's last screen lines, read every 2 s (pane.peek doesn't subscribe to the pane's output)
  let peek = $state("");
  const peekPane = $derived(now != null ? (snap.steps[now]?.pane ?? null) : null);
  $effect(() => {
    const pane = peekPane;
    peek = "";
    if (pane == null || !has(pane)) return;
    const read = () => call("pane.peek", { pane, lines: 8 }).then((r) => (peek = r?.text ?? "")).catch(() => {});
    read();
    const id = setInterval(read, 2000);
    return () => clearInterval(id);
  });
  /// Sederhana: "Claude Code (kalau macet: Codex, lalu Oh My Pi)" instead of "claude › codex › omp"
  const chain = (agents: string[]) => (!simple || agents.length < 2 ? agents.map(agentName).join(" › ") : t("hn.chainS", { first: agentName(agents[0]), rest: agents.slice(1).map(agentName).join(t("hn.chainSep")) }));
  const who = (a: string) => agentName(a); // pen 81: the agent's name ("Oh My Pi"), never its id
  const line = (e: Snap["trace"][number]) => [simple ? tOr(`hn.evS.${e.code}`, tOr(`hn.ev.${e.code}`, e.code)) : tOr(`hn.ev.${e.code}`, e.code), e.step != null ? stepName(e.step) : "", e.agent ? who(e.agent) : ""].filter(Boolean).join(" · ");
  const hm = (unix: number) => new Date(unix * 1000).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  const mins = (secs: number | null) => (secs == null ? "" : t("hn.mins", { n: Math.max(1, Math.round(secs / 60)) }));
  /// a card's state word; a stage after a stop never ran, a Ship ahead waits for the user later
  const label = (v: View, i: number) => (v === "todo" ? (snap.state === "halted" ? t("hn.card.never") : snap.steps[i].human ? t("hn.card.later") : t("hn.card.todo")) : t(`hn.card.${v}`));
  const icon: Record<string, string> = { done: "✓", now: "◌", gate: "✋", failed: "✕", skipped: "⤼", todo: "○" };
  const pos = $derived((snap.current ?? snap.gate ?? snap.halt_step ?? 0) + 1);
  const hasCheck = $derived(snap.steps.some((s) => s.kind === "check"));
</script>

<svelte:window onkeydowncapture={(e) => e.key === "Escape" && (e.stopPropagation(), reader ? (reader = null) : again != null ? (again = null) : onclose())} />

<section class="flow" aria-label={t("hn.flowAria")}>
  <header class="top">
    <div class="title">
      <h2>{snap.name}{#if snap.recipe}<span class="tag">{snap.recipe}</span>{/if}</h2>
      <p class="sub">
        {snap.state === "done" ? t("hn.sub.done", { time: hm(snap.started_at) }) : t("hn.sub.at", { n: Math.min(pos, snap.steps.length), total: snap.steps.length, time: hm(snap.started_at) })}
        · {tOr(`hn.state.${snap.state}`, snap.state)}{snap.halt ? ` · ${tOr(`hn.halt.${snap.halt}`, snap.halt)}` : ""}
      </p>
    </div>
    <!-- 3b: the recipe this run uses, as a builder tab (layar 22); a run started from text has no recipe file -->
    {#if snap.recipe}<button onclick={() => onrecipe(snap.recipe)}>{t("hn.seeRecipe")}</button>{/if}
    {#if live(snap)}
      <button class="stop" onclick={() => act("harness.stop")}>{t("hn.stop")}</button>
    {:else if snap.panes?.some(has)}
      <button title={t("hn.closePanesTip")}
        onclick={() => call("harness.close_panes", { run: snap.run }).then((r) => r.error && (error = errText(r.error, r.args))).catch((e) => (error = errText(e)))}>× {t("hn.closePanes")}</button>
    {/if}
    <button class="esc" onclick={onclose} aria-label={t("hn.close")}>Esc</button>
  </header>

  <div class="scroll">
    <div class="lane">
      <ol class="cards">
        {#each snap.steps as s, i (s.id)}
          {@const v = stepView(snap, i)}
          <li class="card c-{v}">
            <span class="state"><span aria-hidden="true">{icon[v]}</span> {label(v, i)}<span class="m">{v === "done" ? mins(stepSecs(snap, i)) : ""}</span></span>
            <b class="name">{s.name}</b>
            <span class="agent">{#if s.human}{t("hn.ship")}{:else if s.shell}{t("hn.shellStage")}{:else}{s.pane_agent ? who(s.pane_agent) : chain(s.agents)}{/if}</span>
            <small>{s.gate && !s.human ? t("hn.gate") : ""}{v === "now" && snap.round ? t("hn.round", { n: snap.round, max: snap.max_rounds }) : ""}{v === "skipped" ? t("hn.skipped") : ""}</small>
            <span class="foot">
              {#if s.output && !s.human}<button class="chip" disabled={v !== "done" && v !== "gate" && v !== "skipped" && v !== "failed"} onclick={() => readFile(s.output, t("hn.readTitleOther", { name: snap.name, step: s.name }))}>{s.output}</button>{/if}
              {#if s.pane != null && has(s.pane)}<button class="chip" onclick={() => onjump(s.pane!)}>{s.pane_name ?? t("hn.openPane")}</button>{/if}
            </span>
          </li>
        {/each}
      </ol>
      {#if hasCheck && snap.max_rounds > 0}<p class="loop" class:spent={snap.round >= snap.max_rounds}>↻ {t("hn.loop", { n: snap.round, max: snap.max_rounds })}</p>{/if}
    </div>

    <div class="cols">
      <div class="main">
        {#if snap.state === "gate" && gateStep?.human}
          <!-- FR-120 pen 85: Ship, with the worker's commit message draft -->
          <HarnessShip {snap} pane={lastPane(snap)} {onchange} onchanges={(p: number, draft: string) => { onchanges(p, draft); onclose(); }} />
        {:else if snap.state === "gate" && gateFile}
          <!-- FR-120 pen 82: read the result, note per step, approve or send back -->
          <HarnessGate {snap} {onchange} />
        {:else if snap.state === "gate"}
          <div class="box need" role="status">
            <b>{t("hn.gateAsk", { name: stepName(snap.gate) })}</b>
            <p class="m">{t("hn.gateNote")}</p>
            <div class="acts"><button class="go" onclick={() => act("harness.gate")}>{t("hn.gateGo")}</button></div>
          </div>
        {:else if snap.state === "waiting_reset"}
          <div class="box need" role="status">
            <b>{snap.reset_known && snap.reset_at != null ? t("hn.waitResetAt", { time: new Date(snap.reset_at * 1000).toLocaleTimeString() }) : t("hn.waitResetUnknown")}</b>
            <p class="m">{t("hn.waitResetNote")}</p>
          </div>
        {:else if now != null}
          {@const s = snap.steps[now]}
          <div class="box">
            <div class="head">
              <b>{s.name}</b>
              {#if s.pane_name}<span class="live">● {t("hn.runningIn", { pane: s.pane_name })}</span>{/if}
              <span class="grow"></span>
              {#if snap.state === "taken_over"}
                <button onclick={() => act("harness.release")}>{t("hn.release")}</button>
              {:else}
                <button onclick={() => act("harness.takeover")}>{t("hn.takeover")}</button>
              {/if}
              {#if s.pane != null && has(s.pane)}<button class="go" onclick={() => onjump(s.pane!)}>{t("hn.openPane")}</button>{/if}
            </div>
            <dl>
              {#if s.message}<dt>{t("hn.task")}</dt><dd class="clip">{s.message}</dd>{/if}
              {#if s.inputs?.length}
                <dt>{t("hn.given")}</dt>
                <dd>{#each s.inputs as n (n)}<button class="chip" onclick={() => readFile(n, t("hn.readTitleOther", { name: snap.name, step: n }))}>{n}</button>{/each}</dd>
              {/if}
            </dl>
            {#if peek}<pre class="peek" aria-label={t("hn.peek", { pane: s.pane_name ?? "" })}>{peek}</pre>{/if}
          </div>
        {/if}

        {#if stuck != null && snap.halt !== "daemon_restart"}
          <div class="box bad-box" role="status">
            <b>{t("hn.stuckTitle", { name: stepName(stuck) })}</b>
            <p class="m">{snap.halt ? `${tOr(`hn.halt.${snap.halt}`, snap.halt).replace(/^./u, (c) => c.toUpperCase())}. ` : ""}{t("hn.stuckSub")}</p>
            {#if finding}<div class="acts"><button onclick={() => readFile(finding, t("hn.readTitleOther", { name: snap.name, step: stepName(stuck) }))}>{t("hn.do.findingsBtn")}</button></div>{/if}
          </div>
          {#if snap.steps[stuck]?.kind === "check"}
            <!-- FR-120 pen 84: one guided try, or go on past the check -->
            <HarnessTry {snap} {onchange} {agentName} />
          {/if}
          <section class="list">
            {#if stuckPane != null && has(stuckPane)}
              <div class="row"><span class="grow"><b>{t("hn.do.pane")}</b><small>{t("hn.do.paneSub")}</small></span>
                <button onclick={() => onjump(stuckPane)}>{t("hn.openPane")}</button></div>
            {/if}
            <div class="row"><span class="grow"><b>{t("hn.do.rerun")}</b><small>{t("hn.do.rerunSub")}</small></span>
              <button aria-expanded={again != null} onclick={() => (again = again == null ? restartDefault(snap) : null)}>{t("hn.do.rerunBtn")}</button></div>
            {#if again != null}
              <div class="row again">
                <label class="grow">{t("hn.rerunFrom")}
                  <select bind:value={again}>{#each restartStages(snap) as i (i)}<option value={i}>{snap.steps[i].name}</option>{/each}</select>
                </label>
                <button onclick={() => (again = null)}>{t("common.cancel")}</button>
                <button class="go" onclick={rerun}>{t("hn.rerunGo")}</button>
                <small class="warn">{t("hn.rerunWarn")}</small>
              </div>
            {/if}
          </section>
        {/if}

        {#if error}<div class="bad" role="alert">{error}</div>{/if}

        {#if results.length}
          <h4>{t("hn.results")}</h4>
          <section class="list">
            {#each results as { s } (s.id)}
              <div class="row"><span class="grow"><b>{s.name}</b><small>{s.output}</small></span>
                <button onclick={() => readFile(s.output, t("hn.readTitleOther", { name: snap.name, step: s.name }))}>{t("hn.readResult")}</button></div>
            {/each}
          </section>
        {/if}

        <details ontoggle={(e) => e.currentTarget.open && loadOld()}>
          <summary>{t("hn.old")}</summary>
          <section class="list">
            {#each old ?? [] as r (r.run)}
              <div class="row">
                <button class="grow" onclick={() => showOld(r.run)}>{r.name || r.run}</button>
                <span class="m">{tOr(`hn.state.${r.state}`, r.state)}{r.halt ? ` · ${tOr(`hn.halt.${r.halt}`, r.halt)}` : ""} · {new Date(r.started_at * 1000).toLocaleString()}</span>
              </div>
            {:else}
              <div class="row"><span class="m">{old ? t("hn.oldNone") : "…"}</span></div>
            {/each}
          </section>
        </details>
      </div>

      <aside class="side">
        <!-- FR-94: each criterion of the task, the file that proves it, and where it stands; no file = never "proven" -->
        {#if snap.criteria?.length}
          {@const n = criteriaCount(snap.criteria)}
          <section class="box" aria-label={t("hn.criteria")}>
            <div class="head"><b class="grow">{t("hn.criteria")}</b><small class="m" title={t("hn.crit.count", { a: n.proven, b: n.failed, c: n.untested })}>{t("hn.crit.of", { n: n.proven, of: n.proven + n.failed + n.untested })}</small></div>
            <ul class="crit">
              {#each snap.criteria as c (c.text)}
                <li class="k-{c.status}">
                  <span class="dot" class:ring={c.status !== "proven" && c.status !== "failed"} aria-hidden="true">{c.status === "proven" ? "✓" : c.status === "failed" ? "✕" : ""}</span>
                  <span class="grow">{c.text}<small>{c.proof.length ? c.proof.join(", ") : ""} {tOr(`hn.crit.${c.status}`, t("hn.crit.untested"))}</small></span>
                </li>
              {/each}
            </ul>
          </section>
        {/if}
        <section class="box">
          <b>{t("hn.trail")}</b>
          <ol class="trail">
            {#each [...snap.trace].reverse() as e, i (i)}
              <li class="e-{e.code}"><span class="m">{hm(snap.started_at + e.at)}</span><span class="pip" aria-hidden="true"></span><span class="grow">{line(e)}</span></li>
            {/each}
          </ol>
        </section>
      </aside>
    </div>
  </div>
</section>

{#if reader}
  <div class="scrim" role="presentation" onclick={() => (reader = null)}>
    <div class="dlg" role="dialog" aria-modal="true" aria-label={reader.title} tabindex="-1" onclick={(e) => e.stopPropagation()} onkeydown={() => {}}>
      <div class="head"><b class="grow">{reader.title} <small class="m">· {reader.name}</small></b><button onclick={() => (reader = null)} aria-label={t("hn.readClose")}>Esc</button></div>
      <p class="m">{t("hn.readNote")}{reader.truncated ? ` ${t("hn.readTrunc")}` : ""}</p>
      <pre class="txt">{reader.text.trim() ? reader.text : t("hn.readEmpty")}</pre>
      <div class="acts">
        <button onclick={() => (reader = null)}>{t("hn.readClose")}</button>
        {#if gateStep && gateFile === reader.name}<button class="go" onclick={() => ((reader = null), act("harness.gate"))}>{t("hn.gateGo")}</button>{/if}
      </div>
    </div>
  </div>
{/if}

<style>
  .flow{position:absolute;inset:0;z-index:5;display:flex;flex-direction:column;background:var(--bg);color:var(--fg);font:13px system-ui,-apple-system,sans-serif}
  .top{display:flex;align-items:flex-start;gap:8px;padding:18px 24px 12px}
  .title{flex:1;min-width:0}
  h2{margin:0;font-size:20px;font-weight:600;display:flex;align-items:center;gap:10px}
  .tag{font-size:12px;font-weight:400;color:var(--muted);background:var(--card);border:1px solid var(--line);border-radius:6px;padding:2px 8px}
  .sub{margin:4px 0 0;color:var(--muted)}
  .scroll{flex:1;overflow:auto;padding:0 24px 24px;display:grid;gap:16px;align-content:start}
  .lane{border:1px solid var(--line);border-radius:12px;background:var(--card);padding:14px}
  .cards{list-style:none;margin:0;padding:0;display:grid;grid-auto-flow:column;grid-auto-columns:minmax(150px,1fr);gap:14px;overflow-x:auto}
  .card{display:flex;flex-direction:column;gap:4px;padding:12px 14px;border:1px solid var(--line);border-radius:10px;background:var(--bg);min-height:120px}
  .card .state{display:flex;gap:6px;font-weight:600;color:var(--muted)}
  .card .state .m{margin-left:auto;font-weight:400}
  .card .name{font-size:15px}
  .card small{color:var(--muted)}
  .foot{margin-top:auto;display:flex;flex-wrap:wrap;gap:6px;padding-top:6px}
  .c-done .state{color:var(--tx-green)}
  .c-now{border-color:var(--tx-blue);background:color-mix(in srgb,var(--tx-blue) 8%,var(--bg))}
  .c-now .state{color:var(--tx-blue)}
  .c-gate{border-color:var(--need-btn);background:var(--need-bg)}
  .c-gate .state{color:var(--tx-amber)}
  .c-failed{border-color:var(--tx-red)}
  .c-failed .state{color:var(--tx-red)}
  .c-skipped .state{color:var(--tx-amber)}
  .c-todo{opacity:.75}
  .loop{margin:12px 0 0;text-align:center;color:var(--muted)}
  .loop.spent{color:var(--tx-amber);font-weight:600}
  .cols{display:grid;grid-template-columns:minmax(0,1fr) minmax(260px,340px);gap:16px;align-items:start}
  @media (max-width:980px){.cols{grid-template-columns:1fr}}
  .main,.side{display:grid;gap:12px;min-width:0}
  .box{display:grid;gap:8px;padding:14px 16px;border:1px solid var(--line);border-radius:10px;background:var(--card)}
  .box.need{background:var(--need-bg);border-color:color-mix(in srgb,var(--need-btn) 55%,var(--line))}
  .bad-box{border-color:var(--tx-red)}
  .head{display:flex;align-items:center;gap:10px}
  .head b{font-size:15px}
  .live{color:var(--tx-blue)}
  dl{display:grid;grid-template-columns:auto 1fr;gap:8px 16px;margin:0}
  .peek{margin:14px 0 0;padding:12px 14px;min-height:96px;border:1px solid var(--line);border-radius:8px;background:var(--bg);color:var(--fg);font:12px/1.55 ui-monospace,"SF Mono",Menlo,monospace;white-space:pre-wrap;overflow-wrap:anywhere}
  dt{color:var(--muted)}
  dd{margin:0;display:flex;flex-wrap:wrap;gap:6px}
  .clip{display:-webkit-box;-webkit-line-clamp:4;line-clamp:4;-webkit-box-orient:vertical;overflow:hidden;white-space:pre-wrap}
  .crit,.trail{list-style:none;margin:0;padding:0;display:grid;gap:10px}
  .crit li{display:flex;gap:10px}
  .crit small{display:block;color:var(--muted)}
  .dot{width:16px;flex:none;color:var(--muted)}
  .dot.ring::before{content:"";display:inline-block;width:11px;height:11px;border:1.5px dashed var(--muted);border-radius:50%;vertical-align:-1px}
  .k-proven .dot{color:var(--tx-green)}
  .k-failed .dot,.k-failed small{color:var(--tx-red)}
  .trail li{display:flex;align-items:baseline;gap:10px}
  .pip{width:7px;height:7px;flex:none;border-radius:50%;background:var(--muted);align-self:center}
  .trail .e-pass .pip,.trail .e-shell_pass .pip,.trail .e-gate_ok .pip{background:var(--tx-green)}
  .trail .e-fail .pip,.trail .e-shell_fail .pip,.trail .e-halt .pip{background:var(--tx-red)}
  .trail .e-gate .pip,.trail .e-limit .pip,.trail .e-escalate .pip,.trail .e-skip_worker .pip,.trail .e-accepted .pip,.trail .e-revise .pip{background:var(--tx-amber)}
  .grow{flex:1;min-width:0;display:flex;flex-direction:column}
  small,.m{color:var(--muted);font-size:12px}
  p.m{margin:0}
  h4{margin:4px 0 0;color:var(--muted);font:600 12px system-ui,-apple-system,sans-serif}
  .list{border:1px solid var(--line);border-radius:10px;background:var(--card)}
  .row{display:flex;align-items:center;gap:8px;padding:8px 12px}
  .row+.row{border-top:1px solid var(--line)}
  .again{flex-wrap:wrap}
  .again select{margin-left:6px;font:inherit}
  .again .warn{flex-basis:100%;color:var(--tx-amber)}
  .acts{display:flex;gap:8px;justify-content:flex-end}
  .bad{color:var(--tx-red)}
  details summary{cursor:pointer;color:var(--muted)}
  button{font:inherit;padding:5px 11px;border:1px solid var(--line);border-radius:7px;background:var(--card);color:var(--fg);cursor:pointer;white-space:nowrap}
  button:disabled{opacity:.5;cursor:default}
  button.go{background:var(--pri-bg);border-color:var(--pri-bg);color:var(--pri-fg);font-weight:600}
  button.stop{color:var(--tx-red);border-color:color-mix(in srgb,var(--tx-red) 50%,var(--line))}
  button.esc{color:var(--muted)}
  .chip{padding:2px 8px;font:12px ui-monospace,monospace;color:var(--muted);background:var(--card)}
  .scrim{position:fixed;inset:0;z-index:20;display:flex;align-items:center;justify-content:center;background:rgba(0,0,0,.45)}
  .dlg{width:min(760px,92vw);max-height:86vh;display:flex;flex-direction:column;gap:8px;padding:14px 16px;border:1px solid var(--line);border-radius:12px;background:var(--card)}
  .txt{flex:1;min-height:120px;overflow:auto;margin:0;padding:10px 12px;border:1px solid var(--line);border-radius:8px;background:var(--bg);font:12.5px/1.6 "SF Mono",Menlo,monospace;white-space:pre-wrap;word-break:break-word}
</style>
