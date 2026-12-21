//! AirDrop: the protocol Apple devices exchange files with, written from the published research
//! (Stute et al., "A Billion Open Interfaces for Eve and Mallory", USENIX Security 2019, and the OpenDrop notes).
//!
//! Devices find each other with multicast DNS (`_airdrop._tcp`), then talk HTTPS: `/Discover` (who are you),
//! `/Ask` (may I send these files) and `/Upload` (a gzip-compressed cpio archive). Apple devices do all of
//! this only on their own radio link (AWDL). Where Windows has such an interface (`awdl0`) it is used like
//! any other; without one, only devices on the same network that speak the protocol there are reachable.

mod ble;
pub mod cpio;
mod dns;
pub mod funk;
pub mod funklink;
mod http;
mod net;

use dns::{Data, Record};
use net::Iface;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, BufWriter, Read, Write};
use std::net::{SocketAddr, TcpStream, UdpSocket};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const SERVICE: &str = "_airdrop._tcp.local";
/// Takes links, takes files of mixed kinds, answers `/Discover` for everyone.
const FLAGS: u32 = 0x01 | 0x08 | 0x80;
const ASK_WAIT: Duration = Duration::from_secs(60);

pub struct Config {
    /// The name other devices see.
    pub name: String,
    /// Where received files go.
    pub dir: PathBuf,
    pub port: u16,
    /// `false`: this PC only and no device search (tests).
    pub network: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Peer {
    pub id: String,
    pub name: String,
    pub model: String,
    /// Reached over Apple's radio link.
    pub awdl: bool,
}

pub enum Event {
    Peers(Vec<Peer>),
    /// Someone wants to send; answer `true` to take it. No answer within a minute declines.
    Ask { from: String, files: Vec<String>, links: Vec<String>, answer: Sender<bool> },
    Progress { peer: String, done: u64, total: u64, sending: bool },
    Received { from: String, paths: Vec<PathBuf>, links: Vec<String> },
    Sent { to: String, count: usize },
    Failed { peer: String, what: String },
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Radio {
    /// An AWDL interface is there: Apple devices can be reached.
    pub awdl: bool,
    /// The Bluetooth signal that wakes Apple devices is on air.
    pub bluetooth: bool,
    /// Device search on the ordinary network runs.
    pub network: bool,
}

struct Known {
    addr: SocketAddr,
    awdl: bool,
    seen: Instant,
    info: Option<(String, String)>,
    probed: Option<Instant>,
}

struct Inner {
    id: String,
    name: String,
    dir: PathBuf,
    port: u16,
    network: bool,
    tx: Mutex<Sender<Event>>,
    notify: Box<dyn Fn() + Send + Sync>,
    stop: AtomicBool,
    ifaces: Mutex<Vec<Iface>>,
    v4: Option<UdpSocket>,
    v6: Option<UdpSocket>,
    peers: Mutex<HashMap<String, Known>>,
    server: Arc<rustls::ServerConfig>,
    client: Arc<rustls::ClientConfig>,
    beacon: Mutex<Option<ble::Beacon>>,
    /// Lookups of new devices and requests of other devices that run now.
    probing: AtomicUsize,
    serving: AtomicUsize,
}

pub struct AirDrop(Arc<Inner>);

fn other(m: impl Into<String>) -> io::Error {
    io::Error::other(m.into())
}
fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

// ---- TLS: every device brings a certificate it made itself, so there is nothing to check it against ------

#[derive(Debug)]
struct AnyCert(Arc<rustls::crypto::CryptoProvider>);

impl rustls::client::danger::ServerCertVerifier for AnyCert {
    fn verify_server_cert(&self, _: &CertificateDer<'_>, _: &[CertificateDer<'_>], _: &ServerName<'_>, _: &[u8], _: UnixTime) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        Ok(rustls::client::danger::ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(&self, m: &[u8], c: &CertificateDer<'_>, d: &rustls::DigitallySignedStruct) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(m, c, d, &self.0.signature_verification_algorithms)
    }
    fn verify_tls13_signature(&self, m: &[u8], c: &CertificateDer<'_>, d: &rustls::DigitallySignedStruct) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(m, c, d, &self.0.signature_verification_algorithms)
    }
    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

impl rustls::server::danger::ClientCertVerifier for AnyCert {
    fn root_hint_subjects(&self) -> &[rustls::DistinguishedName] {
        &[]
    }
    fn verify_client_cert(&self, _: &CertificateDer<'_>, _: &[CertificateDer<'_>], _: UnixTime) -> Result<rustls::server::danger::ClientCertVerified, rustls::Error> {
        Ok(rustls::server::danger::ClientCertVerified::assertion())
    }
    fn verify_tls12_signature(&self, m: &[u8], c: &CertificateDer<'_>, d: &rustls::DigitallySignedStruct) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(m, c, d, &self.0.signature_verification_algorithms)
    }
    fn verify_tls13_signature(&self, m: &[u8], c: &CertificateDer<'_>, d: &rustls::DigitallySignedStruct) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(m, c, d, &self.0.signature_verification_algorithms)
    }
    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
    fn client_auth_mandatory(&self) -> bool {
        false
    }
}

