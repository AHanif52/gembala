// FR-87 (TECH 27): the one list of notification kinds. Banner, bell, "Butuh lu" strip and Telegram use the same words.
// Pure functions only: `plan` takes the clock as an argument so the replace/repeat/merge/withdraw rules are tested without the app.

export type NoticeKind = "permission" | "answer" | "password" | "limit" | "approve" | "failed" | "done";

export type NoticeNotify = Partial<Record<"on_blocked" | "on_done" | "on_permission" | "on_answer" | "on_password" | "on_limit" | "on_approve" | "on_failed" | "sound" | "sound_done", boolean>>;

type Spec = {
  bounce: boolean; // Dock jumps (needs you now)
  loud: boolean; // plays the sound when [notify].sound is on; done is the exception (`sound_done`)
  waits: boolean; // the pane stays blocked until answered: the banner is withdrawn once it isn't
  act: "answer" | "open"; // the action line of the banner
};

// urgency (BRD FR-87 6): permission/answer/password = sound + bounce; limit/failed (and approve) = sound + badge; done = badge only
export const KINDS: Record<NoticeKind, Spec> = {
  permission: { bounce: true, loud: true, waits: true, act: "answer" },
  answer: { bounce: true, loud: true, waits: true, act: "answer" },
  password: { bounce: true, loud: true, waits: true, act: "answer" },
  approve: { bounce: false, loud: true, waits: true, act: "open" },
  limit: { bounce: false, loud: true, waits: false, act: "open" },
  failed: { bounce: false, loud: true, waits: false, act: "open" },
  done: { bounce: false, loud: false, waits: false, act: "open" },
};

/// i18n key of the word for a kind (`notice.permission` …)
export const wordKey = (k: NoticeKind) => `notice.${k}` as const;
export const actKey = (k: NoticeKind) => `notice.act.${KINDS[k].act}` as const;

/// `blocked` status → kind: only "waiting for an answer" (FR-84) is its own kind; every other reason is a permission-type ask
export const blockedKind = (reasonKey: string | undefined): NoticeKind => (reasonKey === "reason.input" ? "answer" : "permission");

/// [notify] switch: permission/answer/password sit under `on_blocked` (older configs only had that one); the rest have their own.
/// A missing key (older daemon) counts as on.
export function enabled(k: NoticeKind, n: NoticeNotify): boolean {
  if (k === "done") return n.on_done !== false;
  const own = n[`on_${k}` as keyof NoticeNotify] !== false;
  return k === "permission" || k === "answer" || k === "password" ? n.on_blocked !== false && own : own;
}

export const soundOn = (k: NoticeKind, n: NoticeNotify) => (KINDS[k].loud ? n.sound !== false : n.sound_done === true);

/// where a banner says it happened: `Workspace › Tab`; the tab only when a person named it (never the task label, FR-69/SEC-33)
export const where = (ws: string, tab: string) => [ws, tab].filter(Boolean).join(" › ");

export type Banner = { title: string; body: string; pane: number; sound: boolean; bounce: boolean };
export type Plan = { show?: Banner; remove: string[] };
type Shown = { kind: NoticeKind; at: number; title: string };
export type NoticeState = { by: Map<number, Shown>; batch: { panes: number[]; at: number } | null };
export const newState = (): NoticeState => ({ by: new Map(), batch: null });

export const REPEAT_MS = 60_000; // the same kind on the same pane inside this window doesn't ring again
export const MERGE_MS = 5_000; // done on several panes inside this window = one banner

export type Event = {
  pane: number;
  kind: NoticeKind;
  now: number;
  title: string; // "name · agent"
  body: string; // "event · Workspace › Tab\naction"
  sound: boolean;
  merged: (n: number) => { title: string; body: string }; // "3 panes done"; body of the newest pane's workspace
};

/// What to do for one event: nothing, a banner (with the titles it replaces to withdraw), or a merged "N done" banner.
export function plan(st: NoticeState, e: Event): Plan {
  const prev = st.by.get(e.pane);
  if (prev && prev.kind === e.kind && e.now - prev.at < REPEAT_MS) return { remove: [] };
  const remove: string[] = prev ? [prev.title] : [];
  const spec = KINDS[e.kind];
  if (e.kind === "done" && st.batch && e.now - st.batch.at < MERGE_MS) {
    // a later done joins the batch: earlier single banners and the previous merged one are replaced by one count
    const panes = [...st.batch.panes.filter((p) => p !== e.pane), e.pane];
    const m = e.merged(panes.length);
    for (const p of panes) {
      const t = st.by.get(p)?.title;
      if (t && !remove.includes(t)) remove.push(t);
    }
    st.batch = { panes, at: e.now };
    for (const p of panes) st.by.set(p, { kind: "done", at: p === e.pane ? e.now : (st.by.get(p)?.at ?? e.now), title: m.title });
    return { remove, show: { ...m, pane: e.pane, sound: e.sound, bounce: false } };
  }
  if (e.kind === "done") st.batch = { panes: [e.pane], at: e.now };
  st.by.set(e.pane, { kind: e.kind, at: e.now, title: e.title });
  return { remove, show: { title: e.title, body: e.body, pane: e.pane, sound: e.sound, bounce: spec.bounce } };
}

