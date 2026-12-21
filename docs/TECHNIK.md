# Machdock: Technik

Aufbau des Quelltexts, Tests und Prüfnotizen. Überblick: [README](../README.md).

## Aufbau

- `src/dmg.rs` – Öffnen: erst der eigene DMG-Leser, 7-Zip nur als Rückfall bzw. für andere Formate
- `src/dmgfs/` – eigener DMG-Stack in Rust:
  - `udif.rs` – UDIF-Container (koly-Trailer, blkx/mish-Tabellen; zlib, bzip2, LZFSE, LZMA/XZ, ADC, raw, zero), paralleles Entpacken über alle Kerne, GPT/APM-Partitionstabellen
  - `hfsplus.rs` – HFS+/HFSX (Catalog-/Extents-/Attributes-B-Bäume, Hardlinks, Symlinks, HFS-Wrapper)
  - `apfs.rs` – APFS (Checkpoints, Objekt-Maps, Dateisystem-Baum, Extents, Sealed Volumes)
  - `decmpfs.rs` – transparente macOS-Dateikompression (zlib, LZVN, LZFSE)
  - `writer.rs` – Ausgabe nach Windows: gültige Namen, lange Pfade, Symlinks als Junctions/Kopien
- Grenzen: verschlüsselte, mehrteilige und `.sparseimage`/`.sparsebundle`-DMGs werden (noch) nicht unterstützt
- `src/bundle.rs` – Info.plist, Mach-O-Architekturen, Erkennung des App-Typs
- `src/bundle/runtimes.rs` – sucht eingebettete Laufzeiten (Python, Node.js, Java, .NET), Frameworks (Qt, Flutter, Tauri …), Mac-Hilfsprogramme und den Startpunkt des Kerns
- `src/coreapp.rs` – Installation und Fenster für Apps mit Python-/Node.js-Kern, Beschreibung „Was Machdock gefunden hat“
- `src/oss.rs` – findet das GitHub-Projekt einer App und dessen offizielle Windows-Version (Download erst nach Klick, Größe und Prüfsumme geprüft)
- `src/icon.rs` – `.icns` lesen, `.ico` schreiben
- `src/install.rs` – Installer (Electron/Java/Wine), Verknüpfungen, Registry, Selbstinstallation
- `src/winget.rs` – Suche/Installation offizieller Windows-Versionen
- `src/ui.rs` – Oberfläche mit rust-glass (Glas-Seitenleiste, Karten, hell/dunkel, Glas-Tönung)
- `src/catalog.rs`, `src/ui_discover.rs` – Tab „Entdecken“: App-Vorschläge in 22 Kategorien. Mac-Apps mit fester Version, Größe und SHA-256 (Download über `oss::fetch`), sonst die Windows-Fassung über winget (`winget::install_from`, auch Microsoft Store) oder ein Web-Link.
- `src/macrt/` – Machdock-Runtime: lädt x86_64-Mach-O-Programme direkt (Fat-Binaries, Chained Fixups und klassische dyld-Opcodes), bildet ~300 libSystem-Funktionen als `sysv64`-Shims nach (printf-Familie, stdio, malloc, Strings, Zeit, Mathe …). Start: `Machdock.exe --run <App.app|Programm> [Argumente]`. Dazu kommen eine eigene Objective-C-Laufzeit und ein Teil von Foundation/AppKit (Fenster, Menüs, Tray-Symbol, Storyboards/Nibs, `Assets.car`). Swift und SwiftUI: Machdock bringt die quelloffenen Swift-Bibliotheken (swift.org 5.10.1 und 5.3.3) und eigene Nachbauten von SwiftUI, Combine, SwiftData, Observation-Anbindung, Network und den neueren Foundation-Teilen mit (Quellen in `swiftui/`, gepackt in `assets/swift`, ausgepackt von `src/macrt/swiftrt.rs`), dazu LLVMs libc++ (`runtime/cxx`). Zeichnen/Eingabe von SwiftUI in `src/macrt/objc/swiftui.rs`. Geprüft (startet, Fenster bzw. Tray-Symbol erscheint): KeepingYouAwake, MonitorControl, Flycut, Latest, Rectangle, AltTab, Transmission, eul, Applite, Loop, Reminders MenuBar, Ice, Pika, Stats, Clipy, Maccy, Mos, Hidden Bar, SwiftFormat. Nicht alles darin funktioniert: was auf macOS-Innereien zugreift (fremde Fenster verschieben, Menüleiste ordnen, Sensoren), bleibt ohne Wirkung. Erinnerungen liegen statt in EventKit in `%LOCALAPPDATA%\Machdock\Reminders.json`. arm64: Programme für Apple-Chips führt ein Interpreter aus (`src/macrt/arm`: `cpu.rs` Befehle, `mod.rs` Übergänge zu den Funktionen der Runtime, `sig.rs` Aufrufkonventionen, Tabelle aus `build_sigs.rs`; Speicher unter 64 GB aus `lowheap.rs`); die Swift-Bibliotheken dafür liegen in `assets/swift/arm64` (Bau: `ARCH=arm64 swiftui/build.sh`, `swiftui/pack.py <Ordner> assets/swift arm64`). Zum Prüfen: `MACHDOCK_ARCH=arm64` wählt bei Apps für beide Chips den arm64-Teil, `MACHDOCK_ARM_CALLS=1` listet die Aufrufe in die Runtime. Metal-Grafik und Chromium-Browser (Dia) gehen nicht – Machdock erklärt beim Start, was fehlt. Einstellungen solcher Apps liegen in `%LOCALAPPDATA%\Machdock\Preferences`.
- `src/runcmd.rs` – `--run`: Konsole, Prüfung, Start
- `src/pybrain.rs` – Python-Gehirn-Apps: Manifest, Wheel-Auswahl (cp313-win_amd64 > abi3 > py3-none), Entpacken, Installation; Machdock-Helfer in `src/pybrain/` (landen im Ordner `machdock-overlay` der Installation)
- `src/brainclient.rs` – startet das Gehirn (`<paket> serve`, versteckt, endet mit Machdock), v1-Sitzung per WebSocket (Besitzer-Nachweis per HMAC), Bildschirmfotos, Befehle über das Windows-Eingabe-Backend der App, API-Schlüssel in der Windows-Anmeldeinformationsverwaltung
- `src/freefall/` – die Freefall-Oberfläche 1:1 nachgebaut (Win32-Layered-Fenster, gezeichnet mit tiny-skia/cosmic-text): Tray + Popover, Begleiter mit Bestätigungs-Pille und Zeichnungen, Einstellungen, Verlauf, Einführung, Einwilligung; Strg+Leertaste halten = sprechen, Strg+Alt+Leertaste = Befehlsfeld. Portiert aus Freefall (MIT, © 2026 Freefall contributors), siehe `THIRD_PARTY_NOTICES.md`
- Kommandozeile: `Machdock.exe --install <Datei.dmg> [App-Name]` installiert ohne Fenster
- Tests: `MACHDOCK_FREEFALL_APP=<Freefall.app> MACHDOCK_BRAIN_INTEGRATION=1 cargo test --release integration_install -- --nocapture` (lädt ~70 MB, installiert in %TEMP% und startet `freefall doctor`)
- `tools/icongen` – erzeugt das App-Icon (`assets/icon.png`, `icon.ico`, `icon-1024.png`): `cargo run --release -- ../../assets`

