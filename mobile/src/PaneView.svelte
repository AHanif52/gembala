<script module lang="ts">
  // what this phone sent, for its own chat: the machine keeps only how many photos a message had
  const shots = new Map<string, string[]>();
</script>

<script lang="ts">
  // One agent: permission first (A132), then chat, terminal, changes (A133, A135, A134, A169, A172)
  import { untrack } from "svelte";
  import Icon from "./Icon.svelte";
  import { files, type File } from "./diff";
  import { answer, confirmIfLocked } from "./answer";
  import { chosen, same, type Mark } from "./pick";
  import { closeOnBack } from "./back";
  import { call, net, watch, type Pane } from "./net.svelte";
  import { render } from "./md";
  import { cols, fold } from "./term";
  import { MAX, shrink, upload, type Pic } from "./photo";
  import { ago, clock, err, t } from "./text";

  let { pane, tab, ontab, onback, say, now }: { pane: Pane; tab: string; ontab: (t: string) => void; onback: () => void; say: (s: string) => void; now: number } = $props();

  type Turn = { i: number; start: number; end: number; title: string; summary: string; files: number; add: number; del: number };
  type Card = { files: { kind: string; path: string }[]; others: string[]; head_moved: boolean };
  let rows = $state<{ who: string; text: string; from?: string; photos?: number }[]>([]);
  let turns = $state<Turn[]>([]);
  let diff = $state<{ repo: boolean; files: File[]; fresh: string[]; cut: boolean } | null>(null);
  let shut = $state<Record<string, boolean>>({});
  let back = $state<{ turn: Turn; card: Card } | null>(null);
  let text = $state("");
  let why = $state("");
  let peek = $state(false); // the chat was opened from the permission screen
  // pen A173: a question's answer is picked (or written) first, then sent; both hold only for the dialog they were made on
  let pick = $state("");
  let mark = $state<Mark | null>(null);
  let busy = $state(false);
  let end = $state<HTMLElement>();
  // the chat is read again on every change of state, the terminal on every new screen: both follow the newest line
  // only while the user is at the end
  let stick = true;
  const onscroll = ({ currentTarget: b }: { currentTarget: HTMLElement }) => (stick = b.scrollHeight - b.scrollTop - b.clientHeight < 60);
  let shownEnd: HTMLElement | undefined;
  let failed = $state.raw<{ text: string; pics: Pic[]; why: string } | null>(null);
  let sending = $state.raw<{ i: number; n: number } | null>(null);
  let wide = $state(false); // the terminal as the computer draws it, turned a quarter (pen A341)
  const shown = $derived(net.screen.pane === pane.id ? net.screen.text : "");

  const may = $derived(net.up && !!net.state?.write);
  const shell = $derived(!pane.agent);
  const asking = $derived(pane.status === "blocked" && !peek);
  const view = $derived(shell ? "term" : tab);

  // refetched when the agent's state moves, so a finished turn shows its answer
  $effect(() => {
    void [pane.id, pane.status, pane.at, pane.said, net.up, view];
    if (!net.up) return;
    if (view === "chat") {
      call("chat", { pane: pane.id }).then((r) => (rows = r)).catch(() => {});
      // pen A133: the files the last turn touched, as a card that opens Perubahan
      call("turns", { pane: pane.id }).then((r) => (turns = r.filter((x: Turn) => x.files))).catch(() => (turns = []));
    }
    if (view === "diff") {
      call("diff", { pane: pane.id }).then((r) => (diff = { repo: r.repo, files: files(r.diff ?? ""), fresh: r.untracked ?? [], cut: !!r.truncated })).catch((e) => say(err(e)));
      call("turns", { pane: pane.id }).then((r) => (turns = r.filter((x: Turn) => x.files))).catch(() => (turns = []));
    }
  });
  $effect(() => {
    const id = view === "term" && !pane.structured ? pane.id : 0;
    untrack(() => watch(id)); // it reads and writes `net`: tracked, it would run itself forever
    return () => watch(0);
  });
  $effect(() => {
    void [rows.length, failed, sending, shown];
    if (end !== shownEnd) (shownEnd = end), (stick = true); // the chat or the terminal was just opened
    if (stick) end?.scrollIntoView();
  });

  async function run(f: () => Promise<unknown>) {
    if (busy) return;
    busy = true;
    try {
      await f();
    } catch (e) {
      say(err(e));
    } finally {
      busy = false;
    }
  }
  // Android back: the restore sheet first, then the chat peeked at from a permission
  $effect(() => {
    if (back) return closeOnBack(() => (back = null));
    if (wide) return closeOnBack(() => (wide = false));
    if (peek) return closeOnBack(() => (peek = false));
  });
  const question = $derived(pane.dialog?.ask ? "" : (pane.dialog?.question ?? ""));
  // a new dialog drops what was picked or written for the old one
  $effect(() => {
    if (mark && !same(mark, pane.seq, question)) untrack(() => ((mark = null), (pick = ""), (why = "")));
  });
  const reply = (key: string, seq = pane.seq) => run(async () => say(t(`ask.${await answer(pane, key, net.state?.machine ?? "", seq)}`)));
  /// "No, do this instead": the deny first; the words go only once the dialog is really gone (the daemon refuses before)
  const refuse = (seq = pane.seq) =>
    run(async () => {
      const words = why; // the new dialog's reset clears `why` before these are sent
      const r = await answer(pane, "esc", net.state?.machine ?? "", seq);
      if (r !== "sent") return say(t(`ask.${r}`));
      for (let i = 0; i < 20 && pane.status === "blocked"; i++) await new Promise((f) => setTimeout(f, 300));
      await call("send", { pane: pane.id, text: words });
      why = "";
      say(t("ask.sent"));
    });
  // TECH 87.3: photos wait here until the message goes; one that failed stays in the chat with them
  // (App makes a new PaneView per machine and pane, so they never go to another agent)
  let pics = $state.raw<Pic[]>([]);
  let adding = $state(false); // the sheet (pen A334)
  let camera = $state<HTMLInputElement>();
  let gallery = $state<HTMLInputElement>();
  const withPics = $derived(view === "chat" && pics.length > 0);
  const shot = (s: string, n: number) => `${net.cur}:${pane.id}:${n}:${s}`;
  $effect(() => {
    if (adding) return closeOnBack(() => (adding = false));
  });
  const add = (input: HTMLInputElement) =>
    run(async () => {
      const got = [...(input.files ?? [])];
      input.value = ""; // the same photo can be picked again
      adding = false;
      const at = pane.id;
      const room = MAX - pics.length;
      for (const f of got.slice(0, room)) {
        const p = await shrink(f);
        if (pane.id !== at) return;
        pics = [...pics, p];
      }
      if (got.length > room) say(t("err.photo_max"));
    });
  // while one has failed no photo can be added, so this is either the first try or that one again
  async function post(s: string, list: Pic[]) {
    const at = pane.id;
    stick = true;
    failed = null;
    try {
      const photos: number[] = [];
      for (const [i, p] of list.entries()) (sending = { i: i + 1, n: list.length }), photos.push(await upload(call, p));
      const r = await call("send", { pane: at, text: s, photos }).catch((e) => {
        // the answer got lost, maybe after the message went in: a second try could send it twice
        throw ["offline", "unreachable"].includes(e.message) ? new Error("photo_unsure") : e;
      });
      if (r.waiting) say(t("photo.waiting"));
      if (shots.size >= 12) shots.delete(shots.keys().next().value!);
      shots.set(shot(s, list.length), list.map((p) => p.thumb));
      if (pane.id === at) rows = [...rows, { who: "me", text: s, photos: list.length }];
    } catch (e) {
      const code = (e as Error).message;
      if (pane.id === at) failed = { text: s, pics: list, why: err(code === "not_allowed" ? "photo_old" : e) };
    } finally {
      sending = null;
    }
  }
  const send = () =>
    run(async () => {
      const s = text.trim();
      if (withPics) {
        const list = pics;
        (pics = []), (text = "");
        return post(s, list);
      }
      if (!s) return;
      await call("send", { pane: pane.id, text: s });
      text = "";
      stick = true;
      if (view === "chat") rows = [...rows, { who: "me", text: s }];
    });
  const key = (k: string) => run(() => call("key", { pane: pane.id, key: k }));
  const ask = (turn: Turn) => run(async () => (back = { turn, card: await call("turn_preview", { pane: pane.id, i: turn.i }) }));
  const restore = () =>
    run(async () => {
      const b = back!;
      await confirmIfLocked(t("back.lock"));
      const r = await call("turn_restore", { pane: pane.id, i: b.turn.i, start: b.turn.start });
      back = null;
      say(t("back.done", { n: r.restored }));
      ontab("chat");
      ontab("diff");
    });
  const KIND: Record<string, string> = { ubah: "back.edit", hapus: "back.del" };
