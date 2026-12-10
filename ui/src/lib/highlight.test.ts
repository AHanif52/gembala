// @ts-nocheck -- run by `npm test` (node --test), not part of the app build
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  MAX_HIGHLIGHT_BYTES,
  MAX_LINE_CHARS,
  highlightLang,
  highlightLines,
  splitCodeLines,
} from "./highlight.ts";

function checkLossless(pathOrExt: string, text: string) {
  const lines = splitCodeLines(text);
  const rows = highlightLines(pathOrExt, text);
  assert.equal(rows.length, lines.length, `${pathOrExt}: line count mismatch`);
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    const spans = rows[i];
    if (line.length === 0) {
      assert.deepEqual(spans, [], `${pathOrExt} line ${i + 1}: empty line should have no spans`);
      continue;
    }
    let pos = 0;
    let rebuilt = "";
    for (const sp of spans) {
      assert.equal(sp.start, pos, `${pathOrExt} line ${i + 1}: gap or overlap`);
      assert.ok(sp.end > sp.start, `${pathOrExt} line ${i + 1}: empty span`);
      rebuilt += line.slice(sp.start, sp.end);
      pos = sp.end;
    }
    assert.equal(pos, line.length, `${pathOrExt} line ${i + 1}: incomplete coverage`);
    assert.equal(rebuilt, line, `${pathOrExt} line ${i + 1}: text altered`);
  }
  return { lines, rows };
}

function tokens(pathOrExt: string, text: string) {
  const { lines, rows } = checkLossless(pathOrExt, text);
  return rows.map((spans, i) =>
    spans.filter((s) => s.cls !== null).map((s) => [lines[i].slice(s.start, s.end), s.cls]),
  );
}

test("SQL mockup query highlights comments, keywords, functions, strings, and numbers case-insensitively", () => {
  const sql = [
    "-- pesanan per pelanggan, 30 hari terakhir",
    "SELECT c.id, c.nama, COUNT(o.id) AS jumlah,",
    "       SUM(o.total) AS omzet",
    "FROM pelanggan c",
    "JOIN pesanan o ON o.pelanggan_id = c.id",
    "WHERE o.dibuat >= now() - interval '30 days'",
    "  AND o.status = 'lunas'",
    "GROUP BY c.id, c.nama",
    "HAVING SUM(o.total) > 1000000",
    "ORDER BY omzet DESC",
    "LIMIT 50;",
    "",
    "-- indeks yang dipakai query di atas",
    "create index if not exists pesanan_dibuat_idx on pesanan (dibuat);",
  ].join("\n") + "\n";

  const t = tokens("db/q.SQL", sql);
  assert.deepEqual(t[0], [["-- pesanan per pelanggan, 30 hari terakhir", "cmt"]]);
  assert.deepEqual(t[1], [["SELECT", "kw"], ["COUNT", "ty"], ["AS", "kw"]]);
  assert.deepEqual(t[2], [["SUM", "ty"], ["AS", "kw"]]);
  assert.deepEqual(t[5], [["WHERE", "kw"], ["now", "ty"], ["interval", "kw"], ["'30 days'", "str"]]);
  assert.deepEqual(t[6], [["AND", "kw"], ["'lunas'", "str"]]);
  assert.deepEqual(t[8], [["HAVING", "kw"], ["SUM", "ty"], ["1000000", "num"]]);
  assert.deepEqual(t[10], [["LIMIT", "kw"], ["50", "num"]]);
  assert.deepEqual(t[11], []);
  assert.deepEqual(t[13], [["create", "kw"], ["index", "kw"], ["if", "kw"], ["not", "kw"], ["exists", "kw"], ["on", "kw"]]);
});

