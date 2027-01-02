<script lang="ts">
  // Warp-style changes panel (FR-22): read only, docked on the right (the terminal narrows). The diff is redacted by the daemon (SEC-12).
  import { invoke } from "@tauri-apps/api/core";
  import { errText, loc, t, tn } from "./i18n/state.svelte";
  import { combo, keyText, mod } from "./keys.svelte";
  import { fileKind } from "./md";
  let {
    status,
    diff,
    width,
    onclose,
    onreload,
    onwidth,
    pname = "",
    simple = false,
    tabName = "",
    turns = [],
    turn = null,
    ask = null,
    onturn = () => {},
    onrestore = () => {},
    onconfirm = () => {},
    oncancel = () => {},
    act = null,
    onact = () => {},
    onactdo = () => {},
    onactcancel = () => {},
    onmd = () => {},
    host = "",
    cut = false,
  }: {
    /// FR-114 (12): the pane lives on this machine. The daemon there reads the files, so everything that would read this
    /// Mac's disk or commit is left out; `cut` = the machine is unreachable, the last content stays and nothing restores
    host?: string;
    cut?: boolean;
    status: any;
    diff: { repo: boolean; reason?: string; diff?: string; truncated?: boolean; untracked?: string[] } | null;
    width: number;
    onclose: () => void;
    onreload: () => void;
    onwidth: (w: number) => void;
    // FR-70: this pane's agent turns (newest first), the selected turn, the restore card
    pname?: string;
    /// FR-99 P5: everyday words (Simpan versi, Lihat isi), the diff folded, the technical notes left out
    simple?: boolean;
    tabName?: string;
    turns?: { i: number; start: number; end: number; title: string; summary?: string; files: number; add: number; del: number; skipped: string[] }[];
    turn?: number | null;
    ask?: { i: number; files: { kind: string; path: string }[]; others: string[]; head_moved: boolean; skipped: string[] } | null;
    onturn?: (i: number | null) => void;
    onrestore?: (i: number) => void;
    onconfirm?: () => void;
    oncancel?: () => void;
    // FR-23: confirmation card for restoring or committing files (UI channel only)
    act?: { op: "restore" | "commit"; files: { path: string; kind: "mod" | "new"; add: number; del: number }[]; others: string[]; message: string; error?: string; args?: any } | null;
    onact?: (op: "restore" | "commit", paths: string[]) => void;
    onactdo?: () => void;
    onactcancel?: () => void;
    onmd?: (path: string) => void;
  } = $props();
  const hm = (s: number) => new Date(s * 1000).toLocaleTimeString(loc(), { hour: "2-digit", minute: "2-digit" });
  const shownTurn = $derived(turn != null ? turns.find((x) => x.i === turn) : undefined);
  const askTurn = $derived(ask ? turns.find((x) => x.i === ask.i) : undefined);

  function grip(e: PointerEvent) {
    const move = (m: PointerEvent) => onwidth(Math.min(innerWidth * 0.7, Math.max(320, innerWidth - m.clientX)));
    const up = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
    e.preventDefault();
  }

  type File = { path: string; lines: string[]; add: number; del: number; isNew: boolean };

  const files = $derived.by((): File[] => {
    const out: File[] = [];
    for (const block of (diff?.diff ?? "").split(/^(?=diff --git )/m)) {
      const head = block.match(/^diff --git a\/(.+?) b\/(.+)$/m);
      if (!head) continue;
      const lines = block.split("\n").filter((l) => /^[ +\-@]/.test(l) && !/^(\+\+\+|---) /.test(l));
      out.push({
        path: head[2],
        lines,
        isNew: /^new file mode /m.test(block),
        add: lines.filter((l) => l.startsWith("+")).length,
        del: lines.filter((l) => l.startsWith("-")).length,
      });
    }
    return out;
  });

  /// Runs of more than 6 unchanged lines are collapsed (FR-22)
  function compact(lines: string[]): (string | number)[] {
    const out: (string | number)[] = [];
    let run: string[] = [];
    const flush = () => {
      if (run.length > 6) out.push(...run.slice(0, 2), run.length - 4, ...run.slice(-2));
      else out.push(...run);
      run = [];
    };
    for (const l of lines) {
      if (l.startsWith(" ")) run.push(l);
      else {
        flush();
        out.push(l);
      }
    }
    flush();
    return out;
  }

  /// the ⋯ menu of one file (path), closed by a click anywhere else
  let menu = $state("");
  let copied = $state("");
  const copy = (text: string, what: string) =>
    invoke("copy_text", { text }).then(() => (copied = what), () => (copied = t("chg.copyFailed")));
