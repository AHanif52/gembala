/// Pen A173: what was picked or written counts only for the question it was picked on.
/// `seq` moves with every new dialog; a question asked again with the same seq but new words counts as new too.
export type Mark = { seq: number; q: string };
export const same = (m: Mark | null, seq: number, q: string) => !!m && m.seq === seq && m.q === q;
/// the picked answer still on screen, or "" (nothing picked yet, or the question changed: pick again)
export const chosen = (m: Mark | null, key: string, seq: number, q: string, keys: string[]) => (same(m, seq, q) && keys.includes(key) ? key : "");
