import { authenticate, checkStatus } from "@tauri-apps/plugin-biometric";
import { call, ready, type Pane } from "./net.svelte";
import { t } from "./text";

/// SEC-45 (8): the phone's own lock before any answer. Then the daemon checks that the dialog is still the one shown:
/// `seq` is the dialog the answer was chosen on (by default the one on screen now).
export async function answer(p: Pane, key: string, machine: string, seq = p.seq): Promise<"sent" | "changed" | "gone"> {
  await checkStatus().catch(() => {
    throw new Error("no_lock");
  });
  await authenticate(t("ask.lock", { m: machine }), { allowDeviceCredential: true, title: "Gembala", cancelTitle: t("cancel") }).catch((e) => {
    throw new Error(/passcodeNotSet|notEnrolled|noneEnrolled/i.test(JSON.stringify(e) + String(e)) ? "no_lock" : "not_you");
  });
  await ready();
  const r = await call("answer", { pane: p.id, key, seq });
  return r.sent ? "sent" : r.reason === "changed" ? "changed" : "gone";
}
