<script lang="ts">
  /// FR-126 Panel Folder (TECH 71.3, pen 102): read-only list of the focused pane's folder, on this Mac or a host.
  /// The daemon (`dir.list`) decides what's inside the roots and what's secret; this only shows it.
  import { invoke } from "@tauri-apps/api/core";
  import { onMount, untrack } from "svelte";
  import ContextMenu, { type MenuAt, type MItem } from "./ContextMenu.svelte";
  import Icon from "./Icon.svelte";
  import { i18n, t, tn } from "./i18n/state.svelte";
  import { ago, crumbs, join, size } from "./folder";

  const FOLLOW_KEY = "gembala.folder.follow";
  const HIDDEN_KEY = "gembala.folder.hidden";
  let { pane, host = null, cwd = "", dir = null, width = 600, onnav, onopen, onsend, onclose }: {
    pane: number; host?: string | null; cwd?: string; dir?: string | null; width?: number;
    onnav: (dir: string | null) => void; onopen: (path: string) => void; onsend: (path: string) => void; onclose: () => void;
  } = $props();

  // ponytail: in localStorage (every window shares it), not per window in the layout as TECH 71.3 says; move it when
  // a second window needs its own
  const flag = (k: string, fallback: boolean) => { try { const v = localStorage.getItem(k); return v === null ? fallback : v === "1"; } catch { return fallback; } };
  const keep = (k: string, v: boolean) => { try { localStorage.setItem(k, v ? "1" : "0"); } catch {} return v; };
  let follow = $state(flag(FOLLOW_KEY, true));
  let hidden = $state(flag(HIDDEN_KEY, false));

  let list = $state<any>(null);
  let error = $state("");
  let menu = $state<MenuAt | null>(null);
  let now = $state(Date.now() / 1000);
  let trail = $derived(list ? crumbs(list.path, list.display_path ?? "") : []);

  function friendly(e: string) {
    const code = e.split(/[\s:]+/).at(-1) ?? "";
    const keys = { outside_cwd: "folder.error.outside", no_such_file: "folder.error.gone", not_dir: "folder.error.gone", host_not_connected: "folder.error.host" } as const;
    return t(keys[code as keyof typeof keys] ?? "folder.error.unknown");
  }

  let seq = 0;
  async function load() {
    const n = ++seq;
    const r = await invoke<any>("daemon_call", { method: "dir.list", params: { pane, ...(dir ? { path: dir } : {}), hidden } }).catch((e) => ({ error: String(e) }));
    if (n !== seq) return; // a newer load (cd, click) already started
    now = Date.now() / 1000;
    if (r.error) { error = r.error; return; } // the last list stays, dimmed, like a host that dropped (mockup FR-115 4)
    error = ""; list = r;
  }

  // reload on pane, folder, and the hidden switch; while following, on the terminal's cd (no polling, TECH 71.3)
  $effect(() => { void [pane, dir, hidden]; load(); });
  let lastCwd = untrack(() => cwd); // the folder at open; the effect below reacts to the next cd
  $effect(() => {
    if (cwd === lastCwd) return;
    lastCwd = cwd;
    if (follow) dir ? onnav(null) : load();
  });
  onMount(() => { const tick = setInterval(() => (now = Date.now() / 1000), 60_000); return () => clearInterval(tick); });

  function enter(e: any) {
    if (e.blocked || !list) return;
    const p = join(list.path, e.name);
    if (e.kind === "dir") onnav(p);
    else if (e.open) onopen(p);
  }
  function actions(path: string): MItem[] {
    return [[t("folder.send"), () => onsend(path), true, undefined, { icon: "send" }], [t("md.copyPath"), () => void invoke("copy_text", { text: path }), true, undefined, { icon: "copy" }]];
  }
  function rowMenu(ev: MouseEvent, path: string) {
    ev.preventDefault();
    ev.stopPropagation();
    const r = (ev.currentTarget as HTMLElement).getBoundingClientRect();
    menu = { x: ev.type === "contextmenu" ? ev.clientX : r.left, y: ev.type === "contextmenu" ? ev.clientY : r.bottom + 4, items: actions(path) };
  }
</script>

