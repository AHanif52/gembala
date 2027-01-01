import { test } from "node:test";
import assert from "node:assert/strict";
import { chosen, same } from "./pick.ts";

test("a pick holds only for the question it was made on", () => {
  const m = { seq: 4, q: "Di mana?" };
  assert.equal(chosen(m, "2", 4, "Di mana?", ["1", "2"]), "2", "same question");
  assert.equal(chosen(m, "2", 5, "Di mana?", ["1", "2"]), "", "next dialog");
  assert.equal(chosen(m, "2", 4, "Pakai apa?", ["1", "2"]), "", "new words");
  assert.equal(chosen(m, "3", 4, "Di mana?", ["1", "2"]), "", "choice gone");
  assert.equal(chosen(null, "", 4, "Di mana?", ["1", "2"]), "", "nothing picked: no default");
  assert.ok(same(m, 4, "Di mana?") && !same(null, 4, "Di mana?"));
});
