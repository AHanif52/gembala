<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { render } from "./md";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { cancel, Format, requestPermissions, scan } from "@tauri-apps/plugin-barcode-scanner";
  import { version } from "../package.json"; // the app version (ci.yml keeps it equal to tauri.conf.json); no IPC permission
  import Icon from "./Icon.svelte";
  import PaneView from "./PaneView.svelte";
  import { call, cancelPair, confirm, forget, lastSeen, net, open, pair, phoneName, start, type Pane } from "./net.svelte";
  import { ago, clock, err, id as indo, t } from "./text";
  import { setTheme, theme, type Theme } from "./theme";
  import { answer, confirm as unlock, confirmIfLocked, hasLock } from "./answer";
  import { AFTER, due } from "./lock";
  import { quickOf } from "./quick";
  import { closeOnBack } from "./back";
  import { gbTotal, gbUsed, loadOf, mb, parts, upFor, type Load, type MachineStats } from "./mesin";

  // the hash is the route, so Android's back button (webview history) walks the screens
  let route = $state(location.hash.slice(1));
  let now = $state(Date.now());
  let toast = $state("");
  let link = $state("");
  let scanning = $state(false);
  let dialing = $state(false);
  let sure = $state(false);
  let timer = 0;

  const go = (r: string, swap = false) => (swap ? location.replace(`#${r}`) : (location.hash = r));
  const say = (s: string) => ((toast = s), clearTimeout(timer), (timer = setTimeout(() => (toast = ""), 3500) as unknown as number));

  onMount(() => {
    start();
    addEventListener("hashchange", () => ((route = location.hash.slice(1)), (sure = false)));
    const i = setInterval(() => (now = Date.now()), 1000);
    return () => clearInterval(i);
  });

  const st = $derived(net.state);
  const cur = $derived(net.machines.find((m) => m.id === net.cur));
  // TECH 79.8, pen A308: notices made on this phone. Off until the user turns them on.
  type Notify = { on: boolean; machines: string[]; kinds: string[]; hide: boolean; allowed: boolean };
  let nt = $state<Notify | null>(null);
  const readNotify = () => void invoke<Notify>("notify_get").then((v) => (nt = v), () => (nt = null));
  $effect(() => {
    if (route !== "settings") return;
    readNotify();
    // back from the system's permission question, or from the phone's settings
    window.addEventListener("focus", readNotify);
    document.addEventListener("visibilitychange", readNotify);
    return () => (window.removeEventListener("focus", readNotify), document.removeEventListener("visibilitychange", readNotify));
  });
  // TECH 85.2, pen A325: too long in the background, or closed there, and the phone's lock comes first. Only the view is
  // covered: the connection goes on, and a half-written message is still there.
  const away = () => +(localStorage.getItem("away") ?? 0);
  let after = $state(((n) => (AFTER.includes(n) ? n : 5))(+(localStorage.getItem("lock_after") ?? 5)));
  let secure = $state<boolean | null>(null);
  let locked = $state(due(away(), untrack(() => after), Date.now()));
  let asking = $state(false);
  const setAfter = (n: number) => ((after = n), localStorage.setItem("lock_after", String(n)));
  $effect(() => {
    const look = () => void hasLock().then((v) => ((secure = v), v === false && (locked = false)));
    const turn = () => {
      // while locked the time stays, so closing the app does not open it
      if (document.hidden) return void (locked || localStorage.setItem("away", String(Date.now())));
      if (due(away(), untrack(() => after), Date.now())) locked = true;
      else if (!untrack(() => locked)) localStorage.removeItem("away");
      look();
    };
    turn();
    document.addEventListener("visibilitychange", turn);
    return () => document.removeEventListener("visibilitychange", turn);
  });
  async function openUp() {
    if (asking) return;
    asking = true;
    try {
      await unlock(t("lock.why"));
      localStorage.removeItem("away");
      locked = false;
    } catch (e) {
      // the lock was taken off this phone meanwhile: nothing left to ask for
      if ((await hasLock()) === false) localStorage.removeItem("away"), (locked = false);
      else if ((e as Error).message !== "not_you") say(err(e));
    } finally {
      asking = false;
    }
  }
  // a tapped notice opens its pane, on its machine
  const tapped = () =>
    void invoke<string | null>("notify_take").then(async (v) => {
      const [m, pane] = v?.split(":") ?? [];
      if (!m || !net.machines.some((x) => x.id === m)) return;
      if (m !== net.cur) await open(m);
      go(`pane/${pane}/chat`);
    }, () => {});
  $effect(() => {
    tapped();
    window.addEventListener("focus", tapped);
    document.addEventListener("visibilitychange", tapped);
    return () => (window.removeEventListener("focus", tapped), document.removeEventListener("visibilitychange", tapped));
  });
  const setNotify = (patch: Partial<Notify>) => invoke<Notify>("notify_set", { cfg: { ...nt, ...patch, lang: indo ? "id" : "en" } }).then((v) => (nt = v), (e) => say(err(e)));
  const flip = (list: string[], k: string) => (list.includes(k) ? list.filter((x) => x !== k) : [...list, k]);

  // TECH 79.7: machines the computer added for this phone
  $effect(() => {
    if (net.added.length) say(t("m.added", { m: net.added.join(", ") })), (net.added = []);
  });
  // TECH 79.9: while the machine is out of reach, ask the system each retry tick whether this phone is on a VPN at all
  let vpn = $state("unknown");
  $effect(() => {
    if (!net.up && net.retry) void invoke<string>("vpn").then((v) => (vpn = v), () => (vpn = "unknown"));
  });
  const openTailscale = () => invoke<boolean>("open_tailscale").catch(() => false).then((ok) => void (ok || openUrl("https://play.google.com/store/apps/details?id=com.tailscale.ipn").catch(() => {})));
  const part = $derived(route.split("/"));
  const pane = $derived(part[0] === "pane" ? st?.panes.find((p) => p.id === +part[1]) : undefined);
  const ORDER = ["blocked", "working", "done", "idle"];
  const rank = (p: Pane) => (ORDER.includes(p.status) ? p.status : p.status === "unknown" ? "working" : "idle");
  const need = $derived((st?.panes ?? []).filter((p) => p.status === "blocked").sort((a, b) => a.at - b.at));
  const groups = $derived.by(() => {
    const g = new Map<string, Pane[]>();
    for (const p of st?.panes ?? []) if (p.status !== "blocked") g.set(p.ws, [...(g.get(p.ws) ?? []), p]);
    return [...g].map(([ws, panes]) => ({ name: st?.names[ws] ?? "", panes }));
  });
  /** who uses the machine's RAM now, for the new-chat screen (pen A314) */
  const awake = $derived((st?.panes ?? []).filter((p) => p.agent && p.status !== "asleep").slice(0, 3).map((p) => p.title || p.name).join(", "));
  const count = (k: string) => (st?.panes ?? []).filter((p) => rank(p) === k).length;
  const adding = $derived(route === "add" || (net.ready && !net.machines.length));

  async function dial(url: string) {
    dialing = true;
    await pair(url.trim());
    dialing = false;
    if (net.words) link = "";
  }
  async function look() {
    net.pairErr = "";
    try {
      if ((await requestPermissions()) !== "granted") return say(t("err.no_camera"));
      scanning = true;
      document.documentElement.classList.add("scan");
      const r = await scan({ windowed: true, formats: [Format.QRCode] });
      done();
      await dial(r.content);
    } catch (e) {
      // allowed, and still no picture: not the permission's fault, so don't send the user to it
      if (scanning) say(t("err.camera", { e: err(e) }));
      done();
    }
  }
  function done() {
    scanning = false;
    document.documentElement.classList.remove("scan");
  }
  // a fresh pairing lands on the list
  let was = 0;
  $effect(() => {
    if (net.machines.length > was && was + 1 === net.machines.length && route === "add") go("", true);
    was = net.machines.length;
  });

  // pen 150, 167, 176: the machine's load, read every 3 s while a Mesin screen is open; pen A131: every 10 s on the home
  // screen, for the CPU under the title
  let stat = $state<{ m: string; s: MachineStats; l: Load } | null>(null);
  let statErr = $state("");
  $effect(() => {
    const m = net.cur;
    const home = route === "";
    if ((!home && route !== "machines" && route !== "machine") || !net.up) return;
    let prev: MachineStats | null = null;
    let live = true;
    const read = () =>
      call("stats").then(
        (s: MachineStats) => live && ((stat = { m, s, l: loadOf(prev, s) }), (prev = s), (statErr = "")),
        (e) => live && (statErr = e instanceof Error ? e.message : String(e)),
      );
    read();
    // CPU needs two readings: the second comes soon, not a whole interval later
    const j = setTimeout(read, 1500);
    const i = setInterval(read, home ? 10000 : 3000);
    return () => ((live = false), clearTimeout(j), clearInterval(i));
  });
  const mine = $derived(stat?.m === net.cur ? stat : null);
  const ram = $derived(mine && parts(mine.l));
  const cpu = $derived(mine?.l.cpu == null ? "…" : `${Math.round(mine.l.cpu)}%`);
  const up = $derived(mine?.s.uptime == null ? null : upFor(mine.s.uptime * 1000));
  const lang = indo ? "id-ID" : "en";
  // pen A150 "terakhir nyambung 28 Des": the clock today, the date before
  const day = (ms: number) => new Date(ms).toDateString() === new Date().toDateString() ? clock(ms / 1000) : new Date(ms).toLocaleDateString(lang, { day: "numeric", month: "short" });
  // pen 166 "Tampilan"
  let shade = $state<Theme>(theme());
  let looking = $state(false);
  $effect(() => {
    if (looking) return closeOnBack(() => (looking = false));
  });
  const THEMES: [Theme, string][] = [["", "set.follow"], ["dark", "set.dark"], ["light", "set.light"]];

  // "Obrolan baru" (A168)
  type Room = { running: number; suggested: number; max: number };
  let opts = $state<{ workspaces: { id: string; name: string; root?: string; default?: boolean }[]; agents: { id: string; name: string; permission: string }[]; room?: Room } | null>(null);
  // TECH 79.15, pen 313/314: the machine refused for RAM. The message stays in the box; this row says who holds the memory.
  type Full = { total?: number; available?: number; panes?: { name: string; rss: number }[]; limit?: number };
  let full = $state<Full | null>(null);
  // picking another machine to take the message to
  let moving = $state(false);
  $effect(() => {
    if (route !== "machines") moving = false;
    if (route !== "new" && part[0] !== "sleep") full = null;
  });
  const refused = (e: unknown) => {
    const x = e as Error & { detail?: { ram?: Full; limit?: number } };
    // TECH 85.3, pen 327: as many agents from phones as this machine takes
    if (x?.message === "phone_limit") return void (full = { limit: x.detail?.limit ?? 4 });
    if (!x?.message?.startsWith("ram_")) return say(err(e));
    full = x.detail?.ram ?? {};
  };
  let ws = $state("");
  let agent = $state("");
  let first = $state("");
  let starting = $state(false);
  $effect(() => {
    if (route !== "new" || !net.up) return;
    call("options").then((o) => {
      opts = o;
      if (!o.workspaces.some((w: any) => w.id === ws)) ws = o.workspaces[0]?.id ?? "";
      if (!o.agents.some((a: any) => a.id === agent)) agent = o.agents[0]?.id ?? "";
    }).catch((e) => say(err(e)));
  });
  // pen A131: a plain permission is answered on the card (quick.ts says which), behind the same lock as in the pane
  let answering = $state(0);
  async function quick(p: Pane, key: string) {
    if (answering) return;
    answering = p.id;
    try {
      say(t(`ask.${await answer(p, key, st?.machine ?? "")}`));
    } catch (e) {
      say(err(e));
    } finally {
      answering = 0;
    }
  }

  // pen 174: a pane asleep on a host wakes with the first message
  const sleeper = $derived(part[0] === "sleep" ? st?.panes.find((p) => p.status === "asleep" && p.key === part[1]) : undefined);
  let said = $state<{ who: string; text: string }[]>([]);
  const asleep = $derived(net.up ? sleeper?.key : undefined);
  $effect(() => {
    const key = asleep;
    said = [];
    // a machine on an older Gembala has no such answer: the card alone stays
    if (key) call("chat", { key }).then((r) => key === asleep && (said = r)).catch(() => {});
  });
  async function wake() {
    if (starting || !first.trim() || !sleeper) return;
    starting = true;
    try {
      await confirmIfLocked(t("new.lock", { m: st?.machine ?? "" }));
      const r = await call("wake", { key: sleeper.key, text: first.trim() });
      first = "";
      full = null;
      go(`pane/${r.pane}/chat`, true);
    } catch (e) {
      refused(e);
    } finally {
      starting = false;
    }
  }
  async function begin() {
    if (starting || !first.trim()) return;
    starting = true;
    try {
      await confirmIfLocked(t("new.lock", { m: st?.machine ?? "" }));
      const r = await call("start", { ws, agent, text: first.trim() });
      first = "";
      full = null;
      go(`pane/${r.pane}/chat`, true);
    } catch (e) {
      refused(e);
    } finally {
      starting = false;
    }
  }
  const ICON: Record<string, string> = { claude: "✳", codex: "◎", omp: "π", opencode: "▣", gemini: "✦", agy: "△", commandcode: "⌘" };