## Sicherheitsprüfung rust-glass (18.12.2026)

- crates.io-Paket 0.4.0 ist identisch mit Commit `92ca11a` auf GitHub (`.cargo_vcs_info.json` + Quellvergleich).
- Kein `unsafe`, kein `build.rs`, keine Netzwerkzugriffe; einziger Prozessstart ist das Öffnen von http(s)-Links.
- CI mit fest gepinnten Action-SHAs und crates.io Trusted Publishing.
- `cargo audit`: keine Sicherheitslücken, nur „unmaintained“-Hinweise (ttf-parser, zbus – Letzteres nur Linux).
- In `Cargo.toml` exakt auf `=0.4.0` gepinnt; Updates erst nach erneuter Prüfung.
- Risiko: Projekt ist erst wenige Wochen alt.

## Lizenzen Dritter

Die Freefall-Oberfläche in `src/freefall/` ist aus Freefall portiert (MIT-Lizenz, Copyright (c) 2026 Freefall contributors), Details in `THIRD_PARTY_NOTICES.md`.

## AirDrop (Version 2)

`src/airdrop/` spricht das AirDrop-Protokoll nach der veröffentlichten Forschung (Stute et al., USENIX Security 2019; OpenDrop): Gerätesuche über Multicast-DNS (`_airdrop._tcp`, `dns.rs`, `net.rs`), HTTPS mit selbst erzeugtem Zertifikat (`/Discover`, `/Ask`, `/Upload`, `http.rs`), gzip-komprimiertes cpio-Archiv (`cpio.rs`) und das Bluetooth-LE-Signal, das Apple-Geräte aufweckt (`ble.rs`). Oberfläche: `src/ui_airdrop.rs`.

Grenze: Apple-Geräte machen das alles nur über ihre eigene Funkverbindung AWDL. Windows hat dafür keinen Treiber; Machdock benutzt eine Schnittstelle namens `awdl0`, sobald es eine gibt, und findet sonst nur Geräte im selben Netzwerk (Machdock, OpenDrop). Mit einem echten iPhone ist nichts geprüft.

Tests: `cargo test airdrop`; mit echtem Netzwerk `cargo test -- --ignored airdrop_on_the_real_network`. Bilder ohne Fenster: `Machdock.exe --ui-shot "page:2;airdrop;peer:Name;wait:3000;shot:bild.png"`.

Funk zu Apple-Geräten: Machdock.exe enthält das unveränderte Installationsprogramm von nekodrop 3.5.8 (GPL-2.0, fremdes Programm, `assets/nekodrop`). `src/airdrop/funk.rs` packt es auf Wunsch aus, prüft SHA-256 und installiert es ohne Fenster; `src/airdrop/funklink.rs` spricht über die Pipe `\\.\pipe\nekodrop` mit dessen Dienst (`client-open`, `wake`, `touch`, `stop`) und holt so die Schnittstelle `awdl0`, ohne dass nekodrops eigenes Fenster läuft. Mit einem echten iPhone ist die Übertragung noch nicht geprüft.

## Neu in 2.0

- `src/ui_dock.rs` – Dock und Launchpad als eigenes Fenster (`Machdock.exe --dock`)
- `src/update.rs` – Updates aus den GitHub-Releases: Größe und SHA-256 der Datei werden gegen GitHubs Angaben geprüft, die laufende Programmdatei wird getauscht
- Setup: `Machdock-Setup.exe` (dieselbe Programmdatei, am Namen erkannt, oder `--setup [--silent]`) installiert nach `%LOCALAPPDATA%\Programs\Machdock`
- Zwischenablage: per AirDrop empfangener Text und Links landen in der Zwischenablage; „Zwischenablage“ sendet ihren Text als Datei
