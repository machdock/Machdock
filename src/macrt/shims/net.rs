//! BSD sockets on top of Winsock, and the part of libcurl that programs use for web requests (done with ureq).

use super::{cstr, set_errno};
use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex, Once};
use std::time::{Duration, Instant};
use windows_sys::Win32::Networking::WinSock::*;

// ---------------------------------------------------------------- descriptors

/// Socket descriptors live in their own range, so that files keep the small numbers.
const FIRST: i32 = 300;
const LAST: i32 = 1020;
#[derive(Clone, Copy)]
struct Sock {
    s: SOCKET,
    nonblock: bool,
}
static SOCKS: Mutex<Option<HashMap<i32, Sock>>> = Mutex::new(None);

fn socks<R>(f: impl FnOnce(&mut HashMap<i32, Sock>) -> R) -> R {
    static START: Once = Once::new();
    START.call_once(|| {
        // SAFETY: plain start of Winsock 2.2.
        unsafe {
            let mut d = std::mem::zeroed();
            WSAStartup(0x202, &mut d);
        }
    });
    f(SOCKS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default())
}
pub fn is(fd: i32) -> bool {
    (FIRST..LAST).contains(&fd)
}
fn get(fd: i32) -> Option<SOCKET> {
    let s = socks(|m| m.get(&fd).map(|s| s.s));
    if s.is_none() {
        set_errno(9);
    }
    s
}
fn insert(s: SOCKET) -> i32 {
    let fd = socks(|m| {
        let fd = (FIRST..LAST).find(|n| !m.contains_key(n))?;
        m.insert(fd, Sock { s, nonblock: false });
        Some(fd)
    });
    fd.unwrap_or_else(|| {
        // SAFETY: socket without an owner.
        unsafe { closesocket(s) };
        set_errno(24);
        -1
    })
}
fn mac_errno(e: i32) -> i32 {
    match e {
        // Winsock kept the numbers of BSD.
        10035..=10071 => e - 10000,
        10004 | 10009 | 10013 | 10014 | 10022 | 10024 => e - 10000,
        _ => 5,
    }
}
fn failed() -> i32 {
    // SAFETY: reads the thread's last error.
    set_errno(mac_errno(unsafe { WSAGetLastError() }));
    -1
}
fn done(r: i32) -> i32 {
    if r < 0 { failed() } else { r }
}
pub fn close(fd: i32) -> i32 {
    match socks(|m| m.remove(&fd)) {
        // SAFETY: our socket.
        Some(s) => done(unsafe { closesocket(s.s) }),
        None => {
            set_errno(9);
            -1
        }
    }
}
pub fn reset() {
    let all: Vec<Sock> = SOCKS.lock().unwrap_or_else(|e| e.into_inner()).take().map(|m| m.into_values().collect()).unwrap_or_default();
    // SAFETY: our sockets.
    all.into_iter().for_each(|s| unsafe {
        closesocket(s.s);
    });
    EASY.lock().unwrap_or_else(|e| e.into_inner()).take();
}
fn set_nonblock(fd: i32, on: bool) -> i32 {
    let Some(s) = get(fd) else { return -1 };
    let mut v = on as u32;
    // SAFETY: FIONBIO takes one number.
    if unsafe { ioctlsocket(s, FIONBIO, &mut v) } != 0 {
        return failed();
    }
    socks(|m| m.get_mut(&fd).map(|x| x.nonblock = on));
    0
}
pub fn fcntl(fd: i32, cmd: i32, arg: usize) -> i32 {
    match cmd {
        3 => 2 | if socks(|m| m.get(&fd).is_some_and(|s| s.nonblock)) { 4 } else { 0 },
        4 => set_nonblock(fd, arg & 4 != 0),
        _ => 0,
    }
}
pub fn read(fd: i32, p: *mut u8, n: usize) -> isize {
    recv(fd, p, n, 0)
}
pub fn write(fd: i32, p: *const u8, n: usize) -> isize {
    send(fd, p, n, 0)
}

// ---------------------------------------------------------------- addresses

/// macOS: length and family in one byte each; Windows: family in two bytes; IPv6 has another number.
fn to_win(p: *const u8, n: u32) -> ([u8; 128], i32) {
    let mut a = [0u8; 128];
    let n = (n as usize).min(128);
    if !p.is_null() && n >= 2 {
        // SAFETY: address of the guest with its length.
        unsafe { std::ptr::copy_nonoverlapping(p, a.as_mut_ptr(), n) };
        a[0] = if a[1] == 30 { 23 } else { a[1] };
        a[1] = 0;
    }
    (a, n as i32)
}
fn from_win(a: &[u8; 128], n: i32, p: *mut u8, room: *mut u32) {
    if p.is_null() || room.is_null() {
        return;
    }
    let mut b = *a;
    b[1] = if a[0] == 23 { 30 } else { a[0] };
    b[0] = n as u8;
    // SAFETY: out-buffer of the guest with its size.
    unsafe {
        std::ptr::copy_nonoverlapping(b.as_ptr(), p, (n.max(0) as u32).min(*room) as usize);
        *room = n.max(0) as u32;
    }
}
fn family(f: i32) -> i32 {
    if f == 30 { 23 } else { f }
}

