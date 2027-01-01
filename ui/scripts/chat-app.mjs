// FR-121 (TECH 76.2): Gembala Chat is the same UI built under its own name and identifier (`tauri.chat.conf.json`),
// then placed inside Gembala.app at `Contents/Helpers/Gembala Chat.app`, where the daemon accepts it (SEC-41,
// `sign::bundle_uis`). Run from `ui/` by the main build's beforeBuildCommand, after `npm run sidecar`.
// ponytail: macOS only; Linux and Windows get their second menu entry later (FR-121 item 1)
import { execFileSync } from "node:child_process";
import { cpSync, rmSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

if (process.platform !== "darwin") process.exit(0);
const ui = dirname(dirname(fileURLToPath(import.meta.url)));
execFileSync("npx", ["tauri", "build", "--config", "src-tauri/tauri.chat.conf.json", "--bundles", "app"], { cwd: ui, stdio: "inherit" });
const target = process.env.CARGO_TARGET_DIR || join(ui, "..", "target");
const built = join(target, "release", "bundle", "macos", "Gembala Chat.app");
const dest = join(ui, "src-tauri", "binaries", "Gembala Chat.app");
rmSync(dest, { recursive: true, force: true });
cpSync(built, dest, { recursive: true, verbatimSymlinks: true });