fn tls(host: &str) -> io::Result<(Arc<rustls::ServerConfig>, Arc<rustls::ClientConfig>)> {
    let made = rcgen::generate_simple_self_signed(vec![host.to_string()]).map_err(|e| other(e.to_string()))?;
    let cert = made.cert.der().clone();
    let key = || PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(made.signing_key.serialize_der()));
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let any = Arc::new(AnyCert(provider.clone()));
    let e = |e: rustls::Error| other(e.to_string());
    let server = rustls::ServerConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .map_err(e)?
        .with_client_cert_verifier(any.clone())
        .with_single_cert(vec![cert.clone()], key())
        .map_err(e)?;
    let client = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(e)?
        .dangerous()
        .with_custom_certificate_verifier(any)
        .with_client_auth_cert(vec![cert], key())
        .map_err(e)?;
    Ok((Arc::new(server), Arc::new(client)))
}

// ---- Property lists ---------------------------------------------------------------------------------------

fn plist_bytes(d: plist::Dictionary) -> Vec<u8> {
    let mut out = Vec::new();
    let _ = plist::to_writer_binary(&mut out, &plist::Value::Dictionary(d));
    out
}

fn plist_dict(b: &[u8]) -> plist::Dictionary {
    plist::Value::from_reader(io::Cursor::new(b)).ok().and_then(plist::Value::into_dictionary).unwrap_or_default()
}

/// Devices followed at once, lookups of new devices at once, and requests served at once.
const MAX_PEERS: usize = 64;
const MAX_PROBES: usize = 8;
const MAX_CONNECTIONS: usize = 16;
/// Receiving stops when less than this stays free on the disk.
const DISK_RESERVE: u64 = 1 << 30;

/// A name another device gave, made safe to show: no control or direction characters, one line, cut short.
fn shown(s: &str, max: usize) -> String {
    let clean: String = s.chars().filter(|c| !c.is_control() && !matches!(*c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}')).take(max).collect();
    clean.trim().to_string()
}

fn text(d: &plist::Dictionary, key: &str) -> String {
    d.get(key).and_then(|v| v.as_string()).unwrap_or_default().to_string()
}

/// Apple's type name for a file, by its ending.
fn uti(name: &str) -> &'static str {
    match name.rsplit('.').next().unwrap_or("").to_ascii_lowercase().as_str() {
        "jpg" | "jpeg" => "public.jpeg",
        "png" => "public.png",
        "gif" => "com.compuserve.gif",
        "heic" => "public.heic",
        "tif" | "tiff" => "public.tiff",
        "bmp" => "com.microsoft.bmp",
        "webp" => "org.webmproject.webp",
        "pdf" => "com.adobe.pdf",
        "txt" | "log" => "public.plain-text",
        "rtf" => "public.rtf",
        "html" | "htm" => "public.html",
        "json" => "public.json",
        "xml" => "public.xml",
        "csv" => "public.comma-separated-values-text",
        "mp4" => "public.mpeg-4",
        "mov" => "com.apple.quicktime-movie",
        "m4v" => "com.apple.m4v-video",
        "mp3" => "public.mp3",
        "m4a" => "com.apple.m4a-audio",
        "wav" => "com.microsoft.waveform-audio",
        "zip" => "public.zip-archive",
        "docx" => "org.openxmlformats.wordprocessingml.document",
        "xlsx" => "org.openxmlformats.spreadsheetml.sheet",
        "pptx" => "org.openxmlformats.presentationml.presentation",
        "vcf" => "public.vcard",
        _ => "public.data",
    }
}

// ---- The service -------------------------------------------------------------------------------------------

type Conn<C> = BufReader<rustls::StreamOwned<C, TcpStream>>;

impl Inner {
    fn emit(&self, e: Event) {
        let _ = lock(&self.tx).send(e);
        (self.notify)();
    }

    fn instance(&self) -> String {
        format!("{}.{SERVICE}", self.id)
    }
    fn host(&self) -> String {
        format!("{}.local", self.id)
    }

    /// What this PC tells the network about itself on interface `i`.
    fn records(&self, i: &Iface, alive: bool) -> Vec<Record> {
        let ttl = |t| if alive { t } else { 0 };
        let mut v = vec![
            Record { name: SERVICE.into(), ttl: ttl(4500), flush: false, data: Data::Ptr(self.instance()) },
            Record { name: self.instance(), ttl: ttl(120), flush: true, data: Data::Srv { port: self.port, target: self.host() } },
            Record { name: self.instance(), ttl: ttl(4500), flush: true, data: Data::Txt(vec![format!("flags={FLAGS}")]) },
        ];
        v.extend(i.v6.iter().map(|a| Record { name: self.host(), ttl: ttl(120), flush: true, data: Data::Aaaa(*a) }));
        v.extend(i.v4.iter().map(|(a, _)| Record { name: self.host(), ttl: ttl(120), flush: true, data: Data::A(*a) }));
        v
    }

