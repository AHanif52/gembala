// A terminal drawn for a computer's width, on a phone held upright: lines wrap under their own indent, and what only
// makes sense at full width (rules, box sides, the gap before right-aligned text) is taken out. The turned view
// (PaneView) shows the screen as it is.
/// `hang`: the line opens with a mark (●, └, >), so what wraps goes under the words after it
export type Line = { indent: number; hang: boolean; text: string } | null; // null = a rule across the screen

const RULE = /^[\s─━═╌┄▔▁╭╮╰╯┌┐└┘├┤┬┴┼_-]{8,}$/;

export function fold(screen: string): Line[] {
  const out: Line[] = [];
  for (const raw of screen.split("\n")) {
    if (raw.trim() && RULE.test(raw)) {
      if (out.at(-1) !== null || !out.length) out.push(null);
      continue;
    }
    const line = raw
      .replace(/^(\s*)[│┃](.*?)[│┃]?\s*$/, (_, a, b) => a + b.replace(/^ /, ""))
      .replace(/[─━═]{4,}/g, "──")
      .trimEnd();
    const body = line.trimStart();
    // one blank line is enough to tell two blocks apart
    if (!body && (!out.length || out.at(-1)?.text === "")) continue;
    out.push({ indent: Math.min(line.length - body.length, 8), hang: /^[^\p{L}\p{N}\s] /u.test(body), text: body.replace(/ {4,}/g, "  ") });
  }
  while (out.at(-1)?.text === "") out.pop();
  return out;
}

/// columns the screen uses, for a letter size at which all of it fits
export const cols = (screen: string) => Math.max(20, ...screen.split("\n").map((l) => [...l.trimEnd()].length));
