<p align="center"><img src="assets/icon.png" width="128" alt="Machdock"></p>
<h1 align="center">Machdock</h1>
<p align="center"><b>Open, install and run Mac apps on Windows.</b><br>Drop a <code>.dmg</code> on the window and Machdock tells you what is inside and gets it running where that is possible.</p>
<p align="center"><a href="../../releases/latest">Download</a> · <a href="#what-works">What works</a> · <a href="docs/TECHNIK.md">How it works (German)</a></p>

![Machdock](docs/open.png)

**[Watch the one-minute intro on YouTube](https://youtu.be/YOKjihg9FQQ)**


Machdock is a single Windows program written in Rust. It reads Apple disk images itself (HFS+ and APFS, no extra tools), looks into the app bundles and picks the best way to run each app. For native Mac programs it brings its own runtime: it loads the Mach-O program, provides the system libraries and the Objective-C and Swift runtimes on top of Win32, and for apps built only for Apple chips it runs the arm64 code in an emulator.

The interface comes in seven languages: English, German, Spanish, French, Chinese, Hindi and Arabic. It follows the language of Windows and can be switched in Settings.

## Features

- **Open disk images**: `.dmg` (HFS+, APFS, all common compressions), `.zip`, `.pkg`, `.app` folders.
- **Install like a Windows program**: Start menu entry, icon, uninstall entry. Portable mode keeps everything in `Installed_Apps` beside the program.
- **Machdock runtime** for native apps: Cocoa/AppKit, Swift and SwiftUI programs for Intel and for Apple chips.
- **Electron, Java and Wine-wrapped apps** are repacked with the matching Windows runtime (downloads are checked against SHA-256).
- **Discover**: about 180 suggestions in 22 categories, installable with one click.
- **AirDrop**: send and receive between PCs running Machdock or OpenDrop; with the bundled radio driver package also towards Apple devices (see limits).
- **Dock and Launchpad** for the installed Mac apps.
- **Clipboard over AirDrop**: text and links received land on the clipboard.
- **Updates** from this repository's releases, checked against the checksum GitHub publishes.
- **Seven languages**, switchable in Settings.
- **Liquid-glass interface** built with [rust-glass](https://github.com/MasterKPG/rust-glass), light and dark.

![Discover](docs/discover.png)

## What works

This is honest, not marketing. Running Mac programs on Windows means rebuilding a large part of macOS, and Machdock covers a part of it.

| | |
|---|---|
| Works | 20 open-source test apps start and show their windows or menu bar items, among them Maccy, Stats, Rectangle, Hidden Bar, AltTab, Ice, Loop, Pika, Latest, Transmission, Reminders Menu Bar. 17 of them also start from their Apple-chip code. |
| Partly | Larger apps start but miss features wherever they use system services Machdock does not have. Expect rough edges in every app. One test app (Clipy) sometimes stops at start. |
| Does not work | Games and anything using Metal, Chromium-based browsers (Dia, Arc, Chrome), apps that need kernel extensions, encrypted or multi-part disk images. |
| Not yet verified | AirDrop with a real iPhone. The radio link comes up on the tested PC; a transfer with an Apple device has not been tried. |

## Download

Get the latest version from [Releases](../../releases/latest):

- `Machdock-Setup.exe` installs Machdock for the current user (no administrator rights), with Start menu entry and uninstaller.
- `Machdock-Portable.zip` runs from any folder and leaves nothing behind.

Windows 10 or 11, 64-bit, with a graphics driver that supports DirectX 12 or Vulkan. The program is not code-signed, so Windows SmartScreen asks once before the first start.

## Security and privacy

- Machdock sends nothing about you or your PC anywhere. It contacts GitHub, python.org, nodejs.org, PyPI and winget sources only to download what you asked for, plus one request a day to this repository for the update check (can be switched off).
- Every download with a known checksum is verified before use.
- Disk images, archives and AirDrop transfers are untrusted input: names are sanitised, links are resolved inside the image only, sizes are limited.
- AirDrop always asks before it takes anything.
- The AirDrop radio towards Apple devices needs a signed driver and a system service. Machdock carries the unchanged installer of [nekodrop](https://github.com/zheznanohana/nekodrop) (GPL-2.0) for that and installs it only when you switch it on. It takes over the Wi-Fi card while in use.

Found a problem? Please open an issue.

## Build

```powershell
cargo build --release
cargo test --release
```

Rust 1.100 or newer, MSVC toolchain. Layout of the source and the test setup are described in [docs/TECHNIK.md](docs/TECHNIK.md).

## Licenses

Machdock is released under the [MIT license](LICENSE). Parts by others keep their licenses, see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md): the Swift runtime libraries (Apache-2.0 with runtime exception), the nekodrop installer (GPL-2.0), and the Freefall interface port (MIT).

Machdock is an independent project. It is not affiliated with or endorsed by Apple Inc. Mac, macOS, AirDrop, Swift and SwiftUI are trademarks of Apple Inc.
