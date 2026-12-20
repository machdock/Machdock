//! File descriptors, buffered FILE streams and the stdio shims.

use super::{State, cstr, cstring_lossy, errno_from_io, map_path, set_errno, with};
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::mem::ManuallyDrop;
use std::os::windows::io::FromRawHandle;
use windows_sys::Win32::System::Console::{
    GetConsoleMode, GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, WriteConsoleW,
};

pub const EOF: i32 = -1;
const EBADF: i32 = 9;
const EINVAL: i32 = 22;
const BUFSZ: usize = 4096;

pub enum Fd {
    /// A Windows standard handle (not owned).
    Std { h: usize, console: bool, pending: Vec<u8> },
    File(File),
}

fn handle_ok(h: usize) -> bool {
    h != 0 && h != usize::MAX
}

impl Fd {
    fn std(which: u32) -> Fd {
        // SAFETY: simple query calls on process standard handles.
        let h = unsafe { GetStdHandle(which) } as usize;
        let mut mode = 0u32;
        let console = handle_ok(h) && unsafe { GetConsoleMode(h as _, &mut mode) } != 0;
        Fd::Std { h, console, pending: Vec::new() }
    }

    pub fn is_console(&self) -> bool {
        matches!(self, Fd::Std { console: true, .. })
    }

    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        match self {
            Fd::File(f) => f.write(data),
            Fd::Std { h, console, pending } => {
                if !handle_ok(*h) {
                    return Ok(data.len());
                }
                if *console {
                    // Console: convert UTF-8 to UTF-16 so umlauts survive any code page.
                    pending.extend_from_slice(data);
                    let valid = match std::str::from_utf8(pending) {
                        Ok(_) => pending.len(),
                        Err(e) if e.error_len().is_none() => e.valid_up_to(),
                        Err(_) => pending.len(),
                    };
                    let text = String::from_utf8_lossy(&pending[..valid]).into_owned();
                    pending.drain(..valid);
                    let wide: Vec<u16> = text.encode_utf16().collect();
                    let mut done = 0usize;
                    while done < wide.len() {
                        let chunk = (wide.len() - done).min(16 * 1024) as u32;
                        let mut written = 0u32;
                        // SAFETY: valid console handle and a buffer of `chunk` UTF-16 units.
                        let ok = unsafe {
                            WriteConsoleW(*h as _, wide.as_ptr().add(done), chunk, &mut written, std::ptr::null())
                        };
                        if ok == 0 || written == 0 {
                            break;
                        }
                        done += written as usize;
                    }
                    Ok(data.len())
                } else {
                    // SAFETY: borrowing a process std handle as a File without taking ownership.
                    let mut f = ManuallyDrop::new(unsafe { File::from_raw_handle(*h as _) });
                    f.write_all(data)?;
                    Ok(data.len())
                }
            }
        }
    }

    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Fd::File(f) => f.read(buf),
            Fd::Std { h, console, .. } => {
                if !handle_ok(*h) {
                    return Ok(0);
                }
                // SAFETY: borrowed std handle, not closed.
                let mut f = ManuallyDrop::new(unsafe { File::from_raw_handle(*h as _) });
                loop {
                    let n = match f.read(buf) {
                        Ok(n) => n,
                        // A closed pipe on stdin is just EOF.
                        Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => 0,
                        Err(e) => return Err(e),
                    };
                    if !*console || n == 0 {
                        return Ok(n);
                    }
                    // Console line input arrives as CRLF; macOS programs expect LF.
                    let mut w = 0;
                    for r in 0..n {
                        if buf[r] != b'\r' {
                            buf[w] = buf[r];
                            w += 1;
                        }
                    }
                    // Ctrl+Z on a line of its own = EOF (Windows convention).
                    if w >= 1 && buf[0] == 0x1A {
                        return Ok(0);
                    }
                    if w > 0 {
                        return Ok(w);
                    }
                }
            }
        }
    }

    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        match self {
            Fd::File(f) => f.seek(pos),
            Fd::Std { .. } => Err(std::io::Error::from_raw_os_error(29)), // ESPIPE-ish
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BufMode {
    None,
    Line,
    Full,
}

pub struct FileObj {
    pub fd: i32,
    pub readable: bool,
    pub writable: bool,
    pub append: bool,
    pub mode: BufMode,
    wbuf: Vec<u8>,
    rbuf: Vec<u8>,
    rpos: usize,
    pub eof: bool,
    pub err: bool,
    /// Pad so that guest code peeking at a few FILE fields doesn't run off the end.
    _pad: [u64; 20],
}

impl FileObj {
    fn new(fd: i32, readable: bool, writable: bool, append: bool, mode: BufMode) -> Box<Self> {
        Box::new(FileObj {
            fd,
            readable,
            writable,
            append,
            mode,
            wbuf: Vec::new(),
            rbuf: Vec::new(),
            rpos: 0,
            eof: false,
            err: false,
            _pad: [0; 20],
        })
    }
}

pub fn init_std(st: &mut State) {
    st.fds.insert(0, Fd::std(STD_INPUT_HANDLE));
    let out = Fd::std(STD_OUTPUT_HANDLE);
    let out_console = out.is_console();
    st.fds.insert(1, out);
    st.fds.insert(2, Fd::std(STD_ERROR_HANDLE));
    let fin = FileObj::new(0, true, false, false, BufMode::Line);
    let fout = FileObj::new(1, false, true, false, if out_console { BufMode::Line } else { BufMode::Full });
    let ferr = FileObj::new(2, false, true, false, BufMode::None);
    for (cell, f) in [(&super::STDINP, fin), (&super::STDOUTP, fout), (&super::STDERRP, ferr)] {
        let key = &*f as *const FileObj as usize;
        st.files.insert(key, f);
        cell.set(key);
    }
}

pub fn flush_all() {
    let _ = with(|s| s.flush_all_files());
}

/// Best-effort flush from the crash handler (never blocks).
pub fn try_flush_all() {
    let _ = super::try_with(|s| s.flush_all_files());
}

impl State {
    pub fn flush_all_files(&mut self) {
        let keys: Vec<usize> = self.files.keys().copied().collect();
        // stdout before stderr-ish ordering does not matter much; flush everything.
        for k in keys {
            self.flush_file(k);
        }
    }

    pub fn fd_write(&mut self, fd: i32, data: &[u8]) -> Result<usize, i32> {
        let f = self.fds.get_mut(&fd).ok_or(EBADF)?;
        f.write(data).map_err(|e| errno_from_io(&e))
    }

    pub fn fd_read(&mut self, fd: i32, buf: &mut [u8]) -> Result<usize, i32> {
        if fd == 0 {
            // Interactive prompt convention: reading stdin flushes stdout.
            let o = super::STDOUTP.get();
            self.flush_file(o);
        }
        let f = self.fds.get_mut(&fd).ok_or(EBADF)?;
        f.read(buf).map_err(|e| errno_from_io(&e))
    }

    pub fn fd_seek(&mut self, fd: i32, pos: SeekFrom) -> Result<u64, i32> {
        let f = self.fds.get_mut(&fd).ok_or(EBADF)?;
        f.seek(pos).map_err(|e| if e.raw_os_error() == Some(29) { 29 } else { errno_from_io(&e) })
    }

    pub fn alloc_fd(&mut self, fd: Fd) -> i32 {
        let mut n = 3;
        while self.fds.contains_key(&n) {
            n += 1;
        }
        self.fds.insert(n, fd);
        n
    }

    #[allow(clippy::too_many_arguments)]
    pub fn open_path(&mut self, path: &str, read: bool, write: bool, append: bool, create: bool, trunc: bool, excl: bool) -> Result<i32, i32> {
        match path {
            "/dev/stdin" => return Ok(0),
            "/dev/stdout" => return Ok(1),
            "/dev/stderr" => return Ok(2),
            _ => {}
        }
        let mut o = OpenOptions::new();
        o.read(read).write(write || append).append(append);
        if excl {
            o.create_new(true);
        } else {
            o.create(create).truncate(trunc);
        }
        let host = map_path(path);
        if !write && !create && std::path::Path::new(&host).is_dir() {
            // Folders open for reading too (watching them, fstat, fchdir).
            use std::os::windows::fs::OpenOptionsExt;
            o.custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_BACKUP_SEMANTICS);
        }
        match o.open(host) {
            Ok(f) => Ok(self.alloc_fd(Fd::File(f))),
            Err(e) => Err(errno_from_io(&e)),
        }
    }

    fn file_mut(&mut self, f: usize) -> Option<&mut FileObj> {
        self.files.get_mut(&f).map(|b| &mut **b)
    }

    pub fn flush_file(&mut self, f: usize) -> bool {
        let Some(fo) = self.files.get_mut(&f) else { return false };
        if fo.wbuf.is_empty() {
            return true;
        }
        let data = std::mem::take(&mut fo.wbuf);
        let fd = fo.fd;
        let res = match self.fds.get_mut(&fd) {
            Some(d) => d.write(&data).map(|_| ()),
            None => Err(std::io::Error::from_raw_os_error(6)),
        };
        let fo = self.files.get_mut(&f).expect("present");
        let mut data = data;
        data.clear();
        fo.wbuf = data;
        if res.is_err() {
            fo.err = true;
            return false;
        }
        true
    }

    /// Drop read-ahead before writing / seeking; repositions the fd accordingly.
    fn drop_readahead(&mut self, f: usize) {
        let Some(fo) = self.files.get_mut(&f) else { return };
        let unread = (fo.rbuf.len() - fo.rpos) as i64;
        fo.rbuf.clear();
        fo.rpos = 0;
        let fd = fo.fd;
        if unread > 0 {
            let _ = self.fd_seek(fd, SeekFrom::Current(-unread));
        }
    }

    pub fn fwrite(&mut self, f: usize, data: &[u8]) -> bool {
        let Some(fo) = self.file_mut(f) else {
            set_errno(EBADF);
            return false;
        };
        if !fo.writable {
            fo.err = true;
            set_errno(EBADF);
            return false;
        }
        if !fo.rbuf.is_empty() {
            self.drop_readahead(f);
        }
        let fo = self.file_mut(f).expect("present");
        fo.wbuf.extend_from_slice(data);
        let need = match fo.mode {
            BufMode::None => true,
            BufMode::Line => data.contains(&b'\n') || fo.wbuf.len() >= BUFSZ,
            BufMode::Full => fo.wbuf.len() >= BUFSZ,
        };
        if need { self.flush_file(f) } else { true }
    }

    /// Refill the read buffer; false on EOF/error.
    fn fill(&mut self, f: usize) -> bool {
        let Some(fo) = self.file_mut(f) else { return false };
        if !fo.readable {
            fo.err = true;
            set_errno(EBADF);
            return false;
        }
        let fd = fo.fd;
        if !fo.wbuf.is_empty() {
            self.flush_file(f);
        }
        let mut buf = vec![0u8; BUFSZ];
        let r = self.fd_read(fd, &mut buf);
        let fo = self.file_mut(f).expect("present");
        match r {
            Ok(0) => {
                fo.eof = true;
                false
            }
            Ok(n) => {
                buf.truncate(n);
                fo.rbuf = buf;
                fo.rpos = 0;
                true
            }
            Err(e) => {
                fo.err = true;
                set_errno(e);
                false
            }
        }
    }

    pub fn getc(&mut self, f: usize) -> i32 {
        loop {
            let Some(fo) = self.file_mut(f) else {
                set_errno(EBADF);
                return EOF;
            };
            if fo.rpos < fo.rbuf.len() {
                let c = fo.rbuf[fo.rpos];
                fo.rpos += 1;
                return c as i32;
            }
            if !self.fill(f) {
                return EOF;
            }
        }
    }

    pub fn fread(&mut self, f: usize, out: &mut [u8]) -> usize {
        let mut done = 0;
        while done < out.len() {
            let Some(fo) = self.file_mut(f) else { return done };
            if fo.rpos < fo.rbuf.len() {
                let n = (fo.rbuf.len() - fo.rpos).min(out.len() - done);
                out[done..done + n].copy_from_slice(&fo.rbuf[fo.rpos..fo.rpos + n]);
                fo.rpos += n;
                done += n;
                continue;
            }
            if !self.fill(f) {
                break;
            }
        }
        done
    }

    pub fn ungetc(&mut self, c: i32, f: usize) -> i32 {
        if c == EOF {
            return EOF;
        }
        let Some(fo) = self.file_mut(f) else { return EOF };
        if fo.rpos > 0 {
            fo.rpos -= 1;
            fo.rbuf[fo.rpos] = c as u8;
        } else {
            fo.rbuf.insert(0, c as u8);
        }
        fo.eof = false;
        c & 0xFF
    }

    pub fn fseek(&mut self, f: usize, off: i64, whence: i32) -> i32 {
        if !self.files.contains_key(&f) {
            set_errno(EBADF);
            return -1;
        }
        self.flush_file(f);
        let pos = match whence {
            0 if off >= 0 => SeekFrom::Start(off as u64),
            1 => {
                let fo = self.file_mut(f).expect("present");
                SeekFrom::Current(off - (fo.rbuf.len() - fo.rpos) as i64)
            }
            2 => SeekFrom::End(off),
            _ => {
                set_errno(EINVAL);
                return -1;
            }
        };
        let fo = self.file_mut(f).expect("present");
        fo.rbuf.clear();
        fo.rpos = 0;
        let fd = fo.fd;
        match self.fd_seek(fd, pos) {
            Ok(_) => {
                self.file_mut(f).expect("present").eof = false;
                0
            }
            Err(e) => {
                set_errno(e);
                -1
            }
        }
    }

    pub fn ftell(&mut self, f: usize) -> i64 {
        let Some(fo) = self.file_mut(f) else {
            set_errno(EBADF);
            return -1;
        };
        let pending = fo.wbuf.len() as i64 - (fo.rbuf.len() - fo.rpos) as i64;
        let fd = fo.fd;
        match self.fd_seek(fd, SeekFrom::Current(0)) {
            Ok(p) => p as i64 + pending,
            Err(e) => {
                set_errno(e);
                -1
            }
        }
    }

    pub fn fopen(&mut self, path: &str, mode: &str) -> usize {
        let plus = mode.contains('+');
        let excl = mode.contains('x');
        let (r, w, a, create, trunc) = match mode.chars().next() {
            Some('r') => (true, plus, false, false, false),
            Some('w') => (plus, true, false, true, true),
            Some('a') => (plus, true, true, true, false),
            _ => {
                set_errno(EINVAL);
                return 0;
            }
        };
        match self.open_path(path, r, w, a, create, trunc, excl) {
            Ok(fd) => self.fdopen(fd, r, w, a),
            Err(e) => {
                set_errno(e);
                0
            }
        }
    }

    pub fn fdopen(&mut self, fd: i32, r: bool, w: bool, a: bool) -> usize {
        let mode = if self.fds.get(&fd).is_some_and(|d| d.is_console()) { BufMode::Line } else { BufMode::Full };
        let fo = FileObj::new(fd, r, w, a, mode);
        let key = &*fo as *const FileObj as usize;
        self.files.insert(key, fo);
        key
    }

    pub fn fclose(&mut self, f: usize) -> i32 {
        if !self.files.contains_key(&f) {
            set_errno(EBADF);
            return EOF;
        }
        let ok = self.flush_file(f);
        let fo = self.files.remove(&f).expect("present");
        if fo.fd > 2 {
            self.fds.remove(&fo.fd);
        }
        if ok { 0 } else { EOF }
    }
}

