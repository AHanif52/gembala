import assert from "node:assert/strict";
import { test } from "node:test";
import { files } from "./diff.ts";

test("diff is cut per file; added lines that look like headers stay content", () => {
  const f = files("diff --git a/a b.ts b/a b.ts\nindex 1..2 100644\n--- a/a b.ts\n+++ b/a b.ts\n@@ -1,2 +1,3 @@\n x\n-y\n+z\n+++ b/fake\n@@ -9 +10 @@\n q\n\\ No newline at end of file\ndiff --git a/n b/n\nnew file mode 100644\n--- /dev/null\n+++ b/n\n@@ -0,0 +1 @@\n+hi\n");
  assert.deepEqual(f.map((x) => [x.path, x.add, x.del]), [["a b.ts", 2, 1], ["n", 1, 0]]);
  assert.deepEqual(f[0].lines.map((l) => l.t).join(""), " -++@ ");
  assert.deepEqual(files(""), []);
});
