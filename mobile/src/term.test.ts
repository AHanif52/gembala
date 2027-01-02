// @ts-nocheck -- run by `npm test` (node --test), not part of the app build
import { test } from "node:test";
import assert from "node:assert/strict";
import { cols, fold } from "./term.ts";

test("a wide screen folds: rules, box sides and right-aligned gaps go, words and indents stay", () => {
  const s = ["● Bash(ls)", "  └ a -- b", "", "", "╭" + "─".repeat(40) + "╮", "│ > halo" + " ".repeat(30) + "│", "╰" + "─".repeat(40) + "╯", "  ? bantuan" + " ".repeat(60) + "konteks 42%", "", ""].join("\n");
  assert.deepEqual(fold(s), [
    { indent: 0, hang: true, text: "● Bash(ls)" }, { indent: 2, hang: true, text: "└ a -- b" }, { indent: 0, hang: false, text: "" }, null,
    { indent: 0, hang: true, text: "> halo" }, null, { indent: 2, hang: true, text: "? bantuan  konteks 42%" },
  ]);
  assert.deepEqual(fold(""), []);
  assert.deepEqual(fold("| a | b |\n-- x"), [{ indent: 0, hang: true, text: "| a | b |" }, { indent: 0, hang: false, text: "-- x" }]);
  assert.equal(cols("a\n" + "─".repeat(150) + "  "), 150);
});