// ---------------------------------------------------------------------------
// Shims
// ---------------------------------------------------------------------------

fn stdout() -> usize {
    super::STDOUTP.get()
}

/// Write formatted/raw bytes to a FILE; returns bytes or -1.
pub fn file_write(f: usize, data: &[u8]) -> i64 {
    match with(|s| s.fwrite(f, data)) {
        Some(true) => data.len() as i64,
        _ => -1,
    }
}

pub extern "sysv64" fn s_puts(s: *const u8) -> i32 {
    // SAFETY: guest passes a C string.
    let mut b = unsafe { cstr(s) }.to_vec();
    b.push(b'\n');
    if file_write(stdout(), &b) < 0 { EOF } else { 1 }
}

pub extern "sysv64" fn s_putchar(c: i32) -> i32 {
    if file_write(stdout(), &[c as u8]) < 0 { EOF } else { c & 0xFF }
}

pub extern "sysv64" fn s_fputc(c: i32, f: usize) -> i32 {
    if file_write(f, &[c as u8]) < 0 { EOF } else { c & 0xFF }
}

pub extern "sysv64" fn s_fputs(s: *const u8, f: usize) -> i32 {
    // SAFETY: guest C string.
    let b = unsafe { cstr(s) };
    if file_write(f, b) < 0 { EOF } else { 1 }
}