/// The pane stopped waiting (answered, closed, or the card is gone): titles to withdraw, and the next event of that kind rings again.
export function settle(st: NoticeState, pane: number): string[] {
  const prev = st.by.get(pane);
  if (!prev || !KINDS[prev.kind].waits) return [];
  st.by.delete(pane);
  return [prev.title];
}

/// The window is being looked at: every banner of the app goes, and the next events start fresh.
export function clear(st: NoticeState): string[] {
  const titles = [...new Set([...st.by.values()].map((s) => s.title))];
  st.by.clear();
  st.batch = null;
  return titles;
}

export type AppName = "terminal" | "chat";
/// FR-121 pen 155 (TECH 76.4): the one app that posts an OS banner, so a notice comes once with both apps open. It is the
/// app a notification should open (`opens`; "last" = the app whose window was in front last), or the running one when
/// that app isn't connected. `apps` empty = a daemon from before `ui.focus` (still running after an update): Terminal,
/// which posted every banner then, so a closed chosen app never leaves nobody posting.
export function bannerApp(opens: string | undefined, last: string | undefined, apps: string[]): AppName {
  const want: AppName = opens === "chat" || opens === "terminal" ? opens : last === "chat" ? "chat" : "terminal";
  if (!apps.length) return "terminal";
  if (apps.includes(want)) return want;
  return apps.includes("terminal") ? "terminal" : "chat";
}

/// FR-128 (TECH 77.2): one row of the daemon's notification history (`notes.list`, newest first). `at` in unix seconds;
/// `key` = the pane's history key, so a row finds its pane again after a restart; no task label or screen text.
export type NoteRow = { id: number; key: string; pane: number; agent: string; kind: NoticeKind; reason: string; at: number; seen: boolean };
export type NoteGroup = "unseen" | "today" | "yesterday" | "older";

/// pen 190: not seen yet first, then seen ones by local day; empty groups are left out
export function noteGroups<T extends { seen: boolean; at: number }>(rows: T[], now: number): { g: NoteGroup; rows: T[] }[] {
  const today = new Date(now);
  today.setHours(0, 0, 0, 0);
  const yesterday = new Date(today);
  yesterday.setDate(today.getDate() - 1);
  const of = (r: T): NoteGroup => (!r.seen ? "unseen" : r.at * 1000 >= +today ? "today" : r.at * 1000 >= +yesterday ? "yesterday" : "older");
  return (["unseen", "today", "yesterday", "older"] as const).map((g) => ({ g, rows: rows.filter((r) => of(r) === g) })).filter((x) => x.rows.length);
}

/// the rows still waiting on you: only a pane's newest row can be, and only while its pane still waits for that kind
/// (an older permission of a pane that asks again was answered). `rows` newest first, as `notes.list` gives them.
export function stillOpen(rows: { id: number; key: string; kind: NoticeKind }[], waits: (key: string, kind: NoticeKind) => boolean): Set<number> {
  const open = new Set<number>(), saw = new Set<string>();
  for (const r of rows) {
    if (saw.has(r.key)) continue;
    saw.add(r.key);
    if (KINDS[r.kind].waits && waits(r.key, r.kind)) open.add(r.id);
  }
  return open;
}

/// pen 189: the mark on a pane's sidebar row. Only its newest row counts, only an unseen done or failed, and only while the
/// pane is quiet now: working again, waiting on you or out of limit shows that instead (History keeps the row).
export function rowMark<T extends { key: string; kind: NoticeKind; seen: boolean }>(rows: T[], key: string, pane: { status: string; limit: boolean }): T | null {
  const r = rows.find((x) => x.key === key);
  if (!r || r.seen || (r.kind !== "done" && r.kind !== "failed")) return null;
  return pane.limit || ["working", "blocked", "approve"].includes(pane.status) ? null : r;
}

