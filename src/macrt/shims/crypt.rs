//! CommonCrypto (through the crypto library of Windows), zlib and a few rarer C functions.

use std::collections::HashMap;
use std::sync::Mutex;
use windows_sys::Win32::Security::Cryptography::*;

// ---------------------------------------------------------------- digests

fn alg(kind: u32) -> Option<(BCRYPT_ALG_HANDLE, BCRYPT_ALG_HANDLE, usize)> {
    // plain and keyed pseudo handle, size
    Some(match kind {
        0 => (0x31 as _, 0xa1 as _, 20),
        1 => (0x21 as _, 0x91 as _, 16),
        2 => (0x41 as _, 0xb1 as _, 32),
        3 => (0x51 as _, 0xc1 as _, 48),
        4 => (0x61 as _, 0xd1 as _, 64),
        _ => return None,
    })
}
/// Kinds as for CCHmac: 0 SHA-1, 1 MD5, 2 SHA-256, 3 SHA-384, 4 SHA-512.
pub fn digest(kind: u32, key: Option<&[u8]>, data: &[u8]) -> Vec<u8> {
    let Some((plain, keyed, n)) = alg(kind) else { return Vec::new() };
    let mut out = vec![0u8; n];
    let (h, k, kn) = key.map_or((plain, std::ptr::null(), 0), |k| (keyed, k.as_ptr(), k.len() as u32));
    // SAFETY: pseudo handles, all lengths match.
    unsafe { BCryptHash(h, k, kn, data.as_ptr(), data.len() as u32, out.as_mut_ptr(), n as u32) };
    out
}
fn slice<'a>(p: *const u8, n: usize) -> &'a [u8] {
    // SAFETY: buffer of the guest.
    if p.is_null() || n == 0 { &[] } else { unsafe { std::slice::from_raw_parts(p, n) } }
}
fn give(b: &[u8], out: *mut u8) {
    if !out.is_null() {
        // SAFETY: the guest's buffer has the size of the digest.
        unsafe { std::ptr::copy_nonoverlapping(b.as_ptr(), out, b.len()) };
    }
}
struct Running {
    kind: u32,
    key: Option<Vec<u8>>,
    data: Vec<u8>,
}
/// Digests in progress, by the address of the guest's context.
static RUNNING: Mutex<Option<HashMap<usize, Running>>> = Mutex::new(None);
fn running<R>(f: impl FnOnce(&mut HashMap<usize, Running>) -> R) -> R {
    f(RUNNING.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default())
}
extern "sysv64" fn update(c: usize, p: *const u8, n: usize) -> i32 {
    let d = slice(p, n);
    running(|r| r.get_mut(&c).map(|x| x.data.extend_from_slice(d)));
    1
}
extern "sysv64" fn update32(c: usize, p: *const u8, n: u32) -> i32 {
    update(c, p, n as usize)
}
fn finish(c: usize, out: *mut u8) {
    if let Some(r) = running(|r| r.remove(&c)) {
        give(&digest(r.kind, r.key.as_deref(), &r.data), out);
    }
}
extern "sysv64" fn fin(out: *mut u8, c: usize) -> i32 {
    finish(c, out);
    1
}
macro_rules! digests {
    ($($once:ident $init:ident $n:literal $i:literal = $k:literal),*) => {
        $( extern "sysv64" fn $once(p: *const u8, n: u32, out: *mut u8) -> *mut u8 {
            give(&digest($k, None, slice(p, n as usize)), out);
            out
        }
        extern "sysv64" fn $init(c: usize) -> i32 {
            running(|r| r.insert(c, Running { kind: $k, key: None, data: Vec::new() }));
            1
        } )*
        fn digest_fn(n: &str) -> Option<usize> {
            match n { $($n => Some(crate::macrt::arm::sig::note(file!(), stringify!($once), $once as *const () as usize)), $i => Some(crate::macrt::arm::sig::note(file!(), stringify!($init), $init as *const () as usize)),)* _ => None }
        }
    };
}
digests!(sha1 sha1_i "CC_SHA1" "CC_SHA1_Init" = 0, md5 md5_i "CC_MD5" "CC_MD5_Init" = 1, sha256 sha256_i "CC_SHA256" "CC_SHA256_Init" = 2,
    sha384 sha384_i "CC_SHA384" "CC_SHA384_Init" = 3, sha512 sha512_i "CC_SHA512" "CC_SHA512_Init" = 4);
