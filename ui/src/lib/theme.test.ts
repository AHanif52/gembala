// @ts-nocheck -- run by `npm test` (node --test), not part of the app build
// FR-117: both themes define the same color tokens, text tokens are readable, and components carry no fallback colors.
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { test } from "node:test";

const src = new URL("../", import.meta.url);
const css = readFileSync(new URL("lib/theme.css", src), "utf8"); // the tokens, shared by the main window and the tray panel

function block(selector: string): Record<string, string> {
  const at = css.indexOf(`${selector} {`);
  assert.notEqual(at, -1, `no ${selector} block`);
  const body = css.slice(at, css.indexOf("\n}", at));
  return Object.fromEntries([...body.matchAll(/^\s*(--[\w-]+):\s*([^;]+);/gm)].map((m) => [m[1], m[2]]));
}
const themes = { dark: block(":root"), light: block(':root[data-theme="light"]') };

function luminance(hex: string) {
  assert.match(hex, /^#[0-9a-f]{6}$/i);
  const [r, g, b] = [1, 3, 5].map((i) => {
    const v = parseInt(hex.slice(i, i + 2), 16) / 255;
    return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}
function contrast(a: string, b: string) {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}

test("both themes define the same tokens", () => {
  assert.deepEqual(Object.keys(themes.light).sort(), Object.keys(themes.dark).sort());
});

for (const [name, t] of Object.entries(themes)) {
  test(`${name}: text reaches 4.5:1 on every surface it is used on`, () => {
    const pairs = Object.keys(t)
      .filter((k) => k.startsWith("--tx-") || k === "--muted" || k === "--fg")
      .flatMap((k) => ["--bg", "--side", "--card"].map((s) => [k, s]));
    for (const s of ["--on", "--field", "--need-bg"]) pairs.push(["--fg", s], ["--muted", s]);
    for (const k of ["red", "green", "amber", "blue", "purple"]) pairs.push([`--tx-${k}`, "--on"]);
    pairs.push(["--tx-amber", "--need-bg"], ["--tx-purple", "--need-bg"], ["--need-fg", "--need-btn"]);
    pairs.push(["--pri-fg", "--pri-bg"], ["--fg", "--diff-add-bg"], ["--fg", "--diff-del-bg"]);
    const low = pairs.map(([a, b]) => ({ a, b, r: contrast(t[a], t[b]) })).filter((p) => p.r < 4.5);
    assert.deepEqual(low, []);
  });
  test(`${name}: accent lines and status dots reach 3:1`, () => {
    for (const k of ["--accent", "--dot-amber", "--dot-idle"]) for (const s of ["--bg", "--side", "--card"]) assert.ok(contrast(t[k], t[s]) >= 3, `${k} on ${s}`);
  });
  test(`${name}: the terminal uses the theme's background and its colors are readable`, () => {
    const tile = readFileSync(new URL("lib/Tile.svelte", src), "utf8");
    const body = tile.slice(tile.indexOf(`const ${name.toUpperCase()}: ITheme`)).split("};")[0];
    const c = Object.fromEntries([...body.matchAll(/(\w+): "(#[0-9a-f]{6})"/g)].map((m) => [m[1], m[2]]));
    assert.equal(c.background, t["--bg"]);
    assert.deepEqual(Object.entries(c).filter(([k, v]) => !/background|cursor|black$/i.test(k) && contrast(v, c.background) < 4.5), []);
  });
}

test("theme tokens are used without a fallback and exist", () => {
  const files = readdirSync(src, { recursive: true, encoding: "utf8" }).filter((f) => f.endsWith(".svelte"));
  assert.ok(files.length > 10);
  const bad = files.flatMap((f) =>
    [...readFileSync(new URL(f, src), "utf8").matchAll(/var\(\s*(--(?:tx|dot|pri|need|diff)-[\w-]+|--(?:accent|pri|warn|blue|field|on|rail))\s*([,)])/g)]
      .filter((m) => m[2] === "," || !(m[1] in themes.dark))
      .map((m) => `${f}: ${m[0]}`),
  );
  assert.deepEqual(bad, []);
});
