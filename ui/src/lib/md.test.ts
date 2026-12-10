// @ts-nocheck -- run by `npm test` (node --test), not part of the app build
import { test } from "node:test";
import assert from "node:assert/strict";
import { CODE_EXT, MD_EXT, canSwitch, changedLines, fileKind, findFileLinks, markdownTarget, renderMarkdown } from "./md.ts";

test("Markdown rendering escapes raw HTML and drops unsafe links and remote images", () => {
  const html = renderMarkdown('<script>alert(1)</script> [bad](javascript:alert(1))');
  assert.doesNotMatch(html, /<script>|<a |data-md-link="[^"]*javascript:/);
  assert.match(html, /&lt;script&gt;/);
  assert.equal(renderMarkdown("![remote](https://x.test/a.png)"), "<p>remote</p>\n");
  assert.match(renderMarkdown("[safe](https://example.com) [mail](mailto:a@example.com) [local](notes.md) [sql](db/q.sql)"), /data-md-link="https:\/\/example.com".*data-md-link="mailto:a@example.com".*data-md-link="notes.md".*data-md-link="db\/q.sql"/);
});

test("three-way conflict marks changed user lines", () => {
  const result = changedLines("a\nb\nc", "a\nuser\nc");
  assert.deepEqual([...result.changed], [1]);
  assert.equal(result.lines[1], "user");
});

test("dirty files require a decision before switching; task lists render as disabled checkboxes", () => {
  assert.equal(canSwitch(false), true);
  assert.equal(canSwitch(true), false);
  const html = renderMarkdown("- [x] done\n- [ ] todo");
  assert.match(html, /type="checkbox" disabled checked/);
  assert.match(html, /type="checkbox" disabled>/);
  assert.doesNotMatch(html, /\[x\]|\[ \]/);
});

test("relative links tolerate encoded paths, malformed escapes, and code targets", () => {
  assert.equal(markdownTarget("other%20file.md", "/tmp/a #b.md"), "/tmp/other file.md");
  assert.equal(markdownTarget("../db/q.sql", "/tmp/docs/plan.md"), "/tmp/db/q.sql");
  assert.equal(markdownTarget("bad%zz.md", "/tmp/a.md"), null);
});

test("fileKind classifies Markdown and fixed code extensions case-insensitively and rejects secrets and URLs", () => {
  for (const ext of MD_EXT) {
    assert.equal(fileKind(`doc.${ext}`), "md");
    assert.equal(fileKind(`/dir/doc.${ext.toUpperCase()}`), "md");
  }
  for (const ext of CODE_EXT) {
    assert.equal(fileKind(`file.${ext}`), "code", ext);
    assert.equal(fileKind(`dir/file.${ext.toUpperCase()}`), "code", ext);
  }
  assert.equal(fileKind("/tmp/a #b.md"), "md");
  assert.equal(fileKind("notes.md#heading"), "md");
  assert.equal(fileKind("db/q.sql?raw=1"), "code");
  for (const bad of ["", ".env", "/p/.env", ".sql", "Makefile", "/a/md", "cert.pem", "a.key", "a.md.bak", "https://example.com/a.html", "https://example.com/README.md", "//cdn.example/a.js", "mailto:a@b.md"]) {
    assert.equal(fileKind(bad), null, bad);
  }
});

test("findFileLinks extracts supported terminal paths with optional line numbers and skips URLs and secrets", () => {
  const line = 'db/q.sql:12  `migrate.sh`  File "app/main.py", line 4  (src/App.tsx:9)  schema.md  .env  a.md.bak  console.log("x")  https://example.com/index.html';
  assert.deepEqual(findFileLinks(line).map((l) => l.text), ["db/q.sql", "migrate.sh", "app/main.py", "src/App.tsx", "schema.md"]);
});