extern "sysv64" fn hmac(kind: u32, k: *const u8, kn: usize, d: *const u8, n: usize, out: *mut u8) {
    give(&digest(kind, Some(slice(k, kn)), slice(d, n)), out);
}
extern "sysv64" fn hmac_init(c: usize, kind: u32, k: *const u8, kn: usize) {
    running(|r| r.insert(c, Running { kind, key: Some(slice(k, kn).to_vec()), data: Vec::new() }));
}
extern "sysv64" fn hmac_final(c: usize, out: *mut u8) {
    finish(c, out);
}
extern "sysv64" fn random(p: *mut u8, n: usize) -> i32 {
    if n > 0 {
        // SAFETY: buffer of the guest.
        let _ = getrandom::fill(unsafe { std::slice::from_raw_parts_mut(p, n) });
    }
    0
}
extern "sysv64" fn pbkdf(_a: u32, pw: *const u8, pn: usize, salt: *const u8, sn: usize, prf: u32, rounds: u32, out: *mut u8, n: usize) -> i32 {
    let kind = match prf {
        1 => 0,
        3 => 2,
        4 => 3,
        5 => 4,
        _ => return -4300,
    };
    let (key, mut made) = (slice(pw, pn), Vec::new());
    for block in 1u32.. {
        if made.len() >= n {
            break;
        }
        let mut u = digest(kind, Some(key), &[slice(salt, sn), &block.to_be_bytes()].concat());
        let mut t = u.clone();
        for _ in 1..rounds {
            u = digest(kind, Some(key), &u);
            t.iter_mut().zip(&u).for_each(|(a, b)| *a ^= b);
        }
        made.extend(t);
    }
    give(&made[..n], out);
    0
}
/// CCCrypt for AES (CBC or ECB, with or without padding).
#[allow(clippy::too_many_arguments)]
extern "sysv64" fn cccrypt(op: u32, alg: u32, opt: u32, k: *const u8, kn: usize, iv: *const u8, d: *const u8, n: usize, out: *mut u8, room: usize, moved: *mut usize) -> i32 {
    if alg != 0 {
        return -4305;
    }
    let (pad, ecb) = ((opt & 1), opt & 2 != 0);
    let mut key: BCRYPT_KEY_HANDLE = std::ptr::null_mut();
    let mut vector = [0u8; 16];
    if !iv.is_null() && !ecb {
        vector.copy_from_slice(slice(iv, 16));
    }
    let (v, vn) = if ecb { (std::ptr::null_mut(), 0) } else { (vector.as_mut_ptr(), 16) };
    let mut done = 0u32;
    // SAFETY: pseudo handles for AES in the two modes; buffers of the guest with their lengths.
    unsafe {
        let h: BCRYPT_ALG_HANDLE = if ecb { 0x1b1 as _ } else { 0x1a1 as _ };
        if BCryptGenerateSymmetricKey(h, &mut key, std::ptr::null_mut(), 0, k, kn as u32, 0) < 0 {
            return -4300;
        }
        let f = if op == 0 { BCryptEncrypt } else { BCryptDecrypt };
        let r = f(key, d, n as u32, std::ptr::null(), v, vn, out, room as u32, &mut done, pad);
        BCryptDestroyKey(key);
        if !moved.is_null() {
            *moved = done as usize;
        }
        match r {
            0 => 0,
            r if r == 0xC000_0023_u32 as i32 => -4301,
            _ => -4304,
        }
    }
}

// ---------------------------------------------------------------- zlib

