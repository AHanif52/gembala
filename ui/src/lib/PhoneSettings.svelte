<script lang="ts">
  // Settings > Gembala Mobile and Tailscale (Gembala.pen 129, 146, 147; FR-123, FR-124). Both read the same two states
  // from the daemon, so they are one component with two pages. Everything here is the UI channel's: a phone can't do it.
  import { onMount, untrack } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { call } from "./daemon";
  import { errText, loc, t } from "./i18n/state.svelte";
  import { isMac } from "./keys.svelte";
  import { tsKeys, type TsPeer } from "./hosts";
  import type { Upd } from "./update";

  // TECH 74.9: `machines` = connected hosts; a phone pairs with each machine on its own, and the page works on the one picked
  let { page, onpage, ontelegram, machines = [], added = [], upd = null }: { upd?: Upd | null; page: "mobile" | "tailscale"; onpage: (p: "mobile" | "tailscale") => void; ontelegram: () => void; machines?: { name: string; label: string }[]; added?: { name: string; label: string }[] } = $props();
  let on = $state(""); // "" = this Mac

  type Phone = { id: string; name: string; key: string; since: number; seen: number; online: boolean; write?: boolean };
  type Door = { on: boolean; open: boolean; busy: boolean; write: boolean; port: number; error: string | null; closed?: { at: number; from: string } | null; phones: Phone[]; started?: { n: number; max: number } | null; stale_days?: number; dropped?: { name: string; seen: number; at: number }[]; invite: { url: string; qr: string[]; secs: number } | null; pending: { name: string; words: string[]; mac: boolean; phone: boolean } | null };
  type Peer = TsPeer & { path: "" | "direct" | "relay"; ms?: number };
  type Ts = { state: "missing" | "stopped" | "login" | "on"; name?: string; ip?: string; user?: string; serve?: boolean; peers?: Peer[]; exp?: string | null; expired?: boolean };

  let door = $state<Door | null>(null);
  let ts = $state<Ts | null>(null);
  let err = $state("");
  let until = $state(0);
  let now = $state(Date.now());
  let dropAsk = $state("");
  let copied = $state(false);
  let getApp = $state(false); // pen 332: the code that downloads the phone app
  let copiedApk = $state(false);

  // TECH 79.7, pen 304: a phone paired here goes to the other machines without another scan
  type Card = { host: string; port: number; key: string; name: string };
  const others = $derived([{ name: "", label: t("host.thisMac") }, ...machines].filter((m) => m.name !== on));
  let shareOf = $state(""); // phone id whose "other machines" list is open
  let picks = $state<Record<string, boolean>>({});
  let shared = $state<Record<string, string>>({}); // machine name -> "ok" | why not
  let sharing = $state(false);
  let sentNote = $state("");
  /** cards the phone hasn't got yet: sent again when it connects. Memory only. */
  let waiting: { host: string; phone: string; cards: Card[] } | null = null;

  /** the card comes as an event: the daemon asks Tailscale for its address off the request thread */
  async function cardOf(host: string): Promise<Card> {
    let off = () => {};
    const got = new Promise<Card>((ok, no) => {
      const timer = setTimeout(() => no("timeout"), 8000);
      void listen<any>("daemon", ({ payload }) => {
        if (payload.event !== "mobile.card" || (payload.host && payload.host !== "local" ? payload.host : "") !== host) return;
        clearTimeout(timer);
        payload.params?.error ? no(payload.params.error) : ok(payload.params);
      }).then((f) => (off = f));
    });
    try {
      await call("mobile.card", {}, host || undefined);
      return await got;
    } finally {
      off();
    }
  }
  async function deliver() {
    const w = waiting;
    if (!w) return;
    const r = await call("mobile.machines", { phone: w.phone, cards: w.cards }, w.host || undefined).catch(() => null);
    if (r?.sent) (waiting = null), (sentNote = t("set.mob.shareSent"));
    else sentNote = t("set.mob.shareWait");
  }
  async function share(p: Phone) {
    const host = on;
    sharing = true;
    sentNote = "";
    const cards: Card[] = [];
    for (const m of others.filter((m) => picks[m.name])) {
      try {
        const c = await cardOf(m.name);
        await call("mobile.enroll", { name: p.name, key: p.key }, m.name || undefined);
        cards.push(c);
        shared[m.name] = "ok";
      } catch (e) {
        // one machine failing doesn't stop the rest
        shared[m.name] = errText(String(e));
      }
    }
    if (cards.length) (waiting = { host, phone: p.id, cards }), await deliver();
    sharing = false;
  }

  const left = $derived(door?.invite ? Math.max(0, Math.round((until - now) / 1000)) : 0);
  const ready = $derived(ts?.state === "on");
  const phoneOs = (o: string) => /android|ios/i.test(o);
  const steps = $derived([ts != null && ts.state !== "missing", ready, !!door?.open, !!door?.phones.length]);

  function take(d: Door) {
    door = d;
    if (d.invite) until = Date.now() + d.invite.secs * 1000;
  }
  /// FR-123 (16): every phone of the machine on screen. It stops when one fails, or when another machine is picked:
  /// `act` sends to the machine picked at that moment, and that one's phones were never confirmed.
  async function dropAll() {
    const host = on;
    for (const id of (door?.phones ?? []).map((p) => p.id)) {
      if (host !== on) return;
      await act("mobile.remove", { id });
      if (err) return;
    }
  }
  async function act(method: string, params: Record<string, unknown> = {}) {
    // an answer from the machine picked before is dropped: its code and phones must not show on another machine's page
    const host = on;
    err = "";
    dropAsk = "";
    try {
      const r = await call(method, params, host || undefined);
      if (host === on && r && "phones" in r) take(r);
    } catch (e) {
      if (host === on) err = errText(String(e));
    }
  }
  async function setStale(days: number) {
    const host = on;
    err = "";
    try {
      const r = await call("config.set", { section: "mobile", key: "stale_days", value: days }, host || undefined);
      if (r?.error) throw r.error;
    } catch (e) {
      if (host === on) err = errText(String(e));
      return;
    }
    if (host === on) await act("mobile.status");
  }
  // FR-124 (4): latency per device only on the Tailscale page, each time it is looked at
  const check = () => act("tailscale.check", page === "tailscale" ? { ping: true } : {});
  /// a host is Linux: no Tailscale window to open there
  const mac = $derived(isMac && !on);
  const day = (s: number) => new Date(s * 1000).toLocaleDateString(loc(), { day: "numeric", month: "short", year: "numeric" });
  // TECH 79.10, pen 244: keys that run out, of this Mac, every added machine (a lost one may be lost for just this) and the phones
  let aliases = $state<Record<string, string>>({}); // ssh alias -> its HostName
  const keys = $derived(!on && ready && ts ? tsKeys(ts, added.map((h) => ({ label: h.label, addrs: [h.name, aliases[h.name]].filter(Boolean) })), door?.phones.map((p) => p.name) ?? [], now) : []);
  // connected machines whose Tailscale refuses Gembala's account; the command is only copied, never run
  const OPERATOR = "sudo tailscale set --operator=$USER";
  let denied = $state<string[]>([]);
  let copiedOp = $state("");
  const names = $derived(machines.map((m) => m.name).join("\n"));
  $effect(() => {
    if (page !== "tailscale") return;
    const list = names ? names.split("\n") : [];
    let live = true;
    void Promise.all(list.map((m) => call("mobile.status", {}, m).then((d) => (d?.error === "ts_denied" ? m : ""), () => ""))).then((r) => live && (denied = r.filter(Boolean)));
    return () => void (live = false);
  });
  async function copyOperator(m: string) {
    await invoke("copy_text", { text: OPERATOR });
    copiedOp = m;
    setTimeout(() => (copiedOp = ""), 1500);
  }
  const when = (s: number) => new Date(s * 1000).toLocaleString(loc(), { day: "numeric", month: "short", year: "numeric", hour: "2-digit", minute: "2-digit" });
  /** one path for the whole code: a run of dark modules per row */
  const qr = (rows: string[]) => rows.flatMap((r, y) => [...r.matchAll(/1+/g)].map((m) => `M${m.index} ${y}h${m[0].length}v1h-${m[0].length}z`)).join("");

  // on open, and again when Gembala Mobile switches to the Tailscale page (same component): that one pings
  $effect(() => {
    void page;
    untrack(() => void check());
  });

  // a host that went away: back to this Mac
  $effect(() => {
    if (on && !machines.some((m) => m.name === on)) pick("");
  });
  function pick(name: string) {
    if (door?.invite || door?.pending) void call("mobile.cancel", {}, on || undefined).catch(() => {});
    on = name;
    shareOf = "";
    door = null;
    ts = null;
    void act("mobile.status");
    void check();
  }

  onMount(() => {
    const off = listen<any>("daemon", ({ payload }) => {
      if ((payload.host && payload.host !== "local" ? payload.host : "") !== on) return;
      if (payload.event === "mobile.changed") {
        const opened = payload.params?.open !== door?.open;
        take(payload.params);
        if (opened) void check();
        if (waiting?.host === on && payload.params?.phones?.some((p: Phone) => p.id === waiting?.phone && p.online)) void deliver();
      }
      if (payload.event === "tailscale.changed") ts = payload.params;
    });
    void invoke<{ name: string; addr: string }[]>("host_names").then((l) => (aliases = Object.fromEntries(l.filter((h) => h.addr).map((h) => [h.name, h.addr])))).catch(() => {});
    void act("mobile.status");
    const tick = setInterval(() => (now = Date.now()), 1000);
    return () => {
      clearInterval(tick);
      void off.then((f) => f());
      // the code is for whoever is looking at this page
      if (door?.invite || door?.pending) void call("mobile.cancel", {}, on || undefined).catch(() => {});
    };
  });