pub extern "sysv64" fn s_fwrite(p: *const u8, size: usize, n: usize, f: usize) -> usize {
    let Some(total) = size.checked_mul(n) else { return 0 };
    if total == 0 {
        return 0;
    }
    // SAFETY: guest buffer of size*n bytes.
    let b = unsafe { std::slice::from_raw_parts(p, total) };
    if file_write(f, b) < 0 { 0 } else { n }
}

pub extern "sysv64" fn s_fflush(f: usize) -> i32 {
    let r = with(|s| {
        if f == 0 {
            s.flush_all_files();
            true
        } else {
            s.flush_file(f)
        }
    });
    if r == Some(true) { 0 } else { EOF }
}

pub extern "sysv64" fn s_fopen(path: *const u8, mode: *const u8) -> usize {
    // SAFETY: guest C strings.
    let (p, m) = unsafe { (cstring_lossy(path), cstring_lossy(mode)) };
    with(|s| s.fopen(&p, &m)).unwrap_or(0)
}

pub extern "sysv64" fn s_fdopen(fd: i32, mode: *const u8) -> usize {
    // SAFETY: guest C string.
    let m = unsafe { cstring_lossy(mode) };
    let r = m.starts_with('r') || m.contains('+');
    let w = !m.starts_with('r') || m.contains('+');
    with(|s| if s.fds.contains_key(&fd) { s.fdopen(fd, r, w, m.starts_with('a')) } else { 0 }).unwrap_or(0)
}