test("SQL handles multiline block comments, -- inside strings, escaped quotes, and $$ dollar strings", () => {
  const blockCmt = "SELECT 1 /* start\nstill comment\nend */ + 2;";
  const t1 = tokens("q.sql", blockCmt);
  assert.deepEqual(t1[0], [["SELECT", "kw"], ["1", "num"], ["/* start", "cmt"]]);
  assert.deepEqual(t1[1], [["still comment", "cmt"]]);
  assert.deepEqual(t1[2], [["end */", "cmt"], ["2", "num"]]);

  const strDash = "SELECT 'it''s -- not /* a comment' -- real comment";
  const t2 = tokens("q.sql", strDash);
  assert.deepEqual(t2[0], [
    ["SELECT", "kw"],
    ["'it''s -- not /* a comment'", "str"],
    ["-- real comment", "cmt"],
  ]);

  const dollar = "CREATE FUNCTION f() RETURNS text AS $fn$\nSELECT '-- inside' + $1;\n$fn$ LANGUAGE sql;\nSELECT $$a\nb$$, true, null;";
  const t3 = tokens("q.sql", dollar);
  assert.deepEqual(t3[0], [
    ["CREATE", "kw"], ["FUNCTION", "kw"], ["RETURNS", "kw"], ["text", "ty"], ["AS", "kw"], ["$fn$", "str"],
  ]);
  assert.deepEqual(t3[1], [["SELECT '-- inside' + $1;", "str"]]);
  assert.deepEqual(t3[2], [["$fn$", "str"], ["LANGUAGE", "kw"]]);
  assert.deepEqual(t3[3], [["SELECT", "kw"], ["$$a", "str"]]);
  assert.deepEqual(t3[4], [["b$$", "str"], ["true", "lit"], ["null", "lit"]]);
});

test("data family (json, yaml, toml, ini/conf) highlights keys, strings, numbers, literals, and comments", () => {
  const j = tokens("a.json", '{"name": "gembala", "count": 42, "ok": true, "err": null}');
  assert.deepEqual(j[0], [
    ['"name"', "key"], ['"gembala"', "str"], ['"count"', "key"], ["42", "num"],
    ['"ok"', "key"], ["true", "lit"], ['"err"', "key"], ["null", "lit"],
  ]);

  const y = tokens("cfg.yml", "# header\nservice:\n  - port: 8080 # web\n  enabled: false\n  tag: 'v1'");
  assert.deepEqual(y[0], [["# header", "cmt"]]);
  assert.deepEqual(y[1], [["service", "key"]]);
  assert.deepEqual(y[2], [["port", "key"], ["8080", "num"], ["# web", "cmt"]]);
  assert.deepEqual(y[3], [["enabled", "key"], ["false", "lit"]]);
  assert.deepEqual(y[4], [["tag", "key"], ["'v1'", "str"]]);

  const toml = tokens("Cargo.toml", '[package]\nname = "gembala"\nport = 8080\ndoc = """\nline 2\n""" # note');
  assert.deepEqual(toml[0], [["[package]", "kw"]]);
  assert.deepEqual(toml[1], [["name", "key"], ['"gembala"', "str"]]);
  assert.deepEqual(toml[2], [["port", "key"], ["8080", "num"]]);
  assert.deepEqual(toml[3], [["doc", "key"], ['"""', "str"]]);
  assert.deepEqual(toml[4], [["line 2", "str"]]);
  assert.deepEqual(toml[5], [['"""', "str"], ["# note", "cmt"]]);

  const ini = tokens("app.conf", "; comment\n[db]\nhost = 'localhost' # local\nssl = true\nmax = 10");
  assert.deepEqual(ini[0], [["; comment", "cmt"]]);
  assert.deepEqual(ini[1], [["[db]", "kw"]]);
  assert.deepEqual(ini[2], [["host", "key"], ["'localhost'", "str"], ["# local", "cmt"]]);
  assert.deepEqual(ini[3], [["ssl", "key"], ["true", "lit"]]);
  assert.deepEqual(ini[4], [["max", "key"], ["10", "num"]]);
});

