//! File types (UTType): a table of the well-known ones plus those the program declares itself.

use super::found2::{any, put, get, set_any, shared};
use super::foundation::{self, nsstr, str_ar};
use super::*;

/// Identifier, constant, file extensions, MIME type, what it conforms to, description.
const TYPES: &[(&str, &str, &str, &str, &str, &str)] = &[
    ("public.item", "Item", "", "", "", "Objekt"),
    ("public.content", "Content", "", "", "", "Inhalt"),
    ("public.composite-content", "CompositeContent", "", "", "public.content", "Inhalt"),
    ("public.data", "Data", "", "application/octet-stream", "public.item", "Daten"),
    ("public.directory", "Directory", "", "", "public.item", "Verzeichnis"),
    ("public.resolvable", "Resolvable", "", "", "", ""),
    ("public.symlink", "SymbolicLink", "", "", "public.item public.resolvable", "Alias"),
    ("com.apple.alias-file", "AliasFile", "", "", "public.data public.resolvable", "Alias"),
    ("public.executable", "Executable", "", "", "public.item", "Programm"),
    ("public.unix-executable", "UnixExecutable", "", "", "public.data public.executable", "Programm"),
    ("public.folder", "Folder", "", "", "public.directory", "Ordner"),
    ("public.volume", "Volume", "", "", "public.folder", "Volume"),
    ("com.apple.package", "Package", "", "", "public.directory", "Paket"),
    ("com.apple.bundle", "Bundle", "bundle", "", "public.directory", "Paket"),
    ("com.apple.application", "Application", "", "", "public.executable", "Programm"),
    ("com.apple.application-bundle", "ApplicationBundle", "app", "", "com.apple.application com.apple.bundle com.apple.package", "Programm"),
    ("com.apple.application-extension", "ApplicationExtension", "appex", "", "com.apple.bundle com.apple.package", "Erweiterung"),
    ("com.apple.framework", "Framework", "framework", "", "com.apple.bundle", "Framework"),
    ("com.apple.plugin", "PlugIn", "plugin", "", "com.apple.bundle com.apple.package", "Plug-in"),
    ("com.apple.systempreference.prefpane", "SystemPreferencesPane", "prefPane", "", "com.apple.bundle com.apple.package", "Systemeinstellung"),
    ("public.text", "Text", "", "", "public.data public.content", "Text"),
    ("public.plain-text", "PlainText", "txt text", "text/plain", "public.text", "Reiner Text"),
    ("public.utf8-plain-text", "UTF8PlainText", "", "text/plain;charset=utf-8", "public.plain-text", "Unicode-Text"),
    ("public.utf16-plain-text", "UTF16PlainText", "", "text/plain;charset=utf-16", "public.plain-text", "Unicode-Text"),
    ("public.utf16-external-plain-text", "UTF16ExternalPlainText", "", "", "public.plain-text", "Unicode-Text"),
    ("public.delimited-values-text", "DelimitedText", "", "", "public.text", "Text"),
    ("public.comma-separated-values-text", "CommaSeparatedText", "csv", "text/csv", "public.delimited-values-text", "CSV-Dokument"),
    ("public.tab-separated-values-text", "TabSeparatedText", "tsv tab", "text/tab-separated-values", "public.delimited-values-text", "TSV-Dokument"),
    ("public.utf8-tab-separated-values-text", "UTF8TabSeparatedText", "", "", "public.tab-separated-values-text public.utf8-plain-text", "Text"),
    ("public.rtf", "RTF", "rtf", "text/rtf", "public.text", "RTF-Dokument"),
    ("com.apple.rtfd", "RTFD", "rtfd", "", "com.apple.package public.composite-content", "RTFD-Dokument"),
    ("com.apple.flat-rtfd", "FlatRTFD", "", "", "public.data public.composite-content", "RTFD-Dokument"),
    ("public.html", "HTML", "html htm", "text/html", "public.text", "HTML-Dokument"),
    ("public.xhtml", "", "xhtml xht", "application/xhtml+xml", "public.xml", "XHTML-Dokument"),
    ("public.xml", "XML", "xml", "application/xml", "public.text", "XML-Text"),
    ("public.yaml", "YAML", "yml yaml", "application/x-yaml", "public.text", "YAML-Dokument"),
    ("public.css", "CSS", "css", "text/css", "public.text", "CSS"),
    ("net.daringfireball.markdown", "", "md markdown", "text/markdown", "public.text", "Markdown-Dokument"),
    ("public.log", "Log", "log", "", "public.plain-text", "Protokolldatei"),
    ("public.source-code", "SourceCode", "", "", "public.plain-text", "Quelltext"),
    ("public.assembly-source", "AssemblyLanguageSource", "s", "", "public.source-code", "Assembler-Quelltext"),
    ("public.c-source", "CSource", "c", "", "public.source-code", "C-Quelltext"),
    ("public.objective-c-source", "ObjectiveCSource", "m", "", "public.source-code", "Objective-C-Quelltext"),
    ("public.swift-source", "SwiftSource", "swift", "", "public.source-code", "Swift-Quelltext"),
    ("public.c-plus-plus-source", "CPlusPlusSource", "cpp cp c++ cc cxx", "", "public.source-code", "C++-Quelltext"),
    ("public.objective-c-plus-plus-source", "ObjectiveCPlusPlusSource", "mm", "", "public.source-code", "Objective-C++-Quelltext"),
    ("public.c-header", "CHeader", "h", "", "public.source-code", "C-Header"),
    ("public.c-plus-plus-header", "CPlusPlusHeader", "hpp hh h++ hxx", "", "public.source-code", "C++-Header"),
    ("public.script", "Script", "", "", "public.source-code", "Skript"),
    ("com.apple.applescript.text", "AppleScript", "applescript", "", "public.script", "AppleScript"),
    ("com.apple.applescript.script", "OSAScript", "scpt", "", "public.data public.script", "AppleScript"),
    ("com.apple.applescript.script-bundle", "OSAScriptBundle", "scptd", "", "com.apple.bundle com.apple.package public.script", "AppleScript"),
    ("com.netscape.javascript-source", "JavaScript", "js jscript javascript mjs", "text/javascript", "public.source-code public.executable", "JavaScript"),
    ("public.shell-script", "ShellScript", "sh command", "", "public.script", "Shell-Skript"),
    ("public.bash-script", "", "bash", "", "public.shell-script", "Bash-Skript"),
    ("public.zsh-script", "", "zsh", "", "public.shell-script", "Zsh-Skript"),
    ("public.perl-script", "PerlScript", "pl pm", "text/x-perl-script", "public.shell-script", "Perl-Skript"),
    ("public.python-script", "PythonScript", "py", "text/x-python-script", "public.shell-script", "Python-Skript"),
    ("public.ruby-script", "RubyScript", "rb rbw", "text/x-ruby-script", "public.shell-script", "Ruby-Skript"),
    ("public.php-script", "PHPScript", "php php3 php4 ph3 ph4 phtml", "text/php", "public.shell-script", "PHP-Skript"),
    ("public.make-source", "Makefile", "mak", "", "public.script", "Makefile"),
    ("public.json", "JSON", "json", "application/json", "public.text", "JSON-Dokument"),
    ("public.geojson", "GeoJSON", "geojson", "application/geo+json", "public.json", "GeoJSON"),
    ("com.apple.property-list", "PropertyList", "plist", "", "public.data", "Property List"),
    ("com.apple.xml-property-list", "XMLPropertyList", "", "", "public.xml com.apple.property-list", "Property List"),
    ("com.apple.binary-property-list", "BinaryPropertyList", "", "", "com.apple.property-list", "Property List"),
    ("com.adobe.pdf", "PDF", "pdf", "application/pdf", "public.data public.composite-content", "PDF-Dokument"),
    ("com.apple.webarchive", "WebArchive", "webarchive", "", "public.data public.composite-content", "Web-Archiv"),
    ("public.image", "Image", "", "", "public.data public.content", "Bild"),
    ("public.jpeg", "JPEG", "jpg jpeg jpe", "image/jpeg", "public.image", "JPEG-Bild"),
    ("public.tiff", "TIFF", "tiff tif", "image/tiff", "public.image", "TIFF-Bild"),
    ("com.compuserve.gif", "GIF", "gif", "image/gif", "public.image", "GIF-Bild"),
    ("public.png", "PNG", "png", "image/png", "public.image", "PNG-Bild"),
    ("com.apple.icns", "ICNS", "icns", "", "public.image", "Apple-Symbolbild"),
    ("com.microsoft.bmp", "BMP", "bmp dib", "image/bmp", "public.image", "BMP-Bild"),
    ("com.microsoft.ico", "ICO", "ico", "image/vnd.microsoft.icon", "public.image", "Windows-Symbol"),
    ("public.camera-raw-image", "RAWImage", "", "", "public.image", "RAW-Bild"),
    ("public.svg-image", "SVG", "svg svgz", "image/svg+xml", "public.image public.xml", "SVG-Dokument"),
    ("com.apple.live-photo", "LivePhoto", "", "", "", "Live Photo"),
    ("public.heif", "HEIF", "heif", "image/heif", "public.image", "HEIF-Bild"),
    ("public.heic", "HEIC", "heic", "image/heic", "public.image", "HEIC-Bild"),
    ("org.webmproject.webp", "WebP", "webp", "image/webp", "public.image", "WebP-Bild"),
    ("public.3d-content", "ThreeDContent", "", "", "public.content", "3D-Inhalt"),
    ("com.pixar.universal-scene-description", "USD", "usd", "", "public.data public.3d-content", "USD-Datei"),
    ("com.pixar.universal-scene-description-mobile", "USDZ", "usdz", "model/vnd.usdz+zip", "com.pixar.universal-scene-description", "USDZ-Datei"),
    ("public.audiovisual-content", "AudiovisualContent", "", "", "public.data public.content", "Medien"),
    ("public.movie", "Movie", "", "", "public.audiovisual-content", "Film"),
    ("public.video", "Video", "", "", "public.movie", "Video"),
    ("public.audio", "Audio", "", "", "public.audiovisual-content", "Audio"),
    ("com.apple.quicktime-movie", "QuickTimeMovie", "mov qt", "video/quicktime", "public.movie", "QuickTime-Film"),
    ("public.mpeg", "MPEG", "mpg mpeg mpe m75 m15", "video/mpeg", "public.movie", "MPEG-Film"),
    ("public.mpeg-2-video", "MPEG2Video", "m2v", "video/mpeg2", "public.video", "MPEG-2-Video"),
    ("public.mpeg-2-transport-stream", "MPEG2TransportStream", "ts", "", "public.movie", "MPEG-2"),
    ("public.mp3", "MP3", "mp3 mpga", "audio/mpeg", "public.audio", "MP3-Audio"),
    ("public.mpeg-4", "MPEG4Movie", "mp4 mpg4", "video/mp4", "public.movie", "MPEG-4-Film"),
    ("public.mpeg-4-audio", "MPEG4Audio", "mp4 mpg4", "audio/mp4", "public.mpeg-4 public.audio", "MPEG-4-Audio"),
    ("com.apple.m4a-audio", "AppleProtectedMPEG4Audio", "m4a", "audio/x-m4a", "public.mpeg-4-audio", "Apple-MPEG-4-Audio"),
    ("public.avi", "AVI", "avi vfw", "video/avi", "public.movie", "AVI-Film"),
    ("public.aiff-audio", "AIFF", "aiff aif", "audio/aiff", "public.audio", "AIFF-Audio"),
    ("com.microsoft.waveform-audio", "WAV", "wav wave bwf", "audio/vnd.wave", "public.audio", "WAV-Audio"),
    ("org.xiph.flac", "", "flac", "audio/flac", "public.audio", "FLAC-Audio"),
    ("public.midi-audio", "MIDI", "midi mid smf kar", "audio/midi", "public.audio", "MIDI-Audio"),
    ("public.playlist", "Playlist", "", "", "", "Wiedergabeliste"),
    ("public.m3u-playlist", "M3UPlaylist", "m3u m3u8", "audio/mpegurl", "public.text public.playlist", "M3U-Liste"),
    ("public.archive", "Archive", "", "", "public.data", "Archiv"),
    ("org.gnu.gnu-zip-archive", "GZIP", "gz gzip", "application/x-gzip", "public.archive", "GZIP-Archiv"),
    ("public.bzip2-archive", "BZ2", "bz2 bz", "application/x-bzip2", "public.archive", "BZIP2-Archiv"),
    ("public.zip-archive", "ZIP", "zip", "application/zip", "com.pkware.zip-archive", "ZIP-Archiv"),
    ("com.pkware.zip-archive", "", "", "", "public.archive", "ZIP-Archiv"),
    ("com.apple.archive", "AppleArchive", "aar", "", "public.archive", "Apple-Archiv"),
    ("public.tar-archive", "", "tar", "application/x-tar", "public.archive", "TAR-Archiv"),
    ("public.disk-image", "DiskImage", "", "", "public.archive", "Image"),
    ("com.apple.disk-image-udif", "", "dmg smi", "application/x-apple-diskimage", "public.disk-image", "Apple-Image"),
    ("public.iso-image", "", "iso", "", "public.disk-image", "ISO-Image"),
    ("public.spreadsheet", "Spreadsheet", "", "", "public.content", "Tabelle"),
    ("public.presentation", "Presentation", "", "", "public.composite-content", "Präsentation"),
    ("public.database", "Database", "", "", "", "Datenbank"),
    ("com.microsoft.word.doc", "", "doc", "application/msword", "public.data public.composite-content", "Word-Dokument"),
    ("org.openxmlformats.wordprocessingml.document", "", "docx", "application/vnd.openxmlformats-officedocument.wordprocessingml.document", "public.data public.composite-content", "Word-Dokument"),
    ("public.message", "Message", "", "", "", "Nachricht"),
    ("public.email-message", "EmailMessage", "eml", "message/rfc822", "public.data public.message", "E-Mail-Nachricht"),
    ("public.contact", "Contact", "", "", "", "Kontakt"),
    ("public.vcard", "VCard", "vcf vcard", "text/vcard", "public.text public.contact", "vCard"),
    ("public.to-do-item", "ToDoItem", "", "", "", "Aufgabe"),
    ("public.calendar-event", "CalendarEvent", "", "", "", "Termin"),
    ("com.apple.ical.ics", "", "ics ical", "text/calendar", "public.text public.calendar-event", "Kalenderdatei"),
    ("public.url", "URL", "", "", "public.data", "Adresse"),
    ("public.file-url", "FileURL", "", "", "public.url", "Adresse"),
    ("com.apple.internet-location", "InternetLocation", "", "", "public.data", "Internetadresse"),
    ("com.microsoft.internet-shortcut", "InternetShortcut", "url", "", "public.data", "Internetadresse"),
    ("public.font", "Font", "", "", "", "Schrift"),
    ("public.truetype-ttf-font", "", "ttf", "", "public.data public.font", "TrueType-Schrift"),
    ("public.opentype-font", "", "otf", "", "public.data public.font", "OpenType-Schrift"),
    ("public.bookmark", "Bookmark", "", "", "", "Lesezeichen"),
    ("com.rsa.pkcs-12", "PKCS12", "p12 pfx", "application/x-pkcs12", "public.data", "PKCS-12"),
    ("public.x509-certificate", "X509Certificate", "cer crt der", "application/x-x509-ca-cert", "public.data", "Zertifikat"),
    ("org.idpf.epub-container", "EPUB", "epub", "application/epub+zip", "public.data public.composite-content", "EPUB"),
];