pub extern "sysv64" fn s_freopen(path: *const u8, mode: *const u8, f: usize) -> usize {
    // Minimal: close and open anew (pointer changes, which is allowed to callers that
    // use the return value).
    let _ = s_fclose(f);
    s_fopen(path, mode)
}

pub extern "sysv64" fn s_fclose(f: usize) -> i32 {
    with(|s| s.fclose(f)).unwrap_or(EOF)
}

pub extern "sysv64" fn s_fread(p: *mut u8, size: usize, n: usize, f: usize) -> usize {
    let Some(total) = size.checked_mul(n) else { return 0 };
    if total == 0 {
        return 0;
    }
    // SAFETY: guest buffer of size*n bytes.
    let b = unsafe { std::slice::from_raw_parts_mut(p, total) };
    with(|s| s.fread(f, b)).unwrap_or(0) / size
}

pub extern "sysv64" fn s_fgetc(f: usize) -> i32 {
    with(|s| s.getc(f)).unwrap_or(EOF)
}

pub extern "sysv64" fn s_getchar() -> i32 {
    s_fgetc(super::STDINP.get())
}

pub extern "sysv64" fn s_ungetc(c: i32, f: usize) -> i32 {
    with(|s| s.ungetc(c, f)).unwrap_or(EOF)
}

