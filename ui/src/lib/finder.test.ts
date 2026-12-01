// @ts-nocheck -- run by `npm test` (node --test), not part of the app build
import { test } from "node:test";
import assert from "node:assert/strict";
import { dirOf, isMd, placeMd } from "./finder.ts";

test("only .md and .markdown count", () => {
  assert.ok(isMd("/a/README.md") && isMd("/a/x.MARKDOWN"));
  assert.ok(!isMd("/a/x.txt") && !isMd("/a/md") && !isMd("/a/x.md.bak"));
});

test("file inside a workspace opens there, the active workspace first", () => {
  const roots = ["/p/app", "/p", "/q"];
  assert.deepEqual(placeMd("/p/app/docs/a.md", roots, 1), { kind: "workspace", ws: 1 });
  assert.deepEqual(placeMd("/p/app/docs/a.md", roots, 2), { kind: "workspace", ws: 0 }); // deepest folder wins
  assert.deepEqual(placeMd("/q/a.md", roots, 0), { kind: "workspace", ws: 2 });
});

test("a folder that only shares a name prefix is not inside", () => {
  assert.deepEqual(placeMd("/p/app-old/a.md", ["/p/app"], 0), { kind: "newtab", dir: "/p/app-old" });
});

test("outside every workspace = new tab in the file's folder", () => {
  assert.deepEqual(placeMd("/Users/x/Downloads/a.md", ["/p/app/"], 0), { kind: "newtab", dir: "/Users/x/Downloads" });
  assert.deepEqual(placeMd("/a.md", [], 0), { kind: "newtab", dir: "/" });
  assert.equal(placeMd("/p/app/a.md", ["/p/app/"], 0).kind, "workspace"); // trailing slash on the root
  assert.equal(dirOf("/a.md"), "/");
});
