//! FR-125 (TECH 68.4, 68.5): what a host has left. Read only when a client asks (`host.stats`): nothing is computed
//! while no one looks.
//!
//! Memory is the smaller of what the kernel and the cgroup say. A container-based VPS can report its parent machine in
//! `/proc/meminfo`, and its real ceiling is the cgroup's `memory.max`. The cgroup's "left" is not `max - current`:
//! `current` counts the page cache, which the kernel gives back under pressure. On the 1 GB VPS this was measured on
//! (31 Dec 2026) `max - current` said 95 MB while 834 MB was available, 757 MB of it file cache.

use super::*;
use crate::{ports, procs};

const MB: u64 = 1024 * 1024;

/// value of `key` in a `key value` or `Key:   value kB` text, as written
fn field(text: &str, key: &str) -> Option<u64> {
    text.lines().find_map(|l| l.strip_prefix(key)?.trim_start_matches(':').split_whitespace().next()?.parse().ok())
}

/// (total, available) in bytes from `/proc/meminfo` and the cgroup v2 files (`None` = no such file, "max" = no limit)
fn mem_from(meminfo: &str, cg_max: Option<&str>, cg_current: Option<&str>, cg_stat: Option<&str>) -> Option<(u64, u64)> {
    let (mut total, mut avail) = (field(meminfo, "MemTotal")? * 1024, field(meminfo, "MemAvailable")? * 1024);
    if let (Some(max), Some(cur)) = (cg_max.and_then(|m| m.trim().parse::<u64>().ok()), cg_current.and_then(|c| c.trim().parse::<u64>().ok())) {
        let stat = cg_stat.unwrap_or_default();
        let cache: u64 = ["inactive_file ", "active_file ", "slab_reclaimable "].iter().filter_map(|k| field(stat, k)).sum();
        total = total.min(max);
        avail = avail.min(max.saturating_sub(cur.saturating_sub(cache)));
    }
    Some((total, avail))
}

pub fn mem() -> Option<(u64, u64)> {
    let read = |p: &str| std::fs::read_to_string(p).ok();
    let cg = |f: &str| read(&format!("/sys/fs/cgroup/{f}"));
    mem_from(&read("/proc/meminfo")?, cg("memory.max").as_deref(), cg("memory.current").as_deref(), cg("memory.stat").as_deref())
}

/// Agents that may run at once on `total` bytes of RAM: (suggested, hard stop). 400 MB = system, daemon and the 150 MB
/// kept free; 600 MB = one working agent with its small commands. 1 GB 1/2, 2 GB 2/4, 4 GB 6/12, 8 GB 12/24, 16 GB 26/32.
pub fn limits(total: u64) -> (u64, u64) {
    let saran = (total.saturating_sub(400 * MB) / (600 * MB)).max(1);
    (saran, (2 * saran).min(32))
}

fn disk(path: &Path) -> Option<(u64, u64)> {
    let c = std::ffi::CString::new(path.to_string_lossy().as_bytes()).ok()?;
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    (unsafe { libc::statvfs(c.as_ptr(), &mut s) } == 0).then(|| (s.f_blocks as u64 * s.f_frsize as u64, s.f_bavail as u64 * s.f_frsize as u64))
}

/// Seconds since the machine booted (pen 167 "Nyala terus"); not Gembala's own uptime
fn uptime() -> Option<u64> {
    #[cfg(target_os = "macos")]
    {
        let mut tv: libc::timeval = unsafe { std::mem::zeroed() };
        let mut len = std::mem::size_of::<libc::timeval>();
        let mut mib = [libc::CTL_KERN, libc::KERN_BOOTTIME];
        let ok = unsafe { libc::sysctl(mib.as_mut_ptr(), 2, (&mut tv as *mut libc::timeval).cast(), &mut len, std::ptr::null_mut(), 0) } == 0;
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
        ok.then(|| now.saturating_sub(tv.tv_sec as u64))
    }
    #[cfg(not(target_os = "macos"))]
    {
        std::fs::read_to_string("/proc/uptime").ok()?.split('.').next()?.parse().ok()
    }
}

/// a clock that never jumps, for the time between two answers
fn started() -> std::time::Instant {
    static AT: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    *AT.get_or_init(std::time::Instant::now)
}

/// (total, left) of the home folder's filesystem; a provider that shows the parent machine's disk here makes it too large
fn home_disk() -> Option<(u64, u64)> {
    disk(Path::new(&std::env::var_os("HOME")?))
}

/// (pane, pid its processes hang under) of every pane that runs
fn roots(st: &State) -> Vec<(u64, i32)> {
    st.panes.lock().unwrap().iter().filter(|(_, p)| !p.exited.load(Ordering::Relaxed)).map(|(id, p)| (*id, match &p.kind {
        PaneKind::Terminal(t) => t.sid,
        PaneKind::Structured(cc) => cc.pid.load(Ordering::Acquire),
    })).filter(|(_, root)| *root > 0).collect()
}