    /// Takes one multicast DNS packet; returns the answer to send on the same interface, if one is due.
    fn on_packet(self: &Arc<Self>, buf: &[u8], from: SocketAddr, iface: Option<&Iface>) -> Option<Vec<u8>> {
        let m = dns::parse(buf)?;
        if !m.response {
            let (inst, host) = (self.instance(), self.host());
            let asked = m.questions.iter().any(|(n, ty)| {
                (dns::same(n, SERVICE) && matches!(*ty, dns::PTR | dns::ANY))
                    || (dns::same(n, &inst) && matches!(*ty, dns::SRV | dns::TXT | dns::ANY))
                    || (dns::same(n, &host) && matches!(*ty, dns::A | dns::AAAA | dns::ANY))
            });
            return if asked { iface.map(|i| dns::response(&self.records(i, true))) } else { None };
        }
        let suffix = format!(".{SERVICE}");
        let mut changed = false;
        let mut found: HashMap<String, (Option<u16>, bool)> = HashMap::new();
        for r in &m.records {
            let inst = match &r.data {
                Data::Ptr(target) if dns::same(&r.name, SERVICE) => target,
                Data::Srv { .. } => &r.name,
                _ => continue,
            };
            let inst = inst.trim_end_matches('.');
            if inst.len() <= suffix.len() || !inst.get(inst.len() - suffix.len()..).is_some_and(|t| t.eq_ignore_ascii_case(&suffix)) {
                continue;
            }
            let id = inst[..inst.len() - suffix.len()].to_string();
            if id == self.id || id.len() > 64 {
                continue;
            }
            let e = found.entry(id).or_insert((None, true));
            if r.ttl == 0 {
                e.1 = false;
            }
            if let Data::Srv { port, .. } = r.data {
                e.0 = Some(port);
            }
        }
        let mut ask_srv = Vec::new();
        {
            let mut peers = lock(&self.peers);
            for (id, (port, alive)) in found {
                if !alive {
                    changed |= peers.remove(&id).is_some_and(|k| k.info.is_some());
                    continue;
                }
                match (peers.get_mut(&id), port) {
                    (Some(k), port) => {
                        k.seen = Instant::now();
                        if let Some(p) = port {
                            let addr = SocketAddr::new(from.ip(), p);
                            let addr = with_scope(addr, &from);
                            if k.addr != addr {
                                k.addr = addr;
                                k.probed = None;
                            }
                        }
                    }
                    (None, Some(p)) => {
                        let addr = with_scope(SocketAddr::new(from.ip(), p), &from);
                        // a flood of made-up devices is not followed
                        if peers.len() >= MAX_PEERS {
                            continue;
                        }
                        peers.insert(id, Known { addr, awdl: iface.is_some_and(|i| i.awdl), seen: Instant::now(), info: None, probed: None });
                    }
                    (None, None) => ask_srv.push(format!("{id}{suffix}")),
                }
            }
        }
        if changed {
            self.publish();
        }
        self.probe_new();
        if ask_srv.is_empty() {
            return None;
        }
        let q: Vec<(&str, u16)> = ask_srv.iter().map(|n| (n.as_str(), dns::SRV)).collect();
        Some(dns::query(&q))
    }

    /// Asks every device that is new who it is; only those that answer are shown.
    fn probe_new(self: &Arc<Self>) {
        let mut todo = Vec::new();
        for (id, k) in lock(&self.peers).iter_mut() {
            if k.info.is_none() && k.probed.is_none_or(|t| t.elapsed() > Duration::from_secs(8)) {
                k.probed = Some(Instant::now());
                todo.push((id.clone(), k.addr));
            }
        }
        for (id, addr) in todo {
            if self.probing.load(Ordering::Relaxed) >= MAX_PROBES {
                if let Some(k) = lock(&self.peers).get_mut(&id) {
                    k.probed = None;
                }
                continue;
            }
            self.probing.fetch_add(1, Ordering::Relaxed);
            let me = self.clone();
            std::thread::spawn(move || {
                let info = me.discover(addr).ok().flatten();
                me.probing.fetch_sub(1, Ordering::Relaxed);
                if let (Some(info), Some(k)) = (info, lock(&me.peers).get_mut(&id)) {
                    k.info = Some(info);
                } else {
                    return;
                }
                me.publish();
            });
        }
    }

