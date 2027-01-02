import { invoke } from "@tauri-apps/api/core";
import { authenticate, checkStatus } from "@tauri-apps/plugin-biometric";
import { call, ready, type Pane } from "./net.svelte";
import { t } from "./text";

/// Has this phone a PIN, pattern or fingerprint? Null = the system did not say. The plugin's own status can't tell a
/// phone with only a PIN from one without any lock.
export const hasLock = () => invoke<boolean | null>("has_lock").catch(() => null);

/// SEC-45 (8), TECH 85.2: the phone's own lock. Throws `no_lock` or `not_you`; then nothing was sent.
export async function confirm(why: string) {
  await checkStatus().catch(() => {
    throw new Error("no_lock");
  });
  await authenticate(why, { allowDeviceCredential: true, title: "Gembala", cancelTitle: t("cancel") }).catch((e) => {
    throw new Error(/passcodeNotSet|notEnrolled|noneEnrolled/i.test(JSON.stringify(e) + String(e)) ? "no_lock" : "not_you");
  });
}

/// Before starting or waking an agent and before restoring files. A phone known to have no lock could do these so far and
/// still can; an answer to a permission stays refused there.
export async function confirmIfLocked(why: string) {
  if ((await hasLock()) === false) return;
  await confirm(why);
  await ready();
}

/// Then the daemon checks that the dialog is still the one shown: `seq` is the dialog the answer was chosen on (by
/// default the one on screen now).
export async function answer(p: Pane, key: string, machine: string, seq = p.seq): Promise<"sent" | "changed" | "gone"> {
  await confirm(t("ask.lock", { m: machine }));
  await ready();
  const r = await call("answer", { pane: p.id, key, seq });
  return r.sent ? "sent" : r.reason === "changed" ? "changed" : "gone";
}
