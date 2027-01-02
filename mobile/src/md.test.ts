// @ts-nocheck -- run by `npm test` (node --test), not part of the app build
import { test } from "node:test";
import assert from "node:assert/strict";
import { render } from "./md.ts";

test("an answer's Markdown is shown, its HTML, pictures and links are not live", () => {
  const html = render("**kiri atas** `enam`\nbaris dua\n\n1. satu\n2. dua");
  assert.match(html, /<strong>kiri atas<\/strong> <code>enam<\/code><br>\nbaris dua/);
  assert.match(html, /<ol>\n<li>satu<\/li>/);
  const bad = render('<img src=x onerror=alert(1)> ![p](https://x.test/a.png) [sini](https://x.test/"a) [b](javascript:alert(1)) <https://x.test>');
  assert.doesNotMatch(bad, /<img|<a[ >]/);
  assert.match(bad, /sini \(https:\/\/x\.test\/%22a\)/);
});
