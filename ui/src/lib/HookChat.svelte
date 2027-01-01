<script lang="ts">
  // FR-121 (TECH 76.7, stage b1c): a Claude Code pane in Gembala Chat. The agent stays the same CLI in its PTY; this is
  // its conversation as the hooks tell it (chatlog.rs): your messages, its steps with their results and file changes,
  // its answers, its helpers. Messages go to the PTY like Rich Input. What the hooks don't carry is said, not guessed.
  import type { Snippet } from "svelte";
  import { call, onPane } from "./daemon";
  import { errText, loc, t } from "./i18n/state.svelte";
  import CodexHooks from "./CodexHooks.svelte";
  import { pointMarks, type Turn } from "./points";

  type Row = { who: string; text: string; id?: string | null; tool?: string | null; ok?: boolean | null; diff?: { file: string; old: string; new: string } | null; at?: number };

  let {
    pane,
    kind,
    name,
    gone = false,
    onterminal,
    bar,
    onturn,
  }: {
    pane: number;
    /// agent id (what its hooks can carry) and its shown name
    kind: string;
    name: string;
    gone?: boolean;
    onterminal: () => void;
    /// the permission bar of this pane (the page's, so it answers the same way)
    bar?: Snippet<[number]>;
    /// TECH 76.3 stage d (pen 127): a checkpoint mark was clicked = the changes panel at that turn (FR-70)
    onturn?: (mark: { start: number; end: number }) => void;
  } = $props();

  let rows = $state<Row[]>([]);
  // TECH 76.9: Codex shows its steps only once the user allowed Gembala's hooks (the card asks)
  let codex = $state("");
  let since = $state(0);
  let text = $state("");
  let box = $state<HTMLElement>();

  // +page keys this component by pane: loading once per instance is right
  $effect(() => {
    let off = () => {};
    let stop = false;
    const queued: Row[] = [];
    let loaded = false;
    onPane(pane, (ev) => {
      if (ev.event === "pane.turns") return void loadTurns();
      if (ev.event !== "pane.chat" || !ev.params?.row) return;
      if (loaded) rows.push(ev.params.row);
      else queued.push(ev.params.row);
    }).then((un) => (stop ? un() : (off = un)));
    call("chat.rows", { pane })
      .then((r: Row[]) => {
        if (stop) return;
        const seen = new Set((r ?? []).map((x) => JSON.stringify(x)));
        rows = [...(r ?? []), ...queued.filter((x) => !seen.has(JSON.stringify(x)))];
      })
      .catch(() => {})
      .finally(() => (loaded = true));
    return () => {
      stop = true;
      off();
    };
  });

  /// a step and its end are one item; an end whose step was cut off still shows as a step
  const items = $derived.by(() => {
    const out: (Row & { end?: Row })[] = [];
    const steps = new Map<string, Row & { end?: Row }>();
    for (const r of rows) {
      // a helper's end closes the latest open helper of that kind (hooks give helpers no id)
      const open = r.who === "helper_end" ? out.findLast((x) => x.who === "helper" && !x.end && x.tool === r.tool) : undefined;
      if (r.who === "tool_end" && r.id && steps.has(r.id)) steps.get(r.id)!.end = r;
      else if (open) open.end = r;
      else if (r.who === "helper_end") out.push({ ...r, who: "helper", end: r });
      else {
        const it = { ...r };
        if (r.who === "tool" && r.id) steps.set(r.id, it);
        out.push(it);
      }
    }
    return out;
  });

  /// pen 127: FR-70 turns of this pane, asked when this opens and when the daemon says a turn was kept (`pane.turns`);
  /// git.turns runs a numstat per turn, so never per row
  let turns = $state<Turn[]>([]);
  const loadTurns = () => call("git.turns", { pane }).then((t: Turn[]) => (turns = t ?? []), () => {});
  $effect(() => void loadTurns());
  const marks = $derived(pointMarks(items, turns));
  const hhmm = (s: number) => new Date(s * 1000).toLocaleTimeString(loc(), { hour: "2-digit", minute: "2-digit" });

  /// pen 186: stale hooks stopped at the last (re)start; the line goes before the first row after it, else at the end
  const moved = $derived(codex === "stale" && since ? items.findIndex((r) => (r.at ?? 0) >= since) : -2);

  // new rows keep the view at the bottom when it was there
  $effect(() => {
    void items.length;
    const b = box;
    if (b && b.scrollHeight - b.scrollTop - b.clientHeight < 80) queueMicrotask(() => b.scrollTo({ top: b.scrollHeight }));
  });

  let sending = $state(false);
  let refused = $state("");
  /// the daemon decides (a dialog can come up at any moment); a refused message stays in the box
  async function send() {
    const v = text.trim();
    if (!v || gone || sending) return;
    sending = true;
    refused = "";
    try {
      await call("chat.send", { pane, text: v });
      if (text.trim() === v) text = "";
    } catch (e) {
      refused = errText(e);
    }
    sending = false;
  }
  const lines = (s: string) => (s ? s.split("\n") : []);