// ---------------------------------------------------------------- calls

extern "sysv64" fn socket_(f: i32, kind: i32, proto: i32) -> i32 {
    socks(|_| ());
    // SAFETY: plain call.
    let s = unsafe { socket(family(f), kind, proto) };
    if s == INVALID_SOCKET { failed() } else { insert(s) }
}
extern "sysv64" fn bind_(fd: i32, p: *const u8, n: u32) -> i32 {
    let Some(s) = get(fd) else { return -1 };
    let (a, n) = to_win(p, n);
    // SAFETY: address in our buffer.
    done(unsafe { bind(s, a.as_ptr() as _, n) })
}
extern "sysv64" fn connect_(fd: i32, p: *const u8, n: u32) -> i32 {
    let Some(s) = get(fd) else { return -1 };
    let (a, n) = to_win(p, n);
    // SAFETY: as above.
    if unsafe { connect(s, a.as_ptr() as _, n) } == 0 {
        return 0;
    }
    failed();
    if super::ERRNO.get() == 35 {
        set_errno(36); // in progress
    }
    -1
}
extern "sysv64" fn listen_(fd: i32, n: i32) -> i32 {
    // SAFETY: our socket.
    get(fd).map_or(-1, |s| done(unsafe { listen(s, n) }))
}
extern "sysv64" fn accept_(fd: i32, p: *mut u8, room: *mut u32) -> i32 {
    let Some(s) = get(fd) else { return -1 };
    let (mut a, mut n) = ([0u8; 128], 128);
    // SAFETY: address buffer with its size.
    let c = unsafe { accept(s, a.as_mut_ptr() as _, &mut n) };
    if c == INVALID_SOCKET {
        return failed();
    }
    from_win(&a, n, p, room);
    insert(c)
}
type NameFn = unsafe extern "system" fn(SOCKET, *mut SOCKADDR, *mut i32) -> i32;
fn name_of(fd: i32, p: *mut u8, room: *mut u32, f: NameFn) -> i32 {
    let Some(s) = get(fd) else { return -1 };
    let (mut a, mut n) = ([0u8; 128], 128);
    // SAFETY: as above.
    if unsafe { f(s, a.as_mut_ptr() as _, &mut n) } != 0 {
        return failed();
    }
    from_win(&a, n, p, room);
    0
}
extern "sysv64" fn sockname(fd: i32, p: *mut u8, room: *mut u32) -> i32 {
    name_of(fd, p, room, getsockname)
}
extern "sysv64" fn peername(fd: i32, p: *mut u8, room: *mut u32) -> i32 {
    name_of(fd, p, room, getpeername)
}
fn flags(f: i32) -> i32 {
    f & 7 // OOB, PEEK, DONTROUTE
}
extern "sysv64" fn send(fd: i32, p: *const u8, n: usize, f: i32) -> isize {
    // SAFETY: buffer of the guest.
    get(fd).map_or(-1, |s| done(unsafe { windows_sys::Win32::Networking::WinSock::send(s, p, n.min(1 << 30) as i32, flags(f)) }) as isize)
}
extern "sysv64" fn recv(fd: i32, p: *mut u8, n: usize, f: i32) -> isize {
    // SAFETY: as above.
    get(fd).map_or(-1, |s| done(unsafe { windows_sys::Win32::Networking::WinSock::recv(s, p, n.min(1 << 30) as i32, flags(f)) }) as isize)
}
extern "sysv64" fn send_to(fd: i32, p: *const u8, n: usize, f: i32, to: *const u8, tn: u32) -> isize {
    if to.is_null() {
        return send(fd, p, n, f);
    }
    let Some(s) = get(fd) else { return -1 };
    let (a, an) = to_win(to, tn);
    // SAFETY: as above.
    done(unsafe { sendto(s, p, n as i32, flags(f), a.as_ptr() as _, an) }) as isize
}
extern "sysv64" fn recv_from(fd: i32, p: *mut u8, n: usize, f: i32, from: *mut u8, room: *mut u32) -> isize {
    let Some(s) = get(fd) else { return -1 };
    let (mut a, mut an) = ([0u8; 128], 128);
    // SAFETY: as above.
    let r = unsafe { recvfrom(s, p, n as i32, flags(f), a.as_mut_ptr() as _, &mut an) };
    if r >= 0 {
        from_win(&a, an, from, room);
    }
    done(r) as isize
}
extern "sysv64" fn writev(fd: i32, v: *const [usize; 2], n: i32) -> isize {
    let mut b = Vec::new();
    for i in 0..n.max(0) as usize {
        // SAFETY: iovec array of the guest.
        unsafe {
            let [p, l] = *v.add(i);
            if l > 0 {
                b.extend_from_slice(std::slice::from_raw_parts(p as *const u8, l));
            }
        }
    }
    super::stdio::s_write(fd, b.as_ptr(), b.len())
}
extern "sysv64" fn readv(fd: i32, v: *const [usize; 2], n: i32) -> isize {
    let mut total = 0;
    for i in 0..n.max(0) as usize {
        // SAFETY: as above.
        let [p, l] = unsafe { *v.add(i) };
        if l == 0 {
            continue;
        }
        let r = super::stdio::s_read(fd, p as *mut u8, l);
        if r < 0 {
            return if total > 0 { total } else { r };
        }
        total += r;
        if (r as usize) < l {
            break;
        }
    }
    total
}
extern "sysv64" fn shutdown_(fd: i32, how: i32) -> i32 {
    // SAFETY: our socket.
    get(fd).map_or(-1, |s| done(unsafe { shutdown(s, how) }))
}
extern "sysv64" fn set_opt(fd: i32, level: i32, name: i32, v: *const u8, n: u32) -> i32 {
    let Some(s) = get(fd) else { return -1 };
    if level == 0xFFFF && (name == 0x1005 || name == 0x1006) {
        // SAFETY: timeval of the guest.
        let t = unsafe { *(v as *const (i64, i32)) };
        let ms = (t.0 * 1000 + t.1 as i64 / 1000) as u32;
        // SAFETY: number of milliseconds.
        return done(unsafe { setsockopt(s, level, name, &raw const ms as *const u8, 4) });
    }
    if level == 0xFFFF && !matches!(name, 4 | 8 | 0x10 | 0x20 | 0x80 | 0x100 | 0x1001 | 0x1002) {
        return 0; // SO_REUSEPORT, SO_NOSIGPIPE …: nothing to do
    }
    // SAFETY: value of the guest with its size.
    let r = unsafe { setsockopt(s, level, name, v, n as i32) };
    if r != 0 && level != 0xFFFF { 0 } else { done(r) }
}
extern "sysv64" fn get_opt(fd: i32, level: i32, name: i32, v: *mut u8, n: *mut u32) -> i32 {
    let Some(s) = get(fd) else { return -1 };
    // SAFETY: out-buffer of the guest with its size.
    unsafe {
        let mut l = *n as i32;
        if getsockopt(s, level, name, v, &mut l) != 0 {
            return failed();
        }
        *n = l as u32;
        if level == 0xFFFF && name == 0x1007 && l >= 4 && *(v as *const i32) != 0 {
            *(v as *mut i32) = mac_errno(*(v as *const i32));
        }
    }
    0
}
extern "sysv64" fn ioctl(fd: i32, cmd: u64, arg: *mut i32) -> i32 {
    match (is(fd), cmd as u32) {
        // SAFETY: FIONBIO and FIONREAD take the address of one number.
        (true, 0x8004_667E) => set_nonblock(fd, unsafe { *arg } != 0),
        (true, 0x4004_667F) => {
            let mut v = 0u32;
            // SAFETY: as above.
            unsafe {
                if get(fd).is_none_or(|s| ioctlsocket(s, FIONREAD, &mut v) != 0) {
                    return failed();
                }
                *arg = v as i32;
            }
            0
        }
        _ => {
            set_errno(25);
            -1
        }
    }
}
/// Two connected sockets over the own machine.
fn pair(out: *mut i32) -> i32 {
    use std::net::{TcpListener, TcpStream};
    use std::os::windows::io::IntoRawSocket;
    let made = || {
        let l = TcpListener::bind("127.0.0.1:0")?;
        let a = TcpStream::connect(l.local_addr()?)?;
        loop {
            let (b, from) = l.accept()?;
            // somebody else could have connected first
            if from == a.local_addr()? {
                let _ = (a.set_nodelay(true), b.set_nodelay(true));
                return std::io::Result::Ok((b, a));
            }
        }
    };
    match made() {
        Ok((r, w)) => {
            let (r, w) = (insert(r.into_raw_socket() as SOCKET), insert(w.into_raw_socket() as SOCKET));
            // SAFETY: two descriptors for the guest.
            unsafe { out.write(r) };
            unsafe { out.add(1).write(w) };
            0
        }
        Err(_) => {
            set_errno(24);
            -1
        }
    }
}
extern "sysv64" fn pipe(out: *mut i32) -> i32 {
    pair(out)
}
extern "sysv64" fn socketpair(_f: i32, _t: i32, _p: i32, out: *mut i32) -> i32 {
    pair(out)
}
#[repr(C)]
#[derive(Clone, Copy)]
struct PollFd {
    fd: i32,
    want: i16,
    got: i16,
}
fn poll_list(l: &mut [PollFd], ms: i32) -> i32 {
    let mut w: Vec<WSAPOLLFD> = Vec::new();
    let mut at = Vec::new();
    let mut ready = 0;
    for (i, p) in l.iter_mut().enumerate() {
        p.got = 0;
        if p.fd < 0 {
            continue;
        }
        if !is(p.fd) {
            p.got = p.want & 0x45; // files are always ready
            ready += (p.got != 0) as i32;
            continue;
        }
        match get(p.fd) {
            Some(s) => {
                let want = if p.want & 0x41 != 0 { POLLRDNORM } else { 0 } | if p.want & 0x80 != 0 { POLLRDBAND } else { 0 } | if p.want & 4 != 0 { POLLWRNORM } else { 0 };
                w.push(WSAPOLLFD { fd: s, events: want, revents: 0 });
                at.push(i);
            }
            None => {
                p.got = 0x20;
                ready += 1;
            }
        }
    }
    if w.is_empty() {
        if ready == 0 && ms != 0 {
            std::thread::sleep(Duration::from_millis(if ms < 0 { 1000 } else { ms as u64 }));
        }
        return ready;
    }
    // SAFETY: array with its length.
    let r = unsafe { WSAPoll(w.as_mut_ptr(), w.len() as u32, if ready > 0 { 0 } else { ms }) };
    if r < 0 {
        return failed();
    }
    for (x, i) in w.iter().zip(at) {
        let g = x.revents;
        let p = &mut l[i];
        p.got = if g & POLLRDNORM != 0 { p.want & 0x41 } else { 0 } | if g & POLLWRNORM != 0 { p.want & 4 } else { 0 } | if g & POLLERR != 0 { 8 } else { 0 } | if g & POLLHUP != 0 { 0x10 } else { 0 } | if g & POLLNVAL != 0 { 0x20 } else { 0 };
        ready += (p.got != 0) as i32;
    }
    ready
}
extern "sysv64" fn poll(p: *mut PollFd, n: u32, ms: i32) -> i32 {
    if n == 0 {
        return poll_list(&mut [], ms);
    }
    // SAFETY: array of the guest.
    poll_list(unsafe { std::slice::from_raw_parts_mut(p, n as usize) }, ms)
}
extern "sysv64" fn select(n: i32, r: *mut [u32; 32], w: *mut [u32; 32], e: *mut [u32; 32], t: *const (i64, i32)) -> i32 {
    let has = |s: *mut [u32; 32], fd: i32| !s.is_null() && unsafe { (*s)[fd as usize / 32] } >> (fd % 32) & 1 != 0;
    let mut l: Vec<PollFd> = Vec::new();
    for fd in 0..n.clamp(0, 1024) {
        let want = if has(r, fd) { 1 } else { 0 } | if has(w, fd) { 4 } else { 0 };
        if want != 0 || has(e, fd) {
            l.push(PollFd { fd, want, got: 0 });
        }
    }
    // SAFETY: timeval and the three sets of the guest.
    let ms = if t.is_null() { -1 } else { unsafe { ((*t).0 * 1000 + ((*t).1 as i64 + 999) / 1000) as i32 } };
    let c = poll_list(&mut l, ms);
    for s in [r, w, e] {
        if !s.is_null() {
            unsafe { *s = [0; 32] };
        }
    }
    if c < 0 {
        return c;
    }
    let mut total = 0;
    for p in l {
        let mut set = |s: *mut [u32; 32]| {
            if !s.is_null() {
                unsafe { (*s)[p.fd as usize / 32] |= 1 << (p.fd % 32) };
                total += 1;
            }
        };
        if p.want & 1 != 0 && p.got & 0x19 != 0 {
            set(r);
        }
        if p.want & 4 != 0 && p.got & 0xC != 0 {
            set(w);
        }
    }
    total
}

