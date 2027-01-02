// FR-133 (TECH 84.4): the choices for a new worktree and how far its preparation got. No rune here, so `npm test` reads it.
export type WtFile = { path: string; dir: boolean; size: number | null; on: boolean };
export type WtPlan = { files: WtFile[]; more: number; cmd: string; keep: boolean };
export type WtRun = {
  dir: string; branch: string; copy: string[]; kept: string[]; cmd: string; addMs: number; copyMs: number;
  /// the first command runs, is being stopped, ended badly (or a file couldn't be copied), or the user called it off
  state: "run" | "stopping" | "failed" | "canceled";
  at: number; // when the command started, ms
  code?: number;
  copyFailed?: { code: string; path: string };
};

/// The reply of `git.worktree_plan`. A remembered choice replaces the defaults, also for files that start checked.
export function planOf(r: any): WtPlan {
  const files: WtFile[] = (Array.isArray(r?.files) ? r.files : []).map((f: any) => ({ path: String(f.path), dir: !!f.dir, size: f.size ?? null, on: !!f.on }));
  const saved = r?.saved;
  if (!saved) return { files, more: r?.more ?? 0, cmd: "", keep: false };
  const copy: string[] = saved.copy ?? [];
  for (const f of files) f.on = copy.includes(f.path);
  const rest = copy.filter((path) => !files.some((f) => f.path === path)).map((path) => ({ path, dir: false, size: null, on: true }));
  return { files: [...files, ...rest], more: r?.more ?? 0, cmd: saved.cmd ?? "", keep: true };
}

/// A path typed by hand, relative to the repo; one already listed is checked instead of listed twice. The daemon decides
/// whether it may be copied.
export function addPath(files: WtFile[], typed: string): WtFile[] {
  const path = typed.trim().replace(/^\.\//, "").replace(/\/+$/, "");
  if (!path) return files;
  return files.some((f) => f.path === path) ? files.map((f) => (f.path === path ? { ...f, on: true } : f)) : [...files, { path, dir: false, size: null, on: true }];
}

/// What to show once the worktree exists; null = nothing to wait for, the agent starts right away
export function runOf(r: any, now: number): WtRun | null {
  if (!r.cmd && !r.failed) return null;
  return {
    dir: r.dir, branch: r.branch, copy: r.copy ?? [], kept: r.kept ?? [], cmd: r.cmd ?? "", addMs: r.add_ms ?? 0, copyMs: r.copy_ms ?? 0,
    state: r.failed ? "failed" : "run", at: now, copyFailed: r.failed ?? undefined,
  };
}