#[repr(C)]
struct ZStream {
    next_in: *const u8,
    avail_in: u32,
    total_in: u64,
    next_out: *mut u8,
    avail_out: u32,
    total_out: u64,
    msg: usize,
    state: *mut Z,
    alloc: [usize; 3],
    data_type: i32,
    adler: u64,
    reserved: u64,
}
enum Engine {
    Pack(flate2::Compress),
    Unpack(flate2::Decompress),
}
#[derive(Clone, Copy, PartialEq)]
enum Wrap {
    Raw,
    Zlib,
    Gzip,
    /// Reader decides from the first bytes.
    Any,
}
struct Z {
    e: Option<Engine>,
    wrap: Wrap,
    level: u32,
    /// Compressed output that did not fit yet (headers and trailers).
    pending: Vec<u8>,
    /// Input collected for the gzip header or trailer.
    held: Vec<u8>,
    crc: crc32fast::Hasher,
    n: u32,
    started: bool,
    ended: bool,
}
impl Z {
    fn new(bits: i32, level: i32, pack: bool) -> Box<Z> {
        let wrap = match bits {
            b if b < 0 => Wrap::Raw,
            b if b >= 32 => Wrap::Any,
            b if b >= 16 => Wrap::Gzip,
            _ => Wrap::Zlib,
        };
        let level = if level < 0 { 6 } else { level as u32 };
        let e = match (pack, wrap) {
            (true, w) => Some(Engine::Pack(flate2::Compress::new(flate2::Compression::new(level), w == Wrap::Zlib))),
            (false, Wrap::Any) => None,
            (false, w) => Some(Engine::Unpack(flate2::Decompress::new(w == Wrap::Zlib))),
        };
        Box::new(Z { e, wrap, level, pending: Vec::new(), held: Vec::new(), crc: crc32fast::Hasher::new(), n: 0, started: false, ended: false })
    }
}
/// Length of a complete gzip header; None: more needed, Some(0): none.
fn gzip_header(b: &[u8]) -> Option<usize> {
    if b.len() < 10 {
        return if [0x1F, 0x8B].starts_with(&b[..b.len().min(2)]) { None } else { Some(0) };
    }
    if b[..2] != [0x1F, 0x8B] {
        return Some(0);
    }
    let mut p = 10;
    if b[3] & 4 != 0 {
        p += 2 + u16::from_le_bytes([*b.get(10)?, *b.get(11)?]) as usize;
    }
    for f in [8, 16] {
        if b[3] & f != 0 {
            p += b.get(p..)?.iter().position(|&c| c == 0)? + 1;
        }
    }
    if b[3] & 2 != 0 {
        p += 2;
    }
    (b.len() >= p).then_some(p)
}
extern "sysv64" fn inflate_init2(s: *mut ZStream, bits: i32) -> i32 {
    // SAFETY: z_stream of the guest.
    unsafe {
        (*s).state = Box::into_raw(Z::new(bits, 0, false));
        ((*s).total_in, (*s).total_out, (*s).msg) = (0, 0, 0);
    }
    0
}
extern "sysv64" fn inflate_init(s: *mut ZStream) -> i32 {
    inflate_init2(s, 15)
}
extern "sysv64" fn deflate_init2(s: *mut ZStream, level: i32, _m: i32, bits: i32) -> i32 {
    // SAFETY: as above.
    unsafe {
        (*s).state = Box::into_raw(Z::new(bits, level, true));
        ((*s).total_in, (*s).total_out, (*s).msg) = (0, 0, 0);
    }
    0
}
extern "sysv64" fn deflate_init(s: *mut ZStream, level: i32) -> i32 {
    deflate_init2(s, level, 8, 15)
}
extern "sysv64" fn z_end(s: *mut ZStream) -> i32 {
    // SAFETY: state made by one of the init functions.
    unsafe {
        if (*s).state.is_null() {
            return -2;
        }
        drop(Box::from_raw(std::mem::replace(&mut (*s).state, std::ptr::null_mut())));
    }
    0
}
extern "sysv64" fn z_reset(s: *mut ZStream) -> i32 {
    // SAFETY: as above.
    unsafe {
        let Some(z) = (*s).state.as_mut() else { return -2 };
        let pack = matches!(z.e, Some(Engine::Pack(_)));
        let bits = match z.wrap {
            Wrap::Raw => -15,
            Wrap::Zlib => 15,
            Wrap::Gzip => 31,
            Wrap::Any => 47,
        };
        *z = *Z::new(bits, z.level as i32, pack);
        ((*s).total_in, (*s).total_out) = (0, 0);
    }
    0
}
fn flush_pending(st: &mut ZStream, z: &mut Z) -> bool {
    let n = z.pending.len().min(st.avail_out as usize);
    give(&z.pending[..n], st.next_out);
    z.pending.drain(..n);
    advance_out(st, n);
    z.pending.is_empty()
}
fn advance_out(st: &mut ZStream, n: usize) {
    st.next_out = st.next_out.wrapping_add(n);
    st.avail_out -= n as u32;
    st.total_out += n as u64;
}
fn advance_in(st: &mut ZStream, n: usize) {
    st.next_in = st.next_in.wrapping_add(n);
    st.avail_in -= n as u32;
    st.total_in += n as u64;
}
fn out_slice<'a>(st: &ZStream) -> &'a mut [u8] {
    // SAFETY: output room of the guest.
    if st.avail_out == 0 { &mut [] } else { unsafe { std::slice::from_raw_parts_mut(st.next_out, st.avail_out as usize) } }
}
extern "sysv64" fn deflate(s: *mut ZStream, flush: i32) -> i32 {
    // SAFETY: z_stream of the guest with our state.
    let (st, z) = unsafe {
        let Some(z) = (*s).state.as_mut() else { return -2 };
        (&mut *s, z)
    };
    if z.wrap == Wrap::Gzip && !z.started {
        z.pending.extend([0x1F, 0x8B, 8, 0, 0, 0, 0, 0, 0, 3]);
    }
    z.started = true;
    if !flush_pending(st, z) {
        return 0;
    }
    if z.ended {
        return 1;
    }
    let Some(Engine::Pack(c)) = &mut z.e else { return -2 };
    let input = slice(st.next_in, st.avail_in as usize);
    let f = match flush {
        0 => flate2::FlushCompress::None,
        1 => flate2::FlushCompress::Partial,
        2 => flate2::FlushCompress::Sync,
        3 => flate2::FlushCompress::Full,
        _ => flate2::FlushCompress::Finish,
    };
    let (i, o) = (c.total_in(), c.total_out());
    let r = c.compress(input, out_slice(st), f);
    let (i, o) = ((c.total_in() - i) as usize, (c.total_out() - o) as usize);
    z.crc.update(&input[..i]);
    z.n = z.n.wrapping_add(i as u32);
    advance_in(st, i);
    advance_out(st, o);
    match r {
        Ok(flate2::Status::StreamEnd) => {
            if z.wrap == Wrap::Gzip {
                z.pending.extend(z.crc.clone().finalize().to_le_bytes());
                z.pending.extend(z.n.to_le_bytes());
            }
            z.ended = true;
            if flush_pending(st, z) { 1 } else { 0 }
        }
        Ok(flate2::Status::Ok) => 0,
        Ok(flate2::Status::BufError) => if i + o > 0 { 0 } else { -5 },
        Err(_) => -2,
    }
}
extern "sysv64" fn inflate(s: *mut ZStream, _flush: i32) -> i32 {
    // SAFETY: as above.
    let (st, z) = unsafe {
        let Some(z) = (*s).state.as_mut() else { return -2 };
        (&mut *s, z)
    };
    if z.ended {
        return 1;
    }
    if matches!(z.wrap, Wrap::Any | Wrap::Gzip) && !z.started {
        // The header may come in pieces: collect until it is complete.
        let before = z.held.len();
        z.held.extend_from_slice(slice(st.next_in, st.avail_in as usize));
        let Some(h) = gzip_header(&z.held) else {
            let n = st.avail_in as usize;
            advance_in(st, n);
            return 0;
        };
        let gz = h > 0;
        if !gz && z.wrap == Wrap::Gzip {
            return -3;
        }
        if gz || before == 0 {
            advance_in(st, h.saturating_sub(before));
        }
        z.wrap = if gz { Wrap::Gzip } else { Wrap::Zlib };
        z.e = Some(Engine::Unpack(flate2::Decompress::new(!gz)));
        z.held.clear();
    }
    z.started = true;
    let Some(Engine::Unpack(d)) = &mut z.e else { return -2 };
    let input = slice(st.next_in, st.avail_in as usize);
    let (i, o) = (d.total_in(), d.total_out());
    let r = d.decompress(input, out_slice(st), flate2::FlushDecompress::None);
    let (i, o) = ((d.total_in() - i) as usize, (d.total_out() - o) as usize);
    advance_in(st, i);
    advance_out(st, o);
    match r {
        Ok(flate2::Status::StreamEnd) => {
            if z.wrap == Wrap::Gzip {
                let t = st.avail_in.min(8) as usize;
                advance_in(st, t);
            }
            z.ended = true;
            1
        }
        Ok(_) => if i + o > 0 { 0 } else { -5 },
        Err(_) => -3,
    }
}
extern "sysv64" fn crc32(c: u64, p: *const u8, n: u32) -> u64 {
    let mut h = crc32fast::Hasher::new_with_initial(c as u32);
    h.update(slice(p, n as usize));
    h.finalize() as u64
}
extern "sysv64" fn adler32(c: u64, p: *const u8, n: u32) -> u64 {
    if p.is_null() {
        return 1;
    }
    let (mut a, mut b) = (c & 0xFFFF, c >> 16 & 0xFFFF);
    for &x in slice(p, n as usize) {
        a = (a + x as u64) % 65521;
        b = (b + a) % 65521;
    }
    b << 16 | a
}
extern "sysv64" fn bound(_s: usize, n: u64) -> u64 {
    n + n / 1000 + 64
}
extern "sysv64" fn z_compress(out: *mut u8, room: *mut u64, p: *const u8, n: u64) -> i32 {
    use std::io::Write;
    let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    let _ = e.write_all(slice(p, n as usize));
    give_all(&e.finish().unwrap_or_default(), out, room)
}
extern "sysv64" fn z_uncompress(out: *mut u8, room: *mut u64, p: *const u8, n: u64) -> i32 {
    use std::io::Read;
    let mut v = Vec::new();
    match flate2::read::ZlibDecoder::new(slice(p, n as usize)).read_to_end(&mut v) {
        Ok(_) => give_all(&v, out, room),
        Err(_) => -3,
    }
}
fn give_all(v: &[u8], out: *mut u8, room: *mut u64) -> i32 {
    // SAFETY: in/out length of the guest.
    unsafe {
        if v.len() as u64 > *room {
            return -5;
        }
        *room = v.len() as u64;
    }
    give(v, out);
    0
}
extern "sysv64" fn z_version() -> *const u8 {
    c"1.2.12".as_ptr() as *const u8
}

