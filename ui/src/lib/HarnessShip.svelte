<script lang="ts">
  // FR-120 (TECH 68 butir 4, pen 85): the Ship gate. The worker's commit message draft (artefak/commit.md) can be
  // copied, or carried into the changes panel's message box by "Buka perubahan"; the commit is still the user's click.
  // No draft = no box, nothing failed. Gembala never commits or pushes here (SEC-30).
  import { invoke } from "@tauri-apps/api/core";
  import { call } from "./daemon";
  import type { Snap } from "./harness";
  import { errText, t } from "./i18n/state.svelte";

  let { snap, pane, onchange, onchanges }: { snap: Snap; pane: number | null; onchange: (s: Snap) => void; onchanges: (pane: number, draft: string) => void } = $props();

  let draft = $state("");
  let error = $state("");
  let copied = $state(false);
  $effect(() => {
    // a missing draft answers no_such_artifact: that is the normal "no box" case, not an error to show
    call("harness.artifact", { run: snap.run, name: "commit.md" }).then((r) => (draft = r.error ? "" : (r.text ?? "").trim())).catch(() => (draft = ""));
  });
  const done = () => call("harness.gate", { run: snap.run }).then((r) => (r.error ? (error = errText(r.error, r.args)) : onchange(r))).catch((e) => (error = errText(e)));
  function copy() {
    invoke("copy_text", { text: draft });
    copied = true;
    setTimeout(() => (copied = false), 1500);
  }
</script>

<section class="ship">
  <header>
    <span class="grow"><b>{t("hs.title")}</b><small>{t("hs.sub")}</small></span>
    <button onclick={done}>✓ {t("hn.shipDone")}</button>
    <button class="go" disabled={pane == null} title={t("hn.openChangesTip")} onclick={() => pane != null && onchanges(pane, draft)}>{t("hn.openChanges")}</button>
  </header>
  {#if snap.accepted?.length}<p class="warn">{t(snap.accepted_stale ? "hs.acceptedStale" : "hs.accepted", { n: snap.accepted.length })}</p>{/if}
  {#if draft}
    <div class="draft-head"><b>{t("hs.draft")}</b><button class="ghost" onclick={copy}>{copied ? t("hs.copied") : t("hs.copy")}</button></div>
    <pre class="draft">{draft}</pre>
    <small class="m">{t("hs.draftNote")}</small>
  {/if}
  {#if error}<p class="bad" role="alert">{error}</p>{/if}
</section>

<style>
  .ship{display:grid;gap:12px;padding:14px 16px;border:1px solid var(--line);border-radius:10px;background:var(--bg)}
  header,.draft-head{display:flex;align-items:center;gap:10px}
  .grow{flex:1;min-width:0;display:grid;gap:2px}
  header b{font-size:15px}
  small,.m{color:var(--muted)}
  button{font:inherit;border-radius:8px;padding:8px 12px;border:1px solid var(--line);background:var(--card);color:var(--fg);cursor:pointer;white-space:nowrap}
  button:disabled{opacity:.5;cursor:default}
  .go{background:var(--pri-bg);border-color:var(--pri-bg);color:var(--pri-fg);font-weight:600}
  .ghost{border:0;background:none;color:var(--muted);padding:4px 6px}
  .ghost:hover{color:var(--fg)}
  .draft-head b{flex:1}
  .draft{margin:0;padding:12px 14px;border-radius:8px;background:var(--card);border:1px solid var(--line);white-space:pre-wrap;font:12.5px/1.7 ui-monospace,monospace;max-height:40vh;overflow:auto}
  .warn{margin:0;color:var(--tx-amber)}
  .bad{margin:0;color:var(--tx-red)}
</style>
