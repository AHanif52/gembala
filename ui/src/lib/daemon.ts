import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export const call = (method: string, params: object = {}, host?: string) =>
  invoke<any>("daemon_call", host ? { method, params, host } : { method, params });

export function b64(bytes: Uint8Array): string {
  let s = "";
  for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(s);
}

export const unb64 = (s: string) => Uint8Array.from(atob(s), (c) => c.charCodeAt(0));

// jalur1 item 6: one `daemon` listener for all tiles; each tile only receives the events of its own pane
const paneHandlers = new Map<number, Set<(payload: any) => void>>();
let paneListener: Promise<unknown> | undefined;
/// Subscribes `h` to the daemon events whose `params.pane` is `pane`. Resolves (with the unsubscribe) once the shared
/// listener is registered, so awaiting it before `pane.attach` keeps the "listener ready before attach" order.
export function onPane(pane: number, h: (payload: any) => void): Promise<() => void> {
  paneListener ??= listen<any>("daemon", ({ payload }) => paneHandlers.get(payload.params?.pane)?.forEach((f) => f(payload)));
  let set = paneHandlers.get(pane);
  if (!set) paneHandlers.set(pane, (set = new Set()));
  set.add(h);
  return paneListener.then(() => () => void (set.delete(h), set.size || paneHandlers.delete(pane)));
}