// ---------------------------------------------------------------- leftovers

extern "sysv64" fn memset_s(p: *mut u8, room: usize, c: i32, n: usize) -> i32 {
    // SAFETY: buffer of the guest with its size.
    unsafe { std::ptr::write_bytes(p, c as u8, n.min(room)) };
    if n > room { 34 } else { 0 }
}
extern "sysv64" fn clock_getres(_c: i32, out: *mut [i64; 2]) -> i32 {
    if !out.is_null() {
        // SAFETY: timespec of the guest.
        unsafe { *out = [0, 1000] };
    }
    0
}
extern "sysv64" fn qos_self() -> u32 {
    if crate::macrt::rt::is_main_thread() { 0x21 } else { 0x15 }
}
extern "sysv64" fn zero() -> usize {
    0
}
extern "sysv64" fn pointer_id(_log: usize, p: usize) -> usize {
    p.max(1)
}
/// No such process, no child.
extern "sysv64" fn no_child() -> i32 {
    super::set_errno(10);
    -1
}
extern "sysv64" fn not_possible() -> i32 {
    78
}
extern "sysv64" fn uname(out: *mut u8) -> i32 {
    let host = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "Mac".into());
    for (i, t) in ["Darwin", &host, "22.6.0", "Darwin Kernel Version 22.6.0", "x86_64"].into_iter().enumerate() {
        let t = &t.as_bytes()[..t.len().min(255)];
        // SAFETY: struct utsname has five fields of 256 bytes.
        unsafe {
            std::ptr::write_bytes(out.add(i * 256), 0, 256);
            std::ptr::copy_nonoverlapping(t.as_ptr(), out.add(i * 256), t.len());
        }
    }
    0
}
extern "sysv64" fn rename_x(a: *const u8, b: *const u8, flags: u32) -> i32 {
    let exists = std::path::Path::new(&super::map_path(&String::from_utf8_lossy(unsafe { super::cstr(b) }))).exists();
    if flags & 4 != 0 && exists {
        super::set_errno(17);
        return -1;
    }
    super::stdio::s_rename(a, b)
}
extern "sysv64" fn half(x: f32) -> f32 {
    // the result is a half float in the low bits of xmm0
    f32::from_bits(to_half(x) as u32)
}
fn to_half(x: f32) -> u16 {
    let b = x.to_bits();
    let (s, e, m) = ((b >> 16 & 0x8000) as u16, (b >> 23 & 0xFF) as i32 - 112, b & 0x7F_FFFF);
    match e {
        e if e >= 0x8F => s | 0x7C00 | (m != 0) as u16 * 0x200,
        e if e >= 31 => s | 0x7C00,
        e if e <= -11 => s,
        e if e <= 0 => {
            let m = (m | 0x80_0000) >> (1 - e);
            s | ((m + 0xFFF + (m >> 13 & 1)) >> 13) as u16
        }
        e => s + (((e as u32) << 10) + ((m + 0xFFF + (m >> 13 & 1)) >> 13)) as u16,
    }
}

