// @ts-nocheck -- run by `npm test` (node --test), not part of the app build
import test from "node:test";
import assert from "node:assert/strict";
import { GROUPS, INDEX, SECTIONS, find } from "./settings.ts";
import en from "./i18n/en.ts";
import id from "./i18n/id.ts";

const text = (k, or) => id[k] ?? or;

test("every section is in the menu once, and has its name, description, and searchable settings", () => {
  assert.deepEqual(GROUPS.flatMap((g) => g.items.map(([k]) => k)).sort(), [...SECTIONS].sort());
  for (const g of GROUPS) assert.ok(id[`set.group.${g.id}`]);
  for (const s of SECTIONS) assert.ok(id[`set.nav.${s}`] && id[`set.desc.${s}`] && INDEX[s]?.length, s);
});

test("every searchable label is a real string", () => {
  for (const k of Object.values(INDEX).flat()) assert.ok(id[k] && en[k], k);
});

test("search matches all words in the label or page name, and leads to the right page", () => {
  assert.deepEqual(find("  ", text, false), []);
  const [hit] = find("riwayat LAYAR", text, false);
  assert.deepEqual([hit.sec, hit.sub], ["tampilan", "more"]);
  assert.ok(find("tampilan huruf", text, false).some((h) => h.label === id["set.look.fontAria"]));
  assert.ok(find("diagnostik", text, false).length);
  assert.deepEqual(find("diagnostik", text, true), []);
});