/// An agent's own process (Claude Code always listens on a random local port for itself). Its port is no server of the
/// user's, and stopping it would stop the agent. What the agent starts is another process and stays listed.
/// ponytail: by name, so `opencode serve` typed on purpose is left out too; read its arguments if someone misses it.
fn agent_itself(pid: i32, name: &str) -> bool {
    AGENTS.contains(&name) || pty::proc_name(pid).is_some_and(|n| AGENTS.contains(&n.as_str()))
}

/// FR-134: every port a pane's processes listen on, without those of the agent itself
fn ports_of(all: &[procs::Proc], roots: &[(u64, i32)]) -> Vec<Value> {
    let own = procs::owners(all, &roots.iter().map(|r| r.1).collect::<Vec<_>>());
    let mut pids: Vec<i32> = own.keys().copied().collect();
    pids.sort_unstable(); // the same answer twice looks the same
    let pane = |pid: &i32| roots.iter().find(|r| r.1 == own[pid]).map(|r| r.0);
    ports::listening(&pids).iter().filter_map(|(pid, found)| Some((pid, pane(pid)?, ports::name(*pid), found))).filter(|(pid, _, name, _)| !agent_itself(**pid, name))
        .flat_map(|(pid, pane, name, found)| found.iter().map(move |f| json!({"pane": pane, "pid": pid, "name": name, "port": f.port, "open": f.open})))
        .collect()
}

/// FR-134 (4): stop the process that holds a port, and only that one. What the window showed may be five seconds old, so
/// the pid has to belong to the pane and hold the port right now. The pane's own process is not a target (the pane would
/// close), and neither is the agent.
pub fn port_stop(st: &State, p: &Value) -> Res {
    let (pane, pid, port) = (p["pane"].as_u64().ok_or("bad_params")?, p["pid"].as_i64().and_then(|n| i32::try_from(n).ok()).ok_or("bad_params")?, p["port"].as_u64().ok_or("bad_params")?);
    let (_, root) = roots(st).into_iter().find(|r| r.0 == pane).ok_or("no_such_pane")?;
    if pid == root || agent_itself(pid, &ports::name(pid)) {
        return Err("port_pane");
    }
    let mine = move || procs::owners(&procs::all(), &[root]).contains_key(&pid);
    if !mine() || !ports::listening(&[pid]).iter().any(|(_, v)| v.iter().any(|f| u64::from(f.port) == port)) {
        return Err("port_gone");
    }
    unsafe { libc::kill(pid, libc::SIGTERM) };
    thread::spawn(move || {
        for _ in 0..30 {
            thread::sleep(Duration::from_millis(100));
            if unsafe { libc::kill(pid, 0) } != 0 {
                return;
            }
        }
        // the pid may have gone to another program in the meantime
        if mine() {
            unsafe { libc::kill(pid, libc::SIGKILL) };
        }
    });
    Ok(json!({"stopped": true}))
}

pub fn stats(st: &State) -> Res {
    stats_with(st, false)
}

/// `ports` is only filled in for a window that asks for it: a phone gets none
pub fn stats_with(st: &State, ports: bool) -> Res {
    // `mem()` stays Linux only: the guard below must not start refusing agents on a Mac
    #[cfg(target_os = "macos")]
    let ram = procs::mac_mem();
    #[cfg(not(target_os = "macos"))]
    let ram = mem();
    let (total, avail) = ram.ok_or("unsupported")?;
    let meminfo = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let (saran, mentok) = limits(total);
    // the lock is let go before the process table is read
    let roots = roots(st);
    let all = procs::all();
    let sums = procs::by_root(&all, &roots.iter().map(|r| r.1).collect::<Vec<_>>());
    let panes: Vec<Value> = roots.iter().map(|(id, root)| json!({"pane": id, "rss": sums[root].0, "cpu_ms": sums[root].1})).collect();
    let (own_rss, own_cpu) = procs::one(&all, std::process::id() as i32);
    let load: Option<f64> = std::fs::read_to_string("/proc/loadavg").ok().and_then(|l| l.split_whitespace().next()?.parse().ok());
    Ok(json!({
        "ram": {"total": total, "available": avail},
        "swap": {"total": field(&meminfo, "SwapTotal").unwrap_or(0) * 1024, "free": field(&meminfo, "SwapFree").unwrap_or(0) * 1024},
        "disk": home_disk().map(|(t, a)| json!({"total": t, "available": a})),
        "load": load,
        // counters: a client that asks twice gets the share in between (`at` and `cpu_ms` are in ms)
        "cpu": procs::machine_cpu().map(|(busy, total)| json!({"busy": busy, "total": total})),
        "cores": thread::available_parallelism().map_or(1, |n| n.get()),
        "at": started().elapsed().as_millis() as u64,
        "uptime": uptime(),
        "daemon": {"rss": own_rss, "cpu_ms": own_cpu},
        "agents": {"suggested": saran, "max": mentok},
        "panes": panes,
        "ports": ports.then(|| ports_of(&all, &roots)),
        "asleep": st.asleep.lock().unwrap().len(),
        "idle_sleep": st.idle_sleep.load(Ordering::Relaxed),
    }))
}

