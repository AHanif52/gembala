//! FR-134 (TECH 84.5): TCP ports the processes inside panes listen on. Only pids that belong to a pane are looked at, and
//! a name is read only for a pid that has a port; arguments only for `node` and `bun`, to tell an agent from a dev server.

use std::collections::BTreeMap;
use std::net::IpAddr;

#[derive(Debug, Clone, PartialEq)]
pub struct Port {
    pub port: u16,
    /// reachable from the network, not only from this machine
    pub open: bool,
}

/// The same port on IPv4 and IPv6 is one port; it is open when one of its addresses is.
fn merge(found: impl Iterator<Item = (IpAddr, u16)>) -> Vec<Port> {
    let mut out: BTreeMap<u16, bool> = BTreeMap::new();
    for (ip, port) in found.filter(|f| f.1 > 0) {
        *out.entry(port).or_default() |= !ip.to_canonical().is_loopback();
    }
    out.into_iter().map(|(port, open)| Port { port, open }).collect()
}

/// Listening sockets of a `/proc/net/tcp` or `tcp6` text, by inode
#[cfg(any(target_os = "linux", test))]
fn from_table(text: &str) -> std::collections::HashMap<u64, (IpAddr, u16)> {
    let line = |l: &str| {
        let f: Vec<&str> = l.split_whitespace().collect();
        if *f.get(3)? != "0A" {
            return None;
        }
        let (ip, port) = f[1].split_once(':')?;
        // each group of eight digits is one 32-bit word in the machine's own byte order
        let bytes: Vec<u8> = (0..ip.len() / 8).filter_map(|i| u32::from_str_radix(ip.get(i * 8..i * 8 + 8)?, 16).ok()).flat_map(u32::to_ne_bytes).collect();
        let ip = match bytes.len() {
            4 => IpAddr::from(<[u8; 4]>::try_from(bytes).ok()?),
            16 => IpAddr::from(<[u8; 16]>::try_from(bytes).ok()?),
            _ => return None,
        };
        Some((f.get(9)?.parse().ok()?, (ip, u16::from_str_radix(port, 16).ok()?)))
    };
    text.lines().filter_map(line).collect()
}

/// Ports of each of `pids`; a pid without one is left out
#[cfg(target_os = "linux")]
pub fn listening(pids: &[i32]) -> Vec<(i32, Vec<Port>)> {
    let read = |f: &str| from_table(&std::fs::read_to_string(f).unwrap_or_default());
    let mut table = read("/proc/net/tcp");
    table.extend(read("/proc/net/tcp6"));
    let of = |pid: i32| {
        let fds = std::fs::read_dir(format!("/proc/{pid}/fd")).ok()?;
        let inode = |e: std::fs::DirEntry| std::fs::read_link(e.path()).ok()?.to_str()?.strip_prefix("socket:[")?.strip_suffix(']')?.parse::<u64>().ok();
        Some(merge(fds.flatten().filter_map(inode).filter_map(|i| table.get(&i).copied())))
    };
    pids.iter().filter_map(|p| Some((*p, of(*p)?))).filter(|(_, v)| !v.is_empty()).collect()
}

/// `struct socket_fdinfo` of <sys/proc_info.h>, which the libc crate lacks: its size and the offsets read from it
#[cfg(target_os = "macos")]
mod info {
    pub const FLAVOR: i32 = 3; // PROC_PIDFDSOCKETINFO
    pub const SIZE: usize = 792;
    pub const KIND: usize = 256; // SOCKINFO_TCP = 2
    pub const LPORT: usize = 268; // network byte order
    pub const VFLAG: usize = 288; // 1 = IPv4, 2 = IPv6
    pub const LADDR: usize = 312; // 16 bytes; an IPv4 address is the last four
    pub const STATE: usize = 344; // TSI_S_LISTEN = 1

    #[repr(C, align(8))]
    pub struct Buf(pub [u8; SIZE]);
}

#[cfg(target_os = "macos")]
pub fn listening(pids: &[i32]) -> Vec<(i32, Vec<Port>)> {
    pids.iter().map(|p| (*p, merge(sockets(*p).into_iter()))).filter(|(_, v)| !v.is_empty()).collect()
}

