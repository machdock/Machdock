# Objective-C-Testprogramme für die Machdock-Runtime

Kleine macOS-Programme (x86_64), mit `zig cc` ohne Apple-SDK gebaut:

- `a_foundation.m` – Foundation-Kommandozeilenprogramm (ARC und MRC): NSString, NSArray,
  NSDictionary, NSNumber, NSLog, eigene Klassen mit Ivars, Properties, Kategorie, Unterklasse/super.
- `b_hallo.m` – „Hallo Fenster": Fenster, Label, Knopf „Klick mich", Menü mit „Beenden".
- `c_rechner.m` – kleiner Rechner über `NSApplicationMain`, mehrere Knöpfe, Eingabefeld, Checkbox, NSAlert.

`include/` enthält eigene, minimale Header (nur die von Machdock nachgebaute Teilmenge),
`stubs/*.tbd` die Link-Stubs mit den echten Installationsnamen (neu erzeugen: `python gen_stubs.py`).

Bauen: `./build.sh <zig.exe> <Ausgabeordner>` (erzeugt `a_foundation_arc`, `a_foundation_mrc`,
`Hallo Fenster.app`, `Rechner.app`). Die automatischen Tests (`cargo test --release`) bauen und
starten die Programme, wenn `MACHDOCK_ZIG` gesetzt oder `zig` im PATH ist.

Test-Hooks der Runtime: `MACHDOCK_GUI_SCRIPT="dump;click:<Titel>;type:<n>=<Text>;enter:<n>;menu:<Titel>;wait:<ms>;close;quit"`
(Fenster dabei unsichtbar, außer `MACHDOCK_GUI_HIDDEN=0`), `MACHDOCK_GUI_TIMEOUT_MS` (Standard 15000, danach Exit 124).
