//! The addresses of this PC, one per network it is on: the viewer is offered all of them. With a VPN that takes all the
//! traffic, the way out is the VPN's address, which the phone on the same Wi-Fi cannot reach; the Wi-Fi's own address is
//! what links them. A public IPv6 address links two devices that IPv4 hides behind shared addresses (mobile networks).
//! Nothing is sent: Windows lists its adapters.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, UdpSocket};
use windows::Win32::{
    NetworkManagement::{
        IpHelper::{
            GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST, GetAdaptersAddresses, IF_TYPE_SOFTWARE_LOOPBACK, IP_ADAPTER_ADDRESSES_LH,
        },
        Ndis::IfOperStatusUp,
    },
    Networking::WinSock::{AF_INET, AF_INET6, AF_UNSPEC, IpDadStatePreferred, IpSuffixOriginRandom, SOCKADDR_IN, SOCKADDR_IN6},
};

/// Offered at most (each one makes the viewer try one more path).
const MOST: usize = 8;

/// An address of one adapter; `passing`: an IPv6 address that Windows changes every day (it does not name this PC).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Found {
    adapter: u32,
    ip: IpAddr,
    passing: bool,
}

/// The address this PC uses to reach the internet (no packet is sent: the system only picks a route).
pub fn way_out() -> Option<IpAddr> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("1.1.1.1:53").ok()?;
    let ip = s.local_addr().ok()?.ip();
    (!ip.is_unspecified() && !ip.is_loopback()).then_some(ip)
}

fn list() -> Vec<Found> {
    let mut out = Vec::new();
    // SAFETY: the buffer is as large as Windows asked, and lives until the end of the walk through its linked lists.
    unsafe {
        let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
        let mut size = 16 * 1024u32;
        let mut buf: Vec<u64> = Vec::new();
        let mut done = false;
        for _ in 0..3 {
            buf = vec![0u64; size as usize / 8 + 1];
            match GetAdaptersAddresses(AF_UNSPEC.0 as u32, flags, None, Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH), &mut size) {
                0 => {
                    done = true;
                    break;
                }
                111 => {} // ERROR_BUFFER_OVERFLOW: `size` now holds what it needs
                _ => return out,
            }
        }
        if !done {
            return out;
        }
        let mut p = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
        while let Some(a) = p.as_ref() {
            if a.OperStatus == IfOperStatusUp && a.IfType != IF_TYPE_SOFTWARE_LOOPBACK {
                let mut u = a.FirstUnicastAddress;
                while let Some(ua) = u.as_ref() {
                    let sa = ua.Address.lpSockaddr;
                    if !sa.is_null() && ua.DadState == IpDadStatePreferred {
                        let ip = match (*sa).sa_family {
                            AF_INET => Some(IpAddr::V4(Ipv4Addr::from(u32::from_be((*(sa as *const SOCKADDR_IN)).sin_addr.S_un.S_addr)))),
                            AF_INET6 => Some(IpAddr::V6(Ipv6Addr::from((*(sa as *const SOCKADDR_IN6)).sin6_addr.u.Byte))),
                            _ => None,
                        };
                        if let Some(ip) = ip {
                            out.push(Found {
                                adapter: a.Ipv6IfIndex.max(a.Anonymous1.Anonymous.IfIndex),
                                ip,
                                passing: ua.SuffixOrigin == IpSuffixOriginRandom,
                            });
                        }
                    }
                    u = ua.Next;
                }
            }
            p = a.Next;
        }
    }
    out
}

/// Which ones are worth a try, the way out first: every IPv4 address, and one public IPv6 address per adapter (the
/// passing one when there is one). Addresses that only live on the cable (169.254, fe80) are left out.
fn choose(found: &[Found], way_out: Option<IpAddr>) -> Vec<IpAddr> {
    let mut out: Vec<IpAddr> = way_out.into_iter().collect();
    let mut add = |ip: IpAddr| {
        if !out.contains(&ip) {
            out.push(ip);
        }
    };
    for f in found {
        if let IpAddr::V4(v4) = f.ip
            && !v4.is_loopback()
            && !v4.is_unspecified()
            && !v4.is_link_local()
        {
            add(f.ip);
        }
    }
    let public = |f: &&Found| matches!(f.ip, IpAddr::V6(v6) if v6.segments()[0] & 0xe000 == 0x2000);
    let mut seen = Vec::new();
    for f in found.iter().filter(public) {
        if !seen.contains(&f.adapter) {
            seen.push(f.adapter);
            let best = found.iter().filter(public).find(|g| g.adapter == f.adapter && g.passing).unwrap_or(f);
            add(best.ip);
        }
    }
    out.truncate(MOST);
    out
}

/// The addresses to offer to a viewer, the best first (never empty: this PC alone, without a network).
pub fn addresses() -> Vec<IpAddr> {
    let l = choose(&list(), way_out());
    if l.is_empty() { vec![IpAddr::V4(Ipv4Addr::LOCALHOST)] } else { l }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(adapter: u32, ip: &str, passing: bool) -> Found {
        Found { adapter, ip: ip.parse().unwrap(), passing }
    }

    #[test]
    fn with_a_vpn_the_wifi_is_offered_too() {
        let l = [
            f(3, "192.168.40.88", false),
            f(3, "fe80::1", false),
            f(3, "2001:db8:1::5", false),
            f(9, "10.8.0.2", false),
            f(4, "169.254.3.4", false),
            f(3, "2a02:1::aaaa", false),
            f(3, "2a02:1::bbbb", true),
        ];
        let ips: Vec<String> = choose(&l, Some("10.8.0.2".parse().unwrap())).iter().map(|i| i.to_string()).collect();
        assert_eq!(ips, ["10.8.0.2", "192.168.40.88", "2a02:1::bbbb"]);
        assert!(choose(&[], None).is_empty());
        let many: Vec<Found> = (0..20).map(|i| f(i, &format!("10.0.0.{i}"), false)).collect();
        assert_eq!(choose(&many, None).len(), MOST);
    }

    #[test]
    fn this_pc_has_an_address() {
        let l = addresses();
        assert!(!l.is_empty());
        if let Some(w) = way_out() {
            assert_eq!(l[0], w);
        }
        for ip in l {
            assert!(UdpSocket::bind((ip, 0)).is_ok(), "{ip} can be listened on");
        }
    }
}