/// FR-128 (TECH 77.3 `where()`): where an event shows. No Gembala window looked at = the banner (FR-87); its pane on
/// screen = nothing; the window looked at with the sidebar open (Terminal) = the sidebar row and the bell; the sidebar
/// folded, or Gembala Chat = a pop up.
export type Place = "none" | "mark" | "popup" | "banner";
export function placeOf(o: { seen: boolean; visible: boolean; sidebar: boolean; chat: boolean }): Place {
  if (!o.seen) return "banner";
  if (o.visible) return "none";
  return o.sidebar && !o.chat ? "mark" : "popup";
}

/// FR-128 pen 191/193: one pop up; `msg` = the engine message id an approve pop up answers
/// `dur` (ms) = how long the turn that just finished worked; `files` = files its FR-70 snapshot changed (pen 193)
/// a stopped harness stage (TECH 77.3 "gagal"): Ulangi = `harness.restart {run, from: step}` when `retry`; `fix` = the
/// run's worker pane that "Suruh <agent> benerin" writes into; `lines` = the end of test.log for a shell stage
export type Fail = { run: string; step: number; retry: boolean; title: string; lines: string[]; fix?: number; ask: string };
export type Popup = { id: number; pane: number; kind: NoticeKind; at: number; msg?: string; dur?: number; files?: number; fail?: Fail };

/// a pane dialog as `pane.dialogs` gives it (FR-99)
export type PopDialog = { password?: boolean; ask?: string; question?: string; options?: { key: string; label: string }[] };
// the daemon's words for a one-time yes (telegram.rs option_label); "Izinkan terus" and raw agent text are not in here
const ONCE = ["Izinkan", "Izinkan sekali", "Allow", "Allow once"];
/// FR-128 item 3 (the rule of quickOf in mobile/src/quick.ts): Tolak/Izinkan sekali right in a pop up only for a plain
/// one-time permission whose whole command is shown; a cut command, a password, "allow always" first, raw option text
/// or no clear no = only "Buka pane"
export function popQuick(d: PopDialog | undefined): { yes: string; no: string } | null {
  const o = d?.options ?? [];
  const no = o.find((x) => x.key === "esc");
  if (!d?.ask || d.password || d.ask.endsWith("…") || !no || o[0] === no) return null;
  return ONCE.includes(o[0].label.replace(/^\d+\.\s*/, "")) ? { yes: o[0].key, no: no.key } : null;
}
/// a question is answered in a pop up only when its whole text and its choices are there
export const popChoices = (d: PopDialog | undefined) => (d?.question && !d.question.endsWith("…") && !d.password && d.options?.length ? d.options : null);
/// FR-128: an answer button takes no click this long after the stack moved, so a click meant for what was under the
/// cursor never answers a pop up that just slid there
export const POP_SETTLE_MS = 500;
export const popReady = (movedAt: number, now: number) => now - movedAt >= POP_SETTLE_MS;

/// FR-128 (pen 194): one `status.log` row, unix seconds
export type StatusRow = { key: string; pane: number; agent: string; status: string; at: number };
export type LaneTone = "work" | "done" | "failed" | "wait";
export type Lane = { key: string; pane: number; agent: string; segs: { from: number; to: number; tone: LaneTone }[]; end: { tone: LaneTone; at: number } };
const LANE_ORDER: LaneTone[] = ["wait", "failed", "done", "work"];
/// "Selama lu pergi": one lane per agent that did something between `since` and `now`. A stretch of work is coloured by
/// how it ended (done = green, a failure inside it = red, still going or then waiting = blue); waiting is amber; done and
/// idle leave the track empty. Failures come from History rows (`failed`), so a shell command, which has no status log,
/// still gets its red mark. Waiting lanes first, then failed, done, working.
export function awayLanes(rows: StatusRow[], fails: { key: string; pane: number; agent?: string; at: number }[], since: number, now: number): Lane[] {
  const keys = [...new Set([...rows, ...fails].map((r) => r.key))];
  const lanes: Lane[] = [];
  for (const key of keys) {
    const rs = rows.filter((r) => r.key === key).sort((a, b) => a.at - b.at);
    const fs = fails.filter((f) => f.key === key && f.at > since && f.at <= now).map((f) => f.at).sort((a, b) => a - b);
    const inside = rs.filter((r) => r.at > since && r.at <= now);
    if (!inside.length && !fs.length) continue;
    const before = rs.filter((r) => r.at <= since).at(-1);
    const pts = [...(before ? [{ ...before, at: since }] : []), ...inside];
    const segs: Lane["segs"] = [];
    pts.forEach((r, i) => {
      const to = pts[i + 1]?.at ?? now;
      const next = pts[i + 1]?.status;
      if (r.status === "blocked") segs.push({ from: r.at, to, tone: "wait" });
      else if (r.status === "working")
        segs.push({ from: r.at, to, tone: fs.some((f) => f > r.at && f <= to) ? "failed" : next === "done" || next === "idle" ? "done" : "work" });
    });
    for (const f of fs) if (!segs.some((g) => g.tone === "failed" && f > g.from && f <= g.to)) segs.push({ from: f, to: f, tone: "failed" });
    const last = inside.at(-1) ?? before;
    const lastFail = fs.at(-1) ?? 0;
    const end: Lane["end"] =
      lastFail && lastFail >= (last?.at ?? 0) - 5 ? { tone: "failed", at: lastFail }
      : last?.status === "blocked" ? { tone: "wait", at: last.at }
      : last?.status === "working" ? { tone: "work", at: last.at }
      : { tone: "done", at: last?.at ?? since };
    const who = rs.at(-1) ?? fails.find((f) => f.key === key)!;
    lanes.push({ key, pane: who.pane, agent: who.agent ?? "", segs, end });
  }
  return lanes.sort((a, b) => LANE_ORDER.indexOf(a.end.tone) - LANE_ORDER.indexOf(b.end.tone) || a.end.at - b.end.at);
}
/// shown once, when the person comes back after more than 15 minutes away
export const AWAY_MIN_S = 15 * 60;

