<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { onMount } from "svelte";
  import { t, tn } from "./i18n/state.svelte";
  import { highlightLang, highlightLines, splitCodeLines } from "./highlight";
  import { keyText } from "./keys.svelte";
  import { changedLines, fileKind, markdownTarget, renderMarkdown } from "./md";

  const SYNTAX_KEY = "gembala.code.highlight";
  let { pane, path, width = 600, raw = false, switchAsk = false, onclose, onopen, onraw, ondirty, onswitch, onmode, onsend }: { pane: number; path: string; width?: number; raw?: boolean; switchAsk?: boolean; onclose: () => void; onopen: (path: string) => void; onraw: () => void; ondirty: (dirty: boolean) => void; onswitch: (choice: "save" | "discard" | "cancel", save: () => Promise<boolean>, discard: () => void) => void; onmode: (edit: boolean) => void; onsend?: () => void } = $props();
  let file = $state<any>(null);
  let text = $state("");
  let original = $state("");
  let mode = $state<"read" | "edit">("read");
  let conflict = $state<any>(null);
  let question = $state<"close" | "read" | null>(null);
  let menu = $state(false);
  let compare = $state(true); // FR-119 pen 100: both sides are shown at once
  let lineScroll = $state(0);
  let error = $state("");
  let selection = $state({ line: 1, col: 1 });
  let editor = $state<HTMLTextAreaElement | undefined>();
  let syntaxColor = $state((() => {
    try { return localStorage.getItem(SYNTAX_KEY) !== "0"; } catch { return true; }
  })());
  function toggleSyntax() {
    syntaxColor = !syntaxColor;
    try { localStorage.setItem(SYNTAX_KEY, syntaxColor ? "1" : "0"); } catch {}
  }
  let isCode = $derived((file?.kind ?? fileKind(path)) === "code");
  let canHighlight = $derived(isCode && highlightLang(file?.path ?? path) !== null);
  let dirty = $derived(!isCode && text !== original);
  let title = $derived(file?.path?.split("/").at(-1) ?? path.split("/").at(-1) ?? path);
  let words = $derived(text.trim() ? text.trim().split(/\s+/).length : 0);
  let lines = $derived(text.split("\n"));
  let codeLines = $derived(splitCodeLines(text));
  let highlighted = $derived(canHighlight && syntaxColor ? highlightLines(file?.path ?? path, text) : null);
  let localDiff = $derived(changedLines(original, text));
  let agentDiff = $derived(conflict ? changedLines(original, conflict.text) : { lines: [], changed: new Set<number>() });
  const hm = (seconds: number) => seconds ? new Date(seconds * 1000).toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit", hourCycle: "h23" }) : "—";
  const call = (method: string, params: object) => invoke<any>("daemon_call", { method, params });
  function friendlyError(value: string) {
    const keys = { outside_cwd: "md.error.outside_cwd", not_markdown: "md.error.not_markdown", not_supported: "md.error.not_supported", not_text: "md.error.not_text", read_only: "md.error.read_only", too_large: "md.error.too_large", no_such_file: "md.error.no_such_file", not_utf8: "md.error.not_text", io: "md.error.io", not_file: "md.error.io", line_too_long: "md.error.too_large" } as const;
    const code = value.split(/[\s:]+/).at(-1) ?? "";
    return t(keys[code as keyof typeof keys] ?? "md.error.unknown");
  }

  async function load(next = path) {
    error = "";
    file = null; text = original = ""; conflict = null; question = null; menu = false;
    if (fileKind(next) === "code" && mode !== "read") { mode = "read"; onmode(false); }
    const r = await call("md.read", { pane, path: next }).catch((e) => ({ error: String(e) }));
    if (r.error) { error = r.error; mode = "read"; onmode(false); return; }
    file = r; text = original = r.text; conflict = null;
    if (r.kind === "code" && mode !== "read") { mode = "read"; onmode(false); }
  }
  async function save() {
    if (isCode || !file || !dirty) return true;
    if (conflict) return false;
    const r = await call("md.write", { pane, path: file.path, hash: file.hash, text }).catch((e) => ({ error: String(e) }));
    if (r.error) { error = r.error; return false; }
    if (r.conflict) { conflict = r; compare = true; return false; }
    file = { ...file, hash: r.hash, text, modified: Math.floor(Date.now() / 1000) }; original = text;
    return true;
  }
  async function overwrite() {
    if (!conflict) return;
    const r = await call("md.write", { pane, path: file.path, hash: conflict.hash, text }).catch((e) => ({ error: String(e) }));
    if (r.error) { error = r.error; return; }
    if (r.conflict) { conflict = r; compare = true; return; }
    file = { ...file, hash: r.hash, modified: Math.floor(Date.now() / 1000) }; original = text; conflict = null;
  }
  function keepAgent() {
    if (!conflict) return;
    text = original = conflict.text;
    file = { ...file, hash: conflict.hash, modified: conflict.modified };
    conflict = null;
  }
  function discard() { text = original; conflict = null; }
  function handleMarkdownClick(e: MouseEvent) {
    const a = (e.target as HTMLElement).closest<HTMLAnchorElement>("[data-md-link]");
    if (!a) return;
    e.preventDefault();
    const href = a.dataset.mdLink ?? "";
    if (/^(https?:\/\/|mailto:)/i.test(href)) invoke("open_url", { url: href });
    else {
      const target = markdownTarget(href, file.path);
      if (target) onopen(target);
    }
  }
  function leave() {
    if (dirty) { question = "close"; return; }
    onclose();
  }
  function toRead() {
    if (dirty) { question = "read"; return; }
    mode = "read";
    onmode(false);
  }
  function confirmLeave(saveFirst: boolean) {
    const next = question;
    question = null;
    if (saveFirst) {
      save().then(() => { if (!dirty && !conflict) next === "read" ? (mode = "read") : onclose(); });
    } else if (next === "read") { discard(); mode = "read"; onmode(false); }
    else onclose();
  }
  function cursor() {
    if (!editor) return;
    const before = text.slice(0, editor.selectionStart).split("\n");
    selection = { line: before.length, col: before.at(-1)!.length + 1 };
  }
  function keydown(e: KeyboardEvent) {
    if (!isCode && (e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "s") { e.preventDefault(); save(); }
    else if (e.key === "Escape" && menu) menu = false;
  }

  onMount(() => {
    const timer = setInterval(async () => {
      if (!file || mode !== "read" || dirty) return;
      const r = await call("md.read", { pane, path: file.path }).catch(() => null);
      if (r && !r.error && file && r.path === file.path && r.hash !== file.hash) { file = r; text = original = r.text; }
    }, 2000);
    return () => clearInterval(timer);
  });

  $effect(() => ondirty(dirty));

  $effect(() => { load(path); });
</script>

<svelte:window onkeydown={keydown} />
<aside class="md-panel" style:width="{width}px" aria-label={isCode ? t("md.codeTitle") : t("md.title")}>
  <header>
    <div class="file">
      <b><span class="filename">{title}</span>{#if !isCode && dirty}<span class="dirty"> ● {t("md.unsaved")}</span>{/if}</b>
      <small>{#if file}{file.display_path ?? file.path}{#if isCode} · {t("md.readOnly")}{/if} · {t("md.changed", { time: hm(file.modified ?? 0) })}{:else}{path}{/if}</small>
    </div>
    <div class="controls">
      {#if !isCode}
        <span class="seg"><button class:active={mode === "read"} onclick={toRead}>{t("md.read")}</button><button class:active={mode === "edit"} onclick={() => (mode = "edit", onmode(true))}>{t("md.edit")}</button></span>
        {#if mode === "edit"}<button onclick={discard}>{t("md.cancelEdits")}</button><button class="save" onclick={save}>{t("md.save")} {keyText("Cmd+S")}</button>{/if}
      {:else if onsend}
        <!-- FR-119 pen 101: hand this file to the pane's agent; the syntax switch moved to the footer -->
        <button onclick={onsend}>➤ {t("md.send")}</button>
      {/if}
      <button aria-label={t("md.menu")} onclick={() => (menu = !menu)}>⋯</button><button aria-label={t("common.close")} onclick={leave}>×</button>
    </div>
  </header>
  {#if menu && file}
    <nav class="menu">
      <button onclick={() => invoke("copy_text", { text: file.path })}>{t("md.copyPath")}</button>
      <button onclick={() => invoke("md_file_action", { action: "reveal", path: file.path })}>{t("md.finder")}</button>
      <button onclick={() => invoke("md_file_action", { action: "text", path: file.path })}>{t("md.textEditor")}</button>
      {#if !isCode}<button onclick={() => (menu = false, onraw())}>{t("md.raw")} <span class="key">{keyText("Cmd+Shift+M")}</span></button>{/if}
    </nav>
  {/if}
  {#if error}<p class="error" role="alert">{friendlyError(error)}</p>{/if}
  {#if isCode}
    {#if file}
      <div class="code-view">
        <div class="code-nums" aria-hidden="true">{#each codeLines as _, i}<span>{i + 1}</span>{/each}</div>
        <pre class="code-src">{#if highlighted}{#each codeLines as line, li}{#if li > 0}{"\n"}{/if}{#each highlighted[li] ?? [] as sp}{#if sp.cls}<span class="hl-{sp.cls}">{line.slice(sp.start, sp.end)}</span>{:else}{line.slice(sp.start, sp.end)}{/if}{/each}{/each}{:else}{text}{/if}</pre>
      </div>
    {/if}
  {:else if conflict}
    <section class="conflict" role="alert">
      <div class="chead"><span><b>{t("md.conflictHead", { time: hm(conflict.modified) })}</b><small>{t("md.conflictSub")}</small></span>
        <div class="actions"><button onclick={keepAgent}>{t("md.useAgent")}</button><button onclick={overwrite}>{t("md.overwrite")}</button></div></div>
      {#if compare}<div class="compare"><b>{t("md.yours")}</b><b>{t("md.agentSide")}</b>
        <pre>{#each [...localDiff.changed] as i}<span class="userchange">{i + 1}: {localDiff.lines[i] || " "}</span>{:else}<span>{t("md.noChanges")}</span>{/each}</pre>
        <pre>{#each [...agentDiff.changed] as i}<span class="agentchange">{i + 1}: {agentDiff.lines[i] || " "}</span>{:else}<span>{t("md.noChanges")}</span>{/each}</pre>
      </div>{/if}
    </section>
  {:else if mode === "read"}
    {#if raw}<pre class="raw">{text}</pre>{:else}
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <article class="md-body" onclick={handleMarkdownClick}>{@html renderMarkdown(text)}</article>{/if}
  {:else}
    <div class="editor">
      <div class="source"><div class="nums" style:transform="translateY(-{lineScroll}px)">{#each lines as _, i}<span>{i + 1}</span>{/each}</div><textarea bind:this={editor} bind:value={text} oninput={cursor} onselect={cursor} onkeyup={cursor} onscroll={() => editor && (lineScroll = editor.scrollTop)} spellcheck="false" aria-label={t("md.edit")}></textarea></div>
      <!-- svelte-ignore a11y_click_events_have_key_events -->
      <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
      <article class="md-body preview" onclick={handleMarkdownClick}>{@html renderMarkdown(text)}</article>
    </div>
  {/if}
  <footer>{#if isCode}<span>{tn("md.lines", codeLines.length)} · {t("md.codeFooter")}</span>{#if canHighlight}<label class="fhint sw"><span>{t("md.syntax")}</span><input type="checkbox" role="switch" checked={syntaxColor} onchange={toggleSyntax} /></label>{/if}{:else if mode === "edit"}{t("md.position", selection)} · {words} {t("md.words")} · UTF-8 · LF{:else}<span>{words} {t("md.words")}</span><span class="fhint">{t("md.cmdClick")}</span>{/if}</footer>
  {#if !isCode && question}<div class="ask" role="alertdialog"><b>{t("md.leaveAsk")}</b><div class="actions"><button onclick={() => (question = null)}>{t("common.cancel")}</button><button onclick={() => confirmLeave(false)}>{t("md.discard")}</button><button class="save" onclick={() => confirmLeave(true)}>{t("md.save")}</button></div></div>{/if}
  {#if !isCode && switchAsk}<div class="ask switch-ask" role="alertdialog"><b>{t("md.leaveAsk")}</b><div class="actions"><button onclick={() => onswitch("cancel", save, discard)}>{t("common.cancel")}</button><button onclick={() => onswitch("discard", save, discard)}>{t("md.discard")}</button><button class="save" onclick={() => onswitch("save", save, discard)}>{t("md.save")}</button></div></div>{/if}
</aside>

<style>
  .md-panel{position:fixed;inset:0 0 0 auto;z-index:5;display:flex;flex-direction:column;background:var(--bg);color:var(--fg);border-left:1px solid var(--line);box-shadow:-8px 0 24px #0002;min-width:360px;font:13px system-ui,sans-serif}
  header{display:flex;align-items:center;gap:10px;justify-content:space-between;padding:10px 12px;border-bottom:1px solid var(--line);min-height:48px}.file{min-width:0;display:grid;gap:3px}.file b{white-space:nowrap;overflow:hidden;text-overflow:ellipsis}.file small{color:var(--muted);white-space:nowrap;overflow:hidden;text-overflow:ellipsis}.dirty{color:var(--tx-amber)}.controls,.actions{display:flex;align-items:center;gap:6px;flex-shrink:0}button{background:var(--bg);color:var(--fg);border:1px solid var(--line);border-radius:6px;padding:6px 9px;cursor:pointer;font:inherit;font-size:12px}.active,.save{background:var(--pri-bg);color:var(--pri-fg)}.menu{position:absolute;right:48px;top:46px;z-index:2;display:grid;background:var(--bg);border:1px solid var(--line);box-shadow:0 4px 14px #0004}.menu button{text-align:left;border:0;border-radius:0}.editor{flex:1;min-height:0;display:grid;grid-template-columns:1fr 1fr}.source{display:flex;min-width:0;overflow:hidden;border-right:1px solid var(--line);background:color-mix(in srgb,var(--bg) 92%,#777)}.nums{width:42px;overflow:hidden;display:flex;flex-direction:column;align-items:flex-end;padding:10px 8px;color:var(--muted);font:13px/1.65 ui-monospace,monospace}.source textarea{resize:none;flex:1;min-width:0;padding:10px;border:0;outline:0;color:var(--fg);background:transparent;font:13px/1.65 ui-monospace,monospace;white-space:pre;overflow:auto}.md-body{flex:1;min-height:0;overflow:auto;padding:20px 24px;line-height:1.6}.preview{border-left:1px solid var(--line)}.md-body :global(h1),.md-body :global(h2){border-bottom:1px solid var(--line);padding-bottom:8px}.md-body :global(pre){overflow:auto;background:color-mix(in srgb,var(--bg) 88%,#777);padding:12px;border:1px solid var(--line);border-radius:6px}.md-body :global(code){font-family:ui-monospace,monospace}.md-body :global(table){border-collapse:collapse}.md-body :global(td),.md-body :global(th){border:1px solid var(--line);padding:6px 10px}.md-body :global(blockquote){border-left:3px solid var(--accent);padding-left:12px;color:var(--muted)}.md-body :global(a){color:var(--tx-blue)}footer{padding:8px 12px;border-top:1px solid var(--line);color:var(--muted);font-size:11px}.conflict,.ask{padding:14px;background:color-mix(in srgb,var(--tx-amber) 12%,var(--bg));border-bottom:1px solid var(--line)}.compare{display:grid;grid-template-columns:1fr 1fr;gap:8px;max-height:55vh;overflow:auto;margin:10px 0}.compare pre{margin:0;white-space:pre-wrap;overflow-wrap:anywhere;font:12px/1.6 ui-monospace,monospace}.compare span{display:block}.userchange{background:var(--diff-add-bg);color:var(--fg)}.agentchange{background:var(--diff-del-bg);color:var(--fg)}.error{padding:12px;color:var(--tx-amber)}
  .md-body :global(blockquote){background:color-mix(in srgb,var(--line) 20%,transparent);padding:8px 12px;border-radius:0 6px 6px 0}
  .md-body :global(.task-item){list-style:none;margin-left:-1.2em}.md-body :global(.task-item input){margin-right:8px;accent-color:var(--accent)}
  .file b{display:flex;align-items:center;gap:6px;min-width:0;white-space:nowrap}.filename{overflow:hidden;text-overflow:ellipsis}.dirty,.ro-chip{flex:none}
  .ro-chip{padding:1px 8px;border-radius:999px;font-size:11px;font-weight:600;border:1px solid var(--tx-blue);color:var(--tx-blue)}
  .hl-chip{padding:3px 10px;border-radius:999px;font-size:11px;color:var(--muted);background:var(--card)}
  .hl-chip[aria-pressed="true"]{color:var(--fg)}
  .code-view{flex:1;min-height:0;overflow:auto;display:grid;grid-template-columns:max-content 1fr;grid-template-rows:minmax(100%,auto);background:var(--card);font:12.5px/1.6 ui-monospace,"SF Mono",Menlo,monospace}
  .code-nums{position:sticky;left:0;z-index:1;display:flex;flex-direction:column;align-items:flex-end;min-width:44px;padding:12px 10px 12px 14px;color:var(--muted);border-right:1px solid var(--line);background:var(--card);user-select:none;-webkit-user-select:none}
  .code-src{margin:0;padding:12px 14px;font:inherit;white-space:pre;min-width:max-content}
  .hl-kw{color:var(--tx-purple)}.hl-ty{color:var(--tx-blue)}.hl-str{color:var(--tx-green)}.hl-num{color:var(--tx-amber)}.hl-cmt{color:var(--muted)}.hl-key{color:var(--tx-blue)}.hl-lit{color:var(--tx-claude)}
  footer{margin-top:auto}
  .raw{flex:1;overflow:auto;white-space:pre-wrap;padding:20px;font:13px/1.6 ui-monospace,monospace}
  /* FR-119 pen 99/100: segmented Read/Edit, conflict banner with its choices on the right, read footer with word count */
  .seg{display:flex;padding:2px;border:1px solid var(--line);border-radius:7px;background:var(--card)}.seg button{border:0;background:transparent;color:var(--muted)}.seg button.active{background:var(--fg);color:var(--bg)}
  .chead{display:flex;align-items:center;gap:12px;justify-content:space-between}.chead>span{display:grid;gap:2px}.chead small{color:var(--muted)}
  .compare{gap:0;border:1px solid var(--line);border-radius:6px;background:var(--bg)}.compare>b{padding:8px 12px;border-bottom:1px solid var(--line)}.compare pre{padding:8px 12px}
  footer:has(.fhint){display:flex;justify-content:space-between}
  .sw{display:flex;align-items:center;gap:8px;cursor:pointer}.sw input{appearance:none;width:30px;height:18px;margin:0;border-radius:999px;background:var(--line);position:relative;cursor:pointer}.sw input::after{content:"";position:absolute;top:2px;left:2px;width:14px;height:14px;border-radius:50%;background:var(--fg);transition:left .15s}.sw input:checked{background:var(--accent)}.sw input:checked::after{left:14px}
  .nums{height:100%}:global(.md-dot){color:var(--tx-amber);font-size:10px}
</style>