pub extern "sysv64" fn s_fgets(buf: *mut u8, n: i32, f: usize) -> *mut u8 {
    if n <= 0 || buf.is_null() {
        return std::ptr::null_mut();
    }
    let got = with(|s| {
        let mut i = 0usize;
        while (i as i32) < n - 1 {
            let c = s.getc(f);
            if c == EOF {
                break;
            }
            // SAFETY: i < n-1 within the guest buffer of n bytes.
            unsafe { *buf.add(i) = c as u8 };
            i += 1;
            if c == b'\n' as i32 {
                break;
            }
        }
        i
    })
    .unwrap_or(0);
    if got == 0 {
        return std::ptr::null_mut();
    }
    // SAFETY: got <= n-1.
    unsafe { *buf.add(got) = 0 };
    buf
}

/// getline(char **lineptr, size_t *n, FILE *f) / getdelim.
pub extern "sysv64" fn s_getdelim(lineptr: *mut *mut u8, cap: *mut usize, delim: i32, f: usize) -> isize {
    if lineptr.is_null() || cap.is_null() {
        set_errno(EINVAL);
        return -1;
    }
    let mut line = Vec::new();
    with(|s| loop {
        let c = s.getc(f);
        if c == EOF {
            break;
        }
        line.push(c as u8);
        if c == delim {
            break;
        }
    });
    if line.is_empty() {
        return -1;
    }
    // SAFETY: guest-provided pointers; buffer (re)allocated with our malloc.
    unsafe {
        let need = line.len() + 1;
        if (*lineptr).is_null() || *cap < need {
            let p = super::misc::s_realloc(*lineptr, need.max(128));
            if p.is_null() {
                set_errno(12);
                return -1;
            }
            *lineptr = p;
            *cap = need.max(128);
        }
        std::ptr::copy_nonoverlapping(line.as_ptr(), *lineptr, line.len());
        *(*lineptr).add(line.len()) = 0;
    }
    line.len() as isize
}