</script>

<aside class="panel" class:cut aria-label={t("chg.aria")} style:width="{width}px">
  <div class="grip" onpointerdown={grip} role="separator" aria-orientation="vertical" aria-label={t("chg.width")}></div>
  <header>
    {#if simple}
      <span class="repo">{t("chg.headS", { name: tabName || pname })}</span>
      <span class="m">{#if status?.repo}{tn("chg.filesDone", status.files)} <span class="add">+{status.add}</span> <span class="del">−{status.del}</span>{/if}</span>
    {:else if status?.repo}
      <span class="repo">{status.root?.split("/").at(-1)}</span>
      <span class="m">{status.branch ?? t("chg.detached")} · {tn("chg.files", status.files)} <span class="add">+{status.add}</span> <span class="del">−{status.del}</span></span>
    {:else}
      <span class="repo">{t("chg.title")}</span>
    {/if}
    {#if host}<span class="hchip">{host}</span>{/if}
    <span class="m">{copied}</span>
    <button class="mini" disabled={cut} onclick={onreload} title={t("chg.reload")} aria-label={t("chg.reloadAria")}>↻</button>
    <button class="mini" onclick={onclose} title={t("chg.closeTip", { key: combo("pane.diff.toggle") })} aria-label={t("chg.close")}>×</button>
  </header>
  {#if host}<p class="hnote" class:warn={cut} role={cut ? "status" : undefined}>{t(cut ? "chg.hostCut" : "chg.hostNote", { host })}</p>{/if}
  {#if turns.length}
    <div class="turns">
      <span class="m">{host ? t("chg.turnsHost", { name: simple ? (tabName || pname) : pname, host }) : t(simple ? "chg.turnsS" : "chg.turns", { name: simple ? (tabName || pname) : pname })}</span>
      <button class="trow" class:on={turn == null} onclick={() => onturn(null)}>
        <i class="tdot"></i><span>{t(simple ? "chg.sinceCommitS" : "chg.sinceCommit")}</span><span class="m"></span>
        <span class="m">{tn("chg.files", status?.files ?? 0)} · <span class="add">+{status?.add ?? 0}</span> <span class="del">−{status?.del ?? 0}</span></span>
      </button>
      {#each turns as tr (tr.i)}
        <button class="trow" class:on={turn === tr.i} onclick={() => onturn(tr.i)}>
          <i class="tdot"></i><span>{hm(tr.start)} → {hm(tr.end)}</span><span class="m ttl">{tr.title}</span>
          <span class="m">{tn("chg.files", tr.files)}{#if tr.files} · <span class="add">+{tr.add}</span> <span class="del">−{tr.del}</span>{/if}</span>
        </button>
      {/each}
      {#if turn != null}
        <button class="mini ghost" disabled={cut} onclick={() => onrestore(turn!)}>{t("chg.restoreBtn")}</button>
      {/if}
    </div>
  {/if}
  {#if turn != null && shownTurn?.summary}
    <p class="said"><b>{t("tile.did")}</b> {shownTurn.summary}</p>
  {/if}
  {#if ask}
    <div class="ask" role="alertdialog" aria-label={t("chg.restoreAria")}>
      <b>{t("chg.restoreAsk", { time: askTurn ? hm(askTurn.start) : "" })}</b>
      <span class="m">{t("chg.turnRestoreSub")}</span>
      <div class="flist">
        {#each ask.files.slice(0, 40) as f (f.path)}<div><span class={f.kind}>{f.kind}</span> {f.path}</div>{/each}
        {#if ask.files.length > 40}<div class="m">{tn("chg.more", ask.files.length - 40)}</div>{/if}
      </div>
      {#if ask.others.length}<span class="warn">{t("chg.turnOthers", { names: ask.others.join(", ") })}</span>{/if}
      {#if ask.head_moved}<span class="warn">{t("chg.headMoved")}</span>{/if}
      {#if ask.skipped.length}<span class="m">{t("chg.skipped", { files: ask.skipped.join(", ") })}</span>{/if}
      <span class="acts">
        <button class="mini" onclick={oncancel}>{t("common.cancel")}</button>
        <button class="mini undo" disabled={cut} onclick={onconfirm}>{t("chg.restore")}</button>
      </span>
    </div>
  {/if}
  {#if act}
    <div class="ask" class:danger={act.op === "restore"} role="alertdialog" aria-label={act.op === "restore" ? t("chg.restore") : t("chg.commit")}>
      {#if act.op === "restore"}
        <b>{t("chg.discardTitle")}</b>
        <span class="m"><code>{act.files[0]?.path ?? ""}</code> {t("chg.discardSub")}</span>
        {#if act.files[0] && (act.files[0].add || act.files[0].del)}<span class="m">{t("chg.lost", { add: String(act.files[0].add), del: String(act.files[0].del) })}</span>{/if}
      {:else}
        <b>{tn(simple ? "chg.saveTitle" : "chg.commitTitle", act.files.length)}</b>
        <div class="flist">
          {#each act.files.slice(0, 40) as f (f.path)}<div><span class={f.kind}>{t(f.kind === "new" ? "chg.kind.new" : "chg.kind.mod")}</span> {f.path}</div>{/each}
          {#if act.files.length > 40}<div class="m">… {act.files.length - 40}</div>{/if}
        </div>
        <!-- svelte-ignore a11y_autofocus -->
        <textarea rows="3" placeholder={t("chg.message")} aria-label={t("chg.message")} bind:value={act.message} autofocus
          onkeydown={(e) => e.key === "Enter" && mod(e) && (e.preventDefault(), onactdo())}></textarea>
        {#if !simple}<span class="m">{t("chg.commitSub")}</span>{:else}<span class="m">{t("chg.saveSub")}</span>{/if}
      {/if}
      {#if act.others.length}<span class="warn">{t("chg.others", { names: act.others.join(", ") })}</span>{/if}
      {#if act.error}<span class="warn err">{errText(act.error, act.args)}</span>{/if}
      <span class="acts">
        <button class="mini" onclick={onactcancel}>{t("chg.cancel")} <span class="keys">Esc</span></button>
        {#if act.op === "restore"}
          <button class="mini rm" disabled={cut} onclick={onactdo}>{t("chg.discardBtn")}</button>
        {:else}
          <button class="mini" disabled={!act.message.trim()} onclick={onactdo}>{simple ? t("chg.saveVer") : t("chg.commit")} <span class="keys">{keyText("Cmd+Enter")}</span></button>
        {/if}
      </span>
    </div>
  {/if}
  <div class="body">
    {#if !diff}
      <p class="m">{t("common.loading")}</p>
    {:else if !diff.repo}
      <p class="m">{errText(diff.reason ?? "not_repo")}</p>
    {:else if !files.length && !diff.untracked?.length}
      <p class="m">{t("chg.none")}</p>
    {:else}
      {#each files as f (f.path)}
        <details open={!simple && files.length <= 5}>
          <summary>
            {#if fileKind(f.path) && !host}<button class="path md-open" onclick={(e) => (e.preventDefault(), e.stopPropagation(), onmd(f.path))}>{f.path}</button>{:else}<span class="path">{f.path}</span>{/if}
            <span class="m"><span class="add">+{f.add}</span> <span class="del">−{f.del}</span></span>
            {#if simple}<span class="m view">▸ {t("chg.viewBody")}</span>{/if}
            <button class="mini" aria-haspopup="menu" aria-expanded={menu === f.path} aria-label={t("chg.fileMenu", { file: f.path })} onclick={(e) => (e.preventDefault(), e.stopPropagation(), (menu = menu === f.path ? "" : f.path))}>⋯</button>
            {#if menu === f.path}
              <span class="fmenu" role="menu">
                <button role="menuitem" onclick={(e) => (e.preventDefault(), (menu = ""), copy(f.path, t("chg.pathCopied")))}>{t("chg.copyPath")}</button>
                {#if turn == null}
                  {#if !host}<button role="menuitem" onclick={(e) => (e.preventDefault(), (menu = ""), onact("commit", [f.path]))}>{simple ? t("chg.saveFile") : t("chg.commitFile")}</button>{/if}
                  {#if !f.isNew && !cut}<button role="menuitem" class="dn" onclick={(e) => (e.preventDefault(), (menu = ""), onact("restore", [f.path]))}>{t("chg.discardFile")}</button>{/if}
                {/if}
              </span>
            {/if}
          </summary>
          <pre>{#each compact(f.lines) as l}{#if typeof l === "number"}<span class="skip">{tn("chg.same", l)}</span>{"\n"}{:else}<span
                  class:add={l.startsWith("+")}
                  class:del={l.startsWith("-")}
                  class:hunk={l.startsWith("@")}>{l}</span>{"\n"}{/if}{/each}</pre>
        </details>
      {/each}
      {#if diff.untracked?.length}
        <details>
          <summary><span class="path">{t("chg.untracked")}</span><span class="m">{diff.untracked.length}</span></summary>
          <div class="ulist">
            {#each diff.untracked as u (u)}
              <div>{#if fileKind(u) && !host}<button class="path md-open" onclick={() => onmd(u)}>{u}</button>{:else}<span class="path">{u}</span>{/if}{#if !host}<button class="mini" onclick={() => onact("commit", [u])}>{simple ? t("chg.saveVer") : t("chg.commit")}</button>{/if}</div>
            {/each}
          </div>
        </details>
      {/if}
      {#if diff.truncated}<p class="m">{t("chg.truncated")}</p>{/if}
      {#if diff.diff}<button class="mini" onclick={() => copy(diff?.diff ?? "", t("chg.diffCopied"))}>{t("chg.copyDiff")}</button>{/if}
    {/if}
  </div>
  {#if host}
    <footer class="hfoot"><b>{t("chg.hostFootT")}</b><span class="m">{t("chg.hostFootS")}</span></footer>
  {:else if diff?.repo && turn == null && (files.length || diff.untracked?.length)}
    <!-- FR-99 P5: the save action sits at the foot, away from the discard actions at the head of the turns and in the file menus -->
    {@const all = [...files.map((f) => f.path), ...(diff?.untracked ?? [])]}
    <footer>
      <span class="m">{simple ? t("chg.saveNote") : t("chg.commitNote")}</span>
      <button class="mini go" onclick={() => onact("commit", all)}>{simple ? t("chg.saveAll", { n: all.length }) : t("chg.commitAllN", { n: all.length })}</button>
    </footer>
  {/if}
</aside>

<style>
  .md-open{background:transparent;border:0;color:var(--tx-blue);padding:0;text-align:left}.panel {
    position: fixed;
    inset: 0 0 0 auto;
    z-index: 4;
    display: flex;
    flex-direction: column;
    border-left: 1px solid var(--line);
    background: var(--card);
    color: var(--fg);
    font: 13px system-ui, -apple-system, sans-serif;
  }
  .grip {
    position: absolute;
    inset: 0 auto 0 -3px;
    width: 7px;
    cursor: col-resize;
  }
  .grip:hover {
    background: linear-gradient(to right, transparent 3px, var(--muted) 3px, var(--muted) 4px, transparent 4px);
  }
  header {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 12px;
    border-bottom: 1px solid var(--line);
  }
  .repo {
    font-weight: 600;
  }
  header .m:first-of-type {
    flex: 1;
  }
  .body {
    overflow: auto;
    padding: 8px 12px;
  }
  details {
    margin-bottom: 8px;
    border: 1px solid var(--line);
    border-radius: 6px;
  }
  summary {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 6px 10px;
    cursor: default;
  }
  .path {
    flex: 1;
    overflow-wrap: anywhere;
    font: 12px "SF Mono", Menlo, monospace;
  }
  pre {
    margin: 0;
    padding: 6px 10px;
    border-top: 1px solid var(--line);
    overflow-x: auto;
    font: 12px/1.45 "SF Mono", Menlo, monospace;
  }
  .m,
  .skip,
  .hunk {
    color: var(--muted);
    font-size: 12px;
  }
  .add {
    color: var(--tx-green);
  }
  .del {
    color: var(--tx-red);
  }
  /* diff lines with a full background, like Warp */
  pre span.add,
  pre span.del {
    display: inline-block;
    min-width: 100%;
  }
  pre span.add {
    background: rgba(22, 163, 74, 0.12);
  }
  pre span.del {
    background: rgba(220, 38, 38, 0.12);
  }
  /* FR-70: turn list (pen screen 12) */
  .turns {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 8px 12px;
    border-bottom: 1px solid var(--line);
  }
  .turns > .m {
    margin-bottom: 4px;
  }
  .trow {
    display: grid;
    grid-template-columns: 8px auto 1fr auto;
    align-items: center;
    gap: 8px;
    padding: 4px 6px;
    border: 0;
    border-radius: 5px;
    background: none;
    color: var(--fg);
    font: inherit;
    font-size: 12px;
    text-align: left;
    cursor: pointer;
  }
  .trow.on {
    background: var(--line);
  }
  .tdot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: #4a4a4a;
  }
  .trow.on .tdot {
    background: var(--accent);
  }
  .ttl {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .mini.undo {
    align-self: flex-start;
    margin-top: 6px;
    border-color: rgba(217, 119, 6, 0.5);
    background: none;
    color: var(--tx-amber);
  }
  .said {
    margin: 8px 12px 0;
    padding: 8px 10px;
    border: 1px solid var(--line);
    border-radius: 6px;
    color: var(--muted);
    line-height: 1.5;
  }
  .said b {
    color: var(--fg);
  }
  footer {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 12px;
    border-top: 1px solid var(--line);
  }
  footer .m {
    flex: 1;
  }
  footer.hfoot {
    flex-direction: column;
    align-items: stretch;
    gap: 4px;
  }
  .hchip {
    padding: 1px 7px;
    border: 1px solid var(--line);
    border-radius: 5px;
    font-size: 12px;
    color: var(--muted);
  }
  .hnote {
    margin: 10px 12px 0;
    padding: 8px 10px;
    border-radius: 8px;
    background: var(--bg);
    color: var(--muted);
    font-size: 12px;
    line-height: 1.4;
  }
  .hnote.warn {
    color: var(--fg);
    border: 1px solid var(--tx-amber);
  }
  /* the machine is unreachable: what was last read stays readable, but visibly stale */
  .panel.cut .turns,
  .panel.cut .body {
    opacity: 0.55;
  }
  .mini:disabled {
    opacity: 0.45;
    cursor: default;
  }
  .mini.go {
    border-color: var(--accent);
  }
  .mini.rm {
    border-color: var(--tx-red);
    color: var(--tx-red);
  }
  .ask.danger {
    border-color: var(--tx-red);
  }
  .view {
    margin-left: auto;
  }
  summary {
    position: relative;
  }
  .fmenu {
    position: absolute;
    right: 0;
    top: 100%;
    z-index: 3;
    display: flex;
    flex-direction: column;
    min-width: 200px;
    padding: 4px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--card);
  }
  .fmenu button {
    padding: 5px 8px;
    border: 0;
    border-radius: 4px;
    background: none;
    color: var(--fg);
    font: 12px system-ui, -apple-system, sans-serif;
    text-align: left;
  }
  .fmenu button:hover {
    background: var(--hover, rgba(127, 127, 127, 0.2));
  }
  .fmenu .dn {
    color: var(--tx-red);
  }
  .ask {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin: 8px 12px;
    padding: 12px;
    border: 1px solid rgba(217, 119, 6, 0.5);
    border-radius: 6px;
    background: var(--card);
  }
  .flist {
    max-height: 30vh;
    overflow: auto;
    padding: 6px 8px;
    border-radius: 4px;
    background: var(--bg);
    font: 12px "SF Mono", Menlo, monospace;
  }
  .flist .ubah {
    color: var(--tx-amber);
  }
  .flist .hapus {
    color: var(--tx-red);
  }
  .warn {
    padding: 6px 8px;
    border-radius: 4px;
    background: rgba(217, 119, 6, 0.1);
    color: var(--tx-amber);
    font-size: 12px;
  }
  .warn.err {
    white-space: pre-wrap;
    font-family: "SF Mono", Menlo, monospace;
  }
  .flist .new {
    color: var(--tx-green);
  }
  .flist .mod {
    color: var(--tx-amber);
  }
  .ask textarea {
    resize: vertical;
    padding: 6px 8px;
    border: 1px solid var(--line);
    border-radius: 4px;
    background: var(--bg);
    color: var(--fg);
    font: 12px system-ui, -apple-system, sans-serif;
  }
  .ulist {
    border-top: 1px solid var(--line);
    padding: 4px 10px;
  }
  .ulist div {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 2px 0;
  }
  .keys {
    color: var(--muted);
    font-size: 11px;
  }
  .acts {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
  .mini {
    padding: 2px 8px;
    border: 1px solid var(--btn-line);
    border-radius: 4px;
    background: var(--btn);
    color: var(--fg);
    font: 12px system-ui, -apple-system, sans-serif;
  }
</style>
