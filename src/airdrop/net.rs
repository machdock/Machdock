//! The network interfaces that are up, and the multicast sockets for device discovery.

use socket2::{Domain, Protocol, Socket, Type};
use std::io;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV4, SocketAddrV6, TcpListener, UdpSocket};
use windows_sys::Win32::NetworkManagement::IpHelper::{GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST, GetAdaptersAddresses, IP_ADAPTER_ADDRESSES_LH};

pub const MDNS_PORT: u16 = 5353;
pub const GROUP_V4: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 251);
pub const GROUP_V6: Ipv6Addr = Ipv6Addr::new(0xff02, 0, 0, 0, 0, 0, 0, 0xfb);

#[derive(Debug, Clone, PartialEq)]
pub struct Iface {
    pub index: u32,
    pub name: String,
    /// Address and prefix length.
    pub v4: Vec<(Ipv4Addr, u8)>,
    /// Link-local addresses.
    pub v6: Vec<Ipv6Addr>,
    /// Apple Wireless Direct Link, the radio link AirDrop to Apple devices runs over.
    pub awdl: bool,
}

/// # Safety
/// `p` is null or points at a NUL-terminated UTF-16 string.
unsafe fn wide(p: *const u16) -> String {
    if p.is_null() {
        return String::new();
    }
    let mut n = 0;
    // SAFETY: see above; the loop stops at the terminator.
    unsafe {
        while *p.add(n) != 0 {
            n += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
    }
}

pub fn interfaces() -> Vec<Iface> {
    let mut size = 32 * 1024u32;
    let mut buf: Vec<u64> = Vec::new();
    for _ in 0..4 {
        buf = vec![0u64; size as usize / 8 + 1];
        // SAFETY: the buffer is `size` bytes long and aligned for the structure.
        let rc = unsafe { GetAdaptersAddresses(0, GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER, std::ptr::null(), buf.as_mut_ptr().cast(), &mut size) };
        match rc {
            0 => break,
            111 => continue, // ERROR_BUFFER_OVERFLOW: `size` now holds what is needed
            _ => return Vec::new(),
        }
    }
    let mut out = Vec::new();
    let mut p = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
    // SAFETY: a list the system just filled into `buf`; every pointer in it points into `buf`.
    unsafe {
        while !p.is_null() {
            let a = &*p;
            p = a.Next;
            // up, and not the loopback (24)
            if a.OperStatus != 1 || a.IfType == 24 {
                continue;
            }
            let name = wide(a.FriendlyName);
            let text = format!("{name} {}", wide(a.Description)).to_lowercase();
            let mut i = Iface { index: if a.Ipv6IfIndex != 0 { a.Ipv6IfIndex } else { a.Anonymous1.Anonymous.IfIndex }, name, v4: Vec::new(), v6: Vec::new(), awdl: text.contains("awdl") };
            let mut u = a.FirstUnicastAddress;
            while !u.is_null() {
                let ua = &*u;
                u = ua.Next;
                let sa = ua.Address.lpSockaddr as *const u8;
                if sa.is_null() {
                    continue;
                }
                match *(sa as *const u16) {
                    2 if ua.Address.iSockaddrLength >= 8 => {
                        let b = std::slice::from_raw_parts(sa.add(4), 4);
                        i.v4.push((Ipv4Addr::new(b[0], b[1], b[2], b[3]), ua.OnLinkPrefixLength));
                    }
                    23 if ua.Address.iSockaddrLength >= 24 => {
                        let mut b = [0u8; 16];
                        b.copy_from_slice(std::slice::from_raw_parts(sa.add(8), 16));
                        let ip = Ipv6Addr::from(b);
                        if ip.segments()[0] & 0xffc0 == 0xfe80 {
                            i.v6.push(ip);
                        }
                    }
                    _ => {}
                }
            }
            if i.index != 0 && (!i.v4.is_empty() || !i.v6.is_empty()) {
                out.push(i);
            }
        }
    }
    out
}

/// The interface a packet from `from` came in on.
pub fn iface_of<'a>(list: &'a [Iface], from: &SocketAddr) -> Option<&'a Iface> {
    match from {
        SocketAddr::V6(a) => list.iter().find(|i| i.index == a.scope_id()),
        SocketAddr::V4(a) => list.iter().find(|i| {
            i.v4.iter().any(|(ip, bits)| {
                let mask = if *bits == 0 { 0 } else { u32::MAX << (32 - (*bits).min(32) as u32) };
                u32::from(*ip) & mask == u32::from(*a.ip()) & mask
            })
        }),
    }
}