pub extern "sysv64" fn s_getline(lineptr: *mut *mut u8, cap: *mut usize, f: usize) -> isize {
    s_getdelim(lineptr, cap, b'\n' as i32, f)
}

pub extern "sysv64" fn s_fseek(f: usize, off: i64, whence: i32) -> i32 {
    with(|s| s.fseek(f, off, whence)).unwrap_or(-1)
}

pub extern "sysv64" fn s_ftell(f: usize) -> i64 {
    with(|s| s.ftell(f)).unwrap_or(-1)
}

pub extern "sysv64" fn s_rewind(f: usize) {
    with(|s| {
        s.fseek(f, 0, 0);
        if let Some(fo) = s.files.get_mut(&f) {
            fo.err = false;
        }
    });
}

pub extern "sysv64" fn s_feof(f: usize) -> i32 {
    with(|s| s.files.get(&f).map(|fo| fo.eof as i32).unwrap_or(0)).unwrap_or(0)
}

pub extern "sysv64" fn s_ferror(f: usize) -> i32 {
    with(|s| s.files.get(&f).map(|fo| fo.err as i32).unwrap_or(0)).unwrap_or(0)
}

pub extern "sysv64" fn s_clearerr(f: usize) {
    with(|s| {
        if let Some(fo) = s.files.get_mut(&f) {
            fo.err = false;
            fo.eof = false;
        }
    });
}

pub extern "sysv64" fn s_fileno(f: usize) -> i32 {
    with(|s| s.files.get(&f).map(|fo| fo.fd).unwrap_or(-1)).unwrap_or(-1)
}

pub extern "sysv64" fn s_setvbuf(f: usize, _buf: *mut u8, mode: i32, _size: usize) -> i32 {
    // Darwin: _IOFBF 0, _IOLBF 1, _IONBF 2
    with(|s| {
        s.flush_file(f);
        if let Some(fo) = s.files.get_mut(&f) {
            fo.mode = match mode {
                0 => BufMode::Full,
                1 => BufMode::Line,
                _ => BufMode::None,
            };
            0
        } else {
            -1
        }
    })
    .unwrap_or(-1)
}

pub extern "sysv64" fn s_setbuf(f: usize, buf: *mut u8) {
    s_setvbuf(f, buf, if buf.is_null() { 2 } else { 0 }, 0);
}

pub extern "sysv64" fn s_setlinebuf(f: usize) -> i32 {
    s_setvbuf(f, std::ptr::null_mut(), 1, 0)
}

pub extern "sysv64" fn s_perror(msg: *const u8) {
    // SAFETY: guest C string (may be null).
    let m = unsafe { cstr(msg) };
    let e = super::ERRNO.get();
    let mut out = Vec::new();
    if !m.is_empty() {
        out.extend_from_slice(m);
        out.extend_from_slice(b": ");
    }
    out.extend_from_slice(super::string::strerror_text(e).as_bytes());
    out.push(b'\n');
    file_write(super::STDERRP.get(), &out);
}

// ---- fd level ----

