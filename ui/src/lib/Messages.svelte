<script lang="ts">
  // Message drawer (Phase 2): agent status panel (FR-10), pending cards (FR-12), queue, history,
  // recipient policy (SEC-5), mute (SEC-10), shell pane read permission (SEC-21). Every action goes through the UI channel.
  import { call } from "./daemon";
  import { errText, t, tOr } from "./i18n/state.svelte";
  import { combo } from "./keys.svelte";

  type Row = { pane: number; name: string; agent: string; status?: string; policy?: string; readable?: boolean };
  let {
    data,
    rows,
    onchange,
    onclose,
    onopen,
    onreport,
    canWorktree,
    who,
    models,
    efforts,
    agentOf,
    person = (n: string) => n,
    simple = false,
    width = 360,
    right = 0,
    taskCount = 0,
    ontasks,
  }: {
    data: any;
    rows: Row[];
    onchange: () => void;
    onclose: () => void;
    onopen: (o: any) => void;
    onreport: (r: any) => void;
    canWorktree: (o: any) => boolean;
    who: (o: any) => string;
    models: (o: any) => { id: string; label: string }[];
    efforts: string[];
    agentOf: (o: any) => string | undefined;
    person?: (name: string) => string;
    simple?: boolean;
    width?: number;
    right?: number;
    /// FR-92: open tasks, for the other tab's badge
    taskCount?: number;
    ontasks?: () => void;
  } = $props();


  let failed = $state("");
  const act = (method: string, params: object) =>
    call(method, params)
      // FR-89: "already sent" comes back as a normal answer, not an error
      .then((r: any) => (failed = r?.result === "rejected" ? tOr(`msg.reason.${r.reason}`, r.reason) : ""))
      .then(onchange, (e) => {
        failed = errText(e);
        onchange();
      });
  // FR-89: a queued message can be taken back or rewritten until it is typed into the pane
  let editId = $state("");
  let editBody = $state("");
  const save = () => {
    const id = editId;
    editId = "";
    void act("msg.edit", { id, body: editBody });
  };
  const muted = $derived(new Set<string>(data?.muted ?? []));
  /// FR-10: last task per agent = the last message sent to that agent
  const lastTask = $derived(
    Object.fromEntries((data?.history ?? []).filter((h: any) => h.kind === "sent").map((h: any) => [h.msg.to, h.msg.preview])),
  );
</script>