#[repr(C)]
struct Info {
    flags: i32,
    family: i32,
    kind: i32,
    proto: i32,
    len: u32,
    name: *mut u8,
    addr: *mut u8,
    next: *mut Info,
}
extern "sysv64" fn get_info(host: *const u8, service: *const u8, hints: *const Info, out: *mut *mut Info) -> i32 {
    socks(|_| ());
    // SAFETY: structures of the guest and Windows as documented.
    unsafe {
        let mut h: ADDRINFOA = std::mem::zeroed();
        if !hints.is_null() {
            h.ai_flags = (*hints).flags & 7; // PASSIVE, CANONNAME, NUMERICHOST
            h.ai_family = family((*hints).family);
            h.ai_socktype = (*hints).kind;
            h.ai_protocol = (*hints).proto;
        }
        let mut r: *mut ADDRINFOA = std::ptr::null_mut();
        if getaddrinfo(host, service, &h, &mut r) != 0 {
            return 8; // EAI_NONAME
        }
        let mut first: *mut Info = std::ptr::null_mut();
        let mut last: *mut *mut Info = &mut first;
        let mut p = r;
        while !p.is_null() {
            let n = ((*p).ai_addrlen).min(128);
            // one block: structure, then the address
            let m = super::misc::s_calloc(1, 48 + 128 + 8) as *mut Info;
            let a = (m as *mut u8).add(56);
            let mut raw = [0u8; 128];
            std::ptr::copy_nonoverlapping((*p).ai_addr as *const u8, raw.as_mut_ptr(), n);
            let mut room = 128;
            from_win(&raw, n as i32, a, &mut room);
            (*m).family = if (*p).ai_family == 23 { 30 } else { (*p).ai_family };
            ((*m).kind, (*m).proto, (*m).len, (*m).addr) = ((*p).ai_socktype, (*p).ai_protocol, n as u32, a);
            *last = m;
            last = &mut (*m).next;
            p = (*p).ai_next;
        }
        freeaddrinfo(r);
        *out = first;
    }
    0
}
extern "sysv64" fn free_info(mut p: *mut Info) {
    while !p.is_null() {
        // SAFETY: list from get_info.
        unsafe {
            let n = (*p).next;
            super::misc::s_free(p as *mut u8);
            p = n;
        }
    }
}
extern "sysv64" fn name_info(p: *const u8, n: u32, host: *mut u8, hn: u32, serv: *mut u8, sn: u32, _f: i32) -> i32 {
    let (a, _) = to_win(p, n);
    let port = u16::from_be_bytes([a[2], a[3]]);
    let ip = if a[0] == 23 { std::net::Ipv6Addr::from(<[u8; 16]>::try_from(&a[8..24]).unwrap_or_default()).to_string() } else { format!("{}.{}.{}.{}", a[4], a[5], a[6], a[7]) };
    put_text(&ip, host, hn);
    put_text(&port.to_string(), serv, sn);
    0
}
fn put_text(t: &str, p: *mut u8, room: u32) -> bool {
    if p.is_null() || room as usize <= t.len() {
        return false;
    }
    // SAFETY: buffer of the guest with its size.
    unsafe {
        std::ptr::copy_nonoverlapping(t.as_ptr(), p, t.len());
        p.add(t.len()).write(0);
    }
    true
}
extern "sysv64" fn ntop(f: i32, a: *const u8, out: *mut u8, room: u32) -> *mut u8 {
    // SAFETY: 4 or 16 bytes of address.
    let t = unsafe {
        match f {
            2 => std::net::Ipv4Addr::from(*(a as *const [u8; 4])).to_string(),
            _ => std::net::Ipv6Addr::from(*(a as *const [u8; 16])).to_string(),
        }
    };
    if put_text(&t, out, room) { out } else { std::ptr::null_mut() }
}
extern "sysv64" fn pton(f: i32, t: *const u8, out: *mut u8) -> i32 {
    // SAFETY: C string; 4 or 16 bytes of room.
    unsafe {
        let t = String::from_utf8_lossy(cstr(t)).into_owned();
        match f {
            2 => t.parse::<std::net::Ipv4Addr>().map(|a| *(out as *mut [u8; 4]) = a.octets()).is_ok() as i32,
            _ => t.parse::<std::net::Ipv6Addr>().map(|a| *(out as *mut [u8; 16]) = a.octets()).is_ok() as i32,
        }
    }
}
extern "sysv64" fn gai_text(_e: i32) -> *const u8 {
    c"nodename nor servname provided, or not known".as_ptr() as *const u8
}
extern "sysv64" fn zero() -> usize {
    0
}
extern "sysv64" fn no() -> i32 {
    set_errno(78);
    -1
}
extern "sysv64" fn dup(fd: i32) -> i32 {
    if is(fd) { no() } else { super::sysext::fcntl(fd, 0, 0) }
}

