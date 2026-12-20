//! Microphone capture for push to talk and Live, in the format the Swift app
//! sends: PCM16, 24 kHz, mono, 40 ms chunks (960 samples). waveIn with the
//! Windows sound mapper converts from whatever the device records.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::Sender;
use windows_sys::Win32::Media::Audio::*;

pub const RATE: u32 = 24_000;
pub const CHUNK_BYTES: usize = 1920;

/// Whether Windows has a microphone at all (the Microphone permission row).
pub fn available() -> bool {
    // SAFETY: plain query.
    unsafe { waveInGetNumDevs() > 0 }
}

pub struct Mic {
    stop: Arc<AtomicBool>,
    /// Peak level of the last chunk, 0..=1000 (for the listening rings).
    pub level: Arc<AtomicU32>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Mic {
    /// Starts recording; every 40 ms chunk goes to `out`, then `wake` runs.
    pub fn start(out: Sender<Vec<u8>>, wake: fn()) -> Result<Mic, String> {
        let stop = Arc::new(AtomicBool::new(false));
        let level = Arc::new(AtomicU32::new(0));
        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<(), String>>();
        let (s2, l2) = (stop.clone(), level.clone());
        let thread = std::thread::spawn(move || record(out, wake, s2, l2, ready_tx));
        match ready_rx.recv() {
            Ok(Ok(())) => Ok(Mic { stop, level, thread: Some(thread) }),
            Ok(Err(e)) => {
                let _ = thread.join();
                Err(e)
            }
            Err(_) => Err("Microphone unavailable".into()),
        }
    }

    pub fn stop(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for Mic {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn record(out: Sender<Vec<u8>>, wake: fn(), stop: Arc<AtomicBool>, level: Arc<AtomicU32>, ready: Sender<Result<(), String>>) {
    let fmt = WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM as u16,
        nChannels: 1,
        nSamplesPerSec: RATE,
        nAvgBytesPerSec: RATE * 2,
        nBlockAlign: 2,
        wBitsPerSample: 16,
        cbSize: 0,
    };
    let mut h: HWAVEIN = std::ptr::null_mut();
    // SAFETY: opening the default input with a polled (CALLBACK_NULL) device.
    let r = unsafe { waveInOpen(&mut h, WAVE_MAPPER, &fmt, 0, 0, CALLBACK_NULL) };
    if r != 0 || h.is_null() {
        let _ = ready.send(Err("Microphone unavailable".into()));
        return;
    }
    const N: usize = 6;
    let mut bufs: Vec<Vec<u8>> = (0..N).map(|_| vec![0u8; CHUNK_BYTES]).collect();
    let mut hdrs: Vec<WAVEHDR> = (0..N).map(|_| WAVEHDR::default()).collect();
    // SAFETY: buffers and headers live until after waveInReset/Unprepare below.
    unsafe {
        for i in 0..N {
            hdrs[i].lpData = bufs[i].as_mut_ptr();
            hdrs[i].dwBufferLength = CHUNK_BYTES as u32;
            waveInPrepareHeader(h, &mut hdrs[i], size_of::<WAVEHDR>() as u32);
            waveInAddBuffer(h, &mut hdrs[i], size_of::<WAVEHDR>() as u32);
        }
        waveInStart(h);
    }
    let _ = ready.send(Ok(()));
    let mut next = 0usize;
    while !stop.load(Ordering::Relaxed) {
        // Volatile read: the driver sets WHDR_DONE from another thread.
        // SAFETY: reading a field of a header we own.
        let flags = unsafe { std::ptr::read_volatile(std::ptr::addr_of!(hdrs[next].dwFlags)) };
        if flags & WHDR_DONE != 0 {
            let n = hdrs[next].dwBytesRecorded as usize;
            let chunk = bufs[next][..n.min(CHUNK_BYTES)].to_vec();
            let peak = chunk.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]).unsigned_abs() as u32).max().unwrap_or(0);
            level.store(peak * 1000 / 32768, Ordering::Relaxed);
            if !chunk.is_empty() && out.send(chunk).is_err() {
                break;
            }
            wake();
            // SAFETY: re-queue the same header.
            unsafe {
                hdrs[next].dwFlags &= !WHDR_DONE;
                waveInUnprepareHeader(h, &mut hdrs[next], size_of::<WAVEHDR>() as u32);
                hdrs[next].dwBytesRecorded = 0;
                waveInPrepareHeader(h, &mut hdrs[next], size_of::<WAVEHDR>() as u32);
                waveInAddBuffer(h, &mut hdrs[next], size_of::<WAVEHDR>() as u32);
            }
            next = (next + 1) % N;
        } else {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
    // SAFETY: stop the device, then release the headers before the buffers drop.
    unsafe {
        waveInStop(h);
        waveInReset(h);
        for hd in hdrs.iter_mut() {
            waveInUnprepareHeader(h, hd, size_of::<WAVEHDR>() as u32);
        }
        waveInClose(h);
    }
    drop(bufs);
}

#[cfg(test)]
mod tests {
    #[test]
    fn chunk_is_40ms_of_24khz_mono_pcm16() {
        assert_eq!(super::CHUNK_BYTES, (super::RATE as usize / 25) * 2);
    }
}
