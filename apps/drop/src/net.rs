//! This PC's address on the local network: the one of the connection Windows would use to go out (Wi-Fi or
//! Ethernet), read from the network adapters. No packet is sent.

use std::net::Ipv4Addr;
use windows::Win32::{
    NetworkManagement::{
        IpHelper::{
            GAA_FLAG_INCLUDE_GATEWAYS, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST, GetAdaptersAddresses, GetBestInterface,
            IF_TYPE_PPP, IF_TYPE_PROP_VIRTUAL, IF_TYPE_SOFTWARE_LOOPBACK, IF_TYPE_TUNNEL, IP_ADAPTER_ADDRESSES_LH,
        },
        Ndis::IfOperStatusUp,
    },
    Networking::WinSock::{AF_INET, SOCKADDR, SOCKADDR_IN},
};

struct Adapter {
    index: u32,
    ips: Vec<Ipv4Addr>,
    gateway: bool,
    /// A VPN by its kind: Windows' own ones (PPP), WireGuard and most others (virtual).
    vpn: bool,
}

/// The IPv4 address in one of Windows' structures ("0.0.0.0" is none).
unsafe fn ipv4(sa: *const SOCKADDR) -> Option<Ipv4Addr> {
    // SAFETY: Windows gives null, or an address of the kind its family says.
    unsafe {
        if sa.is_null() || (*sa).sa_family != AF_INET {
            return None;
        }
        let ip = Ipv4Addr::from(u32::from_be((*(sa as *const SOCKADDR_IN)).sin_addr.S_un.S_addr));
        (!ip.is_unspecified()).then_some(ip)
    }
}

fn adapters() -> Vec<Adapter> {
    let mut out = Vec::new();
    unsafe {
        let flags = GAA_FLAG_INCLUDE_GATEWAYS | GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
        let mut size = 16 * 1024u32;
        let mut buf: Vec<u64> = Vec::new();
        for _ in 0..3 {
            buf = vec![0u64; size as usize / 8 + 1];
            let r = GetAdaptersAddresses(AF_INET.0 as u32, flags, None, Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH), &mut size);
            match r {
                0 => break,
                111 => continue, // ERROR_BUFFER_OVERFLOW: `size` now holds what it needs
                _ => return out,
            }
        }
        let mut p = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
        while let Some(a) = p.as_ref() {
            if a.OperStatus == IfOperStatusUp && a.IfType != IF_TYPE_SOFTWARE_LOOPBACK && a.IfType != IF_TYPE_TUNNEL {
                let mut ips = Vec::new();
                let mut u = a.FirstUnicastAddress;
                while let Some(ua) = u.as_ref() {
                    ips.extend(ipv4(ua.Address.lpSockaddr).filter(|ip| !ip.is_loopback()));
                    u = ua.Next;
                }
                // (some VPNs are listed with a gateway of 0.0.0.0: that is none)
                let mut gateway = false;
                let mut g = a.FirstGatewayAddress;
                while let Some(ga) = g.as_ref() {
                    gateway |= ipv4(ga.Address.lpSockaddr).is_some();
                    g = ga.Next;
                }
                if !ips.is_empty() {
                    let vpn = matches!(a.IfType, IF_TYPE_PPP | IF_TYPE_PROP_VIRTUAL);
                    out.push(Adapter { index: a.Anonymous1.Anonymous.IfIndex, ips, gateway, vpn });
                }
            }
            p = a.Next;
        }
    }
    out
}

/// Ranked choice: the adapter of the way out, then one with a gateway, then any; private addresses first. A VPN is often
/// the way out, but the phones are not on it: its address serves only when there is no other.
fn choose(list: &[Adapter], best: Option<u32>) -> Option<Ipv4Addr> {
    let routed = |a: &Adapter| a.gateway && !a.vpn;
    let score = |a: &Adapter, ip: &Ipv4Addr| -> i32 {
        let mut s = 0;
        if Some(a.index) == best {
            s += 100;
        }
        // (a VPN that looks like a network card, OpenVPN's: the way out, without a gateway, next to a network that has one)
        let like_vpn = Some(a.index) == best && !a.gateway && list.iter().any(|o| o.index != a.index && routed(o));
        if a.vpn || like_vpn {
            s -= 140;
        }
        if a.gateway {
            s += 20;
        }
        if ip.is_private() {
            s += 10;
        }
        if ip.is_link_local() {
            s -= 50;
        }
        s
    };
    list.iter().flat_map(|a| a.ips.iter().map(move |ip| (score(a, ip), *ip))).max_by_key(|(s, _)| *s).map(|(_, ip)| ip)
}

