// FR-132 (TECH 84.3, pen 320 and 321): the review queue as the daemon's `review.list` and `review.get` tell it.

export type Item = {
  id: number; host: string; pane: number | null; name: string; agent: string; workspace: string; folder: string | null;
  start: number; end: number; title?: string; summary?: string; files: number; add?: number; del?: number; notes?: number;
  done?: number | null; commit?: string; answer?: boolean; alive: boolean; gone: boolean; moved?: boolean;
};
export type RFile = { path: string; add: number | null; del: number | null; hash: string; seen: boolean; again: boolean; dirty: boolean; with: string[] };
export type Note = { file: string; line: number; side: "new" | "old"; quote: string; text: string };

export const keyOf = (i: Item) => `${i.host}:${i.id}`;

/** Waiting ones oldest first (the agent that finished first is read first); today's checked ones newest first */
export function split(items: Item[], now: number): { open: Item[]; today: Item[] } {
  const day = new Date(now).setHours(0, 0, 0, 0) / 1000;
  return {
    open: items.filter((i) => !i.done).sort((a, b) => a.end - b.end),
    today: items.filter((i) => i.done && i.done >= day).sort((a, b) => b.done! - a.done!),
  };
}

/** The row after `cur` in the queue, round to the first one */
export function next(open: Item[], cur: Item): Item | undefined {
  const i = open.findIndex((x) => keyOf(x) === keyOf(cur));
  return [...open.slice(i + 1), ...open.slice(0, Math.max(i, 0))][0];
}

/** The line notes as one message: file and line, the line itself, what the user wrote */
export const noteText = (notes: Note[], head: string, at: (n: Note) => string) =>
  [head, ...notes.filter((n) => n.text.trim()).map((n) => `${at(n)}\n> ${n.quote.trim()}\n${n.text.trim()}`)].join("\n\n");
