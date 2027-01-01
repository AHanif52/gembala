// TECH 76.3 stage d (pen 127): checkpoint marks in a Chat conversation. Each kept FR-70 turn (a snapshot at its end)
// gets "Checkpoint N" after the last row that came before the turn ended; oldest = 1. A turn that ended after every row
// sits after the last row, so it shows as soon as the daemon says it's kept (`pane.turns`), with no new row.

export type Turn = { i: number; start: number; end?: number | null };
export type Mark = { n: number; start: number; end: number };

/// row index -> the marks after that row; a turn that ended before the first row has no place and shows none
export function pointMarks(rows: { at?: number }[], turns: Turn[]): Map<number, Mark[]> {
  const m = new Map<number, Mark[]>();
  [...turns].filter((x) => x.end).sort((a, b) => a.end! - b.end!).forEach((x, n) => {
    const k = rows.findLastIndex((r) => (r.at ?? 0) <= x.end!);
    if (k >= 0) m.set(k, [...(m.get(k) ?? []), { n: n + 1, start: x.start, end: x.end! }]);
  });
  return m;
}

/// the turn a mark points at in a fresh `git.turns` list: `i` shifts once the oldest turn is dropped, start+end don't
export const turnOf = (turns: Turn[], mark: { start: number; end: number }) => turns.find((t) => t.start === mark.start && t.end === mark.end)?.i ?? null;