test("code languages (sh, py, js/ts, rs, go, java, css, html/xml) highlight cleanly and stay lossless", () => {
  const sh = tokens("run.sh", 'export FOO="bar" # cmt\nif [ "$FOO" ]; then echo ${FOO}; fi');
  assert.deepEqual(sh[0], [["export", "kw"], ['"bar"', "str"], ["# cmt", "cmt"]]);
  assert.deepEqual(sh[1], [["if", "kw"], ['"$FOO"', "str"], ["then", "kw"], ["${FOO}", "key"], ["fi", "kw"]]);

  const py = tokens("main.py", 'def f(x: int) -> bool:\n    """doc\n    line"""\n    return True # ok');
  assert.deepEqual(py[0], [["def", "kw"], ["int", "ty"], ["bool", "ty"]]);
  assert.deepEqual(py[1], [['"""doc', "str"]]);
  assert.deepEqual(py[2], [['    line"""', "str"]]);
  assert.deepEqual(py[3], [["return", "kw"], ["True", "lit"], ["# ok", "cmt"]]);

  const ts = tokens("app.tsx", "export const n: number = 12;\nconst s = `hi\nthere`; // end");
  assert.deepEqual(ts[0], [["export", "kw"], ["const", "kw"], ["number", "ty"], ["12", "num"]]);
  assert.deepEqual(ts[1], [["const", "kw"], ["`hi", "str"]]);
  assert.deepEqual(ts[2], [["there`", "str"], ["// end", "cmt"]]);

  // Rust lifetimes must not start an unclosed string.
  const rs = tokens("lib.rs", "pub fn id<'a>(s: &'a str, c: char) -> Option<usize> {\n    let _ = 'x';\n    Some(1)\n}");
  assert.deepEqual(rs[0], [["pub", "kw"], ["fn", "kw"], ["str", "ty"], ["char", "ty"], ["Option", "ty"], ["usize", "ty"]]);
  assert.deepEqual(rs[1], [["let", "kw"], ["'x'", "str"]]);
  assert.deepEqual(rs[2], [["Some", "lit"], ["1", "num"]]);

  const go = tokens("main.go", 'func main() {\n\tvar x int = 7\n\t_ = `raw`\n\treturn\n}');
  assert.deepEqual(go[0], [["func", "kw"]]);
  assert.deepEqual(go[1], [["var", "kw"], ["int", "ty"], ["7", "num"]]);
  assert.deepEqual(go[2], [["`raw`", "str"]]);
  assert.deepEqual(go[3], [["return", "kw"]]);

  const java = tokens("App.java", 'public class App { int n = 3; String s = "hi"; }');
  assert.deepEqual(java[0], [["public", "kw"], ["class", "kw"], ["int", "ty"], ["3", "num"], ["String", "ty"], ['"hi"', "str"]]);

  const css = tokens("a.css", "@media screen {\n  /* cmt */\n  color: #fff;\n  font-size: 14px;\n}");
  assert.deepEqual(css[0], [["@media", "kw"]]);
  assert.deepEqual(css[1], [["/* cmt */", "cmt"]]);
  assert.deepEqual(css[2], [["color", "key"], ["#fff", "num"]]);
  assert.deepEqual(css[3], [["font-size", "key"], ["14px", "num"]]);

  const html = tokens("a.html", '<!-- multi\nline -->\n<div class="box">Halo</div>');
  assert.deepEqual(html[0], [["<!-- multi", "cmt"]]);
  assert.deepEqual(html[1], [["line -->", "cmt"]]);
  assert.deepEqual(html[2], [["div", "kw"], ["class", "key"], ['"box"', "str"], ["div", "kw"]]);
});

test("plain extensions (txt, log), size cap (512 KB), and line cap (2000 chars) stay plain and lossless", () => {
  assert.equal(highlightLang("notes.txt"), null);
  assert.equal(highlightLang("server.log"), null);
  assert.equal(highlightLang("unknown.xyz"), null);
  assert.deepEqual(tokens("notes.txt", "SELECT 1;\n"), [[]]);
  assert.deepEqual(tokens("server.log", "2026-12-10 INFO ok\n"), [[]]);

  const longLine = "SELECT " + "a".repeat(MAX_LINE_CHARS) + ";";
  const mixed = `${longLine}\nSELECT 42;`;
  const tLong = tokens("q.sql", mixed);
  assert.deepEqual(tLong[0], [], "line > 2000 chars stays plain");
  assert.deepEqual(tLong[1], [["SELECT", "kw"], ["42", "num"]], "normal line still highlights");

  const huge = "SELECT 1;\n".repeat(Math.ceil((MAX_HIGHLIGHT_BYTES + 100) / 10));
  const { rows } = checkLossless("q.sql", huge);
  assert.ok(rows.every((r) => r.every((s) => s.cls === null)), "files > 512 KB stay plain");

  // Unicode + CRLF lossless check
  checkLossless("q.sql", "-- catatan 🇮🇩\r\nSELECT 'halo dunia — café';\r\n");
});