    fn snapshot(&self) -> Vec<Peer> {
        let mut v: Vec<Peer> = lock(&self.peers)
            .iter()
            .filter_map(|(id, k)| k.info.as_ref().map(|(name, model)| Peer { id: id.clone(), name: name.clone(), model: model.clone(), awdl: k.awdl }))
            .collect();
        v.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.id.cmp(&b.id)));
        v
    }
    fn publish(&self) {
        self.emit(Event::Peers(self.snapshot()));
    }

    // ---- Sending ------------------------------------------------------------------------------------------

    fn connect(&self, addr: SocketAddr, patience: Duration) -> io::Result<Conn<rustls::ClientConnection>> {
        let tcp = TcpStream::connect_timeout(&addr, Duration::from_secs(6))?;
        tcp.set_read_timeout(Some(patience))?;
        tcp.set_write_timeout(Some(Duration::from_secs(30)))?;
        let _ = tcp.set_nodelay(true);
        let conn = rustls::ClientConnection::new(self.client.clone(), ServerName::IpAddress(addr.ip().into())).map_err(|e| other(e.to_string()))?;
        Ok(BufReader::with_capacity(1 << 16, rustls::StreamOwned::new(conn, tcp)))
    }

    fn post(c: &mut Conn<rustls::ClientConnection>, path: &str, body: &[u8]) -> io::Result<(u16, Vec<u8>)> {
        let w = c.get_mut();
        http::write_request_head(w, path, "airdrop", "application/octet-stream", Some(body.len()))?;
        w.write_all(body)?;
        w.flush()?;
        Self::answer(c)
    }

    fn answer(c: &mut Conn<rustls::ClientConnection>) -> io::Result<(u16, Vec<u8>)> {
        loop {
            let head = http::read_head(c)?.ok_or_else(|| other(crate::i18n::tr("Das Gerät hat die Verbindung beendet.")))?;
            let status = http::status_of(&head.line);
            let mut body = Vec::new();
            head.body(c).take(4 << 20).read_to_end(&mut body)?;
            if status != 100 {
                return Ok((status, body));
            }
        }
    }

    fn discover(&self, addr: SocketAddr) -> io::Result<Option<(String, String)>> {
        let mut c = self.connect(addr, Duration::from_secs(8))?;
        let (status, body) = Self::post(&mut c, "/Discover", &plist_bytes(plist::Dictionary::new()))?;
        let d = plist_dict(&body);
        let name = shown(&text(&d, "ReceiverComputerName"), 60);
        Ok(if status == 200 && !name.is_empty() { Some((name, shown(&text(&d, "ReceiverModelName"), 40))) } else { None })
    }

    fn send_files(&self, peer: &str, addr: SocketAddr, files: &[PathBuf]) -> io::Result<()> {
        let mut c = self.connect(addr, ASK_WAIT + Duration::from_secs(15))?;
        let mut ask = plist::Dictionary::new();
        ask.insert("SenderComputerName".into(), self.name.clone().into());
        ask.insert("BundleID".into(), "com.apple.finder".into());
        ask.insert("SenderModelName".into(), "Windows".into());
        ask.insert("SenderID".into(), self.id.clone().into());
        ask.insert("ConvertMediaFormats".into(), false.into());
        let mut list = Vec::new();
        for f in files {
            let name = f.file_name().ok_or_else(|| other(crate::i18n::tr("Datei ohne Namen")))?.to_string_lossy().into_owned();
            let dir = f.is_dir();
            let mut e = plist::Dictionary::new();
            e.insert("FileType".into(), if dir { "public.folder" } else { uti(&name) }.into());
            e.insert("FileBomPath".into(), format!("./{name}").into());
            e.insert("FileName".into(), name.into());
            e.insert("FileIsDirectory".into(), dir.into());
            e.insert("ConvertMediaFormats".into(), plist::Value::Integer(0.into()));
            list.push(plist::Value::Dictionary(e));
        }
        ask.insert("Files".into(), plist::Value::Array(list));
        let (status, _) = Self::post(&mut c, "/Ask", &plist_bytes(ask))?;
        if status != 200 {
            return Err(other(if status == 401 { crate::i18n::tr("Das Gerät hat abgelehnt.") } else { crate::i18n::tr("Das Gerät hat die Anfrage nicht angenommen.") }));
        }
        let total = cpio::total_size(files);
        let (mut done, mut last) = (0u64, Instant::now());
        self.emit(Event::Progress { peer: peer.into(), done: 0, total, sending: true });
        {
            let w = c.get_mut();
            http::write_request_head(w, "/Upload", "airdrop", "application/x-cpio", None)?;
            let chunks = BufWriter::with_capacity(1 << 16, http::Chunked(w));
            let gz = flate2::write::GzEncoder::new(chunks, flate2::Compression::fast());
            let gz = cpio::write_archive(gz, files, &mut |n| {
                done += n;
                if last.elapsed() > Duration::from_millis(120) {
                    last = Instant::now();
                    self.emit(Event::Progress { peer: peer.into(), done, total, sending: true });
                }
            })?;
            gz.finish()?.into_inner().map_err(|e| other(e.to_string()))?.finish()?;
        }
        let (status, _) = Self::answer(&mut c)?;
        if status != 200 {
            return Err(other(crate::tf!("Das Gerät hat die Übertragung nicht bestätigt (Antwort {}).", status)));
        }
        Ok(())
    }

    // ---- Receiving ----------------------------------------------------------------------------------------

    fn serve(&self, tcp: TcpStream) -> io::Result<()> {
        tcp.set_read_timeout(Some(Duration::from_secs(120)))?;
        tcp.set_write_timeout(Some(Duration::from_secs(30)))?;
        let conn = rustls::ServerConnection::new(self.server.clone()).map_err(|e| other(e.to_string()))?;
        let mut c: Conn<rustls::ServerConnection> = BufReader::with_capacity(1 << 16, rustls::StreamOwned::new(conn, tcp));
        let mut accepted: Option<(String, Vec<String>)> = None;
        while let Some(head) = http::read_head(&mut c)? {
            if head.get("expect").is_some_and(|v| v.to_ascii_lowercase().contains("100-continue")) {
                c.get_mut().write_all(b"HTTP/1.1 100 Continue\r\n\r\n")?;
                c.get_mut().flush()?;
            }
            let mut parts = head.line.split_whitespace();
            let (method, path) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
            match (method, path) {
                ("POST", "/Discover") => {
                    head.body(&mut c).take(1 << 20).read_to_end(&mut Vec::new())?;
                    http::write_response(c.get_mut(), 200, &self.about(true))?;
                }
                ("POST", "/Ask") => {
                    let mut body = Vec::new();
                    head.body(&mut c).take(2 << 20).read_to_end(&mut body)?;
                    let d = plist_dict(&body);
                    let from = match shown(&text(&d, "SenderComputerName"), 60) {
                        n if n.is_empty() => crate::i18n::tr("Unbekanntes Gerät").to_string(),
                        n => n,
                    };
                    let strings = |v: Option<&plist::Value>, key: &str| -> Vec<String> {
                        v.and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|x| if key.is_empty() { x.as_string() } else { x.as_dictionary().and_then(|d| d.get(key)).and_then(|n| n.as_string()) }).map(|s| shown(s, 200)).filter(|s| !s.is_empty()).take(200).collect()).unwrap_or_default()
                    };
                    let files = strings(d.get("Files"), "FileName");
                    let links: Vec<String> = strings(d.get("Items"), "").into_iter().filter(|l| l.starts_with("https://") || l.starts_with("http://")).collect();
                    if files.is_empty() && links.is_empty() {
                        http::write_response(c.get_mut(), 401, &[])?;
                        continue;
                    }
                    let (answer, wait) = channel();
                    self.emit(Event::Ask { from: from.clone(), files: files.clone(), links: links.clone(), answer });
                    if wait.recv_timeout(ASK_WAIT) == Ok(true) {
                        http::write_response(c.get_mut(), 200, &self.about(false))?;
                        if files.is_empty() {
                            self.emit(Event::Received { from, paths: Vec::new(), links });
                        } else {
                            accepted = Some((from, links));
                        }
                    } else {
                        http::write_response(c.get_mut(), 401, &[])?;
                    }
                }
                ("POST", "/Upload") => {
                    let Some((from, links)) = accepted.take() else {
                        // nobody said yes to this: do not read it
                        http::write_response(c.get_mut(), 401, &[])?;
                        return Ok(());
                    };
                    let (mut done, mut last) = (0u64, Instant::now());
                    let result = {
                        let mut body = BufReader::with_capacity(1 << 16, head.body(&mut c));
                        let gzip = body.fill_buf()?.starts_with(&[0x1f, 0x8b]);
                        let mut checked = 0u64;
                        let mut progress = |n: u64| -> io::Result<()> {
                            done += n;
                            // a sender cannot fill the disk: stop while a reserve is still free
                            if done - checked >= 32 << 20 {
                                checked = done;
                                if net::free_space(&self.dir).is_some_and(|f| f < DISK_RESERVE) {
                                    return Err(io::Error::other(crate::i18n::tr("zu wenig freier Speicherplatz")));
                                }
                            }
                            if last.elapsed() > Duration::from_millis(120) {
                                last = Instant::now();
                                self.emit(Event::Progress { peer: from.clone(), done, total: 0, sending: false });
                            }
                            Ok(())
                        };
                        let r = if gzip { cpio::extract(flate2::bufread::GzDecoder::new(&mut body), &self.dir, &mut progress) } else { cpio::extract(&mut body, &self.dir, &mut progress) };
                        // whatever follows the archive (padding) still belongs to this request
                        r.and_then(|paths| io::copy(&mut body, &mut io::sink()).map(|_| paths))
                    };
                    match result {
                        Ok(paths) => {
                            http::write_response(c.get_mut(), 200, &[])?;
                            self.emit(Event::Received { from, paths, links });
                        }
                        Err(e) => {
                            self.emit(Event::Failed { peer: from, what: crate::tf!("Empfang abgebrochen: {}", e) });
                            return Err(e);
                        }
                    }
                }
                _ => {
                    head.body(&mut c).take(1 << 20).read_to_end(&mut Vec::new())?;
                    http::write_response(c.get_mut(), 404, &[])?;
                }
            }
        }
        Ok(())
    }

    fn about(&self, capabilities: bool) -> Vec<u8> {
        let mut d = plist::Dictionary::new();
        d.insert("ReceiverComputerName".into(), self.name.clone().into());
        d.insert("ReceiverModelName".into(), "Windows".into());
        if capabilities {
            d.insert("ReceiverMediaCapabilities".into(), plist::Value::Data(br#"{"Version":1}"#.to_vec()));
        }
        plist_bytes(d)
    }
}

/// A link-local IPv6 address only works together with the interface it was heard on.
fn with_scope(addr: SocketAddr, from: &SocketAddr) -> SocketAddr {
    match (addr, from) {
        (SocketAddr::V6(mut a), SocketAddr::V6(f)) => {
            a.set_scope_id(f.scope_id());
            SocketAddr::V6(a)
        }
        _ => addr,
    }
}

impl AirDrop {
    /// Starts receiving and searching. `notify` is called after every event (to wake the window).
    pub fn start(cfg: Config, tx: Sender<Event>, notify: impl Fn() + Send + Sync + 'static) -> io::Result<AirDrop> {
        let mut raw = [0u8; 6];
        getrandom::fill(&mut raw).map_err(|e| other(e.to_string()))?;
        let id: String = raw.iter().map(|b| format!("{b:02x}")).collect();
        let listener = if cfg.network { net::listener(cfg.port)? } else { std::net::TcpListener::bind(("127.0.0.1", 0))? };
        let port = listener.local_addr()?.port();
        let ifaces = if cfg.network { net::interfaces() } else { Vec::new() };
        let (v4, v6) = if cfg.network { net::mdns_sockets(&ifaces) } else { (None, None) };
        let (server, client) = tls(&format!("{id}.local"))?;
        std::fs::create_dir_all(&cfg.dir)?;
        let inner = Arc::new(Inner {
            id,
            name: cfg.name,
            dir: cfg.dir,
            port,
            network: cfg.network,
            tx: Mutex::new(tx),
            notify: Box::new(notify),
            stop: AtomicBool::new(false),
            ifaces: Mutex::new(ifaces),
            v4,
            v6,
            peers: Mutex::new(HashMap::new()),
            server,
            client,
            beacon: Mutex::new(None),
            probing: AtomicUsize::new(0),
            serving: AtomicUsize::new(0),
        });

        // requests from other devices
        let me = inner.clone();
        listener.set_nonblocking(true)?;
        std::thread::spawn(move || {
            while !me.stop.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((tcp, _)) => {
                        // more at once than any real use needs are turned away
                        if me.serving.load(Ordering::Relaxed) >= MAX_CONNECTIONS {
                            continue;
                        }
                        me.serving.fetch_add(1, Ordering::Relaxed);
                        let me = me.clone();
                        std::thread::spawn(move || {
                            let _ = tcp.set_nonblocking(false);
                            let _ = me.serve(tcp);
                            me.serving.fetch_sub(1, Ordering::Relaxed);
                        });
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(80)),
                }
            }
        });
        if !inner.network {
            return Ok(AirDrop(inner));
        }

        // multicast DNS: answers about this PC, and what other devices say about themselves
        for v6 in [false, true] {
            let me = inner.clone();
            if (if v6 { &me.v6 } else { &me.v4 }).is_none() {
                continue;
            }
            std::thread::spawn(move || {
                let sock = (if v6 { &me.v6 } else { &me.v4 }).as_ref().expect("checked above");
                let mut buf = vec![0u8; 9000];
                while !me.stop.load(Ordering::Relaxed) {
                    let Ok((n, from)) = sock.recv_from(&mut buf) else { continue };
                    let list = lock(&me.ifaces).clone();
                    let iface = net::iface_of(&list, &from);
                    if let (Some(reply), Some(i)) = (me.on_packet(&buf[..n], from, iface), iface) {
                        net::send_on(me.v4.as_ref(), me.v6.as_ref(), i, &reply);
                    }
                }
            });
        }
        let me = inner.clone();
        std::thread::spawn(move || {
            let mut tick = 0u32;
            while !me.stop.load(Ordering::Relaxed) {
                if tick % 10 == 0 && tick > 0 {
                    let now = net::interfaces();
                    let mut cur = lock(&me.ifaces);
                    if *cur != now {
                        // a new interface (the radio link came up): listen there too
                        for i in now.iter().filter(|i| !cur.iter().any(|c| c.index == i.index)) {
                            if let Some(s) = &me.v4 {
                                for (ip, _) in &i.v4 {
                                    let _ = socket2::SockRef::from(s).join_multicast_v4(&net::GROUP_V4, ip);
                                }
                            }
                            if let (Some(s), false) = (&me.v6, i.v6.is_empty()) {
                                let _ = socket2::SockRef::from(s).join_multicast_v6(&net::GROUP_V6, i.index);
                            }
                        }
                        *cur = now;
                    }
                }
                let list = lock(&me.ifaces).clone();
                if tick < 3 || tick % 20 == 0 {
                    for i in &list {
                        net::send_on(me.v4.as_ref(), me.v6.as_ref(), i, &dns::response(&me.records(i, true)));
                    }
                }
                if tick < 4 || tick % 3 == 0 {
                    net::send_all(me.v4.as_ref(), me.v6.as_ref(), &list, &dns::query(&[(SERVICE, dns::PTR)]));
                }
                let before = me.snapshot();
                lock(&me.peers).retain(|_, k| k.seen.elapsed() < Duration::from_secs(20));
                if before != me.snapshot() {
                    me.publish();
                }
                me.probe_new();
                tick += 1;
                std::thread::sleep(Duration::from_secs(1));
            }
            // tell the others this PC is gone
            for i in lock(&me.ifaces).iter() {
                net::send_on(me.v4.as_ref(), me.v6.as_ref(), i, &dns::response(&me.records(i, false)));
            }
        });
        *lock(&inner.beacon) = ble::Beacon::start();
        Ok(AirDrop(inner))
    }

    pub fn radio(&self) -> Radio {
        Radio {
            awdl: lock(&self.0.ifaces).iter().any(|i| i.awdl),
            bluetooth: lock(&self.0.beacon).as_ref().is_some_and(|b| b.on_air()),
            network: self.0.v4.is_some() || self.0.v6.is_some(),
        }
    }

    pub fn name(&self) -> &str {
        &self.0.name
    }
    pub fn folder(&self) -> &std::path::Path {
        &self.0.dir
    }

    /// Sends `files` (files or folders) to the device `peer_id`; the outcome comes as an event.
    pub fn send(&self, peer_id: &str, files: Vec<PathBuf>) {
        let me = self.0.clone();
        let Some((addr, name)) = lock(&me.peers).get(peer_id).map(|k| (k.addr, k.info.as_ref().map_or(String::new(), |i| i.0.clone()))) else {
            me.emit(Event::Failed { peer: String::new(), what: crate::i18n::tr("Das Gerät ist nicht mehr da.").into() });
            return;
        };
        std::thread::spawn(move || match me.send_files(&name, addr, &files) {
            Ok(()) => me.emit(Event::Sent { to: name, count: files.len() }),
            Err(e) => me.emit(Event::Failed { peer: name, what: e.to_string() }),
        });
    }

    /// Makes a device known without the search (tests).
    #[cfg(test)]
    fn learn(&self, id: &str, addr: SocketAddr) {
        lock(&self.0.peers).insert(id.into(), Known { addr, awdl: false, seen: Instant::now(), info: None, probed: None });
        self.0.probe_new();
    }
}

