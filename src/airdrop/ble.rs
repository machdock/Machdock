//! The Bluetooth signal an AirDrop sender puts on air: Apple devices that see it switch their radio link on.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::Arc;
use windows::Devices::Bluetooth::Advertisement::{BluetoothLEAdvertisementPublisher, BluetoothLEAdvertisementPublisherStatus, BluetoothLEManufacturerData};
use windows::Storage::Streams::DataWriter;
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};

pub struct Beacon {
    stop: Sender<()>,
    on: Arc<AtomicBool>,
}

/// Apple's company number, then: kind 5 (AirDrop), 18 bytes; 8 zero bytes, version 1, four short hashes of
/// the sender's mail addresses and phone numbers (none here: sending to "everyone"), a zero byte.
fn payload() -> [u8; 20] {
    let mut p = [0u8; 20];
    (p[0], p[1], p[10]) = (0x05, 0x12, 0x01);
    p
}

fn publisher() -> windows::core::Result<BluetoothLEAdvertisementPublisher> {
    let p = BluetoothLEAdvertisementPublisher::new()?;
    let data = BluetoothLEManufacturerData::new()?;
    data.SetCompanyId(0x004C)?;
    let w = DataWriter::new()?;
    w.WriteBytes(&payload())?;
    data.SetData(&w.DetachBuffer()?)?;
    p.Advertisement()?.ManufacturerData()?.Append(&data)?;
    p.Start()?;
    Ok(p)
}

impl Beacon {
    /// `None` when this PC has no Bluetooth that can send such a signal.
    pub fn start() -> Option<Beacon> {
        let (stop, wait) = channel::<()>();
        let (ready, started) = channel();
        let on = Arc::new(AtomicBool::new(false));
        let flag = on.clone();
        std::thread::spawn(move || {
            // SAFETY: sets up the Windows Runtime for this thread only.
            let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
            let p = publisher();
            let _ = ready.send(p.is_ok());
            let Ok(p) = p else { return };
            loop {
                let status = p.Status().unwrap_or(BluetoothLEAdvertisementPublisherStatus::Aborted);
                flag.store(status == BluetoothLEAdvertisementPublisherStatus::Started || status == BluetoothLEAdvertisementPublisherStatus::Waiting, Ordering::Relaxed);
                // ends when the owner drops the sender
                if wait.recv_timeout(std::time::Duration::from_millis(500)) != Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
                    break;
                }
            }
            flag.store(false, Ordering::Relaxed);
            let _ = p.Stop();
        });
        match started.recv_timeout(std::time::Duration::from_secs(5)) {
            Ok(true) => Some(Beacon { stop, on }),
            _ => None,
        }
    }

    pub fn on_air(&self) -> bool {
        self.on.load(Ordering::Relaxed)
    }
}

impl Drop for Beacon {
    fn drop(&mut self) {
        let _ = self.stop.send(());
    }
}

#[cfg(test)]
mod tests {
    /// Puts the signal on air for a moment: run by hand with `--ignored`.
    #[test]
    #[ignore]
    fn airdrop_bluetooth_signal_starts() {
        // SAFETY: sets up the Windows Runtime for this thread only.
        let _ = unsafe { super::RoInitialize(super::RO_INIT_MULTITHREADED) };
        let p = super::publisher();
        println!("Start: {:?}", p.as_ref().map(|_| ()));
        if let Ok(p) = p {
            for _ in 0..6 {
                println!("Status: {:?}", p.Status());
                std::thread::sleep(std::time::Duration::from_millis(300));
            }
            let _ = p.Stop();
        }
    }

    #[test]
    fn airdrop_bluetooth_signal_has_apples_layout() {
        let p = super::payload();
        assert_eq!(p.len(), 2 + 0x12);
        assert_eq!((p[0], p[1], p[10], p[19]), (5, 18, 1, 0));
    }
}