pub fn lookup(n: &str) -> Option<usize> {
    macro_rules! t {
        ($($($n:literal)|+ => $f:expr),* $(,)?) => {
            match n { $($($n)|+ => Some(crate::macrt::arm::sig::note(file!(), stringify!($f), $f as *const () as usize)),)* _ => digest_fn(n) }
        };
    }
    t! {
        "CC_SHA1_Update" | "CC_MD5_Update" | "CC_SHA256_Update" | "CC_SHA384_Update" | "CC_SHA512_Update" => update32,
        "CC_SHA1_Final" | "CC_MD5_Final" | "CC_SHA256_Final" | "CC_SHA384_Final" | "CC_SHA512_Final" => fin,
        "CCHmac" => hmac, "CCHmacInit" => hmac_init, "CCHmacUpdate" => update, "CCHmacFinal" => hmac_final, "CCRandomGenerateBytes" => random,
        "CCKeyDerivationPBKDF" => pbkdf, "CCCrypt" => cccrypt,
        "inflateInit_" => inflate_init, "inflateInit2_" => inflate_init2, "inflate" => inflate, "inflateEnd" | "deflateEnd" => z_end,
        "inflateReset" | "deflateReset" => z_reset, "deflateInit_" => deflate_init, "deflateInit2_" => deflate_init2, "deflate" => deflate,
        "crc32" => crc32, "adler32" => adler32, "deflateBound" => bound, "compress" => z_compress, "uncompress" => z_uncompress, "zlibVersion" => z_version,
        "memset_s" => memset_s, "clock_getres" => clock_getres, "qos_class_self" | "qos_class_main" => qos_self,
        "voucher_copy" | "voucher_adopt" | "umask" | "sigaltstack" | "pthread_set_qos_class_self_np" | "_os_activity_initiate" | "_os_trace_with_buffer"
            | "os_trace_debug_enabled" | "notify_register_dispatch" | "notify_post" | "notify_cancel" | "notify_register_check" => zero,
        "os_signpost_id_make_with_pointer" => pointer_id, "waitpid" | "wait" | "wait4" | "fork" | "execvp" | "execv" | "execve" => no_child,
        "posix_spawn" | "posix_spawnp" => not_possible,
        "posix_spawnattr_init" | "posix_spawnattr_setflags" | "posix_spawnattr_destroy" | "posix_spawn_file_actions_init" | "posix_spawn_file_actions_destroy"
            | "posix_spawn_file_actions_addinherit_np" | "posix_spawn_file_actions_adddup2" | "posix_spawn_file_actions_addclose" => zero,
        "uname" => uname, "renamex_np" => rename_x, "__truncsfhf2" => half,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digests_match_the_published_values() {
        let hex = |b: Vec<u8>| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
        assert_eq!(hex(digest(1, None, b"abc")), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(hex(digest(0, None, b"abc")), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert!(hex(digest(2, None, b"abc")).starts_with("ba7816bf8f01cfea"));
        assert!(hex(digest(2, Some(b"key"), b"The quick brown fox jumps over the lazy dog")).starts_with("f7bc83f430538424"));
    }
    #[test]
    fn aes_round_trip() {
        let (key, iv) = ([7u8; 16], [9u8; 16]);
        let (mut a, mut b, mut n) = ([0u8; 64], [0u8; 64], 0usize);
        assert_eq!(cccrypt(0, 0, 1, key.as_ptr(), 16, iv.as_ptr(), b"hello world".as_ptr(), 11, a.as_mut_ptr(), 64, &mut n), 0);
        assert_eq!(n, 16);
        assert_eq!(cccrypt(1, 0, 1, key.as_ptr(), 16, iv.as_ptr(), a.as_ptr(), n, b.as_mut_ptr(), 64, &mut n), 0);
        assert_eq!(&b[..n], b"hello world");
    }
    #[test]
    fn gzip_goes_through_small_buffers() {
        let text: Vec<u8> = (0..20_000u32).map(|i| (i * i % 251) as u8).collect();
        let mut s: ZStream = unsafe { std::mem::zeroed() };
        deflate_init2(&mut s, -1, 8, 31);
        let (mut out, mut buf) = (Vec::new(), [0u8; 77]);
        (s.next_in, s.avail_in) = (text.as_ptr(), text.len() as u32);
        loop {
            (s.next_out, s.avail_out) = (buf.as_mut_ptr(), 77);
            let r = deflate(&mut s, 4);
            out.extend_from_slice(&buf[..77 - s.avail_out as usize]);
            assert!(r >= 0 || r == -5);
            if r == 1 {
                break;
            }
        }
        z_end(&mut s);
        inflate_init2(&mut s, 47);
        let mut back = Vec::new();
        for part in out.chunks(5) {
            (s.next_in, s.avail_in) = (part.as_ptr(), part.len() as u32);
            loop {
                (s.next_out, s.avail_out) = (buf.as_mut_ptr(), 77);
                let r = inflate(&mut s, 0);
                back.extend_from_slice(&buf[..77 - s.avail_out as usize]);
                assert!(r >= 0 || r == -5);
                if r != 0 || s.avail_in == 0 && s.avail_out > 0 {
                    break;
                }
            }
        }
        assert!(back == text);
        z_end(&mut s);
    }
    #[test]
    fn half_floats() {
        assert_eq!((to_half(1.0), to_half(-2.0), to_half(0.5), to_half(1e9)), (0x3C00, 0xC000, 0x3800, 0x7C00));
    }
}