#[cfg(target_os = "macos")]
fn sockets(pid: i32) -> Vec<(IpAddr, u16)> {
    const FD: usize = size_of::<libc::proc_fdinfo>();
    let need = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDLISTFDS, 0, std::ptr::null_mut(), 0) };
    if need <= 0 {
        return vec![];
    }
    let mut fds = vec![libc::proc_fdinfo { proc_fd: 0, proc_fdtype: 0 }; need as usize / FD + 16];
    let got = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDLISTFDS, 0, fds.as_mut_ptr().cast(), (fds.len() * FD) as i32) };
    fds.truncate(got.max(0) as usize / FD);
    let one = |fd: i32| {
        let mut buf = info::Buf([0; info::SIZE]);
        if unsafe { libc::proc_pidfdinfo(pid, fd, info::FLAVOR, (&raw mut buf).cast(), info::SIZE as i32) } != info::SIZE as i32 {
            return None;
        }
        let b = &buf.0;
        let int = |at: usize| i32::from_ne_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
        if int(info::KIND) != 2 || int(info::STATE) != 1 {
            return None;
        }
        let addr: [u8; 16] = b[info::LADDR..info::LADDR + 16].try_into().ok()?;
        let ip = if b[info::VFLAG] & 2 != 0 { IpAddr::from(addr) } else { IpAddr::from([addr[12], addr[13], addr[14], addr[15]]) };
        Some((ip, u16::from_be_bytes([b[info::LPORT], b[info::LPORT + 1]])))
    };
    fds.iter().filter(|f| f.proc_fdtype == libc::PROX_FDTYPE_SOCKET as u32).filter_map(|f| one(f.proc_fd)).collect()
}

/// short name of a process ("node"), never its arguments
pub fn name(pid: i32) -> String {
    #[cfg(target_os = "macos")]
    {
        let mut b = [0u8; 64];
        let n = unsafe { libc::proc_name(pid, b.as_mut_ptr().cast(), b.len() as u32) };
        String::from_utf8_lossy(&b[..n.clamp(0, 64) as usize]).into_owned()
    }
    #[cfg(target_os = "linux")]
    {
        std::fs::read_to_string(format!("/proc/{pid}/comm")).unwrap_or_default().trim_end().to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn this_process_listens() {
        let me = std::process::id() as i32;
        let local = TcpListener::bind("127.0.0.1:0").unwrap();
        let six = TcpListener::bind("[::1]:0");
        let a = local.local_addr().unwrap().port();
        let of = |port| listening(&[me]).into_iter().flat_map(|(_, v)| v).find(|p| p.port == port);
        assert_eq!(of(a), Some(Port { port: a, open: false }));
        if let Ok(s) = &six {
            let p = s.local_addr().unwrap().port();
            assert_eq!(of(p), Some(Port { port: p, open: false }));
        }
        drop(local);
        assert_eq!(of(a), None, "a closed port is gone");
        assert!(!name(me).is_empty());
    }

    #[test]
    fn one_row_per_port() {
        let ip = |s: &str| s.parse::<IpAddr>().unwrap();
        let p = |port, open| Port { port, open };
        assert_eq!(merge([(ip("::1"), 5173), (ip("127.0.0.1"), 5173), (ip("127.0.0.53"), 53), (ip("1.2.3.4"), 0)].into_iter()), [p(53, false), p(5173, false)]);
        assert_eq!(merge([(ip("127.0.0.1"), 80), (ip("::"), 80)].into_iter()), [p(80, true)]);
        assert_eq!(merge([(ip("0.0.0.0"), 1), (ip("192.168.1.4"), 2), (ip("::ffff:127.0.0.1"), 3)].into_iter()), [p(1, true), p(2, true), p(3, false)]);
    }

    #[cfg(target_endian = "little")]
    #[test]
    fn linux_table() {
        let t = from_table(
            "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n   \
             0: 0100007F:1435 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 4242 1 0 100 0 0 10 0\n   \
             1: 00000000:0050 00000000:0000 0A 00000000:00000000 00:00000000 00000000     0        0 77 1 0 100 0 0 10 0\n   \
             2: 0100007F:9C40 0100007F:1435 01 00000000:00000000 00:00000000 00000000  1000        0 99 1 0 100 0 0 10 0\n   \
             3: 00000000000000000000000001000000:1F90 00000000000000000000000000000000:0000 0A 00000000:00000000 00:00000000 00000000 1000 0 5 1 0\n   \
             4: zz:1 x 0A\n",
        );
        assert_eq!(t[&4242], ("127.0.0.1".parse().unwrap(), 5173));
        assert_eq!(t[&77], ("0.0.0.0".parse().unwrap(), 80));
        assert_eq!(t[&5], ("::1".parse().unwrap(), 8080));
        assert_eq!(t.len(), 3, "a connection is not a port, and a broken line is skipped");
    }
}
