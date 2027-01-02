<script lang="ts">
  // FR-133 (pen 322): what git leaves out of a new worktree, and the command that runs before the agent. Names and sizes
  // only; the daemon never sends what is in a file.
  import { tick } from "svelte";
  import { size } from "./folder";
  import Icon from "./Icon.svelte";
  import { i18n, t } from "./i18n/state.svelte";
  import { addPath, type WtPlan } from "./worktree";

  let { plan = $bindable(), repo }: { plan: WtPlan; repo: string } = $props();
  let adding = $state<string | null>(null);
  let box = $state<HTMLInputElement>();
  function add() {
    if (adding?.trim()) plan.files = addPath(plan.files, adding);
    adding = null;
  }
</script>

<div class="part">
  <span>{t("wts.copy")}</span>
  <div class="list">
    {#each plan.files as f (f.path)}
      <label class="row" class:off={!f.on}><input type="checkbox" bind:checked={f.on} /><code title={f.path}>{f.path}</code>
        <small>{f.size == null ? (f.dir ? t("wts.big") : "") : size(f.size, i18n.lang)}</small></label>
    {/each}
    {#if plan.more}<span class="row more">{t("wts.more", { n: plan.more })}</span>{/if}
    {#if adding !== null}
      <!-- Enter adds the file; it must not create the worktree yet -->
      <span class="row"><input class="path" bind:this={box} bind:value={adding} placeholder={t("wts.addHint")} aria-label={t("wts.add")} spellcheck="false" autocapitalize="off" onblur={add}
        onkeydown={(e) => (e.key === "Enter" ? (e.preventDefault(), e.stopPropagation(), add()) : e.key === "Escape" && (e.stopPropagation(), (adding = null)))} /></span>
    {:else}
      <button type="button" class="row" onclick={() => ((adding = ""), tick().then(() => box?.focus()))}><Icon name="plus" size={12} />{t("wts.add")}</button>
    {/if}
  </div>
</div>
<label class="part">{t("wts.cmd")}<input class="cmd" bind:value={plan.cmd} maxlength="2000" spellcheck="false" autocapitalize="off" placeholder={t("wts.cmdHint")} /></label>
{#if plan.cmd.trim()}<small class="warn">{t("wts.cmdNote")}</small>{/if}
<label class="keep"><span>{t("wts.keep", { repo })}</span><input type="checkbox" role="switch" bind:checked={plan.keep} /></label>

<style>
  .part {
    display: flex;
    flex-direction: column;
    gap: 4px;
    color: var(--muted);
    font-size: 12px;
  }
  .list {
    display: flex;
    flex-direction: column;
    max-height: 168px;
    overflow-y: auto;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--bg);
  }
  .row {
    display: flex;
    flex: none;
    align-items: center;
    gap: 9px;
    min-height: 31px;
    padding: 0 9px;
    color: var(--fg);
    font-size: 12px;
  }
  .row + .row {
    border-top: 1px solid var(--line);
  }
  .row.off code,
  .more,
  button.row {
    color: var(--muted);
  }
  code {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    font: 12px "SF Mono", Menlo, monospace;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  small {
    color: var(--muted);
    font-size: 11px;
  }
  button.row {
    border-width: 0;
    background: none;
    font-family: inherit;
    cursor: pointer;
  }
  button.row:hover {
    color: var(--fg);
  }
  input {
    margin: 0;
    accent-color: var(--accent);
  }
  .path,
  .cmd {
    box-sizing: border-box;
    width: 100%;
    border: 0;
    outline: none;
    background: none;
    color: var(--fg);
    font: 12px "SF Mono", Menlo, monospace;
  }
  .cmd {
    height: 30px;
    padding: 0 9px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--bg);
  }
  .cmd:focus-visible,
  button:focus-visible,
  input[type="checkbox"]:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -1px;
  }
  .warn {
    margin-top: -6px;
  }
  .keep {
    display: flex;
    align-items: center;
    justify-content: space-between;
    color: var(--fg);
    font-size: 13px;
  }
  input[role="switch"] {
    appearance: none;
    width: 34px;
    height: 20px;
    border-radius: 10px;
    background: var(--line) radial-gradient(circle at 10px 10px, #fff 7px, transparent 7.5px);
    cursor: pointer;
  }
  input[role="switch"]:checked {
    background: var(--accent) radial-gradient(circle at 24px 10px, #fff 7px, transparent 7.5px);
  }
</style>
