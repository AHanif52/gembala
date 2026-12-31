// @ts-nocheck -- run by `npm test` (node --test), not part of the app build
import test from "node:test";
import assert from "node:assert/strict";
import { ago, crumbs, join, size } from "./folder.ts";

test("folder ago: just now, minutes, hours today, yesterday, then the date", () => {
  const now = new Date(2026, 11, 31, 15, 0).getTime() / 1000;
  assert.equal(ago(now - 20, now, "id"), "baru aja");
  assert.equal(ago(now - 120, now, "id"), "2 mnt lalu");
  assert.equal(ago(now - 3 * 3600, now, "id"), "3 jam lalu");
  assert.equal(ago(new Date(2026, 11, 30, 23, 0).getTime() / 1000, now, "id"), "kemarin");
  assert.equal(ago(new Date(2026, 11, 12, 9, 0).getTime() / 1000, now, "id"), "12 Des");
  assert.equal(ago(new Date(2025, 10, 3).getTime() / 1000, now, "en"), "Nov 3, 2025");
  assert.equal(ago(0, now, "id"), "—");
});

test("folder crumbs: root first, then each folder below it, nothing above the root", () => {
  assert.deepEqual(crumbs("/home/dev/toko-api", ""), [{ name: "toko-api", path: "/home/dev/toko-api" }]);
  assert.deepEqual(crumbs("/home/dev/toko-api/src/lib", "src/lib"), [
    { name: "toko-api", path: "/home/dev/toko-api" },
    { name: "src", path: "/home/dev/toko-api/src" },
    { name: "lib", path: "/home/dev/toko-api/src/lib" },
  ]);
  // display_path not under path (daemon fell back to the absolute path): one crumb, no guessed parents
  assert.deepEqual(crumbs("/x/y", "/other"), [{ name: "y", path: "/x/y" }]);
});

test("folder size: bytes, then one decimal under 10 of a unit", () => {
  assert.equal(size(412), "412 B");
  assert.equal(size(18 * 1024), "18 KB");
  assert.equal(size(2.1 * 1024 ** 2), "2,1 MB");
  assert.equal(size(2.1 * 1024 ** 2, "en"), "2.1 MB");
  assert.equal(size(0), "0 B");
});

test("folder join: no double slash at the filesystem root", () => {
  assert.equal(join("/", "etc"), "/etc");
  assert.equal(join("/a", "b"), "/a/b");
});