</script>

<div class="hc">
  <div class="top">
    <small>{t(kind === "opencode" ? "chat.hookLimitsThink" : kind === "codex" && codex !== "on" ? "chat.hookLimitsAnswer" : "chat.hookLimits", { agent: name })}</small>
    <button class="link" onclick={onterminal}>{t("chat.openTerminalView")}</button>
  </div>
  <div class="rows" bind:this={box}>
    {#if !items.length}<p class="empty">{t("chat.hookEmpty", { agent: name })}</p>{/if}
    {#each items as r, i (i)}
      {#if i === moved}<p class="moved">{t("chat.codexMovedLine")}</p>{/if}
      {#if r.who === "me"}
        <div class="me">{r.text}</div>
      {:else if r.who === "agent"}
        <div class="agent">{r.text}</div>
      {:else if r.who === "tool" || r.who === "tool_end"}
        <details class="step" class:fail={r.end?.ok === false || r.ok === false}>
          <summary>
            <span class="dot" class:run={!r.end && r.who === "tool"}></span>
            <b>{r.tool ?? t("chat.step")}</b> <span class="what">{r.who === "tool" ? r.text : ""}</span>
            {#if r.end?.ok === false || r.ok === false}<span class="bad">{t("chat.stepFailed")}</span>{/if}
          </summary>
          {#if r.diff}
            <div class="diff">
              {#each lines(r.diff.old) as l, j (j)}<div class="del">- {l}</div>{/each}
              {#each lines(r.diff.new) as l, j (j)}<div class="add">+ {l}</div>{/each}
            </div>
          {/if}
          {#if (r.end ?? (r.who === "tool_end" ? r : null))?.text}<pre>{(r.end ?? r).text}</pre>{/if}
        </details>
      {:else if r.who === "helper"}
        <div class="helper"><b>{t("chat.helper", { name: r.tool ?? "" })}</b>{#if r.end?.text}<p>{r.end.text}</p>{/if}</div>
      {/if}
      {#each marks.get(i) ?? [] as m (m.start)}
        <button class="mark" disabled={!onturn} onclick={() => onturn?.(m)}>{t("chat.point", { n: m.n, time: hhmm(m.end) })}</button>
      {/each}
    {/each}
    {#if moved === -1 && items.length}<p class="moved">{t("chat.codexMovedLine")}</p>{/if}
  </div>
  {#if bar}{@render bar(pane)}{/if}
  {#if kind === "codex"}<CodexHooks bind:status={codex} bind:since />{/if}
  {#if refused}<p class="refused" role="alert">{refused}</p>{/if}
  <div class="input">
    <textarea bind:value={text} rows="2" disabled={gone} placeholder={t("chat.placeholder")} aria-label={t("chat.placeholder")}
      oninput={() => (refused = "")}
      onkeydown={(e) => {
        if (e.key === "Enter" && !e.shiftKey && !e.isComposing) (e.preventDefault(), send());
      }}></textarea>
    <button class="send" disabled={gone || sending || !text.trim()} onclick={send}>{t("chat.send")}</button>
  </div>
</div>

<style>
  .hc {
    position: absolute;
    inset: 0;
    display: flex;
    flex-direction: column;
  }
  .top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 6px 16px;
    color: var(--muted);
    border-bottom: 1px solid var(--line);
  }
  .link {
    border: 0;
    background: none;
    color: var(--accent);
    font: inherit;
    cursor: pointer;
  }
  .rows {
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding: 16px max(16px, calc((100% - 820px) / 2));
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .empty {
    margin: auto;
    color: var(--muted);
  }
  .me {
    align-self: flex-end;
    max-width: 75%;
    padding: 10px 14px;
    border: 1px solid var(--line);
    border-radius: 10px;
    background: var(--card);
    white-space: pre-wrap;
  }
  .agent {
    white-space: pre-wrap;
    line-height: 1.5;
  }
  .step {
    border: 1px solid var(--line);
    border-radius: 8px;
    padding: 6px 10px;
  }
  .step summary {
    display: flex;
    align-items: center;
    gap: 8px;
    cursor: pointer;
    min-width: 0;
  }
  .what {
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-width: 0;
  }
  .dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--tx-green);
    flex: none;
  }
  .dot.run {
    background: var(--accent);
  }
  .fail .dot,
  .bad {
    color: var(--tx-red);
    background: none;
  }
  .fail .dot {
    background: var(--tx-red);
  }
  pre,
  .diff {
    margin: 8px 0 2px;
    max-height: 240px;
    overflow: auto;
    font: 12px ui-monospace, monospace;
  }
  pre,
  .add,
  .del {
    white-space: pre-wrap;
  }
  .add {
    background: var(--diff-add-bg);
  }
  .del {
    background: var(--diff-del-bg);
  }
  .helper {
    padding: 8px 12px;
    border: 1px solid var(--line);
    border-radius: 8px;
    color: var(--muted);
  }
  .helper b {
    color: var(--tx-purple);
  }
  .helper p {
    margin: 4px 0 0;
    white-space: pre-wrap;
  }
  .refused {
    margin: 0;
    padding: 8px max(16px, calc((100% - 820px) / 2)) 0;
    color: var(--tx-amber);
  }
  .input {
    display: flex;
    gap: 8px;
    align-items: flex-end;
    padding: 10px max(16px, calc((100% - 820px) / 2)) 14px;
  }
  textarea {
    flex: 1;
    resize: none;
    padding: 8px 10px;
    border: 1px solid var(--line);
    border-radius: 8px;
    background: var(--field);
    color: var(--fg);
    font: inherit;
  }
  .send {
    padding: 6px 14px;
    border: 1px solid var(--pri-line);
    border-radius: 8px;
    background: var(--pri-line);
    color: #fff;
    font: inherit;
  }
  .send:disabled {
    opacity: 0.5;
  }
  .mark {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    margin: 2px 0;
    padding: 0;
    border: 0;
    background: none;
    color: var(--muted);
    font: 12px system-ui, -apple-system, sans-serif;
    cursor: pointer;
  }
  .mark:hover:not(:disabled) {
    color: var(--fg);
  }
  .mark::before,
  .mark::after {
    content: "";
    flex: 1;
    border-top: 1px dashed var(--line);
  }
  .moved {
    display: flex;
    align-items: center;
    gap: 10px;
    margin: 4px 0;
    color: var(--tx-amber);
    font-size: 12px;
  }
  .moved::before,
  .moved::after {
    content: "";
    flex: 1;
    border-top: 1px solid var(--tx-amber);
    opacity: 0.5;
  }
</style>