<aside class="folder" style:width="{width}px" aria-label={t("folder.title")}>
  <header>
    <Icon name="folder" size={15} />
    <b>{t("folder.title")}</b>
    {#if host}<span class="host"><Icon name="server" size={11} />{host}</span>{/if}
    <span class="grow"></span>
    {#if list}<button class="icon" aria-label={t("folder.menu")} title={t("folder.menu")} onclick={(e) => rowMenu(e, list.path)}><Icon name="dots" size={15} /></button>{/if}
    <button class="icon" aria-label={t("common.close")} onclick={onclose}><Icon name="x" size={15} /></button>
  </header>
  <nav class="trail" aria-label={t("folder.path")}>
    {#each trail as c, i}
      {#if i}<span class="sep"><Icon name="right" size={11} /></span>{/if}
      {#if i === trail.length - 1}<b>{c.name}</b>{:else}<button onclick={() => onnav(c.path)}>{c.name}</button>{/if}
    {/each}
    <span class="grow"></span>
    <button class="icon" aria-label={t("folder.reload")} title={t("folder.reload")} onclick={load}><Icon name="refresh" size={14} /></button>
  </nav>
  {#if error}<p class="note" role="alert">{friendly(error)}</p>{/if}
  {#if list?.truncated}<p class="note">{t("folder.truncated", { n: list.entries.length })}</p>{/if}
  <ul class="rows" class:stale={!!error} aria-label={t("folder.title")}>
    {#each list?.entries ?? [] as e (e.name)}
      {@const path = list ? join(list.path, e.name) : e.name}
      <li class:blocked={e.blocked} oncontextmenu={(ev) => rowMenu(ev, path)}>
        <button class="name" disabled={e.blocked || (e.kind !== "dir" && !e.open)} title={e.blocked ? t("folder.blockedTip") : path} onclick={() => enter(e)}>
          <Icon name={e.blocked ? "lock" : e.kind === "dir" ? "folder" : "file"} size={14} />
          <span class="label">{e.name}</span>
        </button>
        <span class="why">{e.blocked ? t("folder.blocked") : ""}</span>
        <span class="num">{e.kind === "dir" ? (e.count >= 999 ? "999+" : tn("folder.items", e.count)) : size(e.size, i18n.lang)}</span>
        <span class="num when">{ago(e.modified, now, i18n.lang)}</span>
      </li>
    {:else}
      {#if list}<li class="empty">{t("folder.empty")}</li>{/if}
    {/each}
  </ul>
  <footer>
    <label><span>{t("folder.follow")}</span><input type="checkbox" role="switch" checked={follow} onchange={(e) => { follow = keep(FOLLOW_KEY, e.currentTarget.checked); if (follow && dir) onnav(null); }} /></label>
    <label><span>{t("folder.hidden")}</span><input type="checkbox" role="switch" checked={hidden} onchange={(e) => (hidden = keep(HIDDEN_KEY, e.currentTarget.checked))} /></label>
    <small>{t("folder.readOnly")}</small>
  </footer>
</aside>
<ContextMenu bind:menu />

<style>
  .folder{position:fixed;inset:0 0 0 auto;z-index:5;display:flex;flex-direction:column;background:var(--bg);color:var(--fg);border-left:1px solid var(--line);box-shadow:-8px 0 24px #0002;min-width:360px;font:13px system-ui,sans-serif}
  header,.trail{display:flex;align-items:center;gap:8px;padding:0 12px;border-bottom:1px solid var(--line)}
  header{min-height:46px}
  header b{font-size:14px}
  .trail{min-height:38px;gap:6px;color:var(--muted)}
  .grow{flex:1}
  button{background:none;color:inherit;border:0;font:inherit;cursor:pointer;padding:0}
  .host{display:inline-flex;align-items:center;gap:4px;padding:2px 7px;border-radius:5px;font:11px ui-monospace,monospace;color:var(--muted);background:var(--card);border:1px solid var(--line)}
  .icon{display:grid;place-items:center;width:26px;height:26px;border-radius:6px;color:var(--muted)}
  .icon:hover{color:var(--fg);background:var(--card)}
  .trail button{color:var(--muted)}.trail button:hover{color:var(--fg)}.trail b{color:var(--fg);font-weight:600}
  .sep{color:var(--muted);opacity:.7}
  .note{margin:0;padding:8px 12px;border-bottom:1px solid var(--line);color:var(--tx-amber)}
  .rows{flex:1;min-height:0;overflow:auto;margin:0;padding:0;list-style:none}
  .rows.stale{opacity:.6}
  li{display:grid;grid-template-columns:minmax(0,1fr) auto 70px 84px;align-items:center;column-gap:12px;padding:0 14px;min-height:34px}
  li:hover:not(.empty){background:var(--card)}
  .name{display:flex;align-items:center;gap:10px;min-width:0;text-align:left;height:34px;color:var(--fg)}
  .name :global(svg){color:var(--muted)}
  .name:disabled{cursor:default}
  .label{overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
  .blocked .label{color:var(--muted)}
  .why{color:var(--muted);font-size:12px;white-space:nowrap}
  .num{text-align:right;color:var(--muted);font-size:12px;font-variant-numeric:tabular-nums;white-space:nowrap}
  .empty{display:block;padding:16px 14px;color:var(--muted)}
  footer{display:grid;gap:10px;padding:14px;border-top:1px solid var(--line)}
  footer label{display:flex;align-items:center;justify-content:space-between;gap:12px;cursor:pointer}
  footer small{color:var(--muted);font-size:12px}
  input[role="switch"]{flex:none;width:34px;height:20px;margin:0;border:0;border-radius:999px;background-color:var(--line);background-image:radial-gradient(circle 7px,#fff 99%,transparent 100%);background-repeat:no-repeat;background-position:3px center;background-size:14px 14px;appearance:none;cursor:pointer}
  input[role="switch"]:checked{background-color:var(--accent);background-position:right 3px center}
  input[role="switch"]:focus-visible,button:focus-visible{outline:2px solid var(--accent);outline-offset:1px}
</style>
