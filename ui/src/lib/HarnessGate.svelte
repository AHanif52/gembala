<script lang="ts">
  // FR-120 (TECH 68 butir 1, pen 82): a stage's gate (Plan). The result is read here, a note can go on each step or on
  // the whole thing, then "Setujui" sends the notes along and "Minta direvisi" gives the stage back to the same agent.
  // UI channel only; the daemon writes the notes file and decides what the buttons mean.
  import { call } from "./daemon";
  import { planIntro, planSteps, type Snap } from "./harness";
  import { errText, t, tn } from "./i18n/state.svelte";

  let { snap, onchange }: { snap: Snap; onchange: (s: Snap) => void } = $props();

  const step = $derived(snap.gate != null ? snap.steps[snap.gate] : null);
  const next = $derived(snap.gate != null ? snap.steps[snap.gate + 1] : null);
  let text = $state<string | null>(null);
  let error = $state("");
  let busy = $state(false);
  // note per plan step (n), 0 = the general note
  let notes = $state<Record<number, string>>({});
  let open = $state<Record<number, boolean>>({});
  const steps = $derived(text ? planSteps(text) : null);
  const written = $derived(Object.entries(notes).filter(([, v]) => v.trim()).map(([k]) => +k));

  $effect(() => {
    const name = step?.output;
    if (!name) return;
    call("harness.artifact", { run: snap.run, name })
      .then((r) => (r.error ? (error = errText(r.error, r.args)) : (text = r.text)))
      .catch((e) => (error = errText(e)));
  });

  function payload() {
    return written.map((n) => {
      const s = steps?.find((x) => x.n === n);
      return n && s ? { step: n, quote: `${s.title}\n${s.body}`.trim(), text: notes[n] } : { text: notes[n] };
    });
  }
  async function send(revise: boolean) {
    busy = true;
    error = "";
    const r = await call("harness.gate", { run: snap.run, notes: payload(), revise }).catch((e) => ({ error: String(e) }));
    busy = false;
    if (r.error) return void (error = errText(r.error, r.args));
    notes = {};
    open = {};
    onchange(r);
  }
  const hint = $derived(
    !written.length ? "" : written.length === 1 && written[0] ? t("hg.noteGoes", { n: written[0], next: next?.name ?? "" }) : tn("hg.notesGo", written.length, { next: next?.name ?? "" }),
  );
</script>

<div class="wrap"><div class="gate-view">
  <section class="plan" aria-label={step?.name}>
    <header>
      <b>{t("hg.title", { name: step?.name ?? "" })}</b>
      {#if step?.output}<span class="file">{step.output}</span>{/if}
    </header>
    {#if steps && text && planIntro(text)}<p class="intro">{planIntro(text)}</p>{/if}
    {#if snap.plan_unchanged}<p class="note warn" role="status">{t("hg.unchanged")}</p>{/if}
    {#if text === null && !error}<p class="m">…</p>{/if}
    {#if steps}
      <ol>
        {#each steps as s (s.n)}
          <li>
            <span class="n">{s.n}</span>
            <div class="grow">
              <b>{s.title}</b>
              {#if s.body}<p class="body">{s.body}</p>{/if}
              {#if open[s.n] || notes[s.n]}
                <div class="note-box">
                  <textarea rows="2" placeholder={t("hg.notePh")} aria-label={t("hg.noteFor", { n: s.n })} bind:value={notes[s.n]}></textarea>
                  <button class="x" aria-label={t("hg.noteDrop")} onclick={() => ((notes[s.n] = ""), (open[s.n] = false))}>×</button>
                </div>
              {/if}
            </div>
            {#if !open[s.n] && !notes[s.n]}<button class="add" title={t("hg.noteAdd")} aria-label={t("hg.noteFor", { n: s.n })} onclick={() => (open[s.n] = true)}>+</button>{/if}
          </li>
        {/each}
      </ol>
    {:else if text !== null}
      <pre class="txt">{text.trim() || t("hn.readEmpty")}</pre>
    {/if}
    <label class="general">{t("hg.general")}
      <textarea rows="2" placeholder={t("hg.notePh")} bind:value={notes[0]}></textarea>
    </label>
  </section>

  <aside class="ask">
    <b>{t("hg.ask")}</b>
    {#if next}<p>{t("hg.askSub", { next: next.name })}</p>{/if}
    {#if snap.accepted_stale}<p class="warn">{t("hg.stale")}</p>{/if}
    <button class="go" disabled={busy} onclick={() => send(false)}>✓ {next ? t("hg.approve", { next: next.name }) : t("hn.gateGo")}</button>
    {#if hint}<p class="hint">{hint}</p>{/if}
    <button disabled={busy || !written.length} title={written.length ? "" : t("hg.reviseNeedsNote")} onclick={() => send(true)}>↻ {t("hg.revise")}</button>
    {#if error}<p class="bad" role="alert">{error}</p>{/if}
  </aside>
</div></div>

<style>
  .intro {
    margin: 0;
    white-space: pre-line;
  }
  .wrap{container-type:inline-size}
  .gate-view{display:grid;grid-template-columns:1fr;gap:14px;align-items:start}
  /* pen 82: plan on the left, the question on the right, when there's room (full-page flow) */
  @container (min-width:760px){.gate-view{grid-template-columns:minmax(0,1fr) minmax(240px,320px)}.ask{order:1}}
  .plan,.ask{border:1px solid var(--line);border-radius:10px;background:var(--bg);padding:14px 16px}
  .ask{background:var(--need-bg);border-color:color-mix(in srgb,var(--need-btn) 55%,var(--line));display:grid;gap:10px}
  header{display:flex;align-items:center;gap:10px;margin-bottom:8px}
  header b{flex:1;font-size:15px}
  .file{font:12px ui-monospace,monospace;color:var(--muted);border:1px solid var(--line);border-radius:6px;padding:2px 8px}
  ol{list-style:none;margin:0;padding:0}
  li{display:flex;gap:12px;padding:12px 0;border-top:1px solid var(--line)}
  .n{width:16px;flex:none;color:var(--muted)}
  .grow{flex:1;min-width:0}
  .body{margin:4px 0 0;color:var(--muted);white-space:pre-wrap}
  .add{flex:none;width:24px;height:24px;border-radius:6px;border:1px solid var(--line);background:none;color:var(--muted);cursor:pointer}
  .add:hover{color:var(--fg)}
  .note-box{position:relative;margin-top:8px}
  textarea{width:100%;box-sizing:border-box;resize:vertical;font:inherit;color:var(--fg);background:var(--card);border:1px solid var(--line);border-radius:8px;padding:8px 28px 8px 10px}
  .note-box textarea{border-color:var(--tx-blue)}
  .x{position:absolute;right:6px;top:6px;border:0;background:none;color:var(--muted);cursor:pointer}
  .general{display:grid;gap:6px;margin-top:12px;color:var(--muted);font-size:12px}
  .txt{white-space:pre-wrap;margin:0;max-height:50vh;overflow:auto;font:12.5px/1.6 ui-monospace,monospace}
  .ask p{margin:0}
  button{font:inherit;border-radius:8px;padding:8px 12px;border:1px solid var(--line);background:var(--card);color:var(--fg);cursor:pointer}
  button:disabled{opacity:.5;cursor:default}
  .go{background:var(--need-btn);border-color:var(--need-btn);color:var(--need-fg);font-weight:600}
  .hint,.warn{color:var(--tx-amber);font-size:12px}
  .note.warn{margin:0 0 8px}
  .bad{color:var(--tx-red)}
  .m{color:var(--muted)}
</style>
