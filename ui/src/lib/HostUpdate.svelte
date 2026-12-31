<script lang="ts">
  // FR-114 (8), TECH 62.7 (pen 90): update the gembala on a host. Waiting for quiet is the default; "now" says what it stops.
  import { hostQuiet, type HostPane } from "./hosts";
  import { t, tn } from "./i18n/state.svelte";

  let { host, from, to, panes, sleeps, onGo, onClose }: {
    host: string;
    from: string;
    to: string;
    panes: HostPane[];
    sleeps: boolean; // the version there can put panes to sleep; an older one closes them
    onGo: (wait: boolean) => void;
    onClose: () => void;
  } = $props();

  let wait = $state(true);
  const isQuiet = (p: HostPane) => hostQuiet([p]);
  const working = $derived(panes.filter((p) => !isQuiet(p)));
</script>

<svelte:window onkeydown={(e) => { if (e.key === "Escape") (e.stopPropagation(), onClose()); }} />
<div class="veil" role="presentation" onpointerdown={onClose}></div>
<div class="card" role="dialog" aria-modal="true" aria-label={t("hup.title", { host })}>
  <div>
    <b class="ctitle">{t("hup.title", { host })}</b>
    <p class="sub">{t("hup.sub", { from, to })}</p>
  </div>
  {#if panes.length}
    <b>{t("hup.running")}</b>
    <ul>
      {#each panes as p (p.pane)}
        <li>
          <span class="two">{p.title}<small>{p.what ? `${p.name}, ${p.what}` : t("hup.noCmd", { pane: p.name })}</small></span>
          <span class="st" class:on={!isQuiet(p)}>{t(isQuiet(p) ? "hup.quiet" : p.status === "blocked" ? "hup.blocked" : "hup.working")}</span>
        </li>
      {/each}
    </ul>
  {/if}
  <fieldset>
    <legend>{t("hup.when")}</legend>
    <label class:sel={wait}>
      <input type="radio" name="hup" checked={wait} onchange={() => (wait = true)} />
      <span class="two">{t("hup.wait")}<small>{working.length ? t("hup.waitSub", { names: working.map((p) => p.title).join(", ") }) : t("hup.waitNow")}</small></span>
    </label>
    <label class:sel={!wait}>
      <input type="radio" name="hup" checked={!wait} onchange={() => (wait = false)} />
      <span class="two">{t("hup.now")}<small>{tn("hup.nowSub", panes.length)}{working.length ? ` ${t("hup.nowCut")}` : ""}</small></span>
    </label>
  </fieldset>
  <p class="sub">{t(sleeps ? "hup.after" : "hup.afterOld")}</p>
  <div class="acts">
    <button onclick={onClose}>{t("hup.later")}</button>
    <button class="pri" onclick={() => onGo(wait)}>{t(wait ? "hup.goWait" : "hup.goNow")}</button>
  </div>
</div>

<style>
  .veil {
    position: fixed;
    inset: 0;
    z-index: 11;
    background: rgba(0, 0, 0, 0.45);
  }
  .card {
    position: fixed;
    left: 50%;
    top: 50%;
    transform: translate(-50%, -50%);
    z-index: 12;
    box-sizing: border-box;
    width: min(600px, 94vw);
    max-height: 90vh;
    overflow: auto;
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 20px 24px;
    border: 1px solid var(--line);
    border-radius: 12px;
    background: var(--card);
    color: var(--fg);
    font: 13px system-ui, -apple-system, sans-serif;
  }
  .ctitle {
    font-size: 17px;
  }
  .sub {
    margin: 4px 0 0;
    color: var(--muted);
  }
  ul,
  fieldset {
    margin: 0;
    padding: 0;
    border: 0;
    list-style: none;
  }
  ul {
    border: 1px solid var(--line);
    border-radius: 10px;
  }
  li {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 10px 14px;
  }
  li + li {
    border-top: 1px solid var(--line);
  }
  .two {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .two small,
  .st {
    color: var(--muted);
  }
  .st {
    flex: none;
  }
  .st.on {
    color: var(--accent, #3b82f6);
  }
  legend {
    padding: 0;
    margin-bottom: 8px;
    font-weight: 600;
  }
  input {
    accent-color: var(--accent, #3b82f6);
  }
  label {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 10px 14px;
    border: 1px solid var(--line);
    border-radius: 10px;
    cursor: pointer;
  }
  label + label {
    margin-top: 8px;
  }
  label.sel {
    border-color: var(--accent, #3b82f6);
  }
  .acts {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
  button {
    padding: 6px 12px;
    border: 1px solid var(--line);
    border-radius: 8px;
    background: var(--bg);
    color: var(--fg);
    font: inherit;
    cursor: pointer;
  }
  button.pri {
    border-color: var(--accent, #3b82f6);
    background: #2563eb;
    color: #fff;
  }
</style>
