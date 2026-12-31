<script lang="ts">
  // FR-120 (TECH 68 butir 2, 3; pen 84): what a stopped run offers besides "run again". "Coba sekali lagi" = one guided
  // try from Execute (the user's direction, optionally another agent); "Lanjut walau belum lulus" = let the failed check
  // through. Both are new runs the daemon builds from the old run's own record (harness.restart).
  import { call } from "./daemon";
  import { acceptable, noCheckerFor, restartDefault, stuckStep, tryAgents, type Snap } from "./harness";
  import { errText, t, tOr } from "./i18n/state.svelte";

  let { snap, onchange, agentName = (a: string) => a }: { snap: Snap; onchange: (s: Snap) => void; agentName?: (a: string) => string } = $props();

  const agents = $derived(tryAgents(snap));
  let text = $state("");
  let agent = $state("");
  let error = $state("");
  let busy = $state(false);
  $effect(() => { if (!agents.includes(agent)) agent = agents[0] ?? ""; });
  const stuck = $derived(stuckStep(snap));
  const after = $derived(stuck != null ? snap.steps[stuck + 1] : null);
  const blocked = $derived(agent ? noCheckerFor(snap, agent) : null);
  const exec = $derived(snap.steps[restartDefault(snap)]);

  async function restart(extra: object) {
    busy = true;
    error = "";
    const r = await call("harness.restart", { run: snap.run, ...extra }).catch((e) => ({ error: String(e) }));
    busy = false;
    if (!r.error) return onchange(r);
    error = r.error === "preflight" ? tOr(`hn.fix.${r.args?.check}`, tOr(`hn.check.${r.args?.check}`, r.args?.check)) : errText(r.error, r.args);
  }
  const tryAgain = () => restart({ guided: { text, ...(agent && agent !== exec?.pane_agent ? { agent } : {}) } });
</script>

<section class="try">
  <b>{t("ht.title")}</b>
  <textarea rows="3" placeholder={t("ht.placeholder")} aria-label={t("ht.title")} bind:value={text}></textarea>
  <div class="row">
    <label>{t("ht.by")}
      <select bind:value={agent}>{#each agents as a (a)}<option value={a}>{agentName(a)}</option>{/each}</select>
    </label>
    <span class="grow"></span>
    <button class="go" disabled={busy || !text.trim() || !!blocked} onclick={tryAgain}>↻ {t("ht.go")}</button>
  </div>
  {#if blocked}<small class="warn">{t("ht.noChecker", { agent: agentName(agent), step: blocked })}</small>{:else}<small class="m">{t("ht.sub", { step: exec?.name ?? "" })}</small>{/if}
</section>

{#if acceptable(snap) && after}
  <div class="accept">
    <span class="grow"><b>{t("ht.accept")}</b><small>{t("ht.acceptSub")}</small></span>
    <button disabled={busy} onclick={() => restart({ accept: true })}>{t("ht.acceptGo", { step: after.name })}</button>
  </div>
{/if}
{#if error}<p class="bad" role="alert">{error}</p>{/if}

<style>
  .try{display:grid;gap:10px;padding:14px 16px;border:1px solid var(--tx-blue);border-radius:10px;background:color-mix(in srgb,var(--tx-blue) 8%,var(--bg))}
  textarea{width:100%;box-sizing:border-box;resize:vertical;font:inherit;color:var(--fg);background:var(--bg);border:1px solid var(--line);border-radius:8px;padding:10px}
  .row,.accept{display:flex;align-items:center;gap:10px}
  .grow{flex:1;min-width:0;display:grid;gap:2px}
  label{display:flex;align-items:center;gap:8px;color:var(--muted)}
  select{font:inherit;color:var(--fg);background:var(--card);border:1px solid var(--line);border-radius:8px;padding:6px 8px}
  button{font:inherit;border-radius:8px;padding:8px 12px;border:1px solid var(--line);background:var(--card);color:var(--fg);cursor:pointer;white-space:nowrap}
  button:disabled{opacity:.5;cursor:default}
  .go{background:var(--pri-bg);border-color:var(--pri-bg);color:var(--pri-fg);font-weight:600}
  .accept{margin-top:10px;padding:12px 16px;border:1px solid var(--line);border-radius:10px}
  .accept small,.m{color:var(--muted)}
  .warn{color:var(--tx-amber)}
  .bad{color:var(--tx-red);margin:8px 0 0}
</style>