// ---------------------------------------------------------------- libcurl

#[derive(Default, Clone)]
struct Request {
    url: String,
    agent: String,
    cookie: String,
    range: String,
    body: Option<Vec<u8>>,
    body_len: Option<usize>,
    body_ptr: usize,
    headers: Vec<(String, String)>,
    head: bool,
    timeout: u64,
    write: usize,
    write_arg: usize,
    header_fn: usize,
    header_arg: usize,
    private: usize,
    started: Option<Instant>,
    seconds: f64,
    status: i64,
    finished: Option<Arc<Mutex<Option<Answer>>>>,
    final_url: Vec<u8>,
}
#[derive(Clone, Default)]
struct Answer {
    status: i64,
    code: i32,
    head: Vec<String>,
    body: Vec<u8>,
}
static EASY: Mutex<Option<HashMap<usize, Request>>> = Mutex::new(None);
static ARRIVED: (Mutex<u64>, Condvar) = (Mutex::new(0), Condvar::new());
struct Multi {
    all: Vec<usize>,
    messages: std::collections::VecDeque<(usize, i32)>,
    current: [usize; 3],
}
fn easy<R: Default>(h: usize, f: impl FnOnce(&mut Request) -> R) -> R {
    EASY.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default().get_mut(&h).map(f).unwrap_or_default()
}
fn text(p: usize) -> String {
    // SAFETY: C string of the guest or null.
    if p == 0 { String::new() } else { String::from_utf8_lossy(unsafe { cstr(p as *const u8) }).into_owned() }
}
extern "sysv64" fn version() -> usize {
    static V: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *V.get_or_init(|| {
        let s = |t: &'static std::ffi::CStr| t.as_ptr() as usize;
        let protocols = Box::leak(Box::new([s(c"http"), s(c"https"), 0]));
        let mut v = [0usize; 24];
        // age, version, version_num, host, features, ssl_version, ssl_version_num, libz_version, protocols
        (v[0], v[1], v[2], v[3], v[4]) = (3, s(c"8.1.2"), 0x080102, s(c"x86_64-apple-darwin22.0"), 1 << 2 | 1 << 3 | 1);
        (v[5], v[7], v[8]) = (s(c"SecureTransport"), s(c"1.2.12"), protocols.as_ptr() as usize);
        Box::leak(Box::new(v)).as_ptr() as usize
    })
}
extern "sysv64" fn curl_version() -> *const u8 {
    c"libcurl/8.1.2 SecureTransport zlib/1.2.12".as_ptr() as *const u8
}
extern "sysv64" fn easy_init() -> usize {
    let h = Box::into_raw(Box::new([0u8; 64])) as usize;
    EASY.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default().insert(h, Request::default());
    h
}
extern "sysv64" fn easy_cleanup(h: usize) {
    if EASY.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default().remove(&h).is_some() {
        // SAFETY: Box from easy_init.
        drop(unsafe { Box::from_raw(h as *mut [u8; 64]) });
    }
}
extern "sysv64" fn easy_reset(h: usize) {
    easy(h, |r| *r = Request::default());
}
extern "sysv64" fn easy_setopt(h: usize, opt: i32, v: usize) -> i32 {
    let t = if (10_000..20_000).contains(&opt) && matches!(opt, 10_002 | 10_007 | 10_018 | 10_022) { text(v) } else { String::new() };
    let list = if opt == 10_023 { list_items(v) } else { Vec::new() };
    easy(h, |r| match opt {
        10_002 => r.url = t,
        10_007 => r.range = t,
        10_018 => r.agent = t,
        10_022 => r.cookie = t,
        10_023 => r.headers = list.iter().filter_map(|l| l.split_once(':')).map(|(k, v)| (k.trim().into(), v.trim().into())).collect(),
        10_015 => r.body_ptr = v,
        10_165 => {
            // SAFETY: CURLOPT_COPYPOSTFIELDS: text, or bytes when the size was set before.
            r.body = Some(unsafe { r.body_len.map_or_else(|| cstr(v as *const u8).to_vec(), |n| std::slice::from_raw_parts(v as *const u8, n).to_vec()) });
        }
        60 | 30_120 => r.body_len = (v as isize >= 0).then_some(v),
        44 => r.head = v != 0,
        13 => r.timeout = v as u64 * 1000,
        155 => r.timeout = v as u64,
        10_001 => r.write_arg = v,
        20_011 => r.write = v,
        10_029 => r.header_arg = v,
        20_079 => r.header_fn = v,
        10_103 => r.private = v,
        _ => {}
    });
    0
}
/// struct curl_slist { char *data; struct curl_slist *next; }
fn list_items(mut p: usize) -> Vec<String> {
    let mut v = Vec::new();
    while p != 0 {
        // SAFETY: list made by list_append.
        let [d, n] = unsafe { *(p as *const [usize; 2]) };
        v.push(text(d));
        p = n;
    }
    v
}
extern "sysv64" fn list_append(l: usize, t: *const u8) -> usize {
    // SAFETY: nodes owned by the list.
    unsafe {
        let d = super::string::s_strdup(t) as usize;
        let n = Box::into_raw(Box::new([d, 0usize])) as usize;
        if l == 0 {
            return n;
        }
        let mut p = l as *mut [usize; 2];
        while (*p)[1] != 0 {
            p = (*p)[1] as *mut [usize; 2];
        }
        (*p)[1] = n;
    }
    l
}
extern "sysv64" fn list_free(mut l: usize) {
    while l != 0 {
        // SAFETY: as above.
        let b = unsafe { Box::from_raw(l as *mut [usize; 2]) };
        super::misc::s_free(b[0] as *mut u8);
        l = b[1];
    }
}
extern "sysv64" fn easy_getinfo(h: usize, what: u32, out: *mut u8) -> i32 {
    // SAFETY: out-pointer whose type is given by the number.
    unsafe {
        match what {
            0x10_0015 => *(out as *mut usize) = easy(h, |r| r.private),
            0x10_0001 => *(out as *mut usize) = easy(h, |r| {
                r.final_url = r.url.bytes().chain([0]).collect();
                r.final_url.as_ptr() as usize
            }),
            0x10_0012 | 0x10_001F | 0x10_0020 => *(out as *mut usize) = c"".as_ptr() as usize,
            0x20_0002 => *(out as *mut i64) = easy(h, |r| r.status),
            w if w & 0xF0_0000 == 0x20_0000 => *(out as *mut i64) = 0,
            w if w & 0xF0_0000 == 0x30_0000 => *(out as *mut f64) = easy(h, |r| r.seconds),
            _ => *(out as *mut usize) = 0,
        }
    }
    0
}
fn fetch(r: Request) -> Answer {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global((r.timeout > 0).then(|| Duration::from_millis(r.timeout)))
        .http_status_as_error(false)
        .build()
        .into();
    let mut b = ureq::http::Request::builder().uri(&r.url).method(if r.body.is_some() { "POST" } else if r.head { "HEAD" } else { "GET" });
    for (k, v) in [("User-Agent", &r.agent), ("Cookie", &r.cookie)] {
        if !v.is_empty() {
            b = b.header(k, v);
        }
    }
    if !r.range.is_empty() {
        b = b.header("Range", format!("bytes={}", r.range));
    }
    for (k, v) in &r.headers {
        b = b.header(k, v);
    }
    let sent = match r.body {
        Some(d) => b.body(d).map_err(ureq::Error::from).and_then(|q| agent.run(q)),
        None => b.body(()).map_err(ureq::Error::from).and_then(|q| agent.run(q)),
    };
    match sent {
        Ok(a) => {
            let status = a.status().as_u16() as i64;
            let head = [format!("HTTP/1.1 {status}\r\n")].into_iter().chain(a.headers().iter().map(|(k, v)| format!("{k}: {}\r\n", v.to_str().unwrap_or("")))).chain(["\r\n".into()]).collect();
            match a.into_body().into_with_config().limit(1 << 30).read_to_vec() {
                Ok(body) => Answer { status, code: 0, head, body },
                Err(_) => Answer { status, code: 56, ..Default::default() },
            }
        }
        Err(ureq::Error::Timeout(_)) => Answer { code: 28, ..Default::default() },
        Err(ureq::Error::HostNotFound) => Answer { code: 6, ..Default::default() },
        Err(_) => Answer { code: 7, ..Default::default() },
    }
}
fn request_of(h: usize) -> Request {
    easy(h, |r| {
        if r.body.is_none() && r.body_ptr != 0 {
            // SAFETY: CURLOPT_POSTFIELDS of the guest.
            r.body = Some(unsafe { r.body_len.map_or_else(|| cstr(r.body_ptr as *const u8).to_vec(), |n| std::slice::from_raw_parts(r.body_ptr as *const u8, n).to_vec()) });
        }
        r.started = Some(Instant::now());
        r.clone()
    })
}
/// Hands the answer to the callbacks of the program, on its thread.
fn deliver(h: usize, a: &Answer) -> i32 {
    let (w, wa, hf, ha) = easy(h, |r| {
        r.status = a.status;
        r.seconds = r.started.map_or(0.0, |s| s.elapsed().as_secs_f64());
        (r.write, r.write_arg, r.header_fn, r.header_arg)
    });
    type Callback = extern "sysv64" fn(*const u8, usize, usize, usize) -> usize;
    if hf != 0 {
        // SAFETY: callback of the guest.
        let f: Callback = unsafe { std::mem::transmute(hf) };
        a.head.iter().for_each(|l| {
            f(l.as_ptr(), 1, l.len(), ha);
        });
    }
    if w != 0 {
        // SAFETY: as above.
        let f: Callback = unsafe { std::mem::transmute(w) };
        for c in a.body.chunks(16 * 1024) {
            if f(c.as_ptr(), 1, c.len(), wa) != c.len() {
                return 23;
            }
        }
    }
    a.code
}
extern "sysv64" fn easy_perform(h: usize) -> i32 {
    let r = request_of(h);
    deliver(h, &fetch(r))
}
extern "sysv64" fn easy_error(_c: i32) -> *const u8 {
    c"Die Verbindung ist fehlgeschlagen".as_ptr() as *const u8
}
extern "sysv64" fn multi_init() -> *mut Multi {
    Box::into_raw(Box::new(Multi { all: Vec::new(), messages: Default::default(), current: [0; 3] }))
}
extern "sysv64" fn multi_cleanup(m: *mut Multi) -> i32 {
    // SAFETY: Box from multi_init.
    drop(unsafe { Box::from_raw(m) });
    0
}
extern "sysv64" fn multi_add(m: *mut Multi, h: usize) -> i32 {
    let r = request_of(h);
    let slot = Arc::new(Mutex::new(None));
    let to = slot.clone();
    easy(h, |r| r.finished = Some(slot));
    std::thread::spawn(move || {
        let a = fetch(r);
        *to.lock().unwrap_or_else(|e| e.into_inner()) = Some(a);
        *ARRIVED.0.lock().unwrap_or_else(|e| e.into_inner()) += 1;
        ARRIVED.1.notify_all();
    });
    // SAFETY: as above.
    unsafe { (*m).all.push(h) };
    0
}
extern "sysv64" fn multi_remove(m: *mut Multi, h: usize) -> i32 {
    // SAFETY: as above.
    unsafe { (*m).all.retain(|&x| x != h) };
    easy(h, |r| r.finished = None);
    0
}
extern "sysv64" fn multi_perform(m: *mut Multi, running: *mut i32) -> i32 {
    // SAFETY: as above; the list is copied because callbacks may change it.
    let all = unsafe { (*m).all.clone() };
    let mut n = 0;
    for h in all {
        let Some(slot) = easy(h, |r| r.finished.clone()) else { continue };
        let a = slot.lock().unwrap_or_else(|e| e.into_inner()).take();
        match a {
            Some(a) => {
                easy(h, |r| r.finished = None);
                let c = deliver(h, &a);
                unsafe { (*m).messages.push_back((h, c)) };
            }
            None => n += 1,
        }
    }
    if !running.is_null() {
        // SAFETY: out-pointer of the guest.
        unsafe { *running = n };
    }
    0
}
extern "sysv64" fn multi_info(m: *mut Multi, left: *mut i32) -> usize {
    // SAFETY: as above; the message stays valid until the next call.
    unsafe {
        let Some((h, c)) = (*m).messages.pop_front() else { return 0 };
        if !left.is_null() {
            *left = (*m).messages.len() as i32;
        }
        (*m).current = [1, h, c as usize];
        (&raw const (*m).current) as usize
    }
}
extern "sysv64" fn multi_wait(_m: usize, _fds: usize, _n: u32, ms: i32, out: *mut i32) -> i32 {
    let g = ARRIVED.0.lock().unwrap_or_else(|e| e.into_inner());
    let seen = *g;
    let (g, _) = ARRIVED.1.wait_timeout(g, Duration::from_millis(ms.clamp(0, 1000) as u64)).unwrap_or_else(|e| e.into_inner());
    if !out.is_null() {
        // SAFETY: out-pointer of the guest.
        unsafe { *out = (*g != seen) as i32 };
    }
    0
}
extern "sysv64" fn token() -> usize {
    static T: super::GuestCell<[usize; 8]> = super::GuestCell::new([0; 8]);
    T.addr()
}
extern "sysv64" fn load_first(p: *const u8) -> usize {
    super::string::s_strdup(p) as usize
}