#[derive(Clone, Default)]
struct Kind {
    id: String,
    exts: Vec<String>,
    mime: Vec<String>,
    up: Vec<String>,
    name: String,
}
fn words(s: &str) -> Vec<String> {
    s.split(' ').filter(|w| !w.is_empty()).map(String::from).collect()
}
/// The table plus the program's own declarations; own ones come first.
fn kinds() -> &'static [Kind] {
    static ALL: std::sync::OnceLock<Vec<Kind>> = std::sync::OnceLock::new();
    ALL.get_or_init(|| {
        let mut v = Vec::new();
        let text = |x: Option<&plist::Value>| -> Vec<String> {
            match x {
                Some(plist::Value::String(s)) => vec![s.clone()],
                Some(plist::Value::Array(a)) => a.iter().filter_map(|s| s.as_string().map(String::from)).collect(),
                _ => Vec::new(),
            }
        };
        let info = foundation::info_plist().unwrap_or_default();
        for key in ["UTExportedTypeDeclarations", "UTImportedTypeDeclarations"] {
            for d in info.get(key).and_then(|a| a.as_array()).into_iter().flatten().filter_map(|d| d.as_dictionary()) {
                let Some(id) = d.get("UTTypeIdentifier").and_then(|s| s.as_string()) else { continue };
                let tags = d.get("UTTypeTagSpecification").and_then(|t| t.as_dictionary());
                let tag = |k: &str| text(tags.and_then(|t| t.get(k)));
                v.push(Kind {
                    id: id.to_string(),
                    exts: tag("public.filename-extension"),
                    mime: tag("public.mime-type"),
                    up: text(d.get("UTTypeConformsTo")),
                    name: d.get("UTTypeDescription").and_then(|s| s.as_string()).unwrap_or(id).to_string(),
                });
            }
        }
        v.extend(TYPES.iter().map(|t| Kind { id: t.0.into(), exts: words(t.2), mime: words(t.3), up: words(t.4), name: t.5.into() }));
        v
    })
}
fn find(id: &str) -> Option<&'static Kind> {
    kinds().iter().find(|k| k.id.eq_ignore_ascii_case(id))
}
/// First file extension of a type.
pub fn extension_of(id: &str) -> Option<String> {
    find(id).and_then(|k| k.exts.first().cloned())
}
pub fn conforms(id: &str, to: &str) -> bool {
    fn go(id: &str, to: &str, depth: u32) -> bool {
        id.eq_ignore_ascii_case(to) || depth < 12 && find(id).is_some_and(|k| k.up.iter().any(|u| go(u, to, depth + 1)))
    }
    go(id, to, 0)
}
/// Identifier for a file extension; unknown ones get a made-up type, as on a Mac.
pub fn for_extension(ext: &str) -> String {
    kinds().iter().find(|k| k.exts.iter().any(|e| e.eq_ignore_ascii_case(ext))).map_or_else(|| format!("dyn.{}", ext.to_lowercase()), |k| k.id.clone())
}

