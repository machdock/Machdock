//! Swift libraries for apps that rely on the ones in macOS.
//!
//! Machdock carries the open-source Swift libraries (from the swift.org toolchains), LLVM's C++
//! library, and its own SwiftUI, Combine, SwiftData and newer Foundation parts (`swiftui/`).

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

macro_rules! packed {
    ($dir:literal: $($name:literal)*) => { &[$(($name, include_bytes!(concat!("../../assets/swift/", $dir, $name, ".gz")))),*] };
}
macro_rules! sets {
    ($($name:literal)*) => {
        /// Written by `swiftui/pack.py`: Intel code.
        static PACKED: &[(&str, &[u8])] = packed! { "": $($name)* };
        /// The same libraries for Apple's chips, run by the ARM64 emulator.
        static PACKED_ARM: &[(&str, &[u8])] = packed! { "arm64/": $($name)* };
    };
}
sets! {
    "Combine" "SwiftUI" "libc++.1.dylib" "libswiftAccessibility.dylib" "libswiftAppIntents.dylib" "libswiftAppKit.dylib" "libswiftCore.dylib"
    "libswiftCoreFoundation.dylib" "libswiftCoreGraphics.dylib" "libswiftCoreTransferable.dylib" "libswiftDarwin.dylib" "libswiftDeveloperToolsSupport.dylib"
    "libswiftDispatch.dylib" "libswiftDistributed.dylib" "libswiftFoundation.dylib" "libswiftFoundationNew.dylib"
    "libswiftIOKit.dylib" "libswiftNetwork.dylib" "libswiftObjectiveC.dylib" "libswiftObservation.dylib"
    "libswiftRegexBuilder.dylib" "libswiftStoreKit.dylib" "libswiftSwiftData.dylib" "libswiftSwiftNew.dylib" "libswiftSymbols.dylib"
    "libswiftSynchronization.dylib" "libswiftUniformTypeIdentifiers.dylib" "libswiftVisionKit.dylib" "libswift_Concurrency.dylib"
    "libswift_RegexParser.dylib" "libswift_StoreKit_SwiftUI.dylib" "libswift_StringProcessing.dylib" "libswiftos.dylib"
}

fn set(arm: bool) -> &'static [(&'static str, &'static [u8])] {
    if arm { PACKED_ARM } else { PACKED }
}

/// The library `file`, if Machdock has it. Unpacked when it is first needed.
pub fn find(file: &str) -> Option<PathBuf> {
    static READY: Mutex<Option<HashMap<(bool, String), Option<PathBuf>>>> = Mutex::new(None);
    let arm = super::arm::mode();
    let mut g = READY.lock().unwrap_or_else(|e| e.into_inner());
    let ready = g.get_or_insert_with(HashMap::new);
    if let Some(p) = ready.get(&(arm, file.to_string())) {
        return p.clone();
    }
    let own = std::env::var_os("MACHDOCK_SWIFT_LIBS").map(|d| Path::new(&d).join(file)).filter(|p| p.is_file());
    let p = own.or_else(|| unpack(file, arm));
    ready.insert((arm, file.to_string()), p.clone());
    p
}

fn unpack(name: &str, arm: bool) -> Option<PathBuf> {
    let z = set(arm).iter().find(|p| p.0 == name)?.1;
    let mut crc = flate2::Crc::new();
    set(arm).iter().for_each(|(_, z)| crc.update(&z[z.len().saturating_sub(8)..]));
    let dir = crate::install::cache_dir().join(format!("SwiftRuntime-{}{:08x}", if arm { "arm64-" } else { "" }, crc.sum()));
    std::fs::create_dir_all(&dir).ok()?;
    let mut b = Vec::new();
    flate2::read::GzDecoder::new(z).read_to_end(&mut b).ok()?;
    let file = dir.join(name);
    // Compared every time: the code in these files runs inside the app's process.
    if std::fs::read(&file).is_ok_and(|old| old == b) {
        return Some(file);
    }
    let tmp = dir.join(format!("{name}.{}.tmp", std::process::id()));
    std::fs::write(&tmp, &b).ok()?;
    if std::fs::rename(&tmp, &file).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return None;
    }
    Some(file)
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_embedded_library_is_mac_code_for_its_chip() {
        for (arm, cpu) in [(false, 7u8), (true, 12)] {
            for (name, _) in super::set(arm) {
                let f = super::unpack(name, arm).expect(name);
                assert_eq!(std::fs::read(f).unwrap()[..8], [0xcf, 0xfa, 0xed, 0xfe, cpu, 0, 0, 1], "{name}");
            }
        }
        assert_eq!(super::unpack("libswiftFehlt.dylib", false), None);
    }
}