static IN6ADDR_ANY: super::GuestCell<[u64; 2]> = super::GuestCell::new([0; 2]);

pub fn lookup(n: &str) -> Option<usize> {
    macro_rules! t {
        ($($($n:literal)|+ => $f:expr),* $(,)?) => {
            match n { $($($n)|+ => Some(crate::macrt::arm::sig::note(file!(), stringify!($f), $f as *const () as usize)),)* "in6addr_any" => Some(IN6ADDR_ANY.addr()), _ => None }
        };
    }
    t! {
        "socket" => socket_, "bind" => bind_, "connect" => connect_, "listen" => listen_, "accept" => accept_, "getsockname" => sockname, "getpeername" => peername,
        "send" => send, "recv" => recv, "sendto" => send_to, "recvfrom" => recv_from, "writev" => writev, "readv" => readv, "shutdown" => shutdown_,
        "setsockopt" => set_opt, "getsockopt" => get_opt, "ioctl" => ioctl, "pipe" => pipe, "socketpair" => socketpair, "poll" => poll,
        "select" | "select$DARWIN_EXTSN" | "select$1050" => select, "getaddrinfo" => get_info, "freeaddrinfo" => free_info, "getnameinfo" => name_info,
        "gai_strerror" => gai_text, "inet_ntop" => ntop, "inet_pton" => pton, "dup" => dup,
        "if_nametoindex" | "if_indextoname" | "getprotobynumber" | "getservbyname" | "freeifaddrs" => zero, "kqueue" | "kevent" | "sendfile" | "quotactl" => no,
        "curl_global_init" | "curl_global_cleanup" | "curl_share_setopt" | "curl_share_cleanup" | "curl_easy_pause" | "curl_multi_setopt" => zero,
        "curl_share_init" => token, "curl_version_info" => version, "curl_version" => curl_version, "curl_easy_init" => easy_init, "curl_easy_cleanup" => easy_cleanup,
        "curl_easy_reset" => easy_reset, "curl_easy_setopt" => easy_setopt, "curl_easy_getinfo" => easy_getinfo, "curl_easy_perform" => easy_perform,
        "curl_easy_strerror" | "curl_multi_strerror" => easy_error, "curl_slist_append" => list_append, "curl_slist_free_all" => list_free, "curl_easy_escape" => load_first,
        "curl_multi_init" => multi_init, "curl_multi_cleanup" => multi_cleanup, "curl_multi_add_handle" => multi_add, "curl_multi_remove_handle" => multi_remove,
        "curl_multi_perform" => multi_perform, "curl_multi_info_read" => multi_info, "curl_multi_wait" | "curl_multi_poll" => multi_wait,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pipe_wakes_poll() {
        let mut p = [0i32; 2];
        assert_eq!(pipe(p.as_mut_ptr()), 0);
        let mut l = [PollFd { fd: p[0], want: 1, got: 0 }];
        assert_eq!(poll(l.as_mut_ptr(), 1, 0), 0);
        assert_eq!(write(p[1], b"x".as_ptr(), 1), 1);
        assert_eq!(poll(l.as_mut_ptr(), 1, 2000), 1);
        assert_eq!(l[0].got, 1);
        let mut b = [0u8; 4];
        assert_eq!(read(p[0], b.as_mut_ptr(), 4), 1);
        assert_eq!(fcntl(p[0], 4, 4), 0);
        assert_eq!(read(p[0], b.as_mut_ptr(), 4), -1);
        assert_eq!(super::super::ERRNO.get(), 35);
        assert_eq!((close(p[0]), close(p[1])), (0, 0));
    }
    #[test]
    fn addresses_change_their_shape() {
        let (a, n) = to_win([16, 2, 0x1F, 0x90, 127, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0].as_ptr(), 16);
        assert_eq!((a[0], a[1], a[2], n), (2, 0, 0x1F, 16));
        let (mut back, mut room) = ([0u8; 16], 16u32);
        from_win(&a, n, back.as_mut_ptr(), &mut room);
        assert_eq!(back[..4], [16, 2, 0x1F, 0x90]);
    }
}