<aside class="drawer" style:width="{width}px" style:right="{right}px" aria-label={t("msg.aria")}>
  <header>
    {#if ontasks}
      <span class="tabs">
        <button class="tab" onclick={ontasks}>{t("task.tab")}{#if taskCount}<i>{taskCount}</i>{/if}</button>
        <span class="tab on" title={t("msg.title")}>{t("task.tabMsgs")}{#if data?.pending?.length}<i>{data.pending.length}</i>{/if}</span>
      </span>
    {:else}
      <span>{t("msg.title")}</span>
    {/if}
    <button class="mini" onclick={onclose} aria-label={t("msg.close")}>Esc</button>
  </header>
  {#if failed}<div class="failed" role="alert">{failed}</div>{/if}
  <div class="body">
    {#if data?.pending?.length}
      <h4>{t("msg.pending")}</h4>
      <section>
        {#each data.pending as m (m.id)}
          <div class="msg need">
            <!-- FR-99 P2: the same sentence as the pane card, and no message id on screen -->
            <span class="nh">✋ {simple ? tOr("card.msgSimple", "", { from: person(m.from), to: person(m.to) }) : tOr("card.msgFull", "", { from: m.from, to: m.to })}</span>
            <blockquote>{m.body}</blockquote>
            <span class="acts">
              <button class="mini" onclick={() => act("msg.reject", { id: m.id })}>{t("msg.reject")}</button>
              <button class="mini pri" onclick={() => act("msg.approve", { id: m.id })}>{t("msg.approve")}</button>
            </span>
          </div>
        {/each}
      </section>
    {/if}

    <!-- FR-90: what waited when the daemon stopped; nothing goes out by itself, the user sends or drops each one -->
    {#if data?.held?.length}
      <h4>{t("msg.held")}</h4>
      <section>
        <div class="row"><span class="m">{t("msg.heldNote")}</span></div>
        {#each data.held as m (m.id)}
          <div class="msg">
            <span><b>{m.from}</b> → <b>{m.to}</b>{#if m.kind === "note"}<span class="m"> · {tOr("msg.kind.note", "note")}</span>{/if}</span>
            <blockquote>{m.body}</blockquote>
            {#if m.maybe}<span class="m">{t("msg.maybe")}</span>{/if}
            <span class="acts">
              <button class="mini" onclick={() => act("msg.discard", { id: m.id })}>{t("msg.discard")}</button>
              {#if !m.maybe}<button class="mini pri" onclick={() => act("msg.resend", { id: m.id })}>{t("msg.resend")}</button>{/if}
            </span>
          </div>
        {/each}
      </section>
    {/if}

    <!-- FR-100: an agent's report draft is answerable here too, same card as in its pane -->
    {#if data?.reports?.length}
      <h4>{t("msg.reports")}</h4>
      <section>
        {#each data.reports as r (r.id)}
          <div class="msg">
            <span>{t("rep.card", { from: r.from })} <b>{r.title}</b></span>
            <span class="acts">
              <button class="mini" onclick={() => act("report.discard", { id: r.id })}>{t("rep.discard")}</button>
              <button class="mini pri" onclick={() => onreport(r)}>{t("rep.review")}</button>
            </span>
          </div>
        {/each}
      </section>
    {/if}

    <!-- FR-98 bug: the drawer covers the "Buka dan kirim" card of a pane on the right, so the same request is answerable here -->
    {#if data?.opens?.length}
      <h4>{t("msg.opens")}</h4>
      <section>
        {#each data.opens as o (o.id)}
          <div class="msg">
            <span>{simple ? tOr("open.askSimple", "", { from: person(o.from), who: who(o) }) : tOr("open.ask", "", { from: o.from, who: who(o) })}</span>
            <blockquote>{o.body}</blockquote>
          {#if ["claude", "codex", "omp", "opencode", "gemini", "commandcode", "agy"].includes(agentOf(o) ?? "")}
            <div class="sub"><span>{t("open.modelEffort")}</span>
              {#if models(o).length}
                <select aria-label={t("open.modelEffort")} value={models(o).some((m) => m.id === o.model) ? o.model : ""} onchange={(e) => (o.model = e.currentTarget.value)}>
                  <option value="">{t("set.acc.default.opt")}</option>{#each models(o) as model (model.id)}<option value={model.id}>{model.label}</option>{/each}
                </select>
              {/if}
              <input aria-label={t("open.customModel")} value={o.model} placeholder={t("open.customModel")} oninput={(e) => (o.model = e.currentTarget.value)} />
              {#if ["claude", "codex", "omp", "commandcode", "agy"].includes(agentOf(o) ?? "")}
                <select aria-label={t("open.effort")} bind:value={o.effort}>
                  <option value="">{t("set.acc.default.opt")}</option>{#each efforts as effort (effort)}<option value={effort}>{effort}</option>{/each}
                </select>
              {:else}
                <span>{t("open.effortUnsupported", { agent: agentOf(o) ?? o.profile })}</span>
              {/if}
            </div>
          {:else}
            <span>{t("open.modelUnsupported", { agent: agentOf(o) ?? o.profile })}</span>
          {/if}
            {#if canWorktree(o)}
              <label class="sub"><input type="checkbox" bind:checked={o.worktree} /> {t("open.worktree")}</label>
            {/if}
            <span class="acts">
              <button class="mini" onclick={() => act("open.reject", { id: o.id })}>{t("msg.reject")}</button>
              <button class="mini pri" onclick={() => onopen(o)}>{simple ? tOr("open.goSimple", "", {}) : tOr("open.go", "", {})}</button>
            </span>
          </div>
        {/each}
      </section>
    {/if}

    {#if data?.queued?.length}
      <h4>{t("msg.queue")}</h4>
      <section>
        {#each data.queued as m (m.id)}
          {#if editId === m.id}
            <div class="msg">
              <span><b>{m.from}</b> → <b>{m.to}</b></span>
              <textarea aria-label={t("msg.editAria", { to: m.to })} rows="4" bind:value={editBody}></textarea>
              <span class="acts">
                <button class="mini" onclick={() => (editId = "")}>{t("msg.cancel")}</button>
                <button class="mini pri" onclick={save}>{t("msg.save")}</button>
              </span>
            </div>
          {:else}
            <div class="row">
              <span class="grow"><span><b>{simple ? person(m.from) : m.from}</b> → <b>{simple ? person(m.to) : m.to}</b>{#if simple}<span class="m"> · {t("msg.waitsFor", { to: person(m.to) })}</span>{/if}{#if m.edited}<span class="m"> · {t("msg.edited")}</span>{/if}</span><small>{m.preview}</small></span>
              <button class="mini" onclick={() => ((editId = m.id), (editBody = m.body ?? m.preview))}>{t("msg.edit")}</button>
              <button class="mini" onclick={() => act("msg.cancel", { id: m.id })}>{t("msg.cancel")}</button>
            </div>
          {/if}
        {/each}
      </section>
    {/if}

    <!-- FR-119 pen 78: what needs the user first, then the queue, then who accepts what, then today's log -->
    <h4>{t("msg.agents")}</h4>
    <section>
      {#each rows as r (r.pane)}
        <div class="row arow">
          <span class="grow"
            ><b title={simple ? person(r.name) : r.name}>{simple ? person(r.name) : r.name}</b><small>{r.agent} · {r.status ? tOr(`status.${r.status}`, r.status) : t("msg.untracked")}{lastTask[r.name] ? ` · ${t("msg.lastTask", { task: lastTask[r.name] })}` : ""}</small></span
          >
          {#if r.agent === "shell"}
            <label class="sw"><input type="checkbox" checked={r.readable} onchange={(e) => act("pane.readable", { pane: r.pane, on: e.currentTarget.checked })} /> {t("msg.readable")}</label>
          {:else}
            <small>{t("msg.policyLbl")}</small>
            <select aria-label={t("msg.policyAria", { name: r.name })} value={r.policy} onchange={(e) => act("pane.policy", { pane: r.pane, policy: e.currentTarget.value })}>
              <option value="auto">{t("policy.auto")}</option>
              <option value="confirm">{t("policy.confirm")}</option>
              <option value="deny">{t("policy.deny")}</option>
            </select>
            <label class="sw"><input type="checkbox" checked={muted.has(r.name)} onchange={(e) => act("msg.mute", { pane: r.pane, on: e.currentTarget.checked })} /> {t("msg.mute")}</label>
          {/if}
        </div>
      {:else}
        <div class="row"><span class="m">{t("msg.noPanes")}</span></div>
      {/each}
    </section>

    <h4>{t("msg.history")}</h4>
    <section>
      {#each [...(data?.history ?? [])].reverse() as h, i (i)}
        <div class="row">
          <span class="grow"
            ><span class="kind {h.kind}">{tOr(`msg.kind.${h.kind}`, h.kind)}</span> <b>{simple ? person(h.msg.from) : h.msg.from}</b> → <b>{simple ? person(h.msg.to) : h.msg.to}</b>{#if h.reason}<span class="m">
                · {tOr(`msg.reason.${h.reason}`, h.reason)}</span
              >{/if}<small>{h.msg.preview}</small></span
          >
          <span class="m">{!simple && h.msg.hop ? `hop ${h.msg.hop}` : ""}</span>
        </div>
      {:else}
        <div class="row"><span class="m">{t("msg.none")}</span></div>
      {/each}
    </section>
  </div>
  <!-- FR-99 P2: "hold every message" lives in the footer, away from Close, and says the agents keep working -->
  <footer>
    <button class="mini" class:on={data?.paused} onclick={() => act("msg.pause", { on: !data?.paused })}>
      {data?.paused ? t("msg.resumeAll") : t("msg.holdAll")} <span class="k">{combo("msg.stop")}</span>
    </button>
    {#if !data?.paused}<small>{t("msg.holdNote")}</small>{/if}
  </footer>
</aside>

<style>
  .failed {
    margin: 8px 12px 0;
    padding: 6px 8px;
    border: 1px solid var(--line);
    border-radius: 6px;
    color: var(--tx-amber);
    font-size: 12px;
  }
  .drawer {
    /* FR-99 P2: a column at the right edge, next to the changes panel; the grid narrows by it, so no card is covered */
    position: fixed;
    inset: 0 0 0 auto;
    z-index: 5;
    display: flex;
    flex-direction: column;
    border-left: 1px solid var(--line);
    background: var(--card);
    color: var(--fg);
    font: 13px system-ui, -apple-system, sans-serif;
  }
  header {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 12px;
    border-bottom: 1px solid var(--line);
  }
  header > span:first-child {
    flex: 1;
    font-weight: 600;
  }
  /* FR-92: the same two tabs as the task panel */
  .tabs {
    display: flex;
    gap: 2px;
    align-items: flex-end;
    margin: -8px 0 -8px -12px;
    padding: 8px 0 0 12px;
  }
  .tab {
    padding: 6px 12px;
    border: 0;
    border-bottom: 2px solid transparent;
    background: transparent;
    color: var(--muted);
    font: 600 13px system-ui, -apple-system, sans-serif;
    cursor: pointer;
  }
  .tab.on {
    border-color: var(--tx-blue);
    color: var(--fg);
    cursor: default;
  }
  .tab i {
    margin-left: 5px;
    padding: 0 6px;
    border-radius: 999px;
    background: rgba(217, 119, 6, 0.2);
    color: var(--tx-amber);
    font-size: 10.5px;
    font-style: normal;
  }
  .body {
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding: 4px 12px 28px;
  }
  /* an agent row is two lines: the name (one line, ellipsis) and, under it, its receive policy and mute; never side by side */
  .arow {
    flex-wrap: wrap;
  }
  .arow .grow {
    flex: 1 1 100%;
  }
  .arow .grow b {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .arow > small {
    flex: none;
  }
  .arow > .sw:last-child {
    margin-left: auto;
  }
  footer {
    display: flex;
    gap: 8px;
    align-items: center;
    padding: 8px 12px;
    border-top: 1px solid var(--line);
  }
  footer small {
    color: var(--muted);
    font-size: 11.5px;
  }
  /* FR-119 pen 109: a section heading in the text color, items as rounded cards */
  h4 {
    margin: 16px 0 8px;
    color: var(--fg);
    font: 600 13px system-ui, -apple-system, sans-serif;
  }
  section {
    border: 1px solid var(--line);
    border-radius: 10px;
    background: var(--bg);
    overflow: hidden;
  }
  .row,
  .msg {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 10px 12px;
  }
  .msg {
    flex-direction: column;
    align-items: stretch;
  }
  .row + .row,
  .msg + .msg {
    border-top: 1px solid var(--line);
  }
  .grow {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  small,
  .m,
  .k {
    color: var(--muted);
    font-size: 12px;
  }
  small {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  /* FR-99 P2: the card's own text, quoted like the mockup's message card */
  blockquote {
    margin: 0;
    max-height: 160px;
    overflow: auto;
    padding: 6px 9px;
    border-left: 2px solid var(--line);
    background: var(--bg);
    color: var(--fg);
    font-size: 12.5px;
    white-space: pre-wrap;
  }
  textarea {
    padding: 6px 8px;
    border: 1px solid var(--line);
    border-radius: 4px;
    background: var(--bg);
    color: var(--fg);
    font: 12.5px system-ui, -apple-system, sans-serif;
    resize: vertical;
  }
  .mini.pri {
    border-color: var(--pri-line);
    background: var(--pri-bg);
    color: var(--pri-fg);
  }
  .acts {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
  }
  /* FR-119 pen 78: the card that waits for the user is amber */
  .msg.need {
    background: var(--need-bg);
  }
  section:has(> .msg.need) {
    border-color: var(--dot-amber);
  }
  .msg.need .nh {
    font-weight: 600;
  }
  .msg.need blockquote {
    border-radius: 6px;
    background: var(--bg);
  }
  .msg.need :global(.mini.pri) {
    border-color: var(--need-btn);
    background: var(--need-btn);
    color: var(--need-fg);
  }
  .kind {
    font-size: 11px;
    font-weight: 600;
    color: var(--muted);
  }
  .kind.rejected,
  .kind.cancelled,
  .kind.expired {
    color: var(--tx-red);
  }
  .kind.sent {
    color: var(--tx-green);
  }
  /* FR-119 pen 78: a reply is blue, held is amber */
  .kind.reply {
    color: var(--tx-blue);
  }
  .kind.confirm,
  .kind.held {
    color: var(--tx-amber);
  }
  .sw {
    display: flex;
    align-items: center;
    gap: 4px;
    color: var(--muted);
    font-size: 12px;
    white-space: nowrap;
  }
  select,
  .mini {
    padding: 3px 8px;
    border: 1px solid var(--line);
    border-radius: 4px;
    background: var(--bg);
    color: var(--fg);
    font: 12px system-ui, -apple-system, sans-serif;
  }
  .mini.on {
    border-color: var(--tx-amber);
    color: var(--tx-amber);
  }
</style>