fn new_type(id: &str) -> Id {
    let key = sysfw::leak(format!("uti:{id}"));
    shared(key, || {
        let o = create_instance(host_class("UTType"), 0);
        set_any(o, id.to_string());
        o
    })
}
fn id_of(o: Id) -> String {
    any::<String, _>(o, |s| s.clone()).unwrap_or_default()
}
extern "sysv64" fn with_id(_c: usize, _s: Sel, id: Id) -> Id {
    let id = nsstr(id);
    if find(&id).is_some() || id.starts_with("dyn.") { new_type(&id) } else { 0 }
}
extern "sysv64" fn declared(_c: usize, _s: Sel, id: Id) -> Id {
    new_type(&nsstr(id))
}
extern "sysv64" fn with_ext(_c: usize, _s: Sel, ext: Id) -> Id {
    let e = nsstr(ext);
    if e.is_empty() { 0 } else { new_type(&for_extension(&e)) }
}
extern "sysv64" fn with_ext_to(c: usize, s: Sel, ext: Id, to: Id) -> Id {
    let e = nsstr(ext);
    if to == 0 {
        return with_ext(c, s, ext);
    }
    let want = id_of(to);
    let hit = kinds().iter().find(|k| k.exts.iter().any(|x| x.eq_ignore_ascii_case(&e)) && conforms(&k.id, &want));
    hit.map_or(0, |k| new_type(&k.id))
}
extern "sysv64" fn with_mime(_c: usize, _s: Sel, m: Id) -> Id {
    let m = nsstr(m);
    kinds().iter().find(|k| k.mime.iter().any(|x| x.eq_ignore_ascii_case(&m))).map_or(0, |k| new_type(&k.id))
}
extern "sysv64" fn with_tag(c: usize, s: Sel, tag: Id, class: Id, to: Id) -> Id {
    if nsstr(class) == "public.mime-type" { with_mime(c, s, tag) } else { with_ext_to(c, s, tag, to) }
}
extern "sysv64" fn identifier(o: Id, _s: Sel) -> Id {
    str_ar(&id_of(o))
}
extern "sysv64" fn extension(o: Id, _s: Sel) -> Id {
    let id = id_of(o);
    let e = find(&id).and_then(|k| k.exts.first().cloned()).or_else(|| id.strip_prefix("dyn.").map(String::from));
    e.map_or(0, |e| str_ar(&e))
}
extern "sysv64" fn mime(o: Id, _s: Sel) -> Id {
    find(&id_of(o)).and_then(|k| k.mime.first()).map_or(0, |e| str_ar(e))
}
extern "sysv64" fn description(o: Id, _s: Sel) -> Id {
    find(&id_of(o)).map_or(0, |k| str_ar(&k.name))
}
extern "sysv64" fn tags(o: Id, _s: Sel) -> Id {
    let k = find(&id_of(o)).cloned().unwrap_or_default();
    let list = |v: &[String]| sysfw::arr(&v.iter().map(|s| str_ar(s)).collect::<Vec<_>>());
    let mut d = Vec::new();
    if !k.exts.is_empty() {
        d.push((str_ar("public.filename-extension"), list(&k.exts)));
    }
    if !k.mime.is_empty() {
        d.push((str_ar("public.mime-type"), list(&k.mime)));
    }
    ar(foundation::new_dict(&d))
}
extern "sysv64" fn conforms_to(o: Id, _s: Sel, to: Id) -> u64 {
    conforms(&id_of(o), &id_of(to)) as u64
}
extern "sysv64" fn equal(o: Id, _s: Sel, x: Id) -> u64 {
    (o == x || x != 0 && class_of(x) == class_of(o) && id_of(o) == id_of(x)) as u64
}
extern "sysv64" fn hash(o: Id, _s: Sel) -> u64 {
    id_of(o).bytes().fold(5381, |h: u64, b| h.wrapping_mul(33) ^ b as u64)
}
extern "sysv64" fn is_dynamic(o: Id, _s: Sel) -> u64 {
    id_of(o).starts_with("dyn.") as u64
}
extern "sysv64" fn is_declared(o: Id, _s: Sel) -> u64 {
    find(&id_of(o)).is_some() as u64
}
extern "sysv64" fn supertypes(o: Id, _s: Sel) -> Id {
    fn all(id: &str, out: &mut Vec<String>) {
        for u in find(id).map(|k| k.up.clone()).unwrap_or_default() {
            if !out.contains(&u) {
                out.push(u.clone());
                all(&u, out);
            }
        }
    }
    let known = get(o, "uti:up");
    if known != 0 {
        return known;
    }
    let mut v = Vec::new();
    all(&id_of(o), &mut v);
    let list = sysfw::arr(&v.iter().map(|u| new_type(u)).collect::<Vec<_>>());
    let set = send1(host_class("NSSet"), sel!("setWithArray:"), list);
    put(o, "uti:up", set);
    set
}