pub const SPARE: u64 = 150 << 20;
/// What one more agent is taken to need. // ponytail: fixed; TECH 69.4 wants the median of this machine's last peaks
const GUESS: u64 = 350 << 20;

/// FR-125 (TECH 69.4): may one more agent start? `running` = agents alive now, `over` = a person was warned and
/// clicked through. At the hard limit nothing passes; from the comfortable limit on, or with too little memory left,
/// only a warned person does.
pub fn admit(running: u64, total: u64, avail: u64, over: bool) -> Result<(), &'static str> {
    let (saran, mentok) = limits(total);
    if running >= mentok {
        return Err("ram_full");
    }
    if !over && (running >= saran || avail < SPARE + GUESS) {
        return Err("ram_tight");
    }
    Ok(())
}

/// The guard for a pane about to start an agent on a host. A machine whose memory can't be read (not Linux) has none.
pub fn guard(st: &State, over: bool) -> Result<(), &'static str> {
    if !st.headless {
        return Ok(());
    }
    // an agent that can't write its session loses it; a shell pane still opens, to clean up with
    if home_disk().is_some_and(|(_, left)| left < 500 * MB) {
        return Err("disk_low");
    }
    let Some((total, avail)) = mem() else { return Ok(()) };
    admit(running(st), total, avail, over)
}

/// Agents alive now: what `admit` counts
pub fn running(st: &State) -> u64 {
    st.panes.lock().unwrap().values().filter(|p| p.agent != "shell" && !p.exited.load(Ordering::Relaxed) && !p.closing.load(Ordering::Relaxed)).count() as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn machine_uptime_is_known() {
        assert!(uptime().is_some_and(|s| s > 0));
    }

    #[test]
    fn one_more_agent() {
        let (gb1, plenty) = (953 * MB, 800 * MB);
        // 1 GB: one agent freely, the second only for a warned person, never a third
        assert_eq!(admit(0, gb1, plenty, false), Ok(()));
        assert_eq!(admit(1, gb1, plenty, false), Err("ram_tight"));
        assert_eq!(admit(1, gb1, plenty, true), Ok(()));
        assert_eq!(admit(2, gb1, plenty, true), Err("ram_full"));
        // under the comfortable count but with too little left (150 MB spare + 350 MB for the agent)
        assert_eq!(admit(0, gb1, 499 * MB, false), Err("ram_tight"));
        assert_eq!(admit(0, gb1, 499 * MB, true), Ok(()));
        assert_eq!(admit(0, gb1, 500 * MB, false), Ok(()));
    }

    #[test]
    fn ram_per_host() {
        let gb = |g: u64| g * 1024 * MB;
        // TECH 68.4; a "1 GB" VPS reports 953-990 MB and still gets one agent
        assert_eq!(limits(953 * MB), (1, 2));
        assert_eq!(limits(300 * MB), (1, 2));
        assert_eq!(limits(gb(2)), (2, 4));
        assert_eq!(limits(gb(4)), (6, 12));
        assert_eq!(limits(gb(8)), (12, 24));
        assert_eq!(limits(gb(16)), (26, 32));
        assert_eq!(limits(gb(64)), (108, 32));
    }

    #[test]
    fn cgroup_cache_is_not_used_memory() {
        // the numbers of the 1 GB VPS, 31 Dec 2026
        let meminfo = "MemTotal:         976560 kB\nMemFree:           96636 kB\nMemAvailable:     854067 kB\nSwapTotal:             0 kB\n";
        let stat = "anon 115212288\nfile 757411840\nshmem 274432\ninactive_file 527802368\nactive_file 229335040\nslab_reclaimable 18472264\n";
        let (total, avail) = mem_from(meminfo, Some("999997440\n"), Some("900829184\n"), Some(stat)).unwrap();
        assert_eq!(total, 999997440);
        assert_eq!(avail, 854067 * 1024, "the kernel's own number is the smaller one here");
        // a 1 GB cgroup inside a 32 GB machine: the cgroup wins on both
        let big = "MemTotal:       32000000 kB\nMemAvailable:   30000000 kB\n";
        let (total, avail) = mem_from(big, Some("999997440"), Some("900829184"), Some(stat)).unwrap();
        assert_eq!((total, avail), (999997440, 999997440 - (900829184 - 527802368 - 229335040 - 18472264)));
        // no cgroup limit, or no cgroup v2 at all
        assert_eq!(mem_from(big, Some("max"), Some("1"), None).unwrap().0, 32000000 * 1024);
        assert_eq!(mem_from(big, None, None, None).unwrap().1, 30000000 * 1024);
        assert!(mem_from("garbage", None, None, None).is_none());
    }
}
