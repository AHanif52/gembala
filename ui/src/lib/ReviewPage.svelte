<script lang="ts">
  // FR-132 (pen 320, 321): finished work of every agent in one queue. The page never ticks, closes or commits by itself.
  import AgentBox from "./AgentBox.svelte";
  import Icon from "./Icon.svelte";
  import { call } from "./daemon";
  import { errText, loc, t, tn } from "./i18n/state.svelte";
  import { keyOf, next, noteText, split, type Item, type Note, type RFile } from "./review";
  import { rows, type Row } from "./shared";

  let { items, left, now, working, simple = false, notes = $bindable(), nameOf, wsOf, branchOf, onpane, onsay, onclose }: {
    items: Item[];
    left: number;
    now: number;
    working: number; // agents still at work
    simple?: boolean;
    notes: Record<string, Note[]>; // kept by the page, so closing this one loses nothing
    nameOf: (i: Item) => string;
    wsOf: (i: Item) => string;
    branchOf: (i: Item) => string;
    onpane: (pane: number) => void;
    onsay: (text: string) => void;
    onclose: () => void;
  } = $props();

  type Diff = { hash: string; rows: Row[]; truncated: boolean };
  const hm = (s: number) => new Date(s * 1000).toLocaleTimeString(loc(), { hour: "2-digit", minute: "2-digit" });
  let ws = $state("");
  let pick = $state("");
  const lists = $derived(split(items, now));
  const places = $derived([...new Set(lists.open.map(wsOf))].filter(Boolean).sort());
  const open = $derived(lists.open.filter((i) => !ws || !places.includes(ws) || wsOf(i) === ws));
  const cur = $derived(items.find((i) => keyOf(i) === pick) ?? open[0]);
  const key = $derived(cur ? keyOf(cur) : "");
  const after = $derived(cur && next(open, cur));
  const mine = $derived(notes[key] ?? []);
  const written = $derived(mine.filter((n) => n.text.trim()));

  let files = $state.raw<RFile[] | null>(null);
  let diffs = $state.raw<Record<string, Diff>>({});
  let shownKey = ""; // whose files are on screen
  let folded = $state<Record<string, boolean>>({});
  let error = $state("");
  let busy = $state(false);
  let commit = $state<{ text: string; error: string } | null>(null);

  async function load(i: Item | undefined) {
    const k = i ? keyOf(i) : "";
    if (k !== shownKey) ((shownKey = k), (files = null), (diffs = {}), (folded = {}), (error = ""), (commit = null));
    if (!i || i.answer) return void (files = []);
    try {
      const r = await call("review.get", { id: i.id }, i.host || undefined);
      if (shownKey !== k) return;
      files = r.files;
      error = "";
      // the first file not looked at yet is open; what the user folded or opened stays
      const first = r.files.find((f: RFile) => !f.seen) ?? r.files[0];
      if (first && !Object.keys(folded).length) folded = { [first.path]: false };
    } catch (e) {
      if (shownKey === k) ((files = []), (error = errText(e)));
    }
  }
  // a new turn of the same agent, a tick or a commit changes the row
  $effect(() => {
    items;
    load(cur);
  });
  const shut = (p: string) => folded[p] ?? true;
  $effect(() => {
    const i = cur;
    for (const f of files ?? []) if (i && !shut(f.path) && diffs[f.path]?.hash !== f.hash) loadDiff(i, f);
  });
  async function loadDiff(i: Item, f: RFile) {
    const k = keyOf(i);
    const r = await call("review.get", { id: i.id, path: f.path }, i.host || undefined).catch(() => null);
    // the key is the hash of the list, so content that changed in between is asked again after the next reload, not in a loop
    if (r && shownKey === k) diffs = { ...diffs, [f.path]: { hash: f.hash, rows: rows(r.diff, []), truncated: r.truncated } };
  }

  const seen = $derived((files ?? []).filter((f) => f.seen).length);
  const dirty = $derived((files ?? []).filter((f) => f.dirty));
  const again = $derived(dirty.filter((f) => f.again).length);
  const others = $derived([...new Set(dirty.flatMap((f) => f.with))]);

  async function act(method: string, params: object): Promise<any> {
    if (!cur) return null;
    const r = await call(method, { id: cur.id, ...params }, cur.host || undefined).catch((e) => ({ error: String(e) }));
    return r ?? {};
  }
  async function tick(f: RFile) {
    const on = !f.seen;
    files = (files ?? []).map((x) => (x.path === f.path ? { ...x, seen: on } : x));
    if (on) folded = { ...folded, [f.path]: true };
    const r = await act("review.seen", { path: f.path, hash: on ? f.hash : null });
    if (r?.error) ((error = errText(r.error)), load(cur));
  }
  async function done() {
    const to = after;
    const r = await act("review.done", {});
    if (r?.error) return void (error = errText(r.error));
    pick = to ? keyOf(to) : "";
  }
  async function doCommit() {
    if (!commit || busy || !commit.text.trim()) return;
    busy = true;
    const [n, to] = [dirty.length, after];
    const r = await act("review.commit", { message: commit.text, files: Object.fromEntries(dirty.map((f) => [f.path, f.hash])) });
    busy = false;
    if (r?.error) {
      if (commit) commit.error = errText(r.error, r.args);
      if (r.error === "review_changed") load(cur);
      return;
    }
    commit = null;
    onsay(tn("rev.committed", n, { commit: r.commit }));
    pick = to ? keyOf(to) : "";
  }
  async function send() {
    if (busy || !written.length) return;
    busy = true;
    const k = key;
    const body = noteText(written, t("rev.noteHead"), (n) => t(n.side === "old" ? "rev.noteAtOld" : "rev.noteAt", { file: n.file, line: n.line }));
    const r = await act("review.send", { body, n: written.length });
    busy = false;
    if (r?.error) return void (error = errText(r.error));
    notes[k] = [];
    onsay(t("rev.sent", { name: cur ? nameOf(cur) : "" }));
  }
  const noteOn = (f: string, r: Row) => mine.find((n) => n.file === f && n.line === r.n && n.side === (r.t === "-" ? "old" : "new"));
  function addNote(f: string, r: Row) {
    if (!cur || cur.done || noteOn(f, r)) return;
    notes[key] = [...mine, { file: f, line: r.n, side: r.t === "-" ? "old" : "new", quote: r.s, text: "" }];
  }
  const dropNote = (n: Note) => (notes[key] = mine.filter((x) => !(x.file === n.file && x.line === n.line && x.side === n.side)));
  const how = (i: Item) =>
    i.answer ? t("rev.answer") : [tn("rev.files", i.files), i.notes ? tn("rev.notesSent", i.notes) : "", i.commit ? t("rev.wasCommitted") : ""].filter(Boolean).join(", ");
  function esc(e: KeyboardEvent) {
    if (e.key !== "Escape") return; // the page marks every Esc as handled (full screen), so that says nothing
    e.preventDefault();
    if (commit) commit = null;
    else if (document.activeElement instanceof HTMLTextAreaElement) document.activeElement.blur();
    else onclose();
  }