/// Constants `UTTypePNG`, …: the address of a pointer to the type.
pub fn data_symbol(name: &str) -> Option<usize> {
    let n = name.strip_prefix("UTType")?;
    let t = TYPES.iter().find(|t| !t.1.is_empty() && t.1 == n)?;
    let key = sysfw::leak(name.to_string());
    let a = Box::leak(Box::new(new_type(t.0))) as *mut usize as usize;
    rt(|r| r.string_consts.insert(key, a));
    Some(a)
}

pub fn extend(defs: &mut Vec<ClassDef>) {
    let c: [(&'static str, usize); 6] = [
        ("typeWithIdentifier:", crate::macrt::arm::sig::note(file!(), stringify!(with_id), with_id as *const () as usize)),
        ("exportedTypeWithIdentifier:", crate::macrt::arm::sig::note(file!(), stringify!(declared), declared as *const () as usize)),
        ("importedTypeWithIdentifier:", crate::macrt::arm::sig::note(file!(), stringify!(declared), declared as *const () as usize)),
        ("typeWithFilenameExtension:", crate::macrt::arm::sig::note(file!(), stringify!(with_ext), with_ext as *const () as usize)),
        ("typeWithFilenameExtension:conformingToType:", crate::macrt::arm::sig::note(file!(), stringify!(with_ext_to), with_ext_to as *const () as usize)),
        ("typeWithMIMEType:", crate::macrt::arm::sig::note(file!(), stringify!(with_mime), with_mime as *const () as usize)),
    ];
    let i: [(&'static str, usize); 12] = [
        ("identifier", crate::macrt::arm::sig::note(file!(), stringify!(identifier), identifier as *const () as usize)),
        ("preferredFilenameExtension", crate::macrt::arm::sig::note(file!(), stringify!(extension), extension as *const () as usize)),
        ("preferredMIMEType", crate::macrt::arm::sig::note(file!(), stringify!(mime), mime as *const () as usize)),
        ("localizedDescription", crate::macrt::arm::sig::note(file!(), stringify!(description), description as *const () as usize)),
        ("description", crate::macrt::arm::sig::note(file!(), stringify!(identifier), identifier as *const () as usize)),
        ("tags", crate::macrt::arm::sig::note(file!(), stringify!(tags), tags as *const () as usize)),
        ("supertypes", crate::macrt::arm::sig::note(file!(), stringify!(supertypes), supertypes as *const () as usize)),
        ("conformsToType:", crate::macrt::arm::sig::note(file!(), stringify!(conforms_to), conforms_to as *const () as usize)),
        ("isEqual:", crate::macrt::arm::sig::note(file!(), stringify!(equal), equal as *const () as usize)),
        ("hash", crate::macrt::arm::sig::note(file!(), stringify!(hash), hash as *const () as usize)),
        ("isDynamic", crate::macrt::arm::sig::note(file!(), stringify!(is_dynamic), is_dynamic as *const () as usize)),
        ("isDeclared", crate::macrt::arm::sig::note(file!(), stringify!(is_declared), is_declared as *const () as usize)),
    ];
    let mut d = ClassDef::new("UTType", Some("NSObject"));
    d.cmethods.extend(c);
    d.cmethods.push(("typeWithTag:tagClass:conformingToType:", crate::macrt::arm::sig::note(file!(), stringify!(with_tag), with_tag as *const () as usize)));
    d.imethods.extend(i);
    defs.push(d);
}

#[cfg(test)]
mod tests {
    #[test]
    fn types_conform_through_several_steps() {
        assert!(super::conforms("public.json", "public.item"));
        assert!(super::conforms("com.apple.application-bundle", "public.directory"));
        assert!(!super::conforms("public.png", "public.text"));
        assert_eq!(super::for_extension("PNG"), "public.png");
        assert_eq!(super::for_extension("xyz"), "dyn.xyz");
    }
}
