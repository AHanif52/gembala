// One connection to one machine at a time. Rust moves encrypted messages (src-tauri/src/lib.rs); requests, retries, and
// the last known state live here.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { id as indo } from "./text";

export type Option = { key: string; label: string };
/// `ask` = what it wants to run (a permission); `question` alone = the agent asks the user something
/// `steps`: the agent's last steps above the dialog, newest last (pen A132 "Sebelum ini"; older daemons send none)
export type Dialog = { ask?: string; question?: string; why?: string; steps?: string[]; options?: Option[]; password?: boolean } | null;
/// `status: "asleep"` = a host's pane asleep (TECH 74.9): it has a `key`, `at` = since when, and no id, seq, last or dialog
export type Pane = { id: number; key?: string; name: string; title: string; ws: string; agent: string | null; status: string; said?: number; seq: number; at: number; last: string | null; structured: boolean; dialog: Dialog };
export type State = { machine: string; boot: string; write: boolean; names: Record<string, string>; panes: Pane[] };
export type Machine = { id: string; name: string; host: string };

const RETRY = 8;
const GRACE = 30000; // under the machine's own limit for a quiet phone (45 s)

export const net = $state({
  machines: [] as Machine[],
  ready: false, // machines read once
  cur: "", // id of the machine in front
  up: false,
  revoked: "", // id of a machine that refused this phone
  fatal: "", // error that retrying can't fix
  retry: 0, // seconds to the next try
  ms: 0,
  state: null as State | null,
  seen: 0, // when `state` was last true
  screen: { pane: 0, text: "" },
  words: null as { words: string[]; name: string; sent: boolean } | null,
  pairErr: "",
  added: [] as string[], // machines just added from the computer (TECH 79.7), for one notice
});

let conn = -1;
let seq = 0;
let trying = false;
let watched = 0;
const waits = new Map<number, { ok: (v: any) => void; no: (e: Error) => void; timer: number }>();
const cache = (m: string) => `state:${m}`;
/// when this phone last had a machine's state, in ms (0 = never)
export const lastSeen = (m: string): number => JSON.parse(localStorage.getItem(cache(m)) ?? "null")?.at ?? 0;

function drop(e: string) {
  for (const w of waits.values()) clearTimeout(w.timer), w.no(new Error(e));
  waits.clear();
}

export function call(method: string, params: object = {}): Promise<any> {
  const n = ++seq;
  return new Promise((ok, no) => {
    if (!net.up) return no(new Error("offline"));
    // the first list of installed agents runs each of them once: give the machine time
    const timer = setTimeout(() => (waits.delete(n), no(new Error("unreachable"))), 20000) as unknown as number;
    waits.set(n, { ok, no, timer });
    invoke("send", { msg: { id: n, method, params } }).catch((e) => (clearTimeout(timer), waits.delete(n), no(new Error(String(e)))));
  });
}

/// The connection may be coming back right now (return from the lock screen)
export async function ready(ms = 8000) {
  for (const t0 = Date.now(); !net.up && Date.now() - t0 < ms; ) await new Promise((f) => setTimeout(f, 100));
}

// the `proto` that `connect` in src-tauri/src/lib.rs sends in hello
const PROTO = 1;

export function watch(pane: number) {
  watched = pane;
  // leaving a pane (0) keeps its last screen: the daemon sends a screen only when it changed, so an idle
  // pane opened again would otherwise stay blank
  if (pane && net.screen.pane !== pane) net.screen = { pane, text: "" };
  if (net.up) void call("watch", { pane }).catch(() => {});
}

function wipe(m: string) {
  localStorage.removeItem(cache(m));
  if (net.cur === m) (net.state = null), (net.screen = { pane: 0, text: "" });
}

function onMsg(c: number, v: any) {
  if (net.words && c === conn) {
    if (v.event === "paired" && v.params.ok) {
      net.words = null;
      void reload(v.params.id);
    } else if (v.error || v.event === "closed" || v.event === "paired") {
      net.words = null;
      net.pairErr = v.error ?? "bad_code";
    }
    return;
  }
  if (c !== conn) return;
  if (v.error && v.id === undefined) {
    // refused before anything else: a removed phone keeps nothing of that machine (FR-123 (9))
    if (v.error === "not_paired") wipe(net.cur), (net.revoked = net.cur);
    // TECH 79.4: the machine says which version it speaks (older daemons don't), so name the side to update
    else if (v.error === "version_mismatch" && typeof v.proto === "number") net.fatal = v.proto > PROTO ? "app_old" : "machine_old";
    else net.fatal = v.error;
    net.up = false;
    drop("offline");
    return;
  }
  if (v.id !== undefined) {
    const w = waits.get(v.id);
    waits.delete(v.id);
    if (w) clearTimeout(w.timer), v.error ? w.no(Object.assign(new Error(v.error), { detail: v.detail })) : w.ok(v.result);
    return;
  }
  if (v.event === "state") {
    if (!net.up) (net.up = true), watched && watch(watched);
    net.state = v.params;
    net.seen = Date.now();
    localStorage.setItem(cache(net.cur), JSON.stringify({ at: net.seen, state: v.params }));
  }
  if (v.event === "screen" && v.params.pane === watched) net.screen = v.params;
  if (v.event === "machines" && v.params.added?.length) {
    net.added = v.params.added;
    void invoke<Machine[]>("machines").then((m) => (net.machines = m), () => {});
  }
  if (v.event === "closed") {
    net.up = false;
    drop("offline");
    if (!net.revoked && !net.fatal) net.retry = RETRY;
  }
}

