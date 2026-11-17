// @ts-nocheck -- run by `npm test` (node --test), not part of the app build
import { test } from "node:test";
import assert from "node:assert/strict";
import { changedLines, renderMarkdown } from "./md.ts";

test("Markdown rendering escapes raw HTML and drops unsafe links and remote images", () => {
  const html = renderMarkdown('<script>alert(1)</script> [bad](javascript:alert(1))');
  assert.doesNotMatch(html, /<script>|<a |data-md-link="[^"]*javascript:/);
  assert.match(html, /&lt;script&gt;/);
  assert.equal(renderMarkdown("![remote](https://x.test/a.png)"), "<p>remote</p>\n");
  assert.match(renderMarkdown("[safe](https://example.com) [mail](mailto:a@example.com) [local](notes.md)"), /data-md-link="https:\/\/example.com".*data-md-link="mailto:a@example.com".*data-md-link="notes.md"/);
});

test("three-way conflict marks changed user lines", () => {
  const result = changedLines("a\nb\nc", "a\nuser\nc");
  assert.deepEqual([...result.changed], [1]);
  assert.equal(result.lines[1], "user");
});
