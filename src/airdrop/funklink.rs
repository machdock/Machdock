//! Machdock's line to nekodrop's service. The service owns the Wi-Fi card; a client asks it over the named pipe
//! `\\.\pipe\nekodrop` (one JSON object per line) to bring the Apple radio link `awdl0` up. Where the card
//! cannot serve Wi-Fi and AirDrop at once the service runs "on demand": the link is there only after a
//! `wake`, stays while it is `touch`ed, and the card goes back to Windows on `stop` or after an idle time.
//! This replaces nekodrop's own window: nothing else has to run for Machdock's AirDrop engine to get `awdl0`.

use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const PIPE: &str = r"\\.\pipe\nekodrop";

/// What the service last said.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    /// The pipe is open.
    pub connected: bool,
    /// `off`, `starting`, `on` or what else the service reports.
    pub radio: String,
    /// The card serves either Wi-Fi or AirDrop, not both.
    pub on_demand: bool,
    pub card: String,
    pub detail: String,
}

/// Reads one line of the service into `state`. Lines that are no state report change nothing.
fn read_line(line: &str, state: &mut State) -> bool {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(line.trim()) else { return false };
    if v["event"] != "state" {
        return false;
    }
    let s = |k: &str| v[k].as_str().unwrap_or_default().to_string();
    state.radio = s("radio");
    state.on_demand = s("effectiveMode") == "ondemand";
    state.card = s("card");
    state.detail = s("detail");
    true
}

pub struct Link {
    want: Arc<AtomicBool>,
    quit: Arc<AtomicBool>,
    state: Arc<Mutex<State>>,
}

impl Link {
    /// Starts the line. `changed` is called whenever the service reports something new.
    pub fn start(changed: impl Fn() + Send + 'static) -> Link {
        let l = Link { want: Arc::default(), quit: Arc::default(), state: Arc::default() };
        let (want, quit, state) = (l.want.clone(), l.quit.clone(), l.state.clone());
        std::thread::spawn(move || run(&want, &quit, &state, &changed));
        l
    }

    pub fn state(&self) -> State {
        self.state.lock().map(|s| s.clone()).unwrap_or_default()
    }

    /// Whether the radio link is asked for.
    pub fn wanted(&self) -> bool {
        self.want.load(Ordering::Relaxed)
    }

    /// Asks for the radio link (`true`) or gives the card back to Windows (`false`).
    pub fn want(&self, on: bool) {
        self.want.store(on, Ordering::Relaxed);
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.quit.store(true, Ordering::Relaxed);
    }
}

fn pending(f: &std::fs::File) -> Option<usize> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::Pipes::PeekNamedPipe;
    let mut n = 0u32;
    // SAFETY: the handle is an open pipe; only the count of waiting bytes is asked for.
    let ok = unsafe { PeekNamedPipe(f.as_raw_handle() as _, std::ptr::null_mut(), 0, std::ptr::null_mut(), &mut n, std::ptr::null_mut()) };
    (ok != 0).then_some(n as usize)
}

fn run(want: &AtomicBool, quit: &AtomicBool, state: &Mutex<State>, changed: &dyn Fn()) {
    let set = |f: &dyn Fn(&mut State)| {
        if let Ok(mut s) = state.lock() {
            let before = s.clone();
            f(&mut s);
            if *s != before {
                drop(s);
                changed();
            }
        }
    };
    while !quit.load(Ordering::Relaxed) {
        // identification only: whoever owns that pipe cannot act as this user
        use std::os::windows::fs::OpenOptionsExt;
        let Ok(mut pipe) = std::fs::OpenOptions::new().read(true).write(true).security_qos_flags(0x0001_0000).open(PIPE) else {
            set(&|s| *s = State::default());
            std::thread::sleep(Duration::from_secs(2));
            continue;
        };
        set(&|s| s.connected = true);
        let send = |pipe: &mut std::fs::File, text: &str| pipe.write_all(format!("{text}\n").as_bytes()).is_ok();
        let mut alive = send(&mut pipe, r#"{"do":"client-open"}"#) && send(&mut pipe, r#"{"do":"status"}"#);
        let (mut buf, mut asked, mut woke, mut touched) = (Vec::new(), false, None::<Instant>, Instant::now());
        while alive && !quit.load(Ordering::Relaxed) {
            // what the service says; reading only what waits keeps writing possible on the same handle
            match pending(&pipe) {
                None => break,
                Some(0) => {}
                Some(n) => {
                    let mut chunk = vec![0u8; n.min(1 << 16)];
                    let Ok(got) = pipe.read(&mut chunk) else { break };
                    buf.extend_from_slice(&chunk[..got]);
                    while let Some(end) = buf.iter().position(|&b| b == b'\n') {
                        let line: Vec<u8> = buf.drain(..=end).collect();
                        set(&|s| {
                            read_line(&String::from_utf8_lossy(&line), s);
                        });
                    }
                    if buf.len() > 1 << 20 {
                        buf.clear();
                    }
                }
            }
            let now = want.load(Ordering::Relaxed);
            let radio = state.lock().map(|s| s.radio.clone()).unwrap_or_default();
            if now {
                // ask again if the service let the card go; keep it from running into its idle time
                if radio != "on" && radio != "starting" && woke.is_none_or(|t| t.elapsed() > Duration::from_secs(8)) {
                    alive = send(&mut pipe, r#"{"do":"wake","retry":false,"fromBle":false}"#);
                    woke = Some(Instant::now());
                } else if touched.elapsed() > Duration::from_secs(15) {
                    alive = send(&mut pipe, r#"{"do":"touch"}"#);
                    touched = Instant::now();
                }
            } else if asked {
                let on_demand = state.lock().map(|s| s.on_demand).unwrap_or(false);
                if on_demand {
                    alive = send(&mut pipe, r#"{"do":"stop"}"#);
                }
                woke = None;
            }
            asked = now;
            std::thread::sleep(Duration::from_millis(200));
        }
        // leaving with the card taken on demand: hand it back
        if asked && state.lock().map(|s| s.on_demand).unwrap_or(false) {
            let _ = send(&mut pipe, r#"{"do":"stop"}"#);
        }
        set(&|s| *s = State::default());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn funk_service_state_is_read() {
        let mut s = State { connected: true, ..State::default() };
        assert!(!read_line(r#"{"event":"log","line":"x"}"#, &mut s));
        assert!(!read_line("not json", &mut s));
        assert!(read_line(r#"{"event":"state","radio":"on","mode":"concurrent","effectiveMode":"ondemand","card":"MediaTek MT7925","detail":"","channel":44}"#, &mut s));
        assert_eq!(s, State { connected: true, radio: "on".into(), on_demand: true, card: "MediaTek MT7925".into(), detail: String::new() });
        assert!(read_line(r#"{"event":"state","radio":"off","effectiveMode":"concurrent"}"#, &mut s));
        assert!(s.radio == "off" && !s.on_demand);
    }
}
