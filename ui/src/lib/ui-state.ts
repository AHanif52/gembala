// FR-45: the app view comes back as it was left (sidebar shown or hidden, the right panel that was open). Saved in
// layout.json next to the workspaces; read back as untrusted data.
export type Panel = { kind: "changes"; pane: number } | { kind: "md"; pane: number; path: string };
export type UiState = { sidebar: boolean; panel: Panel | null };

export function uiState(sidebar: boolean, changesPane: number | null, md: { pane: number; path: string } | null): UiState {
  const panel: Panel | null = md ? { kind: "md", pane: md.pane, path: md.path } : changesPane !== null ? { kind: "changes", pane: changesPane } : null;
  return { sidebar, panel };
}

/// A panel whose pane is not open any more is dropped; anything malformed falls back to the defaults.
export function readUiState(saved: unknown, open: Set<number>): UiState {
  const s: any = saved && typeof saved === "object" ? saved : {};
  const p = s.panel;
  let panel: Panel | null = null;
  if (p && Number.isInteger(p.pane) && open.has(p.pane)) {
    if (p.kind === "changes") panel = { kind: "changes", pane: p.pane };
    else if (p.kind === "md" && typeof p.path === "string" && p.path.trim() && p.path.length <= 4096) panel = { kind: "md", pane: p.pane, path: p.path };
  }
  return { sidebar: s.sidebar !== false, panel };
}
