<script lang="ts">
  // FR-128 pen 191/193 (TECH 77.3): pop ups beside the rail, answered in place. Yellow = waits on you and stays; done and
  // failed go after 5 s (History keeps them). Never takes focus: the page gives it back to the terminal after a click,
  // so Enter in a terminal never answers a pop up. Nothing is answered from a pop up that isn't shown whole (BRD FR-128
  // item 3): a cut command, an unreadable dialog or a cut question only opens the pane.
  import AgentBox from "./AgentBox.svelte";
  import { KINDS, popChoices, popQuick, popReady, popStack, type PopDialog, type Popup } from "./notice";
  import { t } from "./i18n/state.svelte";

  let { items, left, titleOf, agentOf, textOf, dialogOf, msgOf, ageOf, onanswer, onopen, onapprove, onreject, onchanges, onclose, onretry, onfix, fixAgent, onhold }: {
    items: Popup[];
    left: number;
    titleOf: (pane: number) => string;
    agentOf: (pane: number) => string;
    textOf: (p: Popup) => string;
    dialogOf: (pane: number) => PopDialog | undefined;
    /// the message an approve pop up is about (FR-87), by id; none = an agent asking to open one: only "Buka pane"
    msgOf: (id?: string) => { from: string; to: string; body: string } | null;
    ageOf: (at: number) => string;
    onanswer: (p: Popup, key: string) => void;
    onopen: (p: Popup) => void;
    onapprove: (p: Popup) => void;
    onreject: (p: Popup) => void;
    onchanges: (p: Popup) => void;
    onclose: (p: Popup) => void;
    /// a stopped harness stage (TECH 77.3): Ulangi starts a run, so it waits for the daemon's answer (two clicks = one run)
    onretry: (p: Popup) => Promise<void>;
    onfix: (p: Popup) => void;
    /// the agent "Suruh <agent> benerin" would write to; "" = no button
    fixAgent: (p: Popup) => string;
    /// the pop ups that must not go yet: under the cursor, holding focus, or waiting on Ulangi's answer
    onhold: (ids: number[]) => void;
  } = $props();
  let retrying = $state<number | null>(null);
  let over = $state<number[]>([]);
  const hold = (ids: number[], on: boolean) => (over = on ? [...new Set([...over, ...ids])] : over.filter((x) => !ids.includes(x)));
  $effect(() => onhold(retrying === null ? over : [...new Set([...over, retrying])]));
  const retry = (p: Popup) =>
    go(() => {
      if (retrying !== null) return;
      retrying = p.id;
      void onretry(p).finally(() => (retrying = null));
    });

  const W = 380;
  // "Lihat satu-satu" on a merged done card; back to merging once those pop ups are gone
  let spread = $state(false);
  const stack = $derived(popStack(items, spread));
  $effect(() => void (items.some((x) => x.kind === "done") || (spread = false)));
  const DOT: Record<string, string> = { done: "done", failed: "stuck", approve: "approve" };
  // below any permission bar in the same columns, so a pop up never covers the buttons of the pane being answered
  let top = $state(90);
  let movedAt = $state(0);
  function place() {
    let y = 90;
    for (const el of document.querySelectorAll(".pbar")) {
      const r = el.getBoundingClientRect();
      if (r.width && r.right > left && r.left < left + W) y = Math.max(y, Math.round(r.bottom) + 8);
    }
    if (y !== top) (top = y), (movedAt = Date.now());
  }
  /// what is on the stack: changes when a pop up comes, goes, or its pane asks something else (the buttons stay in place
  /// then, so a click must wait too); a string, so a poll that changes nothing doesn't hold the clicks
  const shown = $derived(items.map((x) => `${x.id} ${dialogOf(x.pane)?.ask ?? ""} ${dialogOf(x.pane)?.question ?? ""}`).join("\n"));
  $effect(() => {
    void shown;
    void spread; // "Lihat satu-satu" moves the cards under it too
    void left;
    movedAt = Date.now();
    place();
    const id = setInterval(place, 1000);
    return () => clearInterval(id);
  });
  /// a click right after the stack moved was meant for what was under the cursor before
  const go = (f: () => void) => popReady(movedAt, Date.now()) && f();
