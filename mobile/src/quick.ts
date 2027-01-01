import type { Dialog } from "./net.svelte.ts";

// the daemon's words for a one-time yes (telegram.rs option_label); "Izinkan terus" and raw agent text are not in here
const ONCE = ["Izinkan", "Izinkan sekali", "Allow", "Allow once"];

/// Pen A131: the two buttons on a home card, only for a plain one-time permission whose whole command is shown.
/// Anything else (a question, a password, "allow always" first, raw option text, a cut command, no clear no) opens the pane.
export function quickOf(d: Dialog, write: boolean): { yes: string; no: string } | null {
  const o = d?.options ?? [];
  const no = o.find((x) => x.key === "esc");
  if (!write || !d?.ask || d.password || d.ask.endsWith("…") || !no || o[0] === no) return null;
  return ONCE.includes(o[0].label.replace(/^\d+\.\s*/, "")) ? { yes: o[0].key, no: no.key } : null;
}
