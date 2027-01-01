<script lang="ts">
  // Gembala Chat, pen 128: the start of a conversation. Shown when Chat has no agent on screen (a shell pane, an empty
  // workspace, the first launch) and from the + button. Pick the agent, the folder (workspace) and the account, write the
  // first message; a new pane starts in that workspace's folder, never in the folder of the pane that happened to be open.
  // No "other folder" here: Chat keeps no layout of its own (it follows Terminal's), so a workspace made here would vanish.
  import AgentBox from "./AgentBox.svelte";
  import Icon from "./Icon.svelte";
  import { t } from "./i18n/state.svelte";

  type Pick = { id: string; agent: string; name: string };
  let {
    wss,
    wi = $bindable(0),
    draft = "",
    busy = false,
    agents,
    accounts,
    onstart,
    onshell,
    onterminal,
  }: {
    wss: { id: string; name: string; color?: string | null }[];
    wi?: number;
    /// what was written before a start that failed: it comes back, never lost
    draft?: string;
    /// a pane is being made: one Enter, one agent
    busy?: boolean;
    /// installed agent profiles, in the user's order (no shell)
    agents: Pick[];
    accounts: { id: string; name: string; agent: string }[];
    onstart: (profile: string, wi: number, account: string | undefined, text: string) => void;
    /// "Terminal aja": a plain shell, opened in Gembala Terminal
    onshell: (wi: number) => void;
    onterminal: () => void;
  } = $props();

  let sel = $state(0);
  let account = $state("");
  // svelte-ignore state_referenced_locally
  let text = $state(draft);
  const who = $derived(agents[sel] ?? agents[0]);
  const own = $derived(accounts.filter((a) => a.agent === who?.agent));
  // an account belongs to one agent: switching agent falls back to Utama
  $effect(() => {
    if (account && !own.some((a) => a.id === account)) account = "";
  });
  const go = () => who && !busy && onstart(who.id, wi, account || undefined, text.trim());
</script>

<div class="start">
  <div class="col">
    <h1>{t("chatStart.title")}</h1>
    <div class="box">
      <!-- svelte-ignore a11y_autofocus -->
      <textarea bind:value={text} rows="2" autofocus placeholder={t("chatStart.ph")} aria-label={t("chatStart.title")}
        onkeydown={(e) => e.key === "Enter" && !e.shiftKey && !e.isComposing && (e.preventDefault(), go())}></textarea>
      <div class="row">
        <label class="chip">
          <i class="sw {wss[wi]?.color ?? ''}"></i>
          <select aria-label={t("chatStart.folder")} value={String(wi)} onchange={(e) => (wi = +e.currentTarget.value)}>
            {#each wss as w, i (w.id)}<option value={String(i)}>{w.name}</option>{/each}
          </select>
        </label>
        {#if own.length}
          <label class="chip">
            <select aria-label={t("chatStart.account")} bind:value={account}>
              <option value="">{t("acc.main")}</option>
              {#each own as a (a.id)}<option value={a.id}>{a.name}</option>{/each}
            </select>
          </label>
        {/if}
        <button class="send" disabled={!who || busy} onclick={go} aria-label={t("common.send")}><Icon name="up" size={14} /></button>
      </div>
    </div>
    <div class="cards" role="radiogroup" aria-label={t("chatStart.agent")}>
      {#each agents as a, i (a.id)}
        <button class="card" class:on={i === sel} role="radio" aria-checked={i === sel} onclick={() => (sel = i)} ondblclick={go}>
          <AgentBox agent={a.agent} />
          <b>{a.name}</b>
          {#if i === sel}<span class="ok"><Icon name="check" size={12} /></span>{/if}
        </button>
      {/each}
      <button class="card" onclick={() => onshell(wi)}>
        <AgentBox agent="" icon="terminal" />
        <b>{t("chatStart.shell")}</b><small>{t("chatStart.shellSub")}</small>
      </button>
    </div>
    {#if !agents.length}<p class="none">{t("chatStart.noAgent")}</p>{/if}
    <button class="foot" onclick={onterminal}><Icon name="terminal" size={12} />{t("chatStart.terminal")}</button>
  </div>
</div>

<style>
  .start {
    position: absolute;
    inset: 0;
    display: flex;
    justify-content: center;
    overflow: auto;
    background: var(--bg);
    color: var(--fg);
    font: 13px system-ui, -apple-system, sans-serif;
  }
  .col {
    display: flex;
    flex-direction: column;
    gap: 20px;
    width: min(720px, 100% - 48px);
    margin-top: 22vh;
  }
  h1 {
    margin: 0;
    font-size: 28px;
    font-weight: 600;
  }
  .box {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 14px 12px 12px;
    border: 1px solid var(--line);
    border-radius: 12px;
    background: var(--field);
  }
  textarea {
    min-height: 44px;
    padding: 0 4px;
    border: 0;
    outline: none;
    resize: none;
    background: none;
    color: inherit;
    font: 14px system-ui, -apple-system, sans-serif;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .chip {
    display: flex;
    align-items: center;
    gap: 6px;
    height: 30px;
    padding: 0 8px;
    border: 1px solid var(--line);
    border-radius: 7px;
    background: var(--bg);
  }
  .chip select {
    border: 0;
    outline: none;
    background: none;
    color: inherit;
    font: inherit;
  }
  .sw {
    width: 9px;
    height: 9px;
    border-radius: 2px;
    background: var(--tx-blue);
  }
  .send {
    display: grid;
    place-items: center;
    width: 32px;
    height: 32px;
    margin-left: auto;
    border: 0;
    border-radius: 50%;
    background: var(--tx-blue);
    color: #fff;
  }
  .send:disabled {
    opacity: 0.4;
  }
  .cards {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(150px, 1fr));
    gap: 10px;
  }
  .card {
    position: relative;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 6px;
    padding: 14px;
    border: 1px solid var(--line);
    border-radius: 10px;
    background: var(--field);
    color: inherit;
    font: inherit;
    text-align: left;
  }
  .card.on {
    border-color: var(--fg);
  }
  .card b {
    margin-top: 10px;
    font-size: 14px;
  }
  .card small,
  .none {
    color: var(--muted);
  }
  .ok {
    position: absolute;
    top: 12px;
    right: 12px;
  }
  .foot {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 0;
    border: 0;
    background: none;
    color: var(--muted);
    font: inherit;
    cursor: pointer;
  }
  .foot:hover {
    color: var(--fg);
  }
</style>
