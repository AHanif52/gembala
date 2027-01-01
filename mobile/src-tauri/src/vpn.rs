//! FR-123 (13), TECH 79.9: after a failed connection the phone tells "Tailscale is off here" from "the machine is
//! unreachable" by the system's own network interfaces, without asking the Tailscale app anything.

use std::net::Ipv4Addr;

/// "tailnet" = a tunnel holds a Tailscale address (100.64.0.0/10), "other" = a tunnel without one (another VPN; a
/// phone runs one at a time), "none" = no tunnel. A carrier hands out 100.64.0.0/10 too, but not on a tunnel.
// ponytail: a tunnel is told by its interface name and IPv4 only, so an IPv6-only VPN reads as "none"
pub fn kind(up: &[(String, Ipv4Addr)]) -> &'static str {
    let tunnels: Vec<[u8; 4]> = up.iter().filter(|(n, _)| ["tun", "utun", "ppp", "ipsec", "wg"].iter().any(|p| n.starts_with(p))).map(|(_, a)| a.octets()).collect();
    if tunnels.iter().any(|a| a[0] == 100 && a[1] & 0xc0 == 64) {
        "tailnet"
    } else if tunnels.is_empty() {
        "none"
    } else {
        "other"
    }
}

/// Interfaces that are up, with their IPv4 address. None = the system refused the list.
pub fn up() -> Option<Vec<(String, Ipv4Addr)>> {
    let mut head = std::ptr::null_mut();
    if unsafe { libc::getifaddrs(&mut head) } != 0 {
        return None;
    }
    let (mut out, mut p) = (Vec::new(), head);
    while !p.is_null() {
        let a = unsafe { &*p };
        if !a.ifa_addr.is_null() && i32::from(unsafe { (*a.ifa_addr).sa_family }) == libc::AF_INET && a.ifa_flags & libc::IFF_UP as u32 != 0 {
            let sin = unsafe { &*a.ifa_addr.cast::<libc::sockaddr_in>() };
            let name = unsafe { std::ffi::CStr::from_ptr(a.ifa_name) }.to_string_lossy().into_owned();
            out.push((name, Ipv4Addr::from(u32::from_be(sin.sin_addr.s_addr))));
        }
        p = a.ifa_next;
    }
    unsafe { libc::freeifaddrs(head) };
    Some(out)
}

/// Brings the Tailscale app forward. False = not installed (or not Android): the caller opens its store page.
#[cfg(target_os = "android")]
pub fn open_tailscale() -> bool {
    use jni::objects::{JObject, JValue};
    const NEW_TASK: i32 = 0x1000_0000;
    crate::vault::with(|env| {
        let ctx = unsafe { JObject::from_raw(ndk_context::android_context().context().cast()) };
        let pm = env.call_method(&ctx, "getPackageManager", "()Landroid/content/pm/PackageManager;", &[])?.l()?;
        let name = env.new_string("com.tailscale.ipn")?;
        let intent = env.call_method(&pm, "getLaunchIntentForPackage", "(Ljava/lang/String;)Landroid/content/Intent;", &[(&name).into()])?.l()?;
        if intent.is_null() {
            return Ok(false);
        }
        env.call_method(&intent, "addFlags", "(I)Landroid/content/Intent;", &[JValue::Int(NEW_TASK)])?;
        env.call_method(&ctx, "startActivity", "(Landroid/content/Intent;)V", &[(&intent).into()])?;
        Ok(true)
    })
    .unwrap_or(false)
}

#[cfg(not(target_os = "android"))]
pub fn open_tailscale() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::kind;

    #[test]
    fn tells_tailscale_from_another_vpn_and_from_none() {
        let i = |n: &str, a: [u8; 4]| (n.to_string(), a.into());
        assert_eq!(kind(&[i("lo", [127, 0, 0, 1]), i("wlan0", [192, 168, 1, 7])]), "none");
        // a carrier's CGNAT address is in the same range but not on a tunnel
        assert_eq!(kind(&[i("rmnet_data0", [100, 70, 1, 2])]), "none");
        assert_eq!(kind(&[i("wlan0", [192, 168, 1, 7]), i("tun0", [100, 101, 102, 103])]), "tailnet");
        assert_eq!(kind(&[i("utun4", [100, 64, 0, 1])]), "tailnet");
        assert_eq!(kind(&[i("tun0", [10, 8, 0, 2])]), "other");
        // just outside 100.64.0.0/10
        assert_eq!(kind(&[i("tun0", [100, 128, 0, 1])]), "other");
    }
}