</script>

{#if items.length}
  <div class="pops" style:left="{left}px" style:top="{top}px" style:width="{W}px" role="region" aria-label={t("pop.region")}>
    {#each stack as s ("group" in s ? "g" + s.group[0].id : s.id)}
      {#if "group" in s}
        {@const ids = s.group.map((g) => g.id)}
        <div class="pop done" role="status" onmouseenter={() => hold(ids, true)} onmouseleave={() => hold(ids, false)} onfocusin={() => hold(ids, true)} onfocusout={() => hold(ids, false)}>
          <div class="top">
            <span class="boxes">{#each s.group.slice(0, 3) as g (g.id)}<AgentBox agent={agentOf(g.pane)} dot="done" />{/each}</span>
            <span class="txt">
              <b>{t("pop.doneN", { n: s.group.length })}</b>
              <small>{s.group.map((g) => titleOf(g.pane)).join(", ")}</small>
            </span>
            <span class="age">{ageOf(s.group.at(-1)!.at)}</span>
          </div>
          <div class="acts">
            <button class="plain" onclick={() => s.group.forEach(onclose)}>{t("common.close")}</button>
            <span class="grow"></span>
            <button class="btn" onclick={() => (spread = true)}>{t("pop.oneByOne")}</button>
          </div>
        </div>
      {:else}
      {@const p = s}
      {@const d = dialogOf(p.pane)}
      {@const quick = p.kind === "permission" ? popQuick(d) : null}
      {@const choices = p.kind === "answer" ? popChoices(d) : null}
      {@const m = p.kind === "approve" ? msgOf(p.msg) : null}
      <div class="pop {p.kind}" class:wait={KINDS[p.kind].waits} role="status" onmouseenter={() => hold([p.id], true)} onmouseleave={() => hold([p.id], false)} onfocusin={() => hold([p.id], true)} onfocusout={() => hold([p.id], false)}>
        <div class="top">
          <AgentBox agent={agentOf(p.pane)} dot={DOT[p.kind] ?? "blocked"} big />
          <span class="txt">
            <b>{titleOf(p.pane)}</b>
            <small>{m ? t("pop.msgFromTo", { from: m.from, to: m.to }) : textOf(p)}</small>
          </span>
          <span class="age">{ageOf(p.at)}</span>
        </div>
        {#if quick}<pre class="box">{d?.ask}</pre>
        {:else if choices}
          <p class="q">{d?.question}</p>
          <div class="opts">
            {#each choices as o (o.key)}<button class="opt" onclick={() => go(() => onanswer(p, o.key))}><span>{o.key}</span>{o.label.replace(/^\d+\.\s*/, "")}</button>{/each}
          </div>
        {:else if m}<blockquote class="box">{m.body}</blockquote>
        {:else if p.fail?.lines.length}<pre class="box">{p.fail.lines.join("\n")}</pre>{/if}
        <div class="acts">
          {#if quick}
            <button class="plain" onclick={() => onopen(p)}>{t("pop.openPane")}</button>
            <span class="grow"></span>
            <button class="btn" onclick={() => go(() => onanswer(p, quick.no))}>{t("msg.reject")}</button>
            <button class="btn pri" onclick={() => go(() => onanswer(p, quick.yes))}>{t("pop.allowOnce")}</button>
          {:else if choices}
            <span class="grow"></span>
            <button class="btn" onclick={() => onopen(p)}>{t("pop.answerOther")}</button>
          {:else if m}
            <button class="plain" onclick={() => onopen(p)}>{t("pop.editFirst")}</button>
            <span class="grow"></span>
            <button class="btn" onclick={() => go(() => onreject(p))}>{t("msg.reject")}</button>
            <button class="btn pri" onclick={() => go(() => onapprove(p))}>{t("pop.send")}</button>
          {:else if p.fail}
            <button class="plain" onclick={() => onopen(p)}>{t("pop.openPane")}</button>
            <span class="grow"></span>
            {#if p.fail.retry}<button class="btn" disabled={retrying === p.id} onclick={() => retry(p)}>{t("pop.retry")}</button>{/if}
            {#if fixAgent(p)}<button class="btn pri" onclick={() => go(() => onfix(p))}>{t("pop.fix", { agent: fixAgent(p) })}</button>{/if}
          {:else if p.kind === "limit"}
            <span class="grow"></span>
            <button class="btn" onclick={() => onclose(p)}>{t("pop.wait")}</button>
          {:else if p.kind === "done"}
            <button class="plain" onclick={() => onclose(p)}>{t("common.close")}</button>
            <span class="grow"></span>
            <button class="btn" onclick={() => onchanges(p)}>{t("pop.changes")}</button>
            <button class="btn" onclick={() => onopen(p)}>{t("pop.open")}</button>
          {:else}
            <span class="grow"></span>
            {#if !KINDS[p.kind].waits}<button class="plain" onclick={() => onclose(p)}>{t("common.close")}</button>{/if}
            <button class="btn" class:pri={KINDS[p.kind].waits} onclick={() => onopen(p)}>{t(p.kind === "password" ? "pop.openTerminal" : "pop.openPane")}</button>
          {/if}
        </div>
      </div>
      {/if}
    {/each}
  </div>
{/if}

<style>
  .pops {
    position: fixed;
    z-index: 8;
    display: flex;
    flex-direction: column;
    gap: 8px;
    max-width: calc(100vw - 80px);
    max-height: calc(100vh - 120px);
    overflow-y: auto;
    font: 13px system-ui, -apple-system, sans-serif;
  }
  .pop {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 12px 14px;
    border: 1px solid var(--line);
    border-radius: 10px;
    background: var(--card);
    color: var(--fg);
    box-shadow: 0 8px 24px rgba(0, 0, 0, 0.35);
  }
  .pop.wait {
    border-color: color-mix(in srgb, var(--dot-amber) 45%, var(--line));
    background: color-mix(in srgb, var(--dot-amber) 7%, var(--card));
  }
  .pop.failed {
    border-color: color-mix(in srgb, var(--tx-red) 45%, var(--line));
  }
  .top {
    display: flex;
    align-items: flex-start;
    gap: 10px;
  }
  .txt {
    display: flex;
    flex: 1;
    min-width: 0;
    flex-direction: column;
    gap: 2px;
  }
  .txt small,
  .age {
    color: var(--muted);
  }
  .boxes {
    display: flex;
  }
  .boxes > :global(*:not(:first-child)) {
    margin-left: -8px;
  }
  .age {
    font-size: 12px;
    white-space: nowrap;
  }
  /* the whole command or message, wrapped and scrolled, never cut */
  .box {
    max-height: 140px;
    margin: 0;
    padding: 8px 10px;
    overflow-y: auto;
    border-radius: 6px;
    background: var(--bg);
    font: 12px var(--mono, ui-monospace, monospace);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  blockquote.box {
    font: inherit;
  }
  .q {
    margin: 0;
    overflow-wrap: anywhere;
  }
  .opts {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .opt {
    display: flex;
    gap: 10px;
    padding: 7px 10px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--bg);
    color: var(--fg);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .opt span {
    color: var(--muted);
  }
  .acts {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .grow {
    flex: 1;
  }
  .plain {
    padding: 0;
    border: 0;
    background: none;
    color: var(--muted);
    font: inherit;
    cursor: pointer;
  }
  .plain:hover {
    color: var(--fg);
  }
  .btn {
    padding: 5px 12px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--bg);
    color: var(--fg);
    font: inherit;
    font-size: 12px;
    cursor: pointer;
  }
  .btn.pri {
    border-color: var(--need-btn);
    background: var(--need-btn);
    color: var(--need-fg);
    font-weight: 600;
  }
</style>