pub extern "sysv64" fn s_write(fd: i32, p: *const u8, n: usize) -> isize {
    if super::net::is(fd) {
        return super::net::write(fd, p, n);
    }
    if n == 0 {
        return 0;
    }
    // SAFETY: guest buffer of n bytes.
    let b = unsafe { std::slice::from_raw_parts(p, n) };
    match with(|s| s.fd_write(fd, b)) {
        Some(Ok(n)) => n as isize,
        Some(Err(e)) => {
            set_errno(e);
            -1
        }
        None => -1,
    }
}

pub extern "sysv64" fn s_read(fd: i32, p: *mut u8, n: usize) -> isize {
    if super::net::is(fd) {
        return super::net::read(fd, p, n);
    }
    if n == 0 {
        return 0;
    }
    // SAFETY: guest buffer of n bytes.
    let b = unsafe { std::slice::from_raw_parts_mut(p, n) };
    match with(|s| s.fd_read(fd, b)) {
        Some(Ok(n)) => n as isize,
        Some(Err(e)) => {
            set_errno(e);
            -1
        }
        None => -1,
    }
}

/// open(path, flags, mode) — variadic in C, but the mode lands in rdx either way.
pub extern "sysv64" fn s_open(path: *const u8, flags: i32, _mode: u32) -> i32 {
    // SAFETY: guest C string.
    let p = unsafe { cstring_lossy(path) };
    let acc = flags & 3;
    let r = acc == 0 || acc == 2;
    let w = acc == 1 || acc == 2;
    let append = flags & 0x8 != 0;
    let create = flags & 0x200 != 0;
    let trunc = flags & 0x400 != 0;
    let excl = flags & 0x800 != 0 && create;
    match with(|s| s.open_path(&p, r, w, append, create, trunc, excl)) {
        Some(Ok(fd)) => fd,
        Some(Err(e)) => {
            set_errno(e);
            -1
        }
        None => -1,
    }
}

pub extern "sysv64" fn s_creat(path: *const u8, mode: u32) -> i32 {
    s_open(path, 1 | 0x200 | 0x400, mode)
}

pub extern "sysv64" fn s_close(fd: i32) -> i32 {
    if super::net::is(fd) {
        return super::net::close(fd);
    }
    match with(|s| {
        // Keep FILE objects consistent: stdio streams over this fd simply lose it.
        if fd <= 2 { s.fds.contains_key(&fd) } else { s.fds.remove(&fd).is_some() }
    }) {
        Some(true) => 0,
        _ => {
            set_errno(EBADF);
            -1
        }
    }
}

pub extern "sysv64" fn s_lseek(fd: i32, off: i64, whence: i32) -> i64 {
    let pos = match whence {
        0 if off >= 0 => SeekFrom::Start(off as u64),
        1 => SeekFrom::Current(off),
        2 => SeekFrom::End(off),
        _ => {
            set_errno(EINVAL);
            return -1;
        }
    };
    match with(|s| s.fd_seek(fd, pos)) {
        Some(Ok(p)) => p as i64,
        Some(Err(e)) => {
            set_errno(e);
            -1
        }
        None => -1,
    }
}

pub extern "sysv64" fn s_isatty(fd: i32) -> i32 {
    let r = with(|s| s.fds.get(&fd).map(|d| d.is_console()).unwrap_or(false)).unwrap_or(false);
    if !r {
        set_errno(25); // ENOTTY
    }
    r as i32
}

pub extern "sysv64" fn s_remove(path: *const u8) -> i32 {
    // SAFETY: guest C string.
    let p = map_path(&unsafe { cstring_lossy(path) });
    let r = std::fs::remove_file(&p).or_else(|_| std::fs::remove_dir(&p));
    match r {
        Ok(()) => 0,
        Err(e) => {
            set_errno(errno_from_io(&e));
            -1
        }
    }
}

pub extern "sysv64" fn s_rename(a: *const u8, b: *const u8) -> i32 {
    // SAFETY: guest C strings.
    let (a, b) = unsafe { (map_path(&cstring_lossy(a)), map_path(&cstring_lossy(b))) };
    match std::fs::rename(a, b) {
        Ok(()) => 0,
        Err(e) => {
            set_errno(errno_from_io(&e));
            -1
        }
    }
}