/// FR-128 (TECH 77.3): where this app shows an event; both apps run it and exactly one place comes out. The window
/// looked at (`seen`, only one has focus) decides by placeOf; while some Gembala window is looked at (`focused` from
/// daemon.info) the others show nothing; with none looked at, the one app FR-121 picks posts the banner. "Diemin" holds
/// pop ups and banners, not marks. Who noted the event first (notes.add `fresh`) plays no part: that is History only.
export function deliver(o: {
  me: AppName; seen: boolean; focused?: boolean; visible: boolean; sidebar: boolean;
  opens?: string; last?: string; apps: string[]; muted: boolean;
}): Place {
  if (o.seen) {
    const p = placeOf({ seen: true, visible: o.visible, sidebar: o.sidebar, chat: o.me === "chat" });
    return o.muted && p === "popup" ? "none" : p;
  }
  if (o.focused || o.muted) return "none";
  return bannerApp(o.opens, o.last, o.apps) === o.me ? "banner" : "none";
}

/// FR-128 pen 195: the panel adds up to the icon's number. It answers waiting panes and messages itself; the rest of
/// what the strip counts (an agent asking to open one, a recipe stage, a cut-off agent…) is one "N lainnya" line.
export const trayRest = (total: number, shown: number) => Math.max(0, total - shown);

/// FR-128 pen 193 (FR-87 item 5, the banner rule MERGE_MS): done pop ups that came within 5 s of each other show as
/// one "N agent selesai" card, in the place of the first; `open` = "Lihat satu-satu" was pressed. One alone stays itself.
export function popStack<T extends { kind: string; at: number }>(items: T[], open: boolean): (T | { group: T[] })[] {
  if (open) return items;
  const out: (T | { group: T[] })[] = [];
  let g: T[] | null = null;
  for (const x of items) {
    if (x.kind === "done" && g && x.at - g[0].at < MERGE_MS) g.push(x);
    else if (x.kind === "done") out.push({ group: (g = [x]) });
    else out.push(x);
  }
  return out.map((x) => ("group" in x && x.group.length === 1 ? x.group[0] : x));
}

/// TECH 77.3: run caps and recipe problems stop the same way again, and a run the user stopped didn't fail
const NO_RETRY = ["stopped", "total", "cost", "no_agent", "no_checker"];
export const retryable = (halt: string | null, step: number | null) => step != null && !!halt && !NO_RETRY.includes(halt);
/// the run's worker: the last agent work stage at or before the stopped one that still has a pane
export function fixPane(steps: { kind: string; shell: boolean; human: boolean; pane: number | null }[], at: number): number | undefined {
  for (let i = Math.min(at, steps.length - 1); i >= 0; i--) {
    const s = steps[i];
    if (s.kind === "work" && !s.shell && !s.human && s.pane != null) return s.pane;
  }
}
export const lastLines = (log: string, n = 2) => log.split("\n").map((l) => l.trimEnd()).filter((l) => l.trim()).slice(-n);
/// "Suruh benerin" adds under what is already typed in that pane's box, never over it
export const appendDraft = (draft: string, text: string) => (draft.trim() ? `${draft.trimEnd()}\n\n${text}` : text);

/// done and failed pop ups go 5 s after they came, or after the cursor/focus left them or Ulangi got its answer;
/// never while held (`free` = when the hold ended)
export const POP_LIVE_MS = 5_000;
export const popGone = (at: number, free: number | undefined, held: boolean, now: number) => !held && now - Math.max(at, free ?? 0) >= POP_LIVE_MS;
