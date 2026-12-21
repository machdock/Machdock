//! App suggestions for the "Entdecken" page.
//!
//! Three kinds of entries: Mac apps that were tried with the Machdock-Runtime (a pinned release with size
//! and SHA-256, downloaded and opened like a DMG the user dropped), the Windows edition of a well-known
//! app (installed by winget from its community source or from the Microsoft Store), and web sites for
//! the few services that have no program at all.

pub enum Source {
    /// A Mac app from its GitHub release: address, size in bytes, SHA-256.
    Mac(&'static str, u64, &'static str),
    /// Package id in the winget community source.
    Winget(&'static str),
    /// Product id in the Microsoft Store.
    Store(&'static str),
    Web(&'static str),
}

pub struct Entry {
    pub name: &'static str,
    pub about: &'static str,
    pub source: Source,
}

pub struct Category {
    pub name: &'static str,
    pub apps: &'static [Entry],
}

const fn w(name: &'static str, id: &'static str, about: &'static str) -> Entry {
    Entry { name, about, source: Source::Winget(id) }
}
const fn s(name: &'static str, id: &'static str, about: &'static str) -> Entry {
    Entry { name, about, source: Source::Store(id) }
}
const fn web(name: &'static str, url: &'static str, about: &'static str) -> Entry {
    Entry { name, about, source: Source::Web(url) }
}
const fn m(name: &'static str, url: &'static str, size: u64, sha: &'static str, about: &'static str) -> Entry {
    Entry { name, about, source: Source::Mac(url, size, sha) }
}

// Mac apps, in the release that was tried.
const MACCY: Entry = m("Maccy", "https://github.com/p0deje/Maccy/releases/download/2.8.0/Maccy.app.zip", 5288775, "e684e1ce0c60d7cffd3a2b182dc37bd7e88c29967a64a431a2c71be65b1d27e0", "Verlauf der Zwischenablage mit Suche");
const CLIPY: Entry = m("Clipy", "https://github.com/Clipy/Clipy/releases/download/1.4.2/Clipy_1.4.2.dmg", 14790546, "1eaa6076c11d31e3427f775c12b7afdbdd14dedf96828390cf365376adc225a2", "Zwischenablage mit Textbausteinen");
const FLYCUT: Entry = m("Flycut", "https://github.com/TermiT/Flycut/releases/download/1.9.6/Flycut.1.9.6.zip", 1270236, "bc1a73b9cb4b4d316fa11572f43383f0f02fc7e6ba88bbed046cc1b074336862", "Schlanke Zwischenablage für Entwickler");
const REMINDERS: Entry = m("Reminders MenuBar", "https://github.com/DamascenoRafael/reminders-menubar/releases/download/v2.2.0/reminders-menubar.zip", 3428184, "2187c4bac005359fcca53f599ce45bb6ef20b62196ada4cf5fdf62aee203c907", "Erinnerungen im Infobereich (eigene Liste von Machdock)");
const COT: Entry = m("CotEditor", "https://github.com/coteditor/CotEditor/releases/download/7.2.1/CotEditor_7.2.1.dmg", 27994624, "6665e670faaba5c246ce603240f65d50537b45b184154bd9c640bdedf13829ae", "Texteditor mit Syntaxfarben");
const PIKA: Entry = m("Pika", "https://github.com/superhighfives/pika/releases/download/2.1.1/Pika-2.1.1.dmg", 8730721, "5f43ae9e2c80ad75d1247f50b68c443cb647df791642c457d3f448ce424699ed", "Farbwähler mit Kontrastprüfung");
const TRANSMISSION: Entry = m("Transmission", "https://github.com/transmission/transmission/releases/download/4.1.5/Transmission-4.1.5.dmg", 11516315, "84c012b4660c33a1b511f7e8cfce45192e7131f399ff4744de348ad922e50782", "BitTorrent-Programm");
const STATS: Entry = m("Stats", "https://github.com/exelban/stats/releases/download/v3.1.4/Stats.dmg", 8850946, "93351889ad1bb2525aa239840c2c53e7f2a2f2381b806e38e87e39b0bb7dce1f", "Systemanzeige im Infobereich (Sensoren fehlen unter Windows)");
const KYA: Entry = m("KeepingYouAwake", "https://github.com/newmarcel/KeepingYouAwake/releases/download/1.6.8/KeepingYouAwake-1.6.8.zip", 4510061, "8001a149b4490c008fdac19898bce9902d516c4aa6412a7eb0f9a37443b15c6b", "Hält den Rechner wach");
const MONCON: Entry = m("MonitorControl", "https://github.com/MonitorControl/MonitorControl/releases/download/v4.4.0/MonitorControl.4.4.0.dmg", 20391423, "e058da598b92f6ca674f4398c0b6fa49b3b5567ccfddccf6c6a5b23c5c625612", "Helligkeit externer Bildschirme (startet, regelt unter Windows nicht)");
const LATEST: Entry = m("Latest", "https://github.com/mangerlahn/Latest/releases/download/0.11/Latest.dmg", 3994508, "e098ed410240dc90d75faa576b61d384888f51b93ca742c98a599514b02a197e", "Sucht Updates für Mac-Apps");
const EUL: Entry = m("eul", "https://github.com/gao-sun/eul/releases/download/v1.6.2/eul.app.zip", 4453426, "09b036f1e934472d55a0417e2a3ce736559caf81a38537c94ab2c6331f258851", "Systemmonitor in SwiftUI");
const APPLITE: Entry = m("Applite", "https://github.com/milanvarady/Applite/releases/download/v1.4.2/Applite.dmg", 7935548, "94955981298a61ae2d3094c04e2089eefa70d2ceb0099ef2ce0c9ab0af4e6306", "Oberfläche für Homebrew-Apps (startet, Homebrew fehlt unter Windows)");
const ICE: Entry = m("Ice", "https://github.com/jordanbaird/Ice/releases/download/0.11.12/Ice.zip", 3497507, "d770e81597566dd2d2363feb350f808c7a92e363df95c51e48140eb30e452cc9", "Ordnet die Mac-Menüleiste (startet, wirkt unter Windows nicht)");
const RECTANGLE: Entry = m("Rectangle", "https://github.com/rxhanson/Rectangle/releases/download/v2.0.6/Rectangle2.0.6.zip", 5548073, "a499761243aae8d68451c3480d5927fca9325a034c67af3590348e1230515c4d", "Fenster anordnen (startet, verschiebt keine Windows-Fenster)");
const ALTTAB: Entry = m("AltTab", "https://github.com/lwouis/alt-tab-macos/releases/download/v11.12.0/AltTab-11.12.0.zip", 5133301, "9df3000ad4e423267c3207f7cee51f4d09b13626d11231ae9578dcb609def26e", "Fensterwechsler (startet, sieht keine Windows-Fenster)");
const LOOP: Entry = m("Loop", "https://github.com/mrkai77/Loop/releases/download/1.4.2/Loop.zip", 24046630, "514e97faab3843cdfb8b1859b91333704639a1a2ce580e4f684d75efe007d386", "Fenster per Ringmenü anordnen (startet, verschiebt keine Windows-Fenster)");

pub const CATEGORIES: &[Category] = &[
    Category {
        name: "Produktivität",
        apps: &[
            MACCY,
            CLIPY,
            FLYCUT,
            REMINDERS,
            w("Notion", "Notion.Notion", "Notizen, Wikis und Projekte"),
            w("Obsidian", "Obsidian.Obsidian", "Notizen als verknüpfte Markdown-Dateien"),
            w("Todoist", "Doist.Todoist", "Aufgabenlisten"),
            w("TickTick", "Appest.TickTick", "Aufgaben, Kalender und Timer"),
            w("Evernote", "Evernote.Evernote", "Notizen und Web-Ausschnitte"),
        ],
    },
    Category {
        name: "Büro & Office",
        apps: &[
            COT,
            w("LibreOffice", "TheDocumentFoundation.LibreOffice", "Text, Tabellen, Präsentationen"),
            w("ONLYOFFICE", "ONLYOFFICE.DesktopEditors", "Office mit guter Word- und Excel-Treue"),
            w("Thunderbird", "Mozilla.Thunderbird", "E-Mail und Kalender"),
            w("Zotero", "DigitalScholar.Zotero", "Literatur verwalten und zitieren"),
            w("Joplin", "Joplin.Joplin", "Notizen mit Synchronisierung"),
            w("SumatraPDF", "SumatraPDF.SumatraPDF", "Schneller PDF-Betrachter"),
            w("PDF24 Creator", "geeksoftwareGmbH.PDF24Creator", "PDFs zusammenfügen, teilen, drucken"),
        ],
    },
    Category {
        name: "Grafik & Design",
        apps: &[
            PIKA,
            w("GIMP", "GIMP.GIMP.3", "Bildbearbeitung"),
            w("Inkscape", "Inkscape.Inkscape", "Vektorgrafik"),
            w("Krita", "KDE.Krita", "Digitales Malen"),
            w("Blender", "BlenderFoundation.Blender", "3D-Modelle, Animation, Rendering"),
            w("Figma", "Figma.Figma", "Oberflächen entwerfen"),
            w("draw.io", "JGraph.Draw", "Diagramme"),
            w("Scribus", "Scribus.Scribus", "Layout für Druckerzeugnisse"),
            w("Paint.NET", "dotPDN.PaintDotNet", "Einfache Bildbearbeitung"),
        ],
    },
    Category {
        name: "Foto & Video",
        apps: &[
            w("VLC", "VideoLAN.VLC", "Spielt fast jedes Video ab"),
            w("HandBrake", "HandBrake.HandBrake", "Videos umwandeln"),
            w("OBS Studio", "OBSProject.OBSStudio", "Bildschirm aufnehmen und streamen"),
            w("darktable", "darktable.darktable", "RAW-Fotos entwickeln"),
            w("digiKam", "KDE.digiKam", "Fotosammlung verwalten"),
            w("Kdenlive", "KDE.Kdenlive", "Videoschnitt"),
            w("Shotcut", "Meltytech.Shotcut", "Videoschnitt für Einsteiger"),
            w("IrfanView", "IrfanSkiljan.IrfanView", "Schneller Bildbetrachter"),
        ],
    },
    Category {
        name: "Musik & Audio",
        apps: &[
            w("Spotify", "Spotify.Spotify", "Musik und Podcasts streamen"),
            s("Apple Music", "9PFHDD62MXS1", "Apples Musikdienst"),
            w("iTunes", "Apple.iTunes", "Musiksammlung und iPhone-Abgleich"),
            w("Audacity", "Audacity.Audacity", "Ton aufnehmen und schneiden"),
            w("MuseScore", "Musescore.Musescore", "Noten schreiben"),
            w("TIDAL", "TIDALMusicAS.TIDAL", "Musik in hoher Qualität streamen"),
            w("foobar2000", "PeterPawlowski.foobar2000", "Schlanker Musikplayer"),
            w("Mixxx", "Mixxx.Mixxx", "DJ-Programm"),
            w("LMMS", "LMMS.LMMS", "Musik produzieren"),
            w("Mp3tag", "FlorianHeidenreich.Mp3tag", "Titelangaben bearbeiten"),
        ],
    },
    Category {
        name: "Spiele",
        apps: &[
            w("Steam", "Valve.Steam", "Der größte Spiele-Laden"),
            w("Epic Games", "EpicGames.EpicGamesLauncher", "Fortnite und wöchentliche Gratis-Spiele"),
            w("GOG Galaxy", "GOG.Galaxy", "Spiele ohne Kopierschutz"),
            w("Minecraft", "Mojang.MinecraftLauncher", "Minecraft-Launcher"),
            w("Battle.net", "Blizzard.BattleNet", "Spiele von Blizzard"),
            w("EA App", "ElectronicArts.EADesktop", "Spiele von Electronic Arts"),
            s("Xbox", "9MV0B5HZVK9Z", "Game Pass und Xbox-Spiele"),
            w("Heroic", "HeroicGamesLauncher.HeroicGamesLauncher", "Freier Launcher für Epic und GOG"),
            w("Prism Launcher", "PrismLauncher.PrismLauncher", "Minecraft mit Mods"),
            w("RetroArch", "Libretro.RetroArch", "Emulatoren für alte Konsolen"),
            w("Dolphin", "DolphinEmulator.Dolphin", "GameCube- und Wii-Emulator"),
        ],
    },
    Category {
        name: "Unterhaltung & Streaming",
        apps: &[
            s("Netflix", "9WZDNCRFJ3TJ", "Filme und Serien"),
            s("Disney+", "9NXQXXLFST89", "Disney, Marvel, Star Wars"),
            s("Prime Video", "9P6RC76MSMMJ", "Amazons Filme und Serien"),
            s("Apple TV", "9NM4T8B9JQZ1", "Apples Filme und Serien"),
            w("Plex", "Plex.Plex", "Eigene Mediathek und Gratis-Sender"),
            w("Kodi", "XBMCFoundation.Kodi", "Mediacenter"),
            w("Jellyfin", "Jellyfin.JellyfinMediaPlayer", "Freie eigene Mediathek"),
            w("Stremio", "Stremio.Stremio", "Sammelt Streaming-Angebote"),
            w("FreeTube", "FreeTube.FreeTube", "YouTube ohne Konto und Werbung"),
        ],
    },
    Category {
        name: "Soziale Netzwerke & Kommunikation",
        apps: &[
            s("WhatsApp", "9NKSQGP7F2NH", "Nachrichten und Anrufe"),
            w("Telegram", "Telegram.TelegramDesktop", "Schneller Messenger"),
            w("Signal", "OpenWhisperSystems.Signal", "Verschlüsselter Messenger"),
            w("Discord", "Discord.Discord", "Sprach- und Textchat für Gruppen"),
            w("Slack", "SlackTechnologies.Slack", "Chat für Teams"),
            w("Zoom", "Zoom.Zoom", "Videokonferenzen"),
            w("Microsoft Teams", "Microsoft.Teams", "Besprechungen und Chat"),
            w("Element", "Element.Element", "Freier Chat auf Matrix"),
            s("Instagram", "9NBLGGH5L9XT", "Fotos und Reels"),
            s("TikTok", "9NH2GPH4JZS4", "Kurzvideos"),
            s("Facebook", "9WZDNCRFJ2WL", "Soziales Netzwerk"),
        ],
    },
    Category {
        name: "Browser & Internet",
        apps: &[
            TRANSMISSION,
            w("Firefox", "Mozilla.Firefox", "Unabhängiger Browser"),
            w("Google Chrome", "Google.Chrome", "Der meistgenutzte Browser"),
            w("Arc", "TheBrowserCompany.Arc", "Browser mit Seitenleiste, vom Dia-Hersteller"),
            w("Brave", "Brave.Brave", "Browser mit eingebautem Werbeblocker"),
            w("Vivaldi", "Vivaldi.Vivaldi", "Browser zum Anpassen"),
            w("Opera", "Opera.Opera", "Browser mit Seitenleisten-Apps"),
            w("Tor Browser", "TorProject.TorBrowser", "Anonym surfen"),
            w("qBittorrent", "qBittorrent.qBittorrent", "BitTorrent ohne Werbung"),
            w("Cyberduck", "Iterate.Cyberduck", "FTP, SFTP und Cloud-Speicher"),
        ],
    },
    Category {
        name: "Sicherheit & Antivirus",
        apps: &[
            w("Bitwarden", "Bitwarden.Bitwarden", "Passwortmanager"),
            w("1Password", "AgileBits.1Password", "Passwortmanager"),
            w("KeePassXC", "KeePassXCTeam.KeePassXC", "Passwörter in einer eigenen Datei"),
            w("Malwarebytes", "Malwarebytes.Malwarebytes", "Schadsoftware finden und entfernen"),
            w("Proton VPN", "Proton.ProtonVPN", "VPN mit Gratis-Tarif"),
            w("Mullvad VPN", "MullvadVPN.MullvadVPN", "VPN ohne Konto"),
            w("WireGuard", "WireGuard.WireGuard", "VPN zum eigenen Netz"),
            w("VeraCrypt", "IDRIX.VeraCrypt", "Laufwerke verschlüsseln"),
            w("Proton Pass", "Proton.ProtonPass", "Passwörter und E-Mail-Aliasse"),
        ],
    },
    Category {
        name: "Dienstprogramme & Tools",
        apps: &[
            STATS,
            KYA,
            LATEST,
            EUL,
            MONCON,
            APPLITE,
            w("7-Zip", "7zip.7zip", "Archive packen und entpacken"),
            w("Everything", "voidtools.Everything", "Dateien sofort finden"),
            w("PowerToys", "Microsoft.PowerToys", "Fenster-Zonen, Umbenennen, Farbwähler"),
            w("balenaEtcher", "Balena.Etcher", "Abbilder auf USB-Sticks schreiben"),
            w("WizTree", "AntibodySoftware.WizTree", "Zeigt, was Speicher belegt"),
            w("CrystalDiskInfo", "CrystalDewWorld.CrystalDiskInfo", "Zustand der Laufwerke"),
        ],
    },
    Category {
        name: "Entwicklertools",
        apps: &[
            w("Visual Studio Code", "Microsoft.VisualStudioCode", "Der verbreitetste Code-Editor"),
            w("Zed", "ZedIndustries.Zed", "Sehr schneller Editor"),
            w("Sublime Text", "SublimeHQ.SublimeText.4", "Schlanker Editor"),
            w("Git", "Git.Git", "Versionsverwaltung"),
            w("GitHub Desktop", "GitHub.GitHubDesktop", "Git mit Oberfläche"),
            w("Docker Desktop", "Docker.DockerDesktop", "Container"),
            w("Postman", "Postman.Postman", "APIs ausprobieren"),
            w("Windows Terminal", "Microsoft.WindowsTerminal", "Terminal mit Tabs"),
            w("JetBrains Toolbox", "JetBrains.Toolbox", "IntelliJ, PyCharm und Co."),
            w("DBeaver", "DBeaver.DBeaver.Community", "Datenbanken ansehen und abfragen"),
        ],
    },
    Category {
        name: "Bildung & Lernen",
        apps: &[
            w("Anki", "Anki.Anki", "Karteikarten mit Wiederholungsplan"),
            s("Duolingo", "9WZDNCRCV5XN", "Sprachen lernen"),
            w("GeoGebra", "GeoGebra.Classic", "Mathematik zum Anfassen"),
            w("Stellarium", "Stellarium.Stellarium", "Sternenhimmel"),
            w("Scratch", "MITMediaLab.Scratch.3", "Programmieren lernen mit Bausteinen"),
            w("Celestia", "Celestia.Celestia", "Flug durchs Weltall"),
            w("KStars", "KDE.KStars", "Planetarium"),
            w("Marble", "KDE.Marble", "Globus und Weltatlas"),
        ],
    },
    Category {
        name: "Finanzen",
        apps: &[
            w("GnuCash", "GnuCash.GnuCash", "Buchhaltung für Haushalt und Kleinbetrieb"),
            w("KMyMoney", "KDE.kmymoney", "Private Finanzen"),
            w("HomeBank", "HomeBank.HomeBank", "Haushaltsbuch"),
            w("Actual Budget", "ActualBudget.ActualBudget", "Budget nach Umschlägen"),
            w("Portfolio Performance", "buchen.portfolio", "Depot auswerten"),
            w("TradingView", "TradingView.TradingViewDesktop", "Kurse und Charts"),
            w("Ledger Live", "LedgerHQ.LedgerLive", "Begleiter zur Ledger-Wallet"),
            w("Trezor Suite", "SatoshiLabs.trezor-suite", "Begleiter zur Trezor-Wallet"),
        ],
    },
    Category {
        name: "Gesundheit & Fitness",
        apps: &[
            KYA,
            w("f.lux", "flux.flux", "Wärmeres Bildschirmlicht am Abend"),
            w("LightBulb", "Tyrrrz.LightBulb", "Blaulicht nach Tageszeit senken"),
            w("Stretchly", "Stretchly.Stretchly", "Erinnert an Pausen"),
            w("Workrave", "Workrave.Workrave", "Pausen und Übungen gegen Verspannung"),
            w("Garmin Express", "Garmin.Express", "Garmin-Uhren abgleichen"),
            w("Zwift", "Zwift.Zwift", "Radfahren und Laufen in virtuellen Welten"),
        ],
    },
    Category {
        name: "Nachrichten & Wetter",
        apps: &[
            s("MSN Wetter", "9WZDNCRFJ3Q2", "Vorhersage und Karten"),
            s("Microsoft News", "9WZDNCRFHVFW", "Schlagzeilen aus vielen Quellen"),
            w("Tray Weather", "FelixdelasPozas.TrayWeather", "Wetter im Infobereich"),
            w("Fluent Reader", "yang991178.fluent-reader", "Feeds lesen"),
            w("RSS Guard", "martinrotter.RSSGuard", "Feeds und Podcasts"),
            w("Raven Reader", "hello-efficiency-inc.raven-reader", "Feeds ohne Ablenkung"),
            w("gPodder", "gPodder.gPodder", "Podcasts abonnieren"),
        ],
    },
    Category {
        name: "Reisen & Navigation",
        apps: &[
            w("Google Earth Pro", "Google.EarthPro", "Die Erde in 3D"),
            w("Marble", "KDE.Marble", "Karten und Routen, auch offline"),
            w("Garmin BaseCamp", "Garmin.BaseCamp", "Touren für Garmin-Geräte planen"),
            w("TomTom MyDrive Connect", "TomTom.MyDriveConnect", "TomTom-Navi aktualisieren"),
            w("QGIS", "OSGeo.QGIS", "Karten selbst erstellen"),
            w("OpenCPN", "OpenCPN.OpenCPN", "Seekarten für Bootsfahrer"),
            s("Booking", "9NPB0LT2KW4B", "Hotels und Flüge"),
        ],
    },
    Category {
        name: "Shopping",
        apps: &[
            web("Amazon", "https://www.amazon.de/", "Öffnet den Laden im Browser"),
            web("eBay", "https://www.ebay.de/", "Öffnet den Marktplatz im Browser"),
            web("Zalando", "https://www.zalando.de/", "Mode, im Browser"),
            web("IKEA", "https://www.ikea.com/de/de/", "Möbel, im Browser"),
            web("Etsy", "https://www.etsy.com/de/", "Handgemachtes, im Browser"),
            web("idealo", "https://www.idealo.de/", "Preisvergleich, im Browser"),
            w("grocy", "BerndBestel.grocy-desktop", "Vorräte und Einkaufslisten"),
        ],
    },
    Category {
        name: "Lifestyle",
        apps: &[
            s("Pinterest", "9PFHDSF91B9R", "Ideen sammeln"),
            w("Paprika", "PaprikaApp.Paprika.3", "Rezepte und Wochenplan"),
            w("Sweet Home 3D", "eTeks.SweetHome3D", "Wohnung einrichten"),
            w("Philips Hue Sync", "Philips.HueSync", "Licht passend zum Bildschirm"),
            w("Gramps", "Gramps.Gramps", "Stammbaum"),
            w("Standard Notes", "StandardNotes.StandardNotes", "Verschlüsseltes Tagebuch"),
            w("Notion Calendar", "Notion.NotionCalendar", "Kalender"),
        ],
    },
    Category {
        name: "Bücher & Nachschlagewerke",
        apps: &[
            w("calibre", "calibre.calibre", "E-Books verwalten und umwandeln"),
            w("Kindle", "Amazon.Kindle", "Amazons E-Books lesen"),
            w("Thorium Reader", "EDRLab.Thorium", "EPUB-Leser"),
            w("Koodo Reader", "AppByTroye.KoodoReader", "E-Books in vielen Formaten"),
            w("Okular", "KDE.Okular", "PDFs und Comics lesen"),
            w("GoldenDict", "xiaoyifang.GoldenDict-ng", "Wörterbücher"),
            w("Zeal", "OlegShparber.Zeal", "Dokumentation offline"),
            w("Sigil", "Sigil-Ebook.Sigil", "E-Books schreiben"),
        ],
    },
    Category {
        name: "Barrierefreiheit",
        apps: &[
            w("NVDA", "NVAccess.NVDA", "Bildschirmleser"),
            w("Balabolka", "CrossPlusA.Balabolka", "Liest Texte vor"),
            w("eSpeak NG", "eSpeak-NG.eSpeak-NG", "Sprachausgabe in vielen Sprachen"),
            w("ZoomIt", "Microsoft.Sysinternals.ZoomIt", "Bildschirm vergrößern und markieren"),
            w("AutoHotkey", "AutoHotkey.AutoHotkey", "Eigene Tastenkürzel"),
            w("Espanso", "Espanso.Espanso", "Kürzel werden zu ganzen Texten"),
        ],
    },
    Category {
        name: "Personalisierung",
        apps: &[
            ICE,
            RECTANGLE,
            ALTTAB,
            LOOP,
            w("Rainmeter", "Rainmeter.Rainmeter", "Anzeigen auf dem Schreibtisch"),
            w("Lively Wallpaper", "rocksdanister.LivelyWallpaper", "Bewegte Hintergründe"),
            w("TranslucentTB", "CharlesMilette.TranslucentTB", "Durchsichtige Taskleiste"),
            w("Windhawk", "RamenSoftware.Windhawk", "Kleine Umbauten für Windows"),
            w("EarTrumpet", "File-New-Project.EarTrumpet", "Lautstärke je App"),
            w("Files", "FilesCommunity.Files", "Dateimanager mit Tabs"),
            w("StartAllBack", "StartIsBack.StartAllBack", "Klassisches Startmenü"),
            w("Nilesoft Shell", "Nilesoft.Shell", "Eigenes Rechtsklick-Menü"),
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_has_every_category_filled() {
        assert_eq!(CATEGORIES.len(), 22);
        for c in CATEGORIES {
            assert!(c.apps.len() >= 6, "{}", c.name);
            for a in c.apps {
                assert!(!a.name.is_empty() && !a.about.is_empty());
                match a.source {
                    Source::Mac(url, size, sha) => {
                        assert!(url.starts_with("https://github.com/") && size > 0 && sha.len() == 64, "{}", a.name);
                        assert!(mac_file_name(url).is_some(), "{}", a.name);
                    }
                    Source::Winget(id) => assert!(id.contains('.') && !id.contains(' '), "{}", a.name),
                    Source::Store(id) => assert!(id.len() == 12 && id.starts_with('9'), "{}", a.name),
                    Source::Web(url) => assert!(url.starts_with("https://"), "{}", a.name),
                }
            }
        }
    }
}

/// The file name of a Mac download: the last part of its address, if it is a plain `.dmg` or `.zip` name.
pub fn mac_file_name(url: &str) -> Option<&str> {
    let n = url.rsplit('/').next()?;
    let ok = n.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')) && !n.starts_with('.');
    (ok && (n.ends_with(".dmg") || n.ends_with(".zip"))).then_some(n)
}
