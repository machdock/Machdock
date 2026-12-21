//! Debug builds only: `MACHDOCK_PROFILE=1` looks at the program's main thread every 5 ms and
//! prints where it spends its time.

use std::collections::HashMap;
use windows_sys::Win32::System::Diagnostics::Debug::{CONTEXT, GetThreadContext, ReadProcessMemory};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenThread, ResumeThread, SuspendThread, THREAD_ALL_ACCESS};

#[repr(align(16))]
struct Ctx(CONTEXT);

pub fn start(tid: u32) {
    let Ok(secs) = std::env::var("MACHDOCK_PROFILE").map(|s| s.parse::<u64>().unwrap_or(20)) else { return };
    let skip = std::env::var("MACHDOCK_PROFILE_SKIP").ok().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
    std::thread::spawn(move || {
        // SAFETY: the thread is only stopped while its registers and stack are copied; nothing
        // is allocated in between, so locks it holds do not matter.
        unsafe {
            std::thread::sleep(std::time::Duration::from_secs(skip));
            let h = OpenThread(THREAD_ALL_ACCESS, 0, tid);
            let exe = GetModuleHandleW(std::ptr::null()) as usize;
            let mut raw: Vec<[usize; 513]> = Vec::with_capacity((secs * 200) as usize);
            for _ in 0..secs * 200 {
                std::thread::sleep(std::time::Duration::from_millis(5));
                let mut c = Ctx(std::mem::zeroed());
                c.0.ContextFlags = 0x10_0001; // CONTEXT_CONTROL
                if SuspendThread(h) == u32::MAX {
                    break;
                }
                let mut s = [0usize; 513];
                if GetThreadContext(h, &mut c.0) != 0 {
                    s[0] = c.0.Rip as usize;
                    for k in 0..8 {
                        // fails harmlessly beyond the end of the stack
                        ReadProcessMemory(GetCurrentProcess(), (c.0.Rsp as usize + k * 512) as *const _, s[1 + k * 64..].as_mut_ptr() as *mut _, 512, std::ptr::null_mut());
                    }
                }
                ResumeThread(h);
                raw.push(s);
            }
            let mut tops: HashMap<String, usize> = HashMap::new();
            let mut sums: HashMap<String, usize> = HashMap::new();
            for s in &raw {
                let name = |a: usize| {
                    super::images::describe_addr(a).map(|(f, s, o)| format!("{f}:{s}+{o:x}")).or((a > exe && a < exe + 0x800_0000).then(|| format!("machdock+0x{:x}", a - exe)))
                };
                *tops.entry(name(s[0]).unwrap_or("system".into())).or_default() += 1;
                let mut seen = std::collections::HashSet::new();
                for v in s.iter().filter_map(|a| name(*a)).filter(|n| !n.contains("+0\n")) {
                    if seen.insert(v.clone()) {
                        *sums.entry(v).or_default() += 1;
                    }
                }
            }
            for (t, m) in [("oben", tops), ("im Stapel", sums)] {
                let mut v: Vec<_> = m.into_iter().collect();
                v.sort_by_key(|e| std::cmp::Reverse(e.1));
                for (n, k) in v.into_iter().take(70) {
                    eprintln!("[profil {t}] {k} {n}");
                }
            }
        }
    });
}
