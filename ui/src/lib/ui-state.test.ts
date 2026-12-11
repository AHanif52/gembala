// @ts-nocheck -- run by `npm test` (node --test), not part of the app build
import { test } from "node:test";
import assert from "node:assert/strict";
import { readUiState, uiState } from "./ui-state.ts";

test("what was left open comes back", () => {
  const open = new Set([3, 7]);
  const round = (s) => readUiState(JSON.parse(JSON.stringify(s)), open);
  assert.deepEqual(round(uiState(false, null, null)), { sidebar: false, panel: null });
  assert.deepEqual(round(uiState(true, 7, null)), { sidebar: true, panel: { kind: "changes", pane: 7 } });
  assert.deepEqual(round(uiState(true, null, { pane: 3, path: "docs/a.md" })), { sidebar: true, panel: { kind: "md", pane: 3, path: "docs/a.md" } });
});

test("a panel of a pane that is gone does not open", () => {
  assert.equal(readUiState({ sidebar: true, panel: { kind: "changes", pane: 9 } }, new Set([3])).panel, null);
});

test("old layouts and junk fall back to the defaults", () => {
  const open = new Set([1]);
  assert.deepEqual(readUiState(undefined, open), { sidebar: true, panel: null });
  assert.deepEqual(readUiState("x", open), { sidebar: true, panel: null });
  assert.deepEqual(readUiState({ sidebar: "no", panel: { kind: "md", pane: 1, path: "  " } }, open), { sidebar: true, panel: null });
  assert.deepEqual(readUiState({ panel: { kind: "shell", pane: 1 } }, open), { sidebar: true, panel: null });
  assert.equal(readUiState({ panel: { kind: "md", pane: 1, path: "a".repeat(5000) } }, open).panel, null);
});