</script>

<svelte:window onkeydown={esc} onfocus={() => load(cur)} />

{#snippet closer()}<button class="ico" aria-label={t("common.close")} title={t("common.close")} onclick={onclose}><Icon name="x" size={14} /></button>{/snippet}

<section class="rev" style:left="{left}px" aria-label={t("rev.title")}>
  {#if !lists.open.length && !(cur && cur.done)}
    <div class="box whole">
      <header><b>{t("rev.title")}</b><span class="grow"></span>{@render closer()}</header>
      <div class="empty">
        <span class="ok"><Icon name="check" size={16} /></span>
        <h2>{t("rev.allDone")}</h2>
        <p>{working ? tn("rev.working", working) : t("rev.idle")}</p>
        {#if lists.today.length}
          <h3>{t("rev.today")}</h3>
          <div class="hist">
            {#each lists.today as i (keyOf(i))}
              <div class="hrow"><AgentBox agent={i.agent} /><b>{nameOf(i)}</b><span class="m cut">{how(i)}</span><span class="m">{hm(i.done ?? i.end)}</span>
                {#if i.answer}<button class="link" disabled={!i.alive} onclick={() => i.pane !== null && onpane(i.pane)}>{t("rev.openPane")}</button>
                {:else}<button class="link" onclick={() => (pick = keyOf(i))}>{t("rev.again")}</button>{/if}</div>
            {/each}
          </div>
        {/if}
      </div>
    </div>
  {:else}
    <div class="box list">
      <header><b>{t("rev.title")}</b><span class="m">{open.length || ""}</span><span class="grow"></span>
        {#if places.length > 1}
          <select bind:value={ws} aria-label={t("rev.where")}><option value="">{t("rev.everywhere")}</option>{#each places as p (p)}<option value={p}>{p}</option>{/each}</select>
        {/if}
      </header>
      <div class="scroll">
        {#if open.length}
          <h3>{t("rev.open")}</h3>
          <div class="hist">
            {#each open as i (keyOf(i))}
              <button class="item" class:on={i === cur} aria-current={i === cur} onclick={() => (pick = keyOf(i))}>
                <AgentBox agent={i.agent} />
                <span class="txt">
                  <span class="top"><b>{nameOf(i)}</b><span class="m">{hm(i.end)}</span></span>
                  {#if i.summary || i.title}<span class="m cut">{i.summary || i.title}</span>{/if}
                  <span class="m">{i.gone ? t("rev.goneShort") : tn("rev.files", i.files)}{#if !i.gone}{" "}<span class="add">+{i.add ?? 0}</span> <span class="del">−{i.del ?? 0}</span>{/if}{#if i.host}{" · "}{i.host}{/if}</span>
                </span>
              </button>
            {/each}
          </div>
        {/if}
        {#if lists.today.length}
          <h3>{t("rev.today")}</h3>
          <div class="hist">
            {#each lists.today as i (keyOf(i))}
              <button class="item old" class:on={i === cur} disabled={i.answer} onclick={() => (pick = keyOf(i))}>
                <span class="tick"><Icon name="check" size={13} /></span><b>{nameOf(i)}</b><span class="m cut">{how(i)}</span><span class="m">{hm(i.done ?? i.end)}</span>
              </button>
            {/each}
          </div>
        {/if}
      </div>
    </div>
    {#if cur}
      <div class="box detail">
        <header><AgentBox agent={cur.agent} /><b>{nameOf(cur)}</b><span class="m cut">{[wsOf(cur) || cur.folder, branchOf(cur), cur.host].filter(Boolean).join(", ")}</span><span class="grow"></span>
          {#if cur.alive && cur.pane !== null}<button class="open" onclick={() => cur?.pane != null && onpane(cur.pane)}><Icon name="terminal" size={14} />{t("rev.openPane")}</button>{/if}
          {@render closer()}</header>
        <div class="scroll">
          {#if cur.summary || cur.title}<p class="said">{cur.summary || cur.title}</p>{/if}
          <p class="m sub">{t("rev.since", { time: hm(cur.start) })}{#if files?.length}{" "}{t(cur.done && cur.commit ? "rev.isCommitted" : dirty.length ? "rev.notCommitted" : "rev.isCommitted")}{/if}</p>
          {#if cur.moved}<p class="m sub">{t("rev.moved")}</p>{/if}
          {#if error}<p class="warn" role="alert">{error}</p>{/if}
          {#if files && !files.length && !error}<p class="m">{t("rev.noFiles")}</p>{/if}
          {#each files ?? [] as f (f.path)}
            {@const d = diffs[f.path]}
            <div class="file">
              <div class="fhead">
                <button class="fold" aria-expanded={!shut(f.path)} onclick={() => (folded = { ...folded, [f.path]: !shut(f.path) })}><Icon name={shut(f.path) ? "right" : "down"} /><code>{f.path}</code></button>
                {#if f.add !== null}<span class="add">+{f.add}</span> <span class="del">−{f.del}</span>{:else}<span class="m">{t("rev.binary")}</span>{/if}
                {#if !cur.done}<label><input type="checkbox" checked={f.seen} onchange={() => tick(f)} />{t("rev.seen")}</label>{/if}
              </div>
              {#if f.again || f.with.length}
                <p class="warn flag">{#if f.again}{t("rev.changedAgain")}{/if}{#if f.with.length}{" "}{t("rev.with", { names: f.with.join(", ") })}{/if}</p>
              {/if}
              {#if !shut(f.path)}
                <div class="diff">
                  {#if !d}<p class="m pad">{t("common.loading")}</p>{:else if !d.rows.length}<p class="m pad">{t(f.add === null ? "rev.binary" : "rev.noText")}</p>{/if}
                  {#each d?.rows ?? [] as r, k (k)}
                    {#if r.t === "@"}<span class="gap">⋯</span>{:else}
                      {@const n = noteOn(f.path, r)}
                      <!-- the whole line takes the click; the number is the button for the keyboard. Selecting text to copy adds nothing -->
                      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
                      <span class="l" class:plus={r.t === "+"} class:minus={r.t === "-"} class:can={!cur.done && !n} onclick={() => getSelection()?.isCollapsed && addNote(f.path, r)}>
                        <button class="num" disabled={!!cur.done || !!n} title={cur.done ? undefined : t("rev.noteAdd")} aria-label={t("rev.noteOn", { line: r.n })} onclick={() => addNote(f.path, r)}>{r.n}</button><b>{r.t}</b><code>{r.s}</code></span>
                      {#if n}
                        <!-- svelte-ignore a11y_autofocus -->
                        <span class="note"><span class="m">{t("rev.noteOn", { line: r.n })}<button class="link" onclick={() => dropNote(n)}>{t("rev.noteDrop")}</button></span>
                          <textarea rows="2" autofocus={!n.text} aria-label={t("rev.noteOn", { line: r.n })} placeholder={t("rev.notePh")} value={n.text} oninput={(e) => (n.text = e.currentTarget.value)}></textarea></span>
                      {/if}
                    {/if}
                  {/each}
                  {#if d?.truncated}<p class="m pad">{t("rev.truncated")}</p>{/if}
                </div>
              {/if}
            </div>
          {/each}
        </div>
        {#if !cur.done}
          <footer>
            {#if commit}
              <form class="commit" onsubmit={(e) => (e.preventDefault(), doCommit())}>
                {#if again}<p class="warn">{tn("rev.againN", again)}</p>{/if}
                {#if others.length}<p class="warn">{t("rev.withAny", { names: others.join(", ") })}</p>{/if}
                <!-- svelte-ignore a11y_autofocus -->
                <textarea rows="2" autofocus bind:value={commit.text} placeholder={t("chg.message")} aria-label={t("chg.message")} onkeydown={(e) => e.key === "Enter" && (e.metaKey || e.ctrlKey) && (e.preventDefault(), doCommit())}></textarea>
                {#if commit.error}<p class="warn" role="alert">{commit.error}</p>{/if}
                <span class="acts"><span class="m grow">{t(simple ? "chg.saveSub" : "chg.commitSub")}</span>
                  <button type="button" onclick={() => (commit = null)}>{t("common.cancel")}</button>
                  <button class="pri" disabled={busy || !commit.text.trim()}>{simple ? t("chg.saveVer") : tn("rev.commit", dirty.length)}</button></span>
              </form>
            {:else}
              <span class="m grow">{#if files?.length}{t("rev.seenOf", { n: seen, all: files.length })}{/if}{#if again}<br /><span class="amber">{tn("rev.againN", again)}</span>{/if}{#if written.length && !cur.alive}<br /><span class="amber">{t("rev.paneGone")}</span>{/if}</span>
              <!-- as in the changes panel: a folder on another machine is read, not committed, from here -->
              {#if dirty.length && !cur.host}<button onclick={() => (commit = { text: "", error: "" })}><Icon name="commit" />{simple ? t("chg.saveVer") : tn("rev.commit", dirty.length)}</button>{/if}
              {#if written.length}<button disabled={busy || !cur.alive} onclick={send}><Icon name="send" />{tn("rev.send", written.length)}</button>{/if}
              <button class="pri" onclick={done}><Icon name="check" />{after ? t("rev.doneNext", { name: nameOf(after) }) : t("rev.done")}</button>
            {/if}
          </footer>
        {/if}
      </div>
    {/if}
  {/if}
</section>

<style>
  .rev { position: fixed; inset: 0 0 0 auto; z-index: 6; display: flex; gap: 8px; padding: 8px; background: var(--side); color: var(--fg); font: 13px system-ui, -apple-system, sans-serif; }
  .box { display: flex; flex-direction: column; min-width: 0; overflow: hidden; border: 1px solid var(--line); border-radius: 10px; background: var(--side); }
  .whole, .detail { flex: 1; }
  .list { flex: 0 1 360px; }
  header { display: flex; flex: none; align-items: center; gap: 10px; min-height: 45px; padding: 0 12px; border-bottom: 1px solid var(--line); }
  header > b { font-size: 14px; white-space: nowrap; }
  .scroll { flex: 1; min-height: 0; padding: 12px; overflow: auto; }
  .grow { flex: 1; }
  .m { color: var(--muted); }
  .cut { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .add { color: var(--tx-green); }
  .del { color: var(--tx-red); }
  .warn, .amber { color: var(--tx-amber); }
  p { margin: 0; line-height: 1.45; }
  h2 { margin: 12px 0 8px; font-size: 18px; font-weight: 600; }
  h3 { margin: 0 0 10px; color: var(--muted); font-size: 13px; font-weight: 400; }
  .hist + h3 { margin-top: 16px; }
  button { border: 0; border-radius: 6px; background: none; color: inherit; font: inherit; cursor: pointer; }
  button:disabled { cursor: default; }
  button:focus-visible, textarea:focus-visible, select:focus-visible, input:focus-visible { outline: 2px solid var(--accent); outline-offset: -1px; }
  select { max-width: 150px; border: 0; background: none; color: var(--muted); font: inherit; }
  .ico { display: grid; flex: none; place-items: center; width: 26px; height: 26px; color: var(--muted); }
  .ico:hover, .open:hover { background: var(--card); color: var(--fg); }
  .open { display: inline-flex; flex: none; align-items: center; gap: 6px; min-height: 28px; padding: 0 8px; white-space: nowrap; }
  .hist { overflow: hidden; border: 1px solid var(--line); border-radius: 10px; background: var(--card); }
  .item { display: flex; gap: 10px; width: 100%; padding: 11px; border-radius: 0; text-align: left; }
  .item + .item, .hrow + .hrow { border-top: 1px solid var(--line); }
  .item:not(.on):not(:disabled):hover { background: var(--btn); }
  .item.on { background: color-mix(in srgb, var(--tx-blue) 18%, var(--card)); }
  .item b { font-weight: 600; }
  .txt { display: grid; flex: 1; gap: 4px; min-width: 0; }
  .top { display: flex; justify-content: space-between; gap: 8px; }
  .old { align-items: center; }
  .old b { flex: none; max-width: 50%; overflow: hidden; font-weight: 400; text-overflow: ellipsis; white-space: nowrap; }
  .old .cut { flex: 1; }
  .tick, .ok { display: grid; flex: none; place-items: center; color: var(--tx-green); }
  .said { margin-bottom: 6px; font-size: 15px; font-weight: 500; overflow-wrap: anywhere; }
  .sub { margin-bottom: 12px; }
  .file { margin-bottom: 14px; overflow: hidden; border: 1px solid var(--line); border-radius: 10px; background: var(--card); }
  .fhead { display: flex; align-items: center; gap: 8px; min-height: 36px; padding-right: 12px; }
  .fold { display: flex; flex: 1; align-items: center; gap: 10px; min-width: 0; min-height: 36px; padding: 6px 12px; text-align: left; }
  .fold > :global(svg) { flex: none; color: var(--muted); }
  .fold code { min-width: 0; overflow-wrap: anywhere; font: 12px "SF Mono", Menlo, monospace; }
  label { display: inline-flex; flex: none; align-items: center; gap: 6px; margin-left: 4px; color: var(--muted); cursor: pointer; }
  input { accent-color: var(--accent); margin: 0; }
  .flag { padding: 0 12px 8px 34px; font-size: 12px; }
  .pad { padding: 8px 12px; }
  .diff { overflow: auto; border-top: 1px solid var(--line); background: var(--bg); font: 12px/22px "SF Mono", Menlo, monospace; }
  .l { display: flex; gap: 10px; min-width: max-content; padding-right: 12px; }
  .l.plus { background: color-mix(in srgb, var(--tx-green) 12%, transparent); }
  .l.minus { background: color-mix(in srgb, var(--tx-red) 14%, transparent); }
  .num { flex: none; width: 52px; padding: 0 8px 0 0; border-radius: 0; color: var(--muted); text-align: right; user-select: none; }
  .l.can { cursor: pointer; }
  .l.can:hover .num { background: var(--accent); color: #fff; }
  .l b { flex: none; width: 1ch; font-weight: 400; }
  .plus b { color: var(--tx-green); }
  .minus b { color: var(--tx-red); }
  .l code { font: inherit; white-space: pre; }
  .gap { display: block; padding-left: 36px; color: var(--muted); }
  .note { position: sticky; left: 0; display: grid; gap: 4px; max-width: 720px; margin: 8px 12px 8px 42px; padding: 8px 12px; border: 1px solid var(--tx-blue); border-radius: 8px; background: var(--card); font: 13px/1.45 system-ui, sans-serif; }
  .note > .m { display: flex; justify-content: space-between; font-size: 12px; }
  .note textarea { padding: 0; border: 0; background: none; }
  .note textarea:focus-visible { outline: none; }
  .note:has(textarea:focus-visible) { outline: 1px solid var(--accent); }
  textarea { box-sizing: border-box; width: 100%; padding: 8px 10px; border: 1px solid var(--line); border-radius: 8px; background: var(--field); color: var(--fg); font: 13px/1.45 system-ui, sans-serif; resize: vertical; }
  footer { display: flex; flex: none; flex-wrap: wrap; align-items: center; gap: 10px; padding: 12px; border-top: 1px solid var(--line); }
  footer button { display: inline-flex; align-items: center; gap: 7px; min-height: 30px; padding: 0 12px; border: 1px solid var(--btn-line); background: var(--btn); font-weight: 600; }
  footer button.pri { border-color: var(--pri-line); background: var(--pri-line); color: #fff; }
  footer button:disabled { opacity: 0.5; }
  .commit { display: grid; flex: 1; gap: 8px; }
  .acts { display: flex; align-items: center; gap: 8px; }
  .link { padding: 2px 4px; font-weight: 600; white-space: nowrap; }
  .note .link { color: var(--muted); font-weight: 400; }
  .empty { display: flex; flex: 1; flex-direction: column; align-items: center; min-height: 0; padding: 96px 24px 24px; overflow: auto; text-align: center; }
  .ok { width: 24px; height: 24px; border: 2px solid currentColor; border-radius: 50%; }
  .empty p { color: var(--muted); }
  .empty h3, .empty .hist { width: min(640px, 100%); text-align: left; }
  .empty h3 { margin-top: 28px; color: var(--fg); font-weight: 600; }
  .empty .hist { flex: none; }
  .hrow { display: flex; align-items: center; gap: 12px; min-height: 48px; padding: 0 12px; }
  .hrow .cut { flex: 1; }
</style>
