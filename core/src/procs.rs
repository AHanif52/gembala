//! FR-119 (TECH 70.2): CPU and memory per process tree, for `host.stats`. Only pids, sizes and times are read, never a
//! process's name or arguments. CPU is a counter in ms; the client takes the difference between two answers, so the
//! daemon keeps nothing between requests.

use std::collections::HashMap;

pub struct Proc {
    pub pid: i32,
    ppid: i32,
    sid: i32,
    rss: u64,
    cpu: u64,
}

impl Proc {
    /// a process started by `parent` that leads a session of its own: under the daemon that is a pane's shell or agent
    pub fn child_session_of(&self, parent: i32) -> bool {
        self.ppid == parent && self.sid == self.pid
    }
}

/// Every process under a root (a pane's shell pid, which is also its session id), with that root.
/// The parent is followed too: a tool that starts a session of its own (Claude Code's Bash) still belongs to its pane.
fn under<'a>(procs: &'a [Proc], roots: &'a [i32]) -> impl Iterator<Item = (&'a Proc, i32)> {
    let of: HashMap<i32, &Proc> = procs.iter().map(|p| (p.pid, p)).collect();
    procs.iter().filter_map(move |p| {
        let mut at = Some(p);
        for _ in 0..64 {
            let q = at?;
            if let Some(root) = [q.pid, q.sid].into_iter().find(|id| roots.contains(id)) {
                return Some((p, root));
            }
            at = of.get(&q.ppid).copied().filter(|n| n.pid != q.pid);
        }
        None
    })
}

/// Memory (bytes) and CPU time (ms) of everything under each root
pub fn by_root(procs: &[Proc], roots: &[i32]) -> HashMap<i32, (u64, u64)> {
    let mut out: HashMap<i32, (u64, u64)> = roots.iter().map(|r| (*r, (0, 0))).collect();
    for (p, root) in under(procs, roots) {
        let sum = out.entry(root).or_default();
        sum.0 += p.rss;
        sum.1 += p.cpu;
    }
    out
}

/// pid and root of every process under `roots`
pub fn owners(procs: &[Proc], roots: &[i32]) -> HashMap<i32, i32> {
    under(procs, roots).map(|(p, root)| (p.pid, root)).collect()
}

/// one process without its children (the daemon itself: its children are the panes)
pub fn one(procs: &[Proc], pid: i32) -> (u64, u64) {
    procs.iter().find(|p| p.pid == pid).map_or((0, 0), |p| (p.rss, p.cpu))
}

/// `/proc/<pid>/stat` after the `(comm)`, which may hold spaces: state ppid pgrp session … utime stime
#[cfg(any(target_os = "linux", test))]
fn from_stat(pid: i32, stat: &str, rss: u64, tick_ms: u64) -> Option<Proc> {
    let f: Vec<&str> = stat.rsplit_once(')')?.1.split_whitespace().collect();
    let n = |i: usize| f.get(i)?.parse::<u64>().ok();
    Some(Proc { pid, ppid: n(1)? as i32, sid: n(3)? as i32, rss, cpu: (n(11)? + n(12)?) * tick_ms })
}

#[cfg(target_os = "linux")]
pub fn all() -> Vec<Proc> {
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) }.max(0) as u64;
    let tick = 1000 / unsafe { libc::sysconf(libc::_SC_CLK_TCK) }.clamp(1, 1000) as u64;
    let Ok(dir) = std::fs::read_dir("/proc") else { return vec![] };
    dir.flatten()
        .filter_map(|e| {
            let pid = e.file_name().to_str()?.parse::<i32>().ok()?;
            let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
            // statm: size resident shared …, in pages
            let rss = std::fs::read_to_string(format!("/proc/{pid}/statm")).ok()?.split_whitespace().nth(1)?.parse::<u64>().ok()?;
            from_stat(pid, &stat, rss * page, tick)
        })
        .collect()
}

/// (busy, total) CPU time of the machine since it started, in any unit; the client compares two answers
#[cfg(target_os = "linux")]
pub fn machine_cpu() -> Option<(u64, u64)> {
    cpu_line(std::fs::read_to_string("/proc/stat").ok()?.lines().next()?)
}

/// `cpu  user nice system idle iowait irq softirq steal guest guest_nice` (guest is already part of user)
#[cfg(any(target_os = "linux", test))]
fn cpu_line(line: &str) -> Option<(u64, u64)> {
    let v: Vec<u64> = line.strip_prefix("cpu ")?.split_whitespace().take(8).filter_map(|x| x.parse().ok()).collect();
    let total: u64 = v.iter().sum();
    Some((total - v.get(3)? - v.get(4).unwrap_or(&0), total))
}