</script>

<div class="screen">
  <header class="head">
    <button class="icon" aria-label={t("back")} onclick={() => (peek ? (peek = false) : onback())}><Icon n="back" /></button>
    <div class="grow">
      <div class="b cut">{pane.title}</div>
      <div class="mute {pane.status || 'idle'}"><span class="dot"></span>{t(`st.${pane.status}`)}, {ago(pane.at, now)}</div>
    </div>
    {#if pane.status === "working" && may && !pane.structured}
      <button class="icon stop" aria-label={t("pane.stop")} disabled={busy} onclick={() => key("esc")}><Icon n="stop" /></button>
    {/if}
  </header>

  {#if asking}
    {const d = $derived(pane.dialog)}
    {const asks = $derived(d?.ask ? "" : (d?.question ?? ""))}
    <div class="scroll stack">
      <div class="card term ask">
        <div class="mute">{asks ? pane.name : t("ask.run")}</div>
        <div class={["cmd", asks ? "q" : "mono", { long: (d?.ask || asks || pane.last || "").length > 40 }]}>{d?.ask || asks || pane.last || "…"}</div>
        <div class="mute">{net.state?.names[pane.ws] ?? ""}</div>
      </div>
      {#if d?.why}<div><div class="mute">{t("ask.why")}</div>{d.why}</div>{/if}
      {#if d?.steps?.length}
        <div><div class="mute">{t("ask.before")}</div><div class="card">{#each d.steps as s, i (i)}<div class="row mono small">{s}</div>{/each}</div></div>
      {/if}
      <button class="btn plain" onclick={() => ((peek = true), ontab("chat"))}>{t("ask.chat")}</button>
    </div>
    <div class="stack foot">
      {#if !may}
        <div class="card note">{net.up ? t("pane.view") : t("err.offline")}</div>
      {:else if !d?.options?.length}
        <div class="card note">{d?.password ? t("err.password") : t("ask.mac")}</div>
      {:else}
        {#if asks}
          {const opts = $derived(d.options.filter((o) => o.key !== "esc"))}
          {const mine = $derived(chosen(mark, pick, pane.seq, asks, opts.map((o) => o.key)))}
          {const words = $derived(same(mark, pane.seq, asks) && why.trim())}
          {#if opts.length}
            <div class="card picks" role="radiogroup" aria-label={asks}>
              {#each opts as o (o.key)}
                <button class={["row", { sel: mine === o.key && !words }]} role="radio" aria-checked={mine === o.key && !words} onclick={() => ((mark = { seq: pane.seq, q: asks }), (pick = o.key), (why = ""))}><span class="grow">{o.label.replace(/^\d+\. /, "")}</span>{#if mine === o.key && !words}<Icon n="ok" />{/if}</button>
              {/each}
            </div>
          {/if}
          {#if d.options.some((o) => o.key === "esc")}
            {#if opts.length}
              <input class="field" bind:value={why} oninput={() => (mark = { seq: pane.seq, q: asks })} placeholder={t("ask.other")} aria-label={t("ask.other")} />
            {:else}
              <button class="btn no" disabled={busy} onclick={() => reply("esc")}>{d.options.find((o) => o.key === "esc")!.label}</button>
            {/if}
          {/if}
          {#if opts.length}
            <button class="btn pri" disabled={busy || (!mine && !words)} onclick={() => mark && (words ? refuse(mark.seq) : reply(mine, mark.seq))}>{t("ask.send")}</button>
          {/if}
        {:else}
          {#each d.options as o, i (o.key)}
            <!-- words typed below go with the deny button too, not only with the keyboard's send -->
            <button class={["btn", { warn: i === 0, no: o.key === "esc" }]} disabled={busy} onclick={() => (o.key === "esc" && why.trim() ? refuse() : reply(o.key))}>{o.label.replace(/^\d+\. /, "")}</button>
          {/each}
        {/if}
        {#if !asks && d.options.some((o) => o.key === "esc")}
          <form class="no-form" onsubmit={(e) => (e.preventDefault(), why.trim() && refuse())}>
            <input class="field" bind:value={why} placeholder={t("ask.no")} aria-label={t("ask.no")} enterkeyhint="send" />
          </form>
        {/if}
      {/if}
    </div>
  {:else}
    {#if !shell}
      <div class="tabs" role="tablist">
        {#each ["chat", "term", "diff"] as k}
          <button role="tab" aria-selected={view === k} class={{ on: view === k }} onclick={() => ontab(k)}>{t(`pane.${k}`)}</button>
        {/each}
      </div>
    {/if}

    {#if view === "chat"}
      <div class="scroll stack chat" {onscroll}>
        {#each rows as r}
          {#if r.who === "tool"}<div class="mute mono">{r.text}</div>{:else if r.who === "me"}
            {#if r.photos}{@render pictures(shots.get(shot(r.text, r.photos)), r.photos)}{/if}
            {#if r.text}<div class="me">{r.text}</div>{/if}
            {#if !pane.structured}<div class="mute from">{t(`pane.${r.from ?? "phone"}`)}</div>{/if}
          {:else}<div class="said">{@html render(r.text)}</div>{/if}
        {:else}
          <p class="mute">{t("pane.empty")}</p>
        {/each}
        {#if turns.length}
          {const r = $derived(turns.reduce((a, b) => (b.start > a.start ? b : a)))}
          <button class="card row" onclick={() => ontab("diff")}>
            <span class="grow"><div>{t("diff.files", { n: r.files })}</div><div class="mute cut sub">{clock(r.start)} · {r.summary || r.title}</div></span>
            <span class="mono"><span class="done">+{r.add}</span> <span class="del">-{r.del}</span></span><Icon n="go" />
          </button>
        {/if}
        {#if failed}
          {const f = $derived(failed)}
          {@render pictures(f.pics.map((p) => p.thumb), f.pics.length)}
          {#if f.text}<div class="me">{f.text}</div>{/if}
          <div class="from no" role="alert">{f.why}</div>
          <div class="again">
            <button class="chip" disabled={busy} onclick={() => (failed = null)}>{t("photo.drop")}</button>
            <button class="chip" disabled={busy} onclick={() => run(() => post(f.text, f.pics))}>{t("photo.again")}</button>
          </div>
        {/if}
        {#if sending}<div class="mute from" role="status">{t("photo.sending", sending)}</div>{/if}
        {#if pane.status === "working"}<div class="working">{t("st.working")}…</div>{/if}
        <div bind:this={end}></div>
      </div>
    {:else if view === "term"}
      <div class="scroll" {onscroll}>
        {#if pane.structured}<p class="mute">{t("pane.noterm")}</p>{:else}
          <div class="card term mono fold">{#each fold(shown) as l}{#if l}<div style:padding-left="{l.indent + (l.hang ? 2 : 0)}ch" style:text-indent="{l.hang ? -2 : 0}ch">{l.text || "\u00a0"}</div>{:else}<hr />{/if}{/each}</div>
          <div bind:this={end}></div>
        {/if}
      </div>
      {#if !pane.structured && shown}<button class="icon turn" aria-label={t("pane.turn")} onclick={() => (wide = true)}><Icon n="turn" /></button>{/if}
      {#if shell}<div class="card note edge">{t("pane.shell")}</div>{/if}
      {#if !shell && may && !pane.structured}
        <div class="keys">
          {#each [["esc", "Esc"], ["1", "1"], ["2", "2"], ["3", "3"], ["up", "↑"], ["down", "↓"], ["tab", "Tab"], ["enter", "Enter"]] as [k, l]}
            <button class="mono" disabled={busy} onclick={() => key(k)}>{l}</button>
          {/each}
        </div>
      {/if}
    {:else}
      <div class="scroll stack">
        {#if diff && !diff.repo}
          <p class="mute">{t("diff.norepo")}</p>
        {:else if diff}
          <div class="between">
            <span class="b">{diff.files.length + diff.fresh.length ? t("diff.files", { n: diff.files.length + diff.fresh.length }) : t("diff.none")}</span>
            <span class="mono"><span class="done">+{diff.files.reduce((n, f) => n + f.add, 0)}</span> <span class="del">-{diff.files.reduce((n, f) => n + f.del, 0)}</span></span>
          </div>
          {#each diff.files as f (f.path)}
            <div class="card">
              <button class="row" aria-expanded={!shut[f.path]} onclick={() => (shut[f.path] = !shut[f.path])}>
                <Icon n={shut[f.path] ? "go" : "down"} /><span class="grow mono">{f.path}</span>
                <span class="mono"><span class="done">+{f.add}</span> <span class="del">-{f.del}</span></span>
              </button>
              {#if !shut[f.path]}
                <div class="hunk mono">{#each f.lines.slice(0, 400) as l}<div class={l.t === "+" ? "la" : l.t === "-" ? "ld" : ""}><i>{l.t === "@" ? "⋯" : l.t}</i>{l.s}</div>{/each}</div>
              {/if}
            </div>
          {/each}
          {#if diff.fresh.length}
            <div class="card">{#each diff.fresh as f}<div class="row"><span class="grow mono">{f}</span><span class="mute">{t("diff.new")}</span></div>{/each}</div>
          {/if}
          {#if diff.cut}<p class="mute">{t("diff.cut")}</p>{/if}
          {#if turns.length}
            <h2>{t("diff.points")}</h2>
            <div class="card">
              {#each turns as r (r.start)}
                <div class="row">
                  <div class="grow"><div class="cut">{clock(r.start)} · {r.summary || r.title}</div><div class="mute">{t("diff.files", { n: r.files })}</div></div>
                  {#if may}<button class="chip" disabled={busy} onclick={() => ask(r)}>{t("diff.back")}</button>{/if}
                </div>
              {/each}
            </div>
          {/if}
          <p class="mute">{t("diff.commit")}</p>
        {/if}
      </div>
    {/if}

    {#if !shell && view !== "diff"}
      {#if may}
        {#if withPics}
          <div class="pics">
            {#each pics as p, i (p)}
              <div><img src={p.thumb} alt={t("photo.n", { n: i + 1 })} /><button aria-label={t("photo.x", { i: i + 1 })} disabled={busy} onclick={() => (pics = pics.filter((x) => x !== p))}><Icon n="x" /></button></div>
            {/each}
          </div>
          <p class="mute kept">{t("photo.keep", { n: pics.length, k: Math.ceil(pics.reduce((n, p) => n + p.bytes.length, 0) / 1024), m: net.state?.machine ?? "" })}</p>
        {/if}
        <form class="write" onsubmit={(e) => (e.preventDefault(), void send())}>
          {#if view === "chat"}<button type="button" class="icon plain" aria-label={t("pane.photo")} disabled={busy || !!failed || pics.length >= MAX} onclick={() => (adding = true)}><Icon n="photo" /></button>{/if}
          <textarea class="field" rows="1" bind:value={text} placeholder={t(view === "term" ? "pane.key" : "pane.write")} aria-label={t("pane.write")}></textarea>
          <button class="icon" aria-label={t("pane.send")} disabled={busy || !(text.trim() || withPics)}><Icon n="up" /></button>
        </form>
      {:else if net.up}
        <div class="card note edge">{t("pane.view")}</div>
      {/if}
    {/if}
  {/if}
</div>

{#if wide && view === "term"}
  <div class="wide" role="dialog" aria-modal="true" aria-label={t("pane.term")}>
    <pre class="mono" style:--cols={cols(shown)}>{shown}</pre>
    <button class="icon" aria-label={t("close")} onclick={() => (wide = false)}><Icon n="x" /></button>
  </div>
{/if}

{#snippet pictures(urls: string[] | undefined, n: number)}
  {#if urls}<div class="shots">{#each urls as u}<img src={u} alt={t("photo.n", { n: 1 })} />{/each}</div>{:else}<div class="me">{t("photo.n", { n })}</div>{/if}
{/snippet}

<input class="file" type="file" accept="image/*" capture="environment" tabindex="-1" aria-hidden="true" bind:this={camera} onchange={(e) => add(e.currentTarget)} />
<input class="file" type="file" accept="image/*" multiple tabindex="-1" aria-hidden="true" bind:this={gallery} onchange={(e) => add(e.currentTarget)} />
{#if adding}
  <div class="veil" role="presentation" onclick={(e) => e.target === e.currentTarget && (adding = false)}>
    <div class="sheet" role="dialog" aria-modal="true" aria-label={t("photo.title")}>
      <b class="what">{t("photo.title")}</b>
      <button class="row" onclick={() => camera?.click()}><Icon n="camera" /><span class="grow"><div>{t("photo.camera")}</div><div class="mute">{t("photo.camerasub")}</div></span></button>
      <button class="row" onclick={() => gallery?.click()}><Icon n="images" /><span class="grow"><div>{t("photo.pick")}</div><div class="mute">{t("photo.picksub", { n: MAX })}</div></span></button>
      <p class="mute">{t("photo.how", { m: net.state?.machine ?? "" })}</p>
    </div>
  </div>
{/if}

{#if back}
  {const b = $derived(back)}
  <div class="veil" role="presentation" onclick={(e) => e.target === e.currentTarget && (back = null)}>
    <div class="sheet stack" role="dialog" aria-modal="true" aria-label={t("back.title", { t: clock(b.turn.start) })}>
      <b>{t("back.title", { t: clock(b.turn.start) })}</b>
      <span class="mute">{b.card.files.length ? t("back.sub") : t("back.same")}</span>
      {#if b.card.files.length}
        <div class="card list">{#each b.card.files as f}<div class="row"><span class="grow mono">{f.path}</span><span class="mute">{t(KIND[f.kind] ?? "back.add")}</span></div>{/each}</div>
      {/if}
      {#if b.card.others.length}<div class="blocked">{t("back.others", { n: b.card.others.join(", ") })}</div>{/if}
      {#if b.card.head_moved}<div class="blocked">{t("back.head")}</div>{/if}
      {#if b.card.files.length}<button class="btn no" disabled={busy} onclick={restore}>{t("back.go", { n: b.card.files.length })}</button>{/if}
      <button class="btn" onclick={() => (back = null)}>{t("cancel")}</button>
    </div>
  </div>
{/if}

<style>
  .stop { background: var(--chip); color: var(--red); }
  .tabs { display: flex; margin-bottom: 12px; border-bottom: 1px solid var(--line); }
  .tabs button { flex: 1; min-height: 48px; border-bottom: 3px solid transparent; color: var(--mute); font-weight: 500; text-align: center; }
  .tabs .on { border-color: var(--blue); color: var(--blue); }
  .term { background: var(--term); }
  .ask { display: flex; flex-direction: column; gap: 12px; padding: 18px; }
  .cmd { font-size: 26px; font-weight: 600; line-height: 1.3; }
  .cmd.long { font-size: 17px; }
  .cmd.q { font-size: 20px; line-height: 1.35; }
  .plain { background: none; }
  .foot { padding: 8px 16px 12px; }
  .no-form { margin: 0; }
  .sel { background: color-mix(in srgb, var(--pri) 18%, transparent); }
  /* many choices scroll inside the card, so the question above stays on screen */
  .picks { max-height: 40vh; overflow-y: auto; }
  .sub { font-size: 13px; }
  .row.small { min-height: 44px; font-size: 13px; overflow-wrap: anywhere; }
  .note { padding: 12px 14px; color: var(--mute); font-size: 14px; }
  .edge { margin: 8px 16px; }
  .chat { gap: 14px; }
  .file { display: none; }
  .what { display: block; margin-bottom: 10px; }
  .from { align-self: flex-end; margin-top: -4px; font-size: 13px; }
  .from.no { color: var(--red); }
  .again, .shots { display: flex; flex-wrap: wrap; justify-content: flex-end; gap: 8px; }
  .shots img { width: 132px; height: 132px; border-radius: 12px; object-fit: cover; }
  .pics { display: flex; gap: 14px; padding: 12px 16px 0; }
  .pics div { position: relative; }
  .pics img { display: block; width: 72px; height: 72px; border-radius: 12px; object-fit: cover; }
  .pics button { position: absolute; top: -14px; right: -14px; display: grid; place-items: center; width: 40px; height: 40px; }
  .pics button :global(svg) { width: 26px; height: 26px; padding: 6px; border-radius: 50%; background: var(--chip); }
  .kept { margin: 8px 16px 0; }
  .write .plain { background: var(--chip); color: inherit; }
  .fold { min-height: 100%; padding: 12px; font-size: 12px; line-height: 1.5; white-space: pre-wrap; overflow-wrap: anywhere; }
  .fold hr { margin: 6px 0; border: 0; border-top: 1px solid var(--line); }
  .turn { align-self: flex-end; margin: -60px 24px 12px 0; z-index: 1; background: var(--chip); }
  /* turned by CSS, so it works with the phone's own rotation off; a phone that is already on its side isn't turned again */
  .wide { --w: 100vh; --h: 100vw; position: fixed; top: 0; left: 100vw; z-index: 6; display: flex; gap: 8px; width: var(--w); height: var(--h); padding: 12px 12px 12px 40px; background: var(--term); transform: rotate(90deg); transform-origin: 0 0; }
  @media (orientation: landscape) { .wide { --w: 100vw; --h: 100vh; left: 0; transform: none; } }
  .wide pre { flex: 1; min-width: 0; margin: 0; overflow: auto; font-size: clamp(6px, calc((var(--w) - 112px) / var(--cols) / 0.602), 13px); line-height: 1.4; overflow-wrap: normal; }
  .wide .icon { background: var(--chip); }
  .keys { display: flex; gap: 6px; padding: 8px 16px 0; }
  .keys button { flex: 1 0 auto; min-height: 44px; padding: 0 4px; border-radius: 10px; background: var(--chip); font-size: 12px; text-align: center; }
  .between { display: flex; justify-content: space-between; }
  .del { color: var(--red); }
  .hunk { overflow: auto; border-top: 1px solid var(--line); padding: 6px 0; font-size: 12px; line-height: 1.7; white-space: pre; }
  .hunk div { width: max-content; min-width: 100%; padding-right: 12px; }
  .hunk i { display: inline-block; width: 28px; color: var(--mute); font-style: normal; text-align: center; }
  .la { background: var(--add); }
  .ld { background: var(--del); }
  .chip { flex: none; min-height: 40px; padding: 0 14px; border-radius: 20px; background: var(--chip); font-size: 13px; }
  .veil { position: fixed; inset: 0; z-index: 5; display: flex; align-items: flex-end; background: #0009; }
  .sheet { width: 100%; max-height: 85%; padding: 20px 16px calc(16px + env(safe-area-inset-bottom)); border-radius: 24px 24px 0 0; background: var(--bg); }
  .list { overflow: auto; }
</style>