/// This PC's address for the phones, if it is on a network.
pub fn lan_ip() -> Option<Ipv4Addr> {
    let mut best = 0u32;
    // the interface Windows would use to reach the internet (8.8.8.8, in network order)
    let dest = u32::from_ne_bytes([8, 8, 8, 8]);
    let best = (unsafe { GetBestInterface(dest, &mut best) } == 0).then_some(best);
    choose(&adapters(), best)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranking() {
        let list = vec![card(3, [169, 254, 1, 2], false), card(7, [172, 20, 0, 1], false), card(9, [192, 168, 1, 20], true)];
        assert_eq!(choose(&list, Some(9)), Some(Ipv4Addr::new(192, 168, 1, 20)));
        assert_eq!(choose(&list, None), Some(Ipv4Addr::new(192, 168, 1, 20)));
        assert_eq!(choose(&list[..2], Some(7)), Some(Ipv4Addr::new(172, 20, 0, 1)));
        assert_eq!(choose(&[], None), None);
        // two networks, both with a way out: the one Windows uses
        let two = [card(4, [10, 0, 0, 5], true), card(9, [192, 168, 1, 20], true)];
        assert_eq!(choose(&two, Some(4)), Some(Ipv4Addr::new(10, 0, 0, 5)));
        assert_eq!(choose(&two, Some(9)), Some(Ipv4Addr::new(192, 168, 1, 20)));
    }

    fn card(index: u32, ip: [u8; 4], gateway: bool) -> Adapter {
        Adapter { index, ips: vec![Ipv4Addr::from(ip)], gateway, vpn: false }
    }

    #[test]
    fn a_vpn_does_not_take_the_place_of_the_wifi() {
        let wifi = Some(Ipv4Addr::new(192, 168, 1, 20));
        let vpn = |gateway| Adapter { vpn: true, ..card(30, [10, 5, 0, 2], gateway) };
        for gateway in [false, true] {
            // the VPN is the way out: the phones are on the Wi-Fi all the same
            assert_eq!(choose(&[vpn(gateway), card(9, [192, 168, 1, 20], true)], Some(30)), wifi);
            assert_eq!(choose(&[card(9, [192, 168, 1, 20], true), vpn(gateway)], None), wifi);
            // (a network without internet, or a public address, too)
            assert_eq!(choose(&[vpn(gateway), card(9, [192, 168, 1, 20], false)], Some(30)), wifi);
            assert_eq!(choose(&[vpn(gateway), card(9, [130, 1, 2, 3], false)], Some(30)), Some(Ipv4Addr::new(130, 1, 2, 3)));
            // alone: better than nothing
            assert_eq!(choose(&[vpn(gateway)], Some(30)), Some(Ipv4Addr::new(10, 5, 0, 2)));
            assert_eq!(choose(&[vpn(gateway), card(3, [169, 254, 1, 2], false)], Some(30)), Some(Ipv4Addr::new(10, 5, 0, 2)));
        }
        // one that looks like a network card
        let tap = card(31, [10, 8, 0, 6], false);
        assert_eq!(choose(&[tap, card(9, [192, 168, 1, 20], true)], Some(31)), wifi);
        assert_eq!(choose(&[card(31, [10, 8, 0, 6], false)], Some(31)), Some(Ipv4Addr::new(10, 8, 0, 6)));
    }

    #[test]
    fn finds_something_or_nothing() {
        // on a PC with no network this is None; it must not crash either way
        if let Some(ip) = lan_ip() {
            assert!(!ip.is_loopback());
        }
    }
}