pub extern "sysv64" fn s_access(path: *const u8, _mode: i32) -> i32 {
    // SAFETY: guest C string.
    let p = map_path(&unsafe { cstring_lossy(path) });
    match std::fs::metadata(p) {
        Ok(_) => 0,
        Err(e) => {
            set_errno(errno_from_io(&e));
            -1
        }
    }
}

/// `stat` / `lstat` with the 64-bit inode layout (144 bytes).
pub extern "sysv64" fn s_stat(path: *const u8, out: *mut u8) -> i32 {
    // SAFETY: guest C string.
    let p = map_path(&unsafe { cstring_lossy(path) });
    let m = match std::fs::metadata(p) {
        Ok(m) => m,
        Err(e) => {
            set_errno(errno_from_io(&e));
            return -1;
        }
    };
    write_stat(&m, out);
    0
}
pub fn write_stat(m: &std::fs::Metadata, out: *mut u8) {
    let mut b = [0u8; 144];
    let mode: u16 = if m.is_dir() { 0o040755 } else { 0o100755 };
    b[4..6].copy_from_slice(&mode.to_le_bytes());
    b[6..8].copy_from_slice(&1u16.to_le_bytes());
    b[16..20].copy_from_slice(&501u32.to_le_bytes());
    b[20..24].copy_from_slice(&20u32.to_le_bytes());
    let time = |t: std::io::Result<std::time::SystemTime>| t.ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).unwrap_or_default();
    for (at, d) in [(32, time(m.accessed())), (48, time(m.modified())), (64, time(m.modified())), (80, time(m.created()))] {
        b[at..at + 8].copy_from_slice(&d.as_secs().to_le_bytes());
        b[at + 8..at + 16].copy_from_slice(&(d.subsec_nanos() as u64).to_le_bytes());
    }
    b[96..104].copy_from_slice(&m.len().to_le_bytes());
    b[104..112].copy_from_slice(&m.len().div_ceil(512).to_le_bytes());
    b[112..116].copy_from_slice(&4096u32.to_le_bytes());
    // SAFETY: the guest passes a `struct stat`.
    unsafe { std::ptr::copy_nonoverlapping(b.as_ptr(), out, b.len()) };
}

pub extern "sysv64" fn s_mkdir(path: *const u8, _mode: u32) -> i32 {
    // SAFETY: guest C string.
    let p = map_path(&unsafe { cstring_lossy(path) });
    match std::fs::create_dir(p) {
        Ok(()) => 0,
        Err(e) => {
            set_errno(errno_from_io(&e));
            -1
        }
    }
}

pub extern "sysv64" fn s_getcwd(buf: *mut u8, size: usize) -> *mut u8 {
    let Ok(cwd) = std::env::current_dir() else {
        set_errno(2);
        return std::ptr::null_mut();
    };
    let s = cwd.to_string_lossy().replace('\\', "/");
    let b = s.as_bytes();
    // SAFETY: writes at most `size` bytes into the guest buffer / a fresh malloc block.
    unsafe {
        if buf.is_null() {
            let p = super::misc::s_malloc(b.len() + 1);
            if p.is_null() {
                return p;
            }
            std::ptr::copy_nonoverlapping(b.as_ptr(), p, b.len());
            *p.add(b.len()) = 0;
            return p;
        }
        if b.len() + 1 > size {
            set_errno(34);
            return std::ptr::null_mut();
        }
        std::ptr::copy_nonoverlapping(b.as_ptr(), buf, b.len());
        *buf.add(b.len()) = 0;
    }
    buf
}

pub extern "sysv64" fn s_chdir(path: *const u8) -> i32 {
    // SAFETY: guest C string.
    let p = map_path(&unsafe { cstring_lossy(path) });
    match std::env::set_current_dir(p) {
        Ok(()) => 0,
        Err(e) => {
            set_errno(errno_from_io(&e));
            -1
        }
    }
}

pub extern "sysv64" fn s_unlink(path: *const u8) -> i32 {
    // SAFETY: guest C string.
    let p = map_path(&unsafe { cstring_lossy(path) });
    match std::fs::remove_file(p) {
        Ok(()) => 0,
        Err(e) => {
            set_errno(errno_from_io(&e));
            -1
        }
    }
}