#[cfg(target_os = "macos")]
#[allow(deprecated)] // libc points to the mach2 crate; two calls don't need another dependency
pub fn all() -> Vec<Proc> {
    let count = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
    let mut pids = vec![0i32; count.max(0) as usize + 64];
    let n = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), (pids.len() * size_of::<i32>()) as libc::c_int) };
    pids.truncate(n.max(0) as usize);
    // CPU times are in mach units: 1 ns on Intel, 125/3 ns on Apple silicon
    let mut tb: libc::mach_timebase_info = unsafe { std::mem::zeroed() };
    unsafe { libc::mach_timebase_info(&mut tb) };
    let ms = |t: u64| (t as u128 * tb.numer as u128 / tb.denom.max(1) as u128 / 1_000_000) as u64;
    pids.into_iter()
        .filter_map(|pid| {
            let mut i: libc::proc_taskallinfo = unsafe { std::mem::zeroed() };
            let size = size_of::<libc::proc_taskallinfo>() as libc::c_int;
            // another user's process answers with an error and is left out
            if unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTASKALLINFO, 0, (&raw mut i).cast(), size) } != size {
                return None;
            }
            let t = &i.ptinfo;
            Some(Proc { pid, ppid: i.pbsd.pbi_ppid as i32, sid: unsafe { libc::getsid(pid) }, rss: t.pti_resident_size, cpu: ms(t.pti_total_user + t.pti_total_system) })
        })
        .collect()
}

#[cfg(target_os = "macos")]
#[allow(deprecated)] // the same
fn host_info<T>(flavor: i32) -> Option<T> {
    let mut info: T = unsafe { std::mem::zeroed() };
    let mut count = (size_of::<T>() / size_of::<libc::integer_t>()) as libc::mach_msg_type_number_t;
    let host = unsafe { libc::mach_host_self() };
    (unsafe { libc::host_statistics64(host, flavor, (&raw mut info).cast(), &mut count) } == 0).then_some(info)
}

#[cfg(target_os = "macos")]
pub fn machine_cpu() -> Option<(u64, u64)> {
    let [user, system, idle, nice] = host_info::<libc::host_cpu_load_info>(libc::HOST_CPU_LOAD_INFO)?.cpu_ticks.map(u64::from);
    Some((user + system + nice, user + system + nice + idle))
}

/// (total, available) in bytes; "used" is what Activity Monitor calls memory used: app memory, wired and compressed
#[cfg(target_os = "macos")]
pub fn mac_mem() -> Option<(u64, u64)> {
    let v = host_info::<libc::vm_statistics64>(libc::HOST_VM_INFO64)?;
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) }.max(0) as u64;
    let total = unsafe { libc::sysconf(libc::_SC_PHYS_PAGES) }.max(0) as u64 * page;
    let used = (v.internal_page_count.saturating_sub(v.purgeable_count) as u64 + v.wire_count as u64 + v.compressor_page_count as u64) * page;
    Some((total, total.saturating_sub(used)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tree_belongs_to_its_pane() {
        let p = |pid, ppid, sid, rss| Proc { pid, ppid, sid, rss, cpu: rss * 10 };
        // 10 = pane shell, 11 its agent, 12 a tool in its own session, 13 a child left behind by its parent; 20 = other pane
        let all = [p(1, 0, 1, 1000), p(9, 1, 9, 500), p(10, 9, 10, 1), p(11, 10, 10, 2), p(12, 11, 12, 4), p(13, 1, 10, 8), p(20, 9, 20, 16)];
        let sum = by_root(&all, &[10, 20, 99]);
        assert_eq!(sum[&10], (15, 150));
        assert_eq!(sum[&20], (16, 160));
        assert_eq!(sum[&99], (0, 0), "a pane whose process is gone");
        let own = owners(&all, &[10, 20, 99]);
        assert_eq!((own.get(&12), own.get(&13), own.get(&20), own.get(&9), own.len()), (Some(&10), Some(&10), Some(&20), None, 5));
    }

    #[test]
    fn linux_lines() {
        let p = from_stat(7, "7 (my (odd) name) S 3 7 5 0 -1 4194304 1 0 0 0 120 30 0 0 20 0 1 0", 4096, 10).unwrap();
        assert_eq!((p.ppid, p.sid, p.rss, p.cpu), (3, 5, 4096, 1500));
        assert!(from_stat(7, "7 (x) S 3", 0, 10).is_none());
        assert_eq!(cpu_line("cpu  100 5 45 800 50 0 0 0 9 9"), Some((150, 1000)));
    }

    #[test]
    fn this_machine_answers() {
        let me = std::process::id() as i32;
        let (rss, _) = by_root(&all(), &[me])[&me];
        assert!(rss > 1 << 20, "{rss}");
        let (busy, total) = machine_cpu().unwrap();
        assert!(busy > 0 && busy < total);
        #[cfg(target_os = "macos")]
        assert!(mac_mem().is_some_and(|(total, left)| total > 1 << 30 && left < total));
    }
}