/// The multicast DNS sockets, shared with whatever else on this PC listens on the port.
pub fn mdns_sockets(list: &[Iface]) -> (Option<UdpSocket>, Option<UdpSocket>) {
    let v4 = (|| -> io::Result<UdpSocket> {
        let s = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
        s.set_reuse_address(true)?;
        s.bind(&SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, MDNS_PORT)).into())?;
        s.set_multicast_loop_v4(true)?;
        s.set_multicast_ttl_v4(255)?;
        let mut joined = false;
        for i in list {
            for (ip, _) in &i.v4 {
                joined |= s.join_multicast_v4(&GROUP_V4, ip).is_ok();
            }
        }
        if !joined {
            return Err(io::ErrorKind::AddrNotAvailable.into());
        }
        s.set_read_timeout(Some(std::time::Duration::from_millis(300)))?;
        Ok(s.into())
    })();
    let v6 = (|| -> io::Result<UdpSocket> {
        let s = Socket::new(Domain::IPV6, Type::DGRAM, Some(Protocol::UDP))?;
        s.set_only_v6(true)?;
        s.set_reuse_address(true)?;
        s.bind(&SocketAddr::V6(SocketAddrV6::new(Ipv6Addr::UNSPECIFIED, MDNS_PORT, 0, 0)).into())?;
        s.set_multicast_loop_v6(true)?;
        s.set_multicast_hops_v6(255)?;
        let mut joined = false;
        for i in list.iter().filter(|i| !i.v6.is_empty()) {
            joined |= s.join_multicast_v6(&GROUP_V6, i.index).is_ok();
        }
        if !joined {
            return Err(io::ErrorKind::AddrNotAvailable.into());
        }
        s.set_read_timeout(Some(std::time::Duration::from_millis(300)))?;
        Ok(s.into())
    })();
    (v4.ok(), v6.ok())
}

/// Sends `packet` to the multicast group on every interface.
pub fn send_all(v4: Option<&UdpSocket>, v6: Option<&UdpSocket>, list: &[Iface], packet: &[u8]) {
    for i in list {
        send_on(v4, v6, i, packet);
    }
}

pub fn send_on(v4: Option<&UdpSocket>, v6: Option<&UdpSocket>, i: &Iface, packet: &[u8]) {
    if let (Some(s), Some((ip, _))) = (v4, i.v4.first()) {
        let sock = socket2::SockRef::from(s);
        if sock.set_multicast_if_v4(ip).is_ok() {
            let _ = s.send_to(packet, SocketAddrV4::new(GROUP_V4, MDNS_PORT));
        }
    }
    if let (Some(s), false) = (v6, i.v6.is_empty()) {
        let _ = s.send_to(packet, SocketAddrV6::new(GROUP_V6, MDNS_PORT, 0, i.index));
    }
}

/// The listener AirDrop requests come in on, for IPv4 and IPv6.
pub fn listener(port: u16) -> io::Result<TcpListener> {
    let make = |port: u16| -> io::Result<TcpListener> {
        let s = Socket::new(Domain::IPV6, Type::STREAM, Some(Protocol::TCP))?;
        s.set_only_v6(false)?;
        s.bind(&SocketAddr::V6(SocketAddrV6::new(Ipv6Addr::UNSPECIFIED, port, 0, 0)).into())?;
        s.listen(16)?;
        Ok(s.into())
    };
    make(port).or_else(|_| make(0))
}

/// Bytes free for the user on the disk that holds `dir`.
pub fn free_space(dir: &std::path::Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    let path: Vec<u16> = dir.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut free = 0u64;
    // SAFETY: a null-terminated path and one out-value.
    let ok = unsafe { windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(path.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) };
    (ok != 0).then_some(free)
}
