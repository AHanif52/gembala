import { onBackButtonPress } from "@tauri-apps/api/app";

/// Android back closes what is open on top (a sheet, a picker, the chat peeked at from a permission) before it leaves
/// the screen. Held only while something is open: with no listener Tauri goes back in history or closes, as before.
/// Returns the cleanup for an `$effect`.
export function closeOnBack(close: () => void): () => void {
  const held = onBackButtonPress(() => close()).catch(() => null); // not Android, or an older shell: nothing to hold
  return () => void held.then((l) => l?.unregister());
}