</script>

{#snippet ramrow(move: string)}
  {#if full}
    <div class="card pad stack gap ramfull" role="alert">
      {#if full.limit}
        <b>{t("lim.title")}</b>
        <span class="mute">{t("lim.sub", { n: full.limit })} {t("ram.kept")}</span>
        <button class="btn" onclick={() => go("")}>{t("lim.see")}</button>
      {:else}
      <b>{t("ram.title")}</b>
      <span class="mute">{full.total ? t("ram.used", { u: gbUsed(full.total - (full.available ?? 0), lang), t: gbTotal(full.total) }) + " " : ""}{full.panes?.length ? t("ram.by", { l: full.panes.map((p) => `${p.name} ${mb(p.rss)} MB`).join(", ") }) + " " : ""}{t("ram.kept")}</span>
      {#if net.machines.length > 1}<button class="btn" onclick={() => ((moving = true), go("machines"))}>{t(move)}</button>{/if}
      {/if}
    </div>
  {/if}
{/snippet}
{#snippet item(p: Pane, rss?: number)}
  <button class="row" onclick={() => go(p.status === "asleep" ? `sleep/${p.key}` : `pane/${p.id}/${p.agent ? "chat" : "term"}`)}>
    <span class="ag">{p.agent ? (ICON[p.agent] ?? "◇") : ">_"}</span>
    <span class="grow"><span class="b cut block">{p.title}</span><span class="mute cut block">{p.status === "asleep" ? t(p.agent ? "sleep.sub" : "sleep.shell") : (p.last ?? p.name)}</span></span>
    <span class="right {rank(p)}"><span class="block small"><span class="dot"></span>{t(`st.${p.status}`)}</span>{#if p.status !== "asleep" || p.at}<span class="mute block">{rss === undefined || p.status === "asleep" ? ago(p.at, now) : `${mb(rss)} MB`}</span>{/if}</span>
  </button>
{/snippet}

<div class="under" inert={locked}>
{#if scanning}
  <div class="screen aim">
    <div class="frame"></div>
    <p>{t("add.aim")}</p>
    <button class="btn" onclick={() => (done(), void cancel())}>{t("cancel")}</button>
  </div>
{:else if net.words}
  <div class="screen">
    <header class="head"><button class="icon" aria-label={t("back")} onclick={() => cancelPair().then(() => open())}><Icon n="back" /></button><b>{t("pair.title")}</b></header>
    <div class="scroll stack">
      <div class="card pad stack">
        <div><b>{net.words.name}</b><div class="mute">{t("pair.via")}</div></div>
        <div>{t("pair.same")}</div>
        <div class="words">{#each net.words.words as w}<span class="mono">{w}</span>{/each}</div>
      </div>
    </div>
    <div class="stack foot">
      <button class="btn pri" disabled={net.words.sent} onclick={confirm}>{t(net.words.sent ? "pair.wait" : "pair.ok")}</button>
      <button class="btn" onclick={() => cancelPair().then(() => open())}>{t("pair.no")}</button>
    </div>
  </div>
{:else if adding}
  <div class="screen">
    {#if net.machines.length}<header class="head"><button class="icon" aria-label={t("back")} onclick={() => history.back()}><Icon n="back" /></button></header>{/if}
    <div class="scroll stack">
      <div><h1>{t("add.title")}</h1><p class="mute">{t("add.sub")}</p></div>
      {#if net.pairErr}
        <div class="card pad" role="alert"><b>{t(net.pairErr === "bad_code" ? "old.title" : "pair.title")}</b><div class="mute">{net.pairErr === "bad_code" ? t("old.sub") : err(net.pairErr)}</div></div>
      {/if}
      <div class="card">
        <div class="row"><span class="num">1</span><span class="grow"><b>{t("add.s1")}</b><span class="mute block">{t("add.s1s")}</span></span></div>
        <div class="row"><span class="num">2</span><span class="grow"><b>{t("add.s2")}</b><span class="mute block">{t("add.s2s")}</span></span></div>
      </div>
      <button class="btn pri" disabled={dialing} onclick={look}>{t(dialing ? "add.connecting" : "add.scan")}</button>
      <button class="btn" onclick={() => openUrl("https://play.google.com/store/apps/details?id=com.tailscale.ipn").catch(() => {})}>{t("add.ts")}</button>
      <form class="stack" onsubmit={(e) => (e.preventDefault(), void dial(link))}>
        <input class="field" bind:value={link} placeholder={t("add.paste")} aria-label={t("add.paste")} autocapitalize="off" autocomplete="off" spellcheck="false" />
        {#if link.trim()}<button class="btn" disabled={dialing}>{t("add.go")}</button>{/if}
      </form>
    </div>
  </div>
{:else if pane}
  {#key `${net.cur}:${pane.id}`}
    <PaneView {pane} tab={part[2] ?? "chat"} ontab={(k) => go(`pane/${pane.id}/${k}`, true)} onback={() => (history.length > 1 ? history.back() : go("", true))} {say} {now} />
  {/key}
{:else if part[0] === "pane" && net.up}
  <div class="screen"><header class="head"><button class="icon" aria-label={t("back")} onclick={() => go("", true)}><Icon n="back" /></button></header><div class="scroll mute">{t("pane.gone")}</div></div>
{:else if sleeper}
  <div class="screen">
    <header class="head"><button class="icon" aria-label={t("back")} onclick={() => history.back()}><Icon n="back" /></button><div><b>{sleeper.title}</b><div class="mute"><span class="dot"></span>{t("st.asleep")}{sleeper.at ? `, ${ago(sleeper.at, now)}` : ""}</div></div></header>
    <div class="scroll stack">
      {#each said as r}{#if r.who === "tool"}<div class="mute mono">{r.text}</div>{:else if r.who === "me"}<div class="me">{r.text}</div>{:else}<div class="said">{@html render(r.text)}</div>{/if}{/each}
      <div class="card pad mute">{t(sleeper.agent ? "sleep.card" : "sleep.shell")}</div>
    </div>
    {@render ramrow("ram.fresh")}
    {#if sleeper.agent}<form class="write" onsubmit={(e) => (e.preventDefault(), void wake())}>
      <textarea class="field" rows="2" bind:value={first} placeholder={t("sleep.write")} aria-label={t("sleep.write")}></textarea>
      <button class="icon" aria-label={t("pane.send")} disabled={!net.up || starting || !st?.write || !first.trim()}><Icon n="up" /></button>
    </form>{/if}
  </div>
{:else if part[0] === "sleep" && net.up}
  <div class="screen"><header class="head"><button class="icon" aria-label={t("back")} onclick={() => go("", true)}><Icon n="back" /></button></header><div class="scroll mute">{t("pane.gone")}</div></div>
{:else if route === "new"}
  <div class="screen">
    <header class="head"><button class="icon" aria-label={t("back")} onclick={() => history.back()}><Icon n="back" /></button><div><b>{t("home.new")}</b><div class="mute">{st?.machine}</div></div></header>
    <div class="scroll">
      {#if opts}
        <h2>{t("new.ws")}</h2>
        <div class="card" role="radiogroup" aria-label={t("new.ws")}>{#each opts.workspaces as w (w.id)}<button class={["row", { sel: ws === w.id }]} role="radio" aria-checked={ws === w.id} onclick={() => (ws = w.id)}><span class="grow">{w.name}{#if w.root}<span class="mute block cut">{w.root}</span>{/if}</span>{#if ws === w.id}<Icon n="ok" />{/if}</button>{:else}<div class="row mute">{t("new.nows")}</div>{/each}</div>
        {#if opts.workspaces.some((w) => w.default)}<p class="mute small">{t("new.only")}</p>{/if}
        <h2>{t("new.agent")}</h2>
        <div class="card" role="radiogroup" aria-label={t("new.agent")}>{#each opts.agents as a (a.id)}<button class={["row", { sel: agent === a.id }]} role="radio" aria-checked={agent === a.id} onclick={() => (agent = a.id)}><span class="ag">{ICON[a.id] ?? "◇"}</span><span class="grow">{a.name}</span>{#if agent === a.id}<Icon n="ok" />{/if}</button>{:else}<div class="row mute">{t("new.none")}</div>{/each}</div>
        {#if opts.agents.length}<p class="mute small">{t("new.have")}</p>{/if}
        {#if opts.room}<p class={["small", opts.room.running >= opts.room.suggested ? "blocked" : "mute"]}>{t(opts.room.running >= opts.room.suggested ? "new.roomfull" : "new.room", { n: opts.room.running, s: opts.room.suggested })}{awake ? ` ${t("new.awake", { l: awake })}` : ""}</p>{/if}
        {#if agent}<div class="card perm"><div class="row"><Icon n="lock" /><span class="grow">{t("new.perm", { p: opts.agents.find((a) => a.id === agent)?.permission || "default" })}<span class="mute block">{t("new.permsub")}</span></span></div></div>{/if}
      {/if}
    </div>
    {@render ramrow("ram.move")}
    <form class="write" onsubmit={(e) => (e.preventDefault(), void begin())}>
      <textarea class="field" rows="2" bind:value={first} placeholder={t("new.what")} aria-label={t("new.what")}></textarea>
      <button class="icon" aria-label={t("pane.send")} disabled={!net.up || starting || !ws || !agent || !first.trim()}><Icon n="up" /></button>
    </form>
  </div>
{:else if route === "machine" && cur}
  <div class="screen">
    <header class="head"><button class="icon" aria-label={t("back")} onclick={() => history.back()}><Icon n="back" /></button><div><b>{cur.name}</b><div class="mute"><span class="dot" style:color={net.up ? "var(--green)" : "var(--red)"}></span>{net.up ? t("m.now", { n: net.ms }) : t("m.off")}</div></div></header>
    <div class="scroll">
      {#if statErr === "not_allowed"}
        <p class="mute">{t("m.old")}</p>
      {:else if mine && ram}
        <div class="card pad">
          <b>{t("m.ram", { u: gbUsed(ram.used, lang), t: gbTotal(ram.total) })}</b>
          <div class="ram"><i class="sys" style:flex-grow={ram.system}></i><i class="gem" style:flex-grow={ram.gembala}></i><i class="agt" style:flex-grow={ram.agents}></i><i style:flex-grow={Math.max(0, ram.total - ram.used)}></i></div>
          <div class="legend mute small"><span><i class="sys"></i>{t("m.system", { n: mb(ram.system) })}</span><span><i class="gem"></i>{t("m.gembala", { n: mb(ram.gembala) })}</span><span><i class="agt"></i>{t("m.agent", { n: mb(ram.agents) })}</span></div>
        </div>
        <h2>{t("tab.agent")}</h2>
        <div class="card">
          {#each (st?.panes ?? []).filter((p) => p.agent) as p (p.id ?? p.key)}{@render item(p, mine.l.panes[p.id]?.rss)}{:else}<div class="row mute">{t("home.none", { m: cur.name })}</div>{/each}
        </div>
        {#if mine.s.asleep}<p class="mute small">{t("m.asleep", { n: mine.s.asleep })}</p>{/if}
        <div class="card">
          {#if mine.s.disk}<div class="row"><span class="grow">{t("m.disk")}</span><span class="mute">{t("m.of", { u: gbUsed(mine.s.disk.total - mine.s.disk.available, lang), t: gbTotal(mine.s.disk.total) })}</span></div>{/if}
          <div class="row"><span class="grow">CPU</span><span class="mute">{cpu}</span></div>
          {#if up}<div class="row"><span class="grow">{t("m.up")}</span><span class="mute">{t(`m.up.${up.unit}`, { n: up.n })}</span></div>{/if}
        </div>
      {:else if statErr}
        <p class="mute">{err(statErr)}</p>
      {/if}
    </div>
  </div>
{:else if route === "lock"}
  <div class="screen">
    <header class="head"><button class="icon" aria-label={t("back")} onclick={() => history.back()}><Icon n="back" /></button><div><b>{t("lock.set")}</b><div class="mute">{t("tab.set")}</div></div></header>
    <div class="scroll">
      {#if secure === false}<div class="card pad" role="alert">{t("lock.none")}</div>{/if}
      <h2>{t("lock.before")}</h2>
      <div class="card">{#each ["answer", "back", "start"] as k}<div class="row"><span class="grow">{t(`lock.${k}`)}</span><span class={secure === false ? "mute" : "done"}>{t(secure === false ? "lock.cant" : "set.always")}</span></div>{/each}</div>
      <p class="mute">{t("lock.how")}</p>
      <h2>{t("lock.after")}</h2>
      <div class="card" role="radiogroup" aria-label={t("lock.after")}>{#each AFTER as n (n)}<button class={["row", { sel: after === n }]} role="radio" aria-checked={after === n} onclick={() => setAfter(n)}><span class="grow">{n ? t("lock.min", { n }) : t("lock.off")}</span>{#if after === n}<Icon n="ok" />{/if}</button>{/each}</div>
      <p class="mute">{t("lock.aftersub")}</p>
    </div>
  </div>
{:else if net.ready}
  <div class="screen">
    <div class="scroll">
      {#if net.revoked && route !== "machines"}
        <h1>{t("tab.agent")}</h1>
        <div class="card pad stack gap" role="alert">
          <b>{t("gone.title", { m: cur?.name ?? "" })}</b><span class="mute">{t("gone.sub")}</span>
          <button class="btn pri" onclick={() => go("add")}>{t("gone.again")}</button>
          <button class="btn" onclick={() => forget(net.revoked)}>{t("gone.drop")}</button>
        </div>
      {:else if route === "machines"}
        <div class="title"><h1>{t("tab.machine")}</h1><button class="icon" aria-label={t("m.add")} onclick={() => ((net.pairErr = ""), go("add"))}><Icon n="scan" /></button></div>
        <div class="stack gap">
          {#if moving}<p class="mute">{t("ram.pick")}</p>{/if}
          {#each net.machines.filter((m) => !moving || m.id !== net.cur) as m (m.id)}
            <button class="card row mcard" onclick={() => (moving ? ((full = null), void open(m.id), go("new", true)) : m.id === net.cur && net.up ? go("machine") : (void open(m.id), go("", true)))}>
              <Icon n="machine" />
              <span class="grow"><b>{m.name}</b><span class="mute block">{m.id !== net.cur ? (lastSeen(m.id) ? t("m.seen", { t: day(lastSeen(m.id)) }) : t("m.tap")) : net.up ? t("m.now", { n: net.ms }) : t("m.off")}</span></span>
              {#if m.id === net.cur && st && !mine}<span class="mute">{t("m.agents", { n: st.panes.filter((p) => p.agent).length })}</span>{/if}
              <Icon n="go" />
              {#if m.id === net.cur && st && mine}
                <span class="nums"><span><b>{st.panes.filter((p) => p.agent).length}</b>{t("m.col")}</span><span><b class={need.length ? "blocked" : ""}>{need.length}</b>{t("m.need")}</span><span><b>{cpu}</b>CPU</span></span>
              {/if}
            </button>
          {/each}
          <button class="btn" onclick={() => ((net.pairErr = ""), go("add"))}>{t("m.add")}</button>
        </div>
      {:else if route === "settings"}
        <h1>{t("tab.set")}</h1>
        <h2>{t("set.phone")}</h2>
        <div class="card">
          <div class="row"><span class="grow">{t("set.name")}</span><span class="mute">{phoneName()}</span></div>
          <button class="row" onclick={() => go("lock")}><span class="grow">{t("lock.set")}</span><span class="mute">{after ? t("lock.min", { n: after }) : t("lock.off")}</span><Icon n="go" /></button>
          <button class="row" aria-expanded={looking} onclick={() => (looking = !looking)}><span class="grow">{t("set.theme")}</span><span class="mute">{t(THEMES.find((x) => x[0] === shade)![1])}</span></button>
          {#if looking}
            <div role="radiogroup" aria-label={t("set.theme")}>{#each THEMES as [k, label] (k)}<button class={["row", { sel: shade === k }]} role="radio" aria-checked={shade === k} onclick={() => (setTheme(k), (shade = k), (looking = false))}><span class="grow">{t(label)}</span>{#if shade === k}<Icon n="ok" />{/if}</button>{/each}</div>
          {/if}
          <div class="row"><span class="grow">{t("set.version")}</span><span class="mute">{version}</span></div>
        </div>
        {#if nt}
          <h2>{t("nt.title")}</h2>
          <div class="card">
            <label class="row"><span class="grow">{t("nt.on")}</span><input type="checkbox" role="switch" checked={nt.on} onchange={(e) => setNotify({ on: e.currentTarget.checked, machines: nt?.machines.length ? nt.machines : net.machines.map((m) => m.id) })} /></label>
            {#if nt.on}
              <label class="row"><span class="grow">{t("nt.hide")}<span class="mute block small">{t("nt.hidesub")}</span></span><input type="checkbox" role="switch" checked={nt.hide} onchange={(e) => setNotify({ hide: e.currentTarget.checked })} /></label>
            {/if}
          </div>
          {#if nt.on}
            <h2>{t("nt.when")}</h2>
            <div class="card">
              {#each ["blocked", "ask", "done", "limit"] as k}
                <label class="row"><span class="grow">{t(`nt.${k}`)}</span><input type="checkbox" role="switch" checked={nt.kinds.includes(k)} onchange={() => setNotify({ kinds: flip(nt?.kinds ?? [], k) })} /></label>
              {/each}
            </div>
            <h2>{t("nt.from")}</h2>
            <div class="card">
              {#each net.machines as m (m.id)}
                <label class="row"><span class="grow">{m.name}</span><input type="checkbox" role="switch" checked={nt.machines.includes(m.id)} onchange={() => setNotify({ machines: flip(nt?.machines ?? [], m.id) })} /></label>
              {/each}
            </div>
          {/if}
          <p class="mute">{t(nt.on && !nt.allowed ? "nt.denied" : nt.on ? "nt.sub" : "nt.off")}</p>
        {/if}
        <p class="mute">{t("set.tg")}</p>
        {#if st}
          <h2>{t("set.may")}</h2>
          <div class="card">{#each ["answer", "start", "type"] as k}<div class="row"><span class="grow">{t(`set.${k}`)}</span><span class={st.write ? "done" : "mute"}>{t(st.write ? "set.yes" : "set.no")}</span></div>{/each}</div>
          <p class="mute">{t("set.mac", { m: st.machine })}</p>
        {/if}
        <h2>{t("set.conn")}</h2>
        <div class="card"><button class="row" onclick={() => go("machines", true)}><span class="grow">{t("set.machines")}</span><span class="mute">{net.machines.length}</span></button></div>
        {#if cur}
          <button class="btn no apart" onclick={() => (sure ? forget(cur.id).then(() => go("", true)) : (sure = true))}>{sure ? t("set.dropsure") : t("set.drop", { m: cur.name })}</button>
          <p class="mute">{t("set.dropsub")}</p>
        {/if}
      {:else}
        <h1>{t("tab.agent")}</h1>
        <div class="mute"><span class="dot" style:color={net.up ? "var(--green)" : "var(--red)"}></span>{cur?.name}{net.up ? (mine?.l.cpu != null ? `, CPU ${cpu}` : "") : `, ${t("m.off")}`}</div>
        {#if !net.up && (net.retry || net.fatal)}
          <div class="card pad stack gap">
            {#if net.fatal}
              <b>{t("off.title", { m: cur?.name ?? "" })}</b>
              <span class="mute">{err(net.fatal)}</span>
            {:else if vpn === "none" || vpn === "other"}
              <!-- pen A310: it's this phone, not the machine -->
              <b>{t(vpn === "none" ? "off.ts.title" : "off.vpn.title")}</b>
              <span class="mute">{t(vpn === "none" ? "off.ts.sub" : "off.vpn.sub", { m: cur?.name ?? "" })} {net.seen ? t("off.last", { t: clock(net.seen / 1000) }) : ""}</span>
              <button class="btn pri" onclick={openTailscale}>{t("off.open")}</button>
            {:else}
              <b>{t("off.title", { m: cur?.name ?? "" })}</b>
              <span class="mute">{net.seen ? t("off.last", { t: clock(net.seen / 1000) }) : ""} {t("off.sub")}</span>
              <ul class="mute"><li>{t(vpn === "tailnet" ? "off.there" : "off.ts")}</li><li>{t("off.sleep")}</li></ul>
            {/if}
            <button class={["btn", { pri: net.fatal || (vpn !== "none" && vpn !== "other") }]} onclick={() => open()}>{t("off.retry")}</button>
            {#if net.retry}<div class="mute center">{t("off.auto", { n: net.retry })}</div>{/if}
          </div>
          {#if st}<h2>{t("off.state", { t: clock(net.seen / 1000) })}</h2>{/if}
        {:else if st?.panes.length}
          <div class="bar">{#each ORDER as k}{#each { length: count(k) }}<i class={k}></i>{/each}{/each}</div>
          <div class="sum"><span class="blocked">{t("home.need", { n: count("blocked") })}</span><span class="working">{t("home.work", { n: count("working") })}</span><span class="done">{t("home.done", { n: count("done") })}</span><span class="mute">{t("home.idle", { n: count("idle") })}</span></div>
        {/if}
        <div class={{ dim: !net.up }}>
          {#each need as p (p.id)}
            <div class="card need">
              <button class="top" onclick={() => go(`pane/${p.id}/chat`)}><span class="ag">{ICON[p.agent ?? ""] ?? "◇"}</span><span class="grow"><span class="b block cut">{p.title}</span><span class="mute">{[st?.names[p.ws], t(p.dialog?.question && !p.dialog.ask ? "home.asks" : "home.wants")].filter(Boolean).join(", ")}</span></span><span class="blocked small">{ago(p.at, now)}</span></button>
              {#if p.dialog?.ask || p.dialog?.question}<div class="mono code">{p.dialog.ask || p.dialog.question}</div>{/if}
              {#if p.dialog?.why}<span class="mute">{t("ask.why")}: {p.dialog.why}</span>{/if}
              {#if quickOf(p.dialog, !!st?.write)}
                <div class="two">
                  <button class="btn no" disabled={!!answering} onclick={() => quick(p, quickOf(p.dialog, true)!.no)}>{t("home.no")}</button>
                  <button class="btn warn" disabled={!!answering} onclick={() => quick(p, quickOf(p.dialog, true)!.yes)}>{t("home.yes")}</button>
                </div>
              {:else}
                <button class="btn warn" onclick={() => go(`pane/${p.id}/chat`)}>{t("home.see")}</button>
              {/if}
            </div>
          {/each}
          {#each groups as g}
            <h2>{g.name || "—"}</h2>
            <div class="card">{#each g.panes as p (p.id ?? p.key)}{@render item(p)}{/each}</div>
          {/each}
          {#if net.up && st && !st.panes.length}<p class="mute">{t("home.none", { m: cur?.name ?? "" })}</p>{/if}
          <!-- room under the list, so "Obrolan baru" never covers the last row -->
          {#if net.up && st?.write}<div class="under-fab"></div>{/if}
        </div>
      {/if}
    </div>
    {#if route === "" && net.up && st?.write}<button class="fab" onclick={() => go("new")}><Icon n="plus" />{t("home.new")}</button>{/if}
    <nav>
      {#each [["", "agent"], ["machines", "machine"], ["settings", "set"]] as [r, k]}
        <button class={{ on: route === r }} aria-current={route === r ? "page" : undefined} onclick={() => go(r, true)}><span><Icon n={k} /></span>{t(`tab.${k}`)}</button>
      {/each}
    </nav>
  </div>
{/if}
</div>
{#if locked}
  <div class="locked" role="dialog" aria-modal="true" aria-label={t("lock.title")}>
    <span class="disc"><Icon n="lock" /></span>
    <h1>{t("lock.title")}</h1>
    <p class="mute">{t("lock.sub", { n: after })}</p>
    <button class="btn pri" disabled={asking} onclick={openUp}>{t("lock.open")}</button>
    <p class="mute">{t("lock.runs")}</p>
  </div>
{/if}
{#if toast}<div class="toast" role="status">{toast}</div>{/if}

<style>
  .block { display: block; }
  .small { font-size: 13px; }
  .center { text-align: center; }
  .pad { padding: 16px; }
  .gap { margin-top: 14px; }
  .dim { opacity: 0.55; pointer-events: none; }
  .foot { padding: 8px 16px 16px; }
  .ag { display: grid; flex: none; place-items: center; width: 32px; height: 32px; border-radius: 8px; background: var(--chip); font-size: 15px; }
  .num { display: grid; flex: none; place-items: center; width: 28px; height: 28px; border-radius: 50%; background: var(--chip); font-size: 13px; }
  .words { display: grid; grid-template-columns: 1fr 1fr; gap: 8px; }
  .words span { padding: 12px; border-radius: 12px; background: var(--chip); font-size: 18px; font-weight: 600; text-align: center; }
  .bar { display: flex; gap: 4px; margin: 14px 0 6px; }
  .bar i { flex: 1; height: 8px; border-radius: 4px; background: currentColor; }
  .ram { display: flex; gap: 2px; height: 10px; margin: 12px 0 8px; border-radius: 5px; overflow: hidden; background: var(--chip); }
  .ram i { flex: 0 0 0; min-width: 0; }
  .legend { display: flex; flex-wrap: wrap; gap: 4px 14px; }
  .legend i { display: inline-block; width: 8px; height: 8px; margin-right: 6px; border-radius: 2px; }
  .sys { background: var(--mute); }
  .gem { background: #f97316; }
  .agt { background: var(--blue); }
  .sum { display: flex; justify-content: space-between; font-size: 13px; }
  .need { display: flex; flex-direction: column; gap: 12px; margin-top: 14px; padding: 14px; border-color: var(--yellow-line); background: var(--yellow-bg); }
  .top { display: flex; align-items: center; gap: 12px; padding: 0; border: 0; background: none; color: inherit; font: inherit; text-align: left; }
  .mcard { flex-wrap: wrap; }
  .title { display: flex; align-items: center; justify-content: space-between; margin-top: 12px; }
  .title h1 { margin: 0; }
  .nums { flex-basis: 100%; display: grid; grid-template-columns: repeat(3, 1fr); padding-left: 32px; }
  .nums > span { display: flex; flex-direction: column; color: var(--mute); font-size: 13px; }
  .nums b { font-size: 17px; }
  .nums b:not(.blocked) { color: var(--fg); }
  .two { display: grid; grid-template-columns: 1fr 1fr; gap: 10px; }
  .code { padding: 10px 12px; border-radius: 10px; background: var(--term); font-size: 14px; }
  .sel { background: color-mix(in srgb, var(--pri) 18%, transparent); }
  .perm { margin-top: 16px; color: var(--mute); }
  ul { margin: 0; padding-left: 20px; }
  nav { display: flex; border-top: 1px solid var(--line); background: var(--card); }
  nav button { display: flex; flex: 1; flex-direction: column; align-items: center; gap: 4px; padding: 10px 0; color: var(--mute); font-size: 12px; }
  nav span { display: grid; place-items: center; width: 60px; height: 30px; border-radius: 15px; }
  nav .on { color: var(--fg); font-weight: 600; }
  nav .on span { background: color-mix(in srgb, var(--pri) 30%, transparent); color: var(--blue); }
  .under-fab { height: 80px; }
  .fab { position: fixed; right: 16px; bottom: calc(92px + env(safe-area-inset-bottom)); display: flex; align-items: center; gap: 10px; height: 56px; padding: 0 20px; border-radius: 16px; background: var(--pri); color: #fff; font-weight: 600; box-shadow: 0 4px 16px #0006; }
  .aim { align-items: center; justify-content: center; gap: 20px; padding: 24px; }
  .aim p { padding: 8px 14px; border-radius: 10px; background: #000a; color: #fff; }
  .under { display: contents; }
  .locked { position: fixed; inset: 0; z-index: 8; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 12px; padding: 36px; background: var(--bg); text-align: center; }
  .locked .btn { width: 100%; }
  .disc { display: grid; place-items: center; width: 84px; height: 84px; border: 1px solid var(--line); border-radius: 50%; background: var(--card); }
  .frame { width: 240px; height: 240px; border: 3px solid #fff; border-radius: 24px; }
</style>