</script>

<!-- back from the Tailscale app or its admin page: look again without a click -->
<svelte:window onfocus={check} />

{#snippet code(rows: string[], label: string)}
  {@const n = rows.length}
  <svg viewBox="-3 -3 {n + 6} {n + 6}" role="img" aria-label={label} shape-rendering="crispEdges"><path fill="#fff" d="M-3-3h{n + 6}v{n + 6}h-{n + 6}z" /><path d={qr(rows)} /></svg>
{/snippet}

{#snippet openBtn()}
  {#if ts?.state === "missing"}
    <button class="mini pri" onclick={() => invoke("open_url", { url: "https://tailscale.com/download" })}>{t("set.ts.get")}</button>
  {:else if mac}
    <button class="mini" class:pri={!ready} onclick={() => act("tailscale.open")}>{t("set.ts.open")}</button>
  {/if}
{/snippet}

{#snippet doorSwitch()}
  <input type="checkbox" role="switch" aria-label={t("set.mob.on")} checked={!!door?.on} disabled={!door || door.busy || (!ready && !door.on)}
    onchange={(e) => act("mobile.on", { on: e.currentTarget.checked })} />
{/snippet}

{#if err || door?.error}<div class="errs" role="alert">{err || errText(door?.error ?? "")}</div>{/if}

{#if machines.length}
  <section>
    <div class="row">
      <span>{t("set.mob.machine")}</span>
      <select class="mini" aria-label={t("set.mob.machine")} value={on} onchange={(e) => pick(e.currentTarget.value)}>
        <option value="">{t("host.thisMac")}</option>
        {#each machines as m (m.name)}<option value={m.name}>{m.label}</option>{/each}
      </select>
    </div>
  </section>
{/if}

{#if page === "mobile"}
  <p class="note">{t("set.mob.intro")}</p>
  {#if door?.closed}
    <!-- TECH 79.6, pen 306: shut with `gembala tutup-hp` on the machine; `from` is only what that command said -->
    <div class="errs shut" role="status">
      <b>{t("set.mob.closedTitle")}</b>
      <p>{t(door.closed.from ? "set.mob.closedFrom" : "set.mob.closed", { d: when(door.closed.at), from: door.closed.from })}</p>
      <small>{t("set.mob.closedHint")}</small>
      <div class="acts">
        <button class="mini pri" disabled={door.busy || !ready} onclick={() => act("mobile.on", { on: true })}>{t("set.mob.reopen")}</button>
        {#if door.phones.length}<button class="mini danger" onclick={() => (dropAsk === "*" ? void dropAll() : (dropAsk = "*"))}>{t(dropAsk === "*" ? "set.mob.dropAllSure" : "set.mob.dropAll", { n: door.phones.length })}</button>{/if}
      </div>
    </div>
  {/if}
  <h4>{t("set.mob.app")}</h4>
  <section>
    {#if upd?.apk && getApp}
      <div class="qr">
        {@render code(upd.apk.qr, t("set.mob.appQr"))}
        <div>
          <p>{t("set.mob.appScan", { v: upd.latest ?? "" })}</p>
          <small>{t("set.mob.appAllow")}</small>
          <div class="acts">
            <button class="mini" onclick={() => (invoke("copy_text", { text: upd?.apk?.url }), (copiedApk = true), setTimeout(() => (copiedApk = false), 1500))}>{t(copiedApk ? "set.mob.copied" : "set.mob.appCopy")}</button>
            <button class="mini" onclick={() => (getApp = false)}>{t("set.mob.appHide")}</button>
          </div>
        </div>
      </div>
    {:else if upd?.apk}
      <div class="row"><span>Gembala Mobile {upd.latest}<small>{t("set.mob.appSub")}</small></span><button class="mini" onclick={() => (getApp = true)}>{t("set.mob.show")}</button></div>
    {:else}
      <div class="row"><span>{t(upd?.latest ? "set.mob.appNone" : "set.mob.appUnknown")}<small>{t("set.mob.appNoneSub")}</small></span><button class="mini" onclick={() => call("update.check").catch(() => {})}>{t("set.mob.appCheck")}</button></div>
    {/if}
  </section>
  <h4>{t("set.mob.link")}</h4>
  <section>
    <div class="row">
      <span>{t("set.mob.on")}<small>{door?.busy ? t("set.mob.busy") : ready || door?.on ? t("set.mob.onSub") : t("set.mob.needTs")}</small></span>
      {#if ready || door?.on}{@render doorSwitch()}{:else}<button class="mini pri" onclick={() => onpage("tailscale")}>{t("set.mob.setup")}</button>{/if}
    </div>
  </section>

  {#if door?.open}
    <h4>{t("set.mob.add")}</h4>
    <section>
      {#if door.pending}
        <div class="pend">
          <b>{t("set.mob.wants", { name: door.pending.name })}</b>
          <small>{t("set.mob.same")}</small>
          <div class="words">{#each door.pending.words as w}<span>{w}</span>{/each}</div>
          <div class="acts">
            <button class="mini" onclick={() => act("mobile.cancel")}>{t("set.mob.differ")}</button>
            <button class="mini pri" disabled={door.pending.mac} onclick={() => act("mobile.approve", { words: [...(door?.pending?.words ?? [])] })}>{t(door.pending.mac ? "set.mob.waitPhone" : "set.mob.match")}</button>
          </div>
        </div>
      {:else if door.invite && left > 0}
        <div class="qr">
          {@render code(door.invite.qr, t("set.mob.qr"))}
          <div>
            <ol>
              <li>{t("set.mob.s1")}</li>
              <li>{t("set.mob.s2")}</li>
              <li>{t("set.mob.s3")}</li>
            </ol>
            <small>{t("set.mob.left", { t: `${Math.floor(left / 60)}:${String(left % 60).padStart(2, "0")}` })}</small>
            <div class="acts">
              <button class="mini" onclick={() => (invoke("copy_text", { text: door?.invite?.url }), (copied = true), setTimeout(() => (copied = false), 1500))}>{t(copied ? "set.mob.copied" : "set.mob.copy")}</button>
              <button class="mini" onclick={() => act("mobile.cancel")}>{t("common.cancel")}</button>
            </div>
          </div>
        </div>
      {:else}
        <div class="row">
          <span>{t("set.mob.new")}<small>{t("set.mob.newSub")}</small></span>
          <button class="mini pri" onclick={() => act("mobile.invite")}>{t("set.mob.show")}</button>
        </div>
      {/if}
    </section>
  {/if}

  {#if door?.phones.length}
    <h4>{t("set.mob.list")}</h4>
    <section>
      {#each door.phones as p (p.id)}
        <div class="row">
          <span>{p.name}<small>{p.online ? t("set.mob.online") : t("set.mob.seen", { d: day(p.seen) })} · {t("set.mob.since", { d: day(p.since) })}</small></span>
          <span class="acts">
            <!-- a machine on an older Gembala knows only the switch for all phones, and would turn that one -->
            {#if p.write !== undefined}
              <select class="mini" aria-label={t("set.mob.may", { name: p.name })} disabled={!door.write} value={p.write && door.write ? "1" : ""} onchange={(e) => act("mobile.write", { phone: p.id, on: !!e.currentTarget.value })}>
                <option value="1">{t("set.mob.mayAnswer")}</option>
                <option value="">{t("set.mob.mayLook")}</option>
              </select>
            {/if}
            {#if others.length}<button class="mini" aria-expanded={shareOf === p.id} onclick={() => ((shareOf = shareOf === p.id ? "" : p.id), (picks = {}), (shared = {}), (sentNote = ""))}>{t("set.mob.share")}</button>{/if}
            <button class="mini danger" onclick={() => (dropAsk === p.id ? act("mobile.remove", { id: p.id }) : (dropAsk = p.id))}>{t(dropAsk === p.id ? "set.mob.dropSure" : "set.mob.drop")}</button>
          </span>
        </div>
        {#if shareOf === p.id}
          <div class="pend">
            <b>{t("set.mob.shareTitle", { name: p.name })}</b>
            <small>{t("set.mob.shareSub")}</small>
            {#each others as m (m.name)}
              <label class="pick"><input type="checkbox" bind:checked={picks[m.name]} disabled={sharing} /> {m.label}{#if shared[m.name]}<small class:bad={shared[m.name] !== "ok"}>{shared[m.name] === "ok" ? t("set.mob.shareOk") : shared[m.name]}</small>{/if}</label>
            {/each}
            {#if sentNote}<small role="status">{sentNote}</small>{/if}
            <div class="acts">
              <button class="mini pri" disabled={sharing || !others.some((m) => picks[m.name])} onclick={() => share(p)}>{t(sharing ? "set.mob.busy" : "set.mob.shareGo")}</button>
            </div>
          </div>
        {/if}
      {/each}
    </section>
  {/if}

  {#if door?.on || door?.phones.length}
    <h4>{t("set.mob.rules")}</h4>
    <section>
      <div class="row">
        <span>{t("set.mob.path")}<small>{t("set.mob.pathSub")}</small></span>
        <button class="mini" onclick={() => onpage("tailscale")}>{t(ready ? "set.ts.st.on" : "set.mob.check")}</button>
      </div>
      <div class="row">
        <span>{t("set.mob.write")}<small>{t("set.mob.writeSub")}</small></span>
        <input type="checkbox" role="switch" aria-label={t("set.mob.write")} checked={door.write} onchange={(e) => act("mobile.write", { on: e.currentTarget.checked })} />
      </div>
      {#if door.stale_days !== undefined}
        <div class="row">
          <span>{t("set.mob.stale")}<small>{t("set.mob.staleSub")}</small></span>
          <select class="mini" aria-label={t("set.mob.stale")} value={door.stale_days} onchange={(e) => setStale(+e.currentTarget.value)}>
            {#each [...new Set([30, 60, 90, 180, 365, 0, door.stale_days])] as n}<option value={n}>{n ? t("set.mob.staleDays", { n }) : t("set.mob.staleNever")}</option>{/each}
          </select>
        </div>
        {#each [...(door.dropped ?? [])].reverse() as d}
          <div class="row"><span>{d.name}<small>{t("set.mob.dropped", { at: day(d.at) })}{d.seen ? ` ${t("set.mob.droppedSeen", { d: day(d.seen) })}` : ""}</small></span></div>
        {/each}
      {/if}
      {#if door.started}
        <div class="row"><span>{t("set.mob.started")}<small>{t("set.mob.startedSub", { n: door.started.max })}</small></span><small>{t("set.mob.startedOf", { ...door.started })}</small></div>
      {/if}
    </section>
  {/if}
  <p class="warnbox">{t("set.mob.cant")}</p>
{:else}
  <p class="note">{t("set.ts.intro")}</p>
  {#if ready}
    <section>
      <div class="row">
        <span>{t("set.ts.acct")}<small>{[ts?.user, ts?.name, ts?.ip].filter(Boolean).join(" · ")}</small></span>
        {@render openBtn()}
      </div>
      <div class="row">
        <span>{t("set.mob.on")}<small>{door?.open ? t("set.ts.doorOn", { port: door.port }) : t("set.ts.doorOff")}</small></span>
        {@render doorSwitch()}
      </div>
      {#if door?.open && ts?.serve === false && !door.busy}
        <div class="row"><span>{t("set.ts.noServe")}<small>{t("set.ts.noServeSub")}</small></span><button class="mini pri" onclick={() => act("mobile.on", { on: true })}>{t("set.ts.again")}</button></div>
      {/if}
    </section>
    {#if keys.length}
      <h4>{t("set.ts.keys")}</h4>
      <section class="keys">
        {#each keys as k}
          {@const warn = k.state === "soon" || k.state === "gone"}
          <div class="row">
            <span>{k.name || t("host.thisMac")}{#if warn}<small>{t(k.state === "gone" ? "set.ts.keyGone" : "set.ts.keySoon", { d: day(k.at / 1000), name: k.name || t("host.thisMac") })} {t(`set.ts.keyFix.${k.kind}`)}</small>{/if}</span>
            <span class="acts">
              <span class="state {k.state}">{k.state === "never" ? t("set.ts.keyNever") : k.state === "gone" ? t("set.ts.keyOver") : k.state === "soon" ? t("set.ts.keyDays", { n: k.days }) : t("set.ts.keyOk", { d: day(k.at / 1000) })}</span>
              {#if warn}<button class="mini" onclick={() => invoke("open_url", { url: "https://login.tailscale.com/admin/machines" })}>{t("set.ts.keyManage")}</button>{/if}
            </span>
          </div>
        {/each}
      </section>
    {/if}
    {#if denied.length}
      <h4>{t("set.ts.perm")}</h4>
      <section>
        {#each denied as m (m)}
          <div class="row">
            <span>{t("set.ts.denied", { host: machines.find((x) => x.name === m)?.label ?? m })}<small>{t("set.ts.deniedSub")}</small><code>{OPERATOR}</code></span>
            <button class="mini" onclick={() => copyOperator(m)}>{t(copiedOp === m ? "common.copied" : "host.copy")}</button>
          </div>
        {/each}
      </section>
    {/if}
    {#if ts?.peers?.length}
      <h4>{t("set.ts.peers")}</h4>
      <section>
        {#each ts.peers as p}
          <div class="row" class:off={!p.online}>
            <span>{p.name}<small>{phoneOs(p.os) ? t("set.ts.phone") : p.os}</small></span>
            <span class="state">{!p.online ? t("set.ts.offline") : p.path ? t(`set.ts.${p.path}`) + (p.ms != null ? `, ${p.ms} ms` : "") : t("set.ts.online")}</span>
          </div>
        {/each}
      </section>
    {/if}
    <h4>{t("set.ts.guard")}</h4>
    <section>
      <div class="row"><span>{t("set.ts.g1")}<small>{t("set.ts.g1Sub")}</small></span><span class="state">{t("set.ts.always")}</span></div>
      <div class="row"><span>{t("set.ts.g2")}<small>{t("set.ts.g2Sub")}</small></span><span class="state">{t("set.ts.always")}</span></div>
    </section>
  {:else if ts}
    <section>
      {#each ["1", "2", "3", "4"] as const as k, i}
        <div class="row" class:off={!steps[i] && steps.indexOf(false) !== i}>
          <span>{steps[i] ? "✓" : k} · {t(`set.ts.s${k}`)}<small>{t(k === "2" && !mac ? "set.ts.s2Linux" : `set.ts.s${k}Sub`)}</small></span>
          {#if !steps[i] && steps.indexOf(false) === i}
            <span class="acts">{@render openBtn()}<button class="mini" onclick={check}>{t("set.ts.check")}</button></span>
          {/if}
        </div>
      {/each}
    </section>
    <p class="warnbox">{t("set.ts.tg")} <button class="link" onclick={ontelegram}>{t("set.ts.tgOpen")}</button></p>
  {:else}
    <p class="note">{t("set.ts.checking")}</p>
  {/if}
{/if}

<style>
  /* the row look is Settings' own (scoped there); kept to what these two pages use */
  section {
    border: 1px solid var(--line);
    border-radius: 8px;
  }
  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    padding: 9px 12px;
  }
  .row + .row {
    border-top: 1px solid var(--line);
  }
  .row.off {
    opacity: 0.55;
  }
  .row > span:first-child {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  small,
  .note,
  .state {
    color: var(--muted);
    font-size: 12px;
    line-height: 1.35;
  }
  .state.ok {
    color: var(--tx-green);
  }
  .state.soon {
    color: var(--tx-amber);
  }
  .state.gone {
    color: var(--tx-red);
  }
  .row code {
    font: 12px "SF Mono", Menlo, monospace;
  }
  .keys .acts {
    flex: none;
    align-items: center;
  }
  .state,
  .mini {
    flex: none;
    white-space: nowrap;
  }
  h4 {
    margin: 18px 0 8px;
    font-size: 13px;
  }
  .mini {
    padding: 4px 8px;
    border: 1px solid var(--btn-line);
    border-radius: 4px;
    background: var(--btn);
    color: var(--fg);
    font: inherit;
  }
  .mini.pri {
    border-color: var(--pri-line);
    color: var(--tx-blue);
  }
  .mini.danger {
    color: var(--tx-red);
  }
  .mini:disabled {
    opacity: 0.5;
  }
  .link {
    padding: 0;
    border: 0;
    background: none;
    color: var(--tx-blue);
    font: inherit;
  }
  .acts {
    display: flex;
    gap: 6px;
  }
  .errs,
  .warnbox {
    margin: 0 0 12px;
    padding: 10px 12px;
    border: 1px solid #b45309;
    border-radius: 6px;
    font-size: 12px;
  }
  .warnbox {
    margin: 18px 0 0;
    border-color: var(--line);
    color: var(--muted);
  }
  .shut {
    margin: 18px 0;
    border-color: var(--tx-red);
  }
  .shut p {
    margin: 6px 0;
  }
  .shut .acts {
    margin-top: 10px;
  }
  .qr {
    display: flex;
    gap: 18px;
    align-items: center;
    padding: 14px;
  }
  .qr svg {
    flex: none;
    width: 190px;
    height: 190px;
    border-radius: 6px;
  }
  .qr > div {
    display: flex;
    flex-direction: column;
    gap: 10px;
    min-width: 0;
  }
  .qr p {
    margin: 0;
  }
  .pick {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .pick small {
    margin-left: auto;
  }
  .pick small.bad {
    color: var(--red);
  }
  .pend {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .pend {
    padding: 14px;
  }
  ol {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin: 0;
    padding-left: 18px;
  }
  .words {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .words span {
    padding: 6px 12px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--bg);
    font: 600 15px "SF Mono", Menlo, monospace;
  }
  input[role="switch"] {
    flex: none;
    width: 28px;
    height: 16px;
    margin: 0;
    border-radius: 999px;
    background: var(--line) radial-gradient(circle 6px, #ffffff 99%, transparent 100%) no-repeat 2px center / 12px 12px;
    appearance: none;
    -webkit-appearance: none;
  }
  input[role="switch"]:checked {
    background-color: var(--pri-line);
    background-position: right 2px center;
  }
  input[role="switch"]:disabled {
    opacity: 0.5;
  }
</style>