impl Drop for AirDrop {
    fn drop(&mut self) {
        self.0.stop.store(true, Ordering::Relaxed);
        lock(&self.0.beacon).take();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::Receiver;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("machdock-airdrop-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    fn node(name: &str) -> (AirDrop, Receiver<Event>, PathBuf) {
        let dir = tmp(name);
        let (tx, rx) = channel();
        (AirDrop::start(Config { name: name.into(), dir: dir.clone(), port: 0, network: false }, tx, || {}).unwrap(), rx, dir)
    }
    fn wait<T>(rx: &Receiver<Event>, mut pick: impl FnMut(Event) -> Option<T>) -> T {
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            let e = rx.recv_timeout(end.saturating_duration_since(Instant::now())).expect("kein Ereignis");
            if let Some(v) = pick(e) {
                return v;
            }
        }
    }

    #[test]
    fn airdrop_two_devices_exchange_files() {
        let (a, a_rx, a_dir) = node("Sender");
        let (b, b_rx, b_dir) = node("Empfänger");
        let src = tmp("quelle");
        std::fs::write(src.join("Notiz.txt"), "Grüße vom Sender").unwrap();
        std::fs::create_dir_all(src.join("Bilder")).unwrap();
        let big: Vec<u8> = (0..3_000_000u32).map(|i| (i.wrapping_mul(2654435761) >> 24) as u8).collect();
        std::fs::write(src.join("Bilder/gross.bin"), &big).unwrap();

        a.learn("bbbbbbbbbbbb", SocketAddr::from(([127, 0, 0, 1], b.0.port)));
        let peers = wait(&a_rx, |e| if let Event::Peers(p) = e { Some(p) } else { None });
        assert_eq!(peers, vec![Peer { id: "bbbbbbbbbbbb".into(), name: "Empfänger".into(), model: "Windows".into(), awdl: false }]);

        // declined first
        a.send("bbbbbbbbbbbb", vec![src.join("Notiz.txt")]);
        let (from, files, answer) = wait(&b_rx, |e| if let Event::Ask { from, files, answer, .. } = e { Some((from, files, answer)) } else { None });
        assert_eq!((from.as_str(), files), ("Sender", vec!["Notiz.txt".to_string()]));
        answer.send(false).unwrap();
        let what = wait(&a_rx, |e| if let Event::Failed { what, .. } = e { Some(what) } else { None });
        assert!(what.contains("abgelehnt"), "{what}");
        assert_eq!(std::fs::read_dir(&b_dir).unwrap().count(), 0);

        // then accepted: a file and a folder
        a.send("bbbbbbbbbbbb", vec![src.join("Notiz.txt"), src.join("Bilder")]);
        wait(&b_rx, |e| if let Event::Ask { answer, .. } = e { Some(answer) } else { None }).send(true).unwrap();
        let paths = wait(&b_rx, |e| if let Event::Received { paths, .. } = e { Some(paths) } else { None });
        assert_eq!(paths, vec![b_dir.join("Notiz.txt"), b_dir.join("Bilder")]);
        assert_eq!(wait(&a_rx, |e| if let Event::Sent { to, count } = e { Some((to, count)) } else { None }), ("Empfänger".to_string(), 2));
        assert_eq!(std::fs::read_to_string(b_dir.join("Notiz.txt")).unwrap(), "Grüße vom Sender");
        assert_eq!(std::fs::read(b_dir.join("Bilder/gross.bin")).unwrap(), big);
        for d in [a_dir, b_dir, src] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    /// Uses the real network of this PC (multicast DNS, Bluetooth): run by hand with `--ignored`.
    #[test]
    #[ignore]
    fn airdrop_on_the_real_network() {
        let start = |name: &str| {
            let dir = tmp(name);
            let (tx, rx) = channel();
            (AirDrop::start(Config { name: name.into(), dir: dir.clone(), port: 8770, network: true }, tx, || {}).unwrap(), rx, dir)
        };
        let (a, a_rx, a_dir) = start("Netz A");
        let (b, b_rx, b_dir) = start("Netz B");
        println!("Schnittstellen: {:?}", net::interfaces());
        println!("A {:?} Port {}, B {:?} Port {}", a.radio(), a.0.port, b.radio(), b.0.port);
        let peers = wait(&a_rx, |e| if let Event::Peers(p) = e { p.iter().any(|p| p.name == "Netz B").then_some(p) } else { None });
        println!("A sieht: {peers:?}");
        let id = peers.iter().find(|p| p.name == "Netz B").unwrap().id.clone();
        std::fs::write(a_dir.join("hin.txt"), "über das Netz").unwrap();
        a.send(&id, vec![a_dir.join("hin.txt")]);
        wait(&b_rx, |e| if let Event::Ask { answer, .. } = e { Some(answer) } else { None }).send(true).unwrap();
        let paths = wait(&b_rx, |e| if let Event::Received { paths, .. } = e { Some(paths) } else { None });
        assert_eq!(std::fs::read_to_string(&paths[0]).unwrap(), "über das Netz");
        drop((a, b));
        std::thread::sleep(Duration::from_millis(1500));
        for d in [a_dir, b_dir] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    #[test]
    fn airdrop_upload_without_a_yes_is_refused() {
        let (a, _a_rx, a_dir) = node("Frech");
        let (b, _b_rx, b_dir) = node("Ziel");
        let mut c = a.0.connect(SocketAddr::from(([127, 0, 0, 1], b.0.port)), Duration::from_secs(5)).unwrap();
        let w = c.get_mut();
        http::write_request_head(w, "/Upload", "airdrop", "application/x-cpio", Some(3)).unwrap();
        w.write_all(b"abc").unwrap();
        w.flush().unwrap();
        assert_eq!(Inner::answer(&mut c).unwrap().0, 401);
        assert_eq!(std::fs::read_dir(&b_dir).unwrap().count(), 0);
        for d in [a_dir, b_dir] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    #[test]
    fn airdrop_devices_find_each_other_by_multicast_dns() {
        let (a, a_rx, a_dir) = node("Eins");
        let (b, _b_rx, b_dir) = node("Zwei");
        let lan = Iface { index: 7, name: "WLAN".into(), v4: vec![("127.0.0.1".parse().unwrap(), 8)], v6: Vec::new(), awdl: false };
        let from = SocketAddr::from(([127, 0, 0, 1], 5353));
        // B answers A's question, A learns B from the answer and asks it for its name
        let reply = b.0.on_packet(&dns::query(&[(SERVICE, dns::PTR)]), from, Some(&lan)).expect("Antwort");
        assert!(a.0.on_packet(&reply, from, Some(&lan)).is_none());
        let peers = wait(&a_rx, |e| if let Event::Peers(p) = e { Some(p) } else { None });
        assert_eq!(peers.len(), 1);
        assert_eq!((peers[0].name.as_str(), peers[0].id.as_str()), ("Zwei", b.0.id.as_str()));
        // its own answer does not make A a device of its own
        let own = a.0.on_packet(&dns::query(&[(SERVICE, dns::PTR)]), from, Some(&lan)).unwrap();
        a.0.on_packet(&own, from, Some(&lan));
        assert_eq!(a.0.snapshot().len(), 1);
        // a goodbye removes B
        a.0.on_packet(&dns::response(&b.0.records(&lan, false)), from, Some(&lan));
        assert!(a.0.snapshot().is_empty());
        // a question about something else gets no answer
        assert!(b.0.on_packet(&dns::query(&[("_ipp._tcp.local", dns::PTR)]), from, Some(&lan)).is_none());
        for d in [a_dir, b_dir] {
            let _ = std::fs::remove_dir_all(d);
        }
    }
}