export async function open(m = net.cur) {
  if (m !== net.cur) {
    net.cur = m;
    localStorage.setItem("cur", m);
    const old = JSON.parse(localStorage.getItem(cache(m)) ?? "null");
    net.state = old?.state ?? null;
    net.seen = old?.at ?? 0;
    watched = 0;
  }
  if (!m || trying) return;
  trying = true;
  net.up = false;
  net.revoked = net.fatal = "";
  net.retry = 0;
  drop("offline");
  conn = -1;
  const early: any[] = [];
  held = early;
  try {
    conn = await invoke<number>("connect", { id: m, lang: indo ? "id" : "en" });
    // the machine may have spoken before `connect` returned the number
    held = null;
    for (const p of early) onMsg(p.conn, p.msg);
  } catch (e) {
    held = null;
    if (["no_keystore", "key_lost"].includes(String(e))) net.fatal = String(e);
    else net.retry = RETRY;
  } finally {
    trying = false;
    if (net.cur !== m) void open(net.cur);
  }
}
let held: any[] | null = null;

export async function reload(pick?: string) {
  net.machines = await invoke<Machine[]>("machines").catch(() => []);
  net.ready = true;
  const want = pick ?? localStorage.getItem("cur") ?? "";
  const m = net.machines.find((x) => x.id === want) ?? net.machines[0];
  if (!m) return void ((net.cur = ""), (net.state = null));
  await open(m.id);
}

export async function pair(url: string) {
  net.pairErr = "";
  net.up = false;
  net.retry = 0;
  const early: any[] = [];
  held = early;
  try {
    const r = await invoke<{ conn: number; words: string[]; name: string }>("pair", { url, name: phoneName() });
    conn = r.conn;
    net.words = { words: r.words, name: r.name, sent: false };
  } catch (e) {
    net.pairErr = String(e);
  }
  held = null;
  for (const p of early) onMsg(p.conn, p.msg);
}
export async function confirm() {
  if (!net.words) return;
  net.words.sent = true;
  await invoke("send", { msg: { method: "confirm" } }).catch(() => {});
}
export async function cancelPair() {
  net.words = null;
  await invoke("hang_up").catch(() => {});
}

export async function forget(m: string) {
  if (m === net.cur) await invoke("hang_up").catch(() => {});
  wipe(m);
  await invoke("forget", { id: m }).catch(() => {});
  net.revoked = "";
  net.cur = "";
  await reload();
}

/// Android puts the model in the user agent: "(Linux; Android 16; Pixel 8 Build/…)"
// the name the computer lists this phone under: sent once when pairing, the daemon keeps the first 40 characters
export const phoneName = () => /Android [^;]+; ([^;)]+?)(?: Build|;|\))/.exec(navigator.userAgent)?.[1] ?? "HP";

export function start() {
  void listen<{ conn: number; msg: any }>("link", ({ payload: p }) => (held ? held.push(p) : onMsg(p.conn, p.msg))).then(() => reload());
  setInterval(() => {
    if (document.hidden || !net.cur || net.words) return;
    if (net.retry > 0 && --net.retry === 0) void open();
  }, 1000);
  setInterval(() => {
    if (!net.up) return;
    const t0 = performance.now();
    call("ping").then(() => (net.ms = Math.round(performance.now() - t0))).catch(() => {});
  }, 15000);
  // in the background the phone lets go and comes back on return: no battery spent, the Telegram bot does the alerts.
  // Not at once: the phone's own lock screen (SEC-45 (8)) hides the page too, and its answer still has to go out.
  let left = 0;
  let timer = 0;
  const letGo = () => {
    net.up = false;
    drop("offline");
    void invoke("hang_up").catch(() => {});
  };
  document.addEventListener("visibilitychange", () => {
    if (net.words || !net.cur) return;
    clearTimeout(timer);
    if (document.hidden) (left = Date.now()), (timer = setTimeout(letGo, GRACE) as unknown as number);
    else if (!net.up || Date.now() - left > GRACE) void open();
  });
}
