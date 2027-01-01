<script module lang="ts">
  /// "Later": hidden until the app restarts, for every Codex pane
  const later = $state({ on: false });
</script>

<script lang="ts">
  // TECH 76.9: Gembala's Codex hooks are allowed once (`codex.hooks`), asked above Chat's composer (pen 184, 186). The
  // daemon keeps the approval; this card only asks. Terminal has no card (decision 1 Jan 2027).
  import { call } from "./daemon";
  import { errText, t } from "./i18n/state.svelte";

  let { status = $bindable(""), since = $bindable(0) }: { status?: string; since?: number } = $props();
  let note = $state("");

  $effect(() => {
    call("codex.hooks", {}).then((r: { state: string; since: number }) => ((status = r.state), (since = r.since)), () => {});
  });
  async function allow() {
    note = "";
    try {
      status = (await call("codex.hooks", { on: true })).state;
      if (status === "on") note = t("chat.codexAllowed");
    } catch (e) {
      note = errText(e);
    }
  }
  const again = $derived(status === "stale");
  const title = $derived(t(again ? "chat.codexAgainTitle" : "chat.codexAskTitle"));
</script>

{#if (status === "off" || status === "stale") && !later.on}
  <section class="ask" class:again aria-label={title}>
    <b>{title}</b>
    <p>{t(again ? "chat.codexAgainBody" : "chat.codexAskBody")}</p>
    <div class="foot">
      <small>{t(again ? "chat.codexAgainNote" : "chat.codexAskNote")}</small>
      <button class="later" onclick={() => (later.on = true)}>{t("chat.codexLater")}</button>
      <button class="allow" onclick={allow}>{t(again ? "chat.codexAllowAgain" : "chat.codexAllow")}</button>
    </div>
    {#if note}<p class="note" role="status">{note}</p>{/if}
  </section>
{:else if note}
  <p class="note solo" role="status">{note}</p>
{/if}

<style>
  .ask {
    margin: 8px max(16px, calc((100% - 820px) / 2)) 0;
    padding: 12px 14px;
    border: 1px solid var(--line);
    border-radius: 10px;
    background: var(--card);
  }
  .ask.again {
    border-color: var(--tx-amber);
  }
  .ask p {
    margin: 6px 0 10px;
    color: var(--muted);
  }
  .foot {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 8px;
  }
  .foot small {
    flex: 1;
    color: var(--muted);
  }
  .later,
  .allow {
    padding: 6px 14px;
    border: 1px solid var(--line);
    border-radius: 8px;
    background: none;
    color: inherit;
    font: inherit;
  }
  .allow {
    border-color: var(--pri-line);
    background: var(--pri-line);
    color: #fff;
  }
  .note {
    margin: 8px 0 0;
    color: var(--tx-amber);
  }
  .note.solo {
    margin: 0;
    padding: 8px max(16px, calc((100% - 820px) / 2)) 0;
  }
</style>
