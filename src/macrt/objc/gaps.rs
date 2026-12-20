//! Smaller parts of AppKit and Foundation that real programs asked for.

use super::foundation::{self, array_items, nsstr, str_ar};
use super::found2::{self, any, data_bytes, get, set_any, put, to_win, url_path};
use super::sysfw::{self, call1, call2, copy_block, int, later, make, prop, props, set_prop};
use super::*;

fn list() -> Id {
    send0(host_class("NSMutableArray"), sel!("array"))
}
fn f(p: *const ()) -> usize {
    p as usize
}
macro_rules! l {
    ($($n:literal => $f:expr),* $(,)?) => { &[$(($n, crate::macrt::arm::sig::note(file!(), stringify!($f), $f as *const () as usize))),*] };
}

// ---------------------------------------------------------------- menus, documents, toolbars

extern "sysv64" fn mn_set_items(o: Id, _s: Sel, a: Id) {
    send0(o, sel!("removeAllItems"));
    for i in array_items(a) {
        let m = send0(i, sel!("menu"));
        if m != 0 && m != o {
            send1(m, sel!("removeItem:"), i);
        }
        send1(o, sel!("addItem:"), i);
    }
}
extern "sysv64" fn mn_super(o: Id, _s: Sel) -> Id {
    prop(o, "supermenu")
}
extern "sysv64" fn mn_insert(o: Id, _s: Sel, t: Id, a: Sel, k: Id, at: i64) -> Id {
    let i = ar(send3(alloc_of("NSMenuItem"), sel!("initWithTitle:action:keyEquivalent:"), t, a, k));
    send2(o, sel!("insertItem:atIndex:"), i, at as usize);
    i
}
fn alloc_of(c: &str) -> Id {
    create_instance(host_class(c), 0)
}
static DOCUMENTS: Mutex<Id> = Mutex::new(0);
fn documents() -> Id {
    *DOCUMENTS.lock().unwrap_or_else(|e| e.into_inner())
}
/// The first document controller of a program is the shared one.
extern "sysv64" fn dc_shared(c: usize, _s: Sel) -> Id {
    if documents() == 0 {
        let o = send0(create_instance(c, 0), sel!("init"));
        let mut d = DOCUMENTS.lock().unwrap_or_else(|e| e.into_inner());
        if *d == 0 {
            *d = o;
        }
    }
    documents()
}
extern "sysv64" fn dc_init(o: Id, _s: Sel) -> Id {
    let mut d = DOCUMENTS.lock().unwrap_or_else(|e| e.into_inner());
    if *d == 0 {
        *d = retain(o);
    }
    o
}
fn docs(o: Id) -> Id {
    match get(o, "documents") {
        0 => {
            put(o, "documents", list());
            get(o, "documents")
        }
        a => a,
    }
}
extern "sysv64" fn dc_documents(o: Id, _s: Sel) -> Id {
    docs(o)
}
extern "sysv64" fn dc_add(o: Id, _s: Sel, d: Id) {
    send1(docs(o), sel!("addObject:"), d);
}
extern "sysv64" fn dc_remove(o: Id, _s: Sel, d: Id) {
    send1(docs(o), sel!("removeObjectIdenticalTo:"), d);
}
extern "sysv64" fn dc_current(o: Id, _s: Sel) -> Id {
    array_items(docs(o)).last().copied().unwrap_or(0)
}
/// First entry of CFBundleDocumentTypes: type name and class.
fn doc_types() -> Vec<(String, String, Vec<String>)> {
    let Some(p) = foundation::info_plist() else { return Vec::new() };
    let Some(a) = p.get("CFBundleDocumentTypes").and_then(|v| v.as_array()) else { return Vec::new() };
    a.iter()
        .filter_map(|v| v.as_dictionary())
        .map(|d| {
            let s = |k: &str| d.get(k).and_then(|v| v.as_string()).unwrap_or("").to_string();
            let list = |k: &str| d.get(k).and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|v| v.as_string().map(String::from)).collect::<Vec<_>>()).unwrap_or_default();
            let mut types = list("LSItemContentTypes");
            let name = types.first().cloned().unwrap_or_else(|| s("CFBundleTypeName"));
            types.extend(list("CFBundleTypeExtensions"));
            (name, s("NSDocumentClass"), types)
        })
        .collect()
}
extern "sysv64" fn dc_default_type(_o: Id, _s: Sel) -> Id {
    doc_types().first().map_or(0, |t| str_ar(&t.0))
}
extern "sysv64" fn dc_class(_o: Id, _s: Sel, t: Id) -> usize {
    let t = nsstr(t);
    let all = doc_types();
    let hit = all.iter().find(|d| d.0 == t || d.2.contains(&t)).or(all.iter().find(|d| !d.1.is_empty()));
    hit.map_or(0, |d| rt(|r| r.class_named(&d.1)))
}
extern "sysv64" fn dc_class_names(_o: Id, _s: Sel) -> Id {
    let mut v: Vec<String> = doc_types().into_iter().map(|d| d.1).filter(|n| !n.is_empty()).collect();
    v.dedup();
    sysfw::arr(&v.iter().map(|n| str_ar(n)).collect::<Vec<_>>())
}
/// The one controller of a program with document types; 0 for other programs.
pub fn document_controller() -> Id {
    let made = *DOCUMENTS.lock().unwrap_or_else(|e| e.into_inner());
    if made != 0 || doc_types().iter().all(|d| d.1.is_empty()) { made } else { documents() }
}
/// After the start: opens the files given on the command line, or an empty document.
pub fn launch_documents(delegate: Id) {
    let args = send0(send0(host_class("NSProcessInfo"), sel!("processInfo")), sel!("arguments"));
    let files: Vec<String> = array_items(args).into_iter().skip(1).map(nsstr).filter(|a| !a.starts_with('-') && std::path::Path::new(&to_win(a)).exists()).collect();
    let app = appkit::NSAPP.get();
    let can = |s: Sel| delegate != 0 && send1(delegate, sel!("respondsToSelector:"), s) & 0xFF != 0;
    let c = document_controller();
    if !files.is_empty() {
        let url = |f: &String| send1(host_class("NSURL"), sel!("fileURLWithPath:"), str_ar(f));
        if can(sel!("application:openURLs:")) {
            send2(delegate, sel!("application:openURLs:"), app, sysfw::arr(&files.iter().map(url).collect::<Vec<_>>()));
        } else if can(sel!("application:openFiles:")) {
            send2(delegate, sel!("application:openFiles:"), app, sysfw::arr(&files.iter().map(|f| str_ar(f)).collect::<Vec<_>>()));
        } else if can(sel!("application:openFile:")) {
            for f in &files {
                send2(delegate, sel!("application:openFile:"), app, str_ar(f));
            }
        } else if c != 0 {
            for f in &files {
                send3(c, sel!("openDocumentWithContentsOfURL:display:completionHandler:"), url(f), 1, 0);
            }
        }
        return;
    }
    if c == 0 || can(sel!("applicationShouldOpenUntitledFile:")) && send1(delegate, sel!("applicationShouldOpenUntitledFile:"), app) & 0xFF == 0 {
        return;
    }
    if can(sel!("applicationOpenUntitledFile:")) {
        send1(delegate, sel!("applicationOpenUntitledFile:"), app);
    } else {
        send2(c, sel!("openUntitledDocumentAndDisplay:error:"), 1, 0);
    }
}
fn show_document(o: Id, d: Id) {
    send1(o, sel!("addDocument:"), d);
    send0(d, sel!("makeWindowControllers"));
    send0(d, sel!("showWindows"));
}
extern "sysv64" fn dc_open_untitled(o: Id, _s: Sel, show: u64, err: *mut Id) -> Id {
    let t = send0(o, sel!("defaultType"));
    let d = send2(o, sel!("makeUntitledDocumentOfType:error:"), t, err as usize);
    if d == 0 {
        return 0;
    }
    if sysfw::on(show) {
        show_document(o, d);
    } else {
        send1(o, sel!("addDocument:"), d);
    }
    d
}
extern "sysv64" fn dc_make_untitled(o: Id, _s: Sel, t: Id, err: *mut Id) -> Id {
    let c = send1(o, sel!("documentClassForType:"), t);
    if c == 0 {
        return 0;
    }
    ar(send2(create_instance(c, 0), sel!("initWithType:error:"), t, err as usize))
}
extern "sysv64" fn dc_make_from(o: Id, _s: Sel, u: Id, t: Id, err: *mut Id) -> Id {
    let c = send1(o, sel!("documentClassForType:"), t);
    if c == 0 {
        return 0;
    }
    ar(send3(create_instance(c, 0), sel!("initWithContentsOfURL:ofType:error:"), u, t, err as usize))
}
extern "sysv64" fn dc_type_of(_o: Id, _s: Sel, u: Id, _e: *mut Id) -> Id {
    let p = url_path(u);
    str_ar(&uti::for_extension(p.rsplit('.').next().unwrap_or("")))
}
extern "sysv64" fn dc_open_url(o: Id, _s: Sel, u: Id, show: u64, done: usize) {
    let t = send2(o, sel!("typeForContentsOfURL:error:"), u, 0);
    let mut err: Id = 0;
    let d = send3(o, sel!("makeDocumentWithContentsOfURL:ofType:error:"), u, t, &raw mut err as usize);
    if d != 0 && sysfw::on(show) {
        show_document(o, d);
    }
    if done != 0 {
        // SAFETY: block (document, already open, error) of the guest.
        let g: extern "sysv64" fn(usize, Id, u8, Id) = unsafe { std::mem::transmute(*((done + 16) as *const usize)) };
        g(done, d, 0, err);
    }
}
extern "sysv64" fn dc_new(o: Id, _s: Sel, _x: Id) {
    send2(o, sel!("openUntitledDocumentAndDisplay:error:"), 1, 0);
}
extern "sysv64" fn dc_open(o: Id, _s: Sel, _x: Id) {
    let p = send0(host_class("NSOpenPanel"), sel!("openPanel"));
    if send0(p, sel!("runModal")) == 1 {
        for u in array_items(send0(p, sel!("URLs"))) {
            send3(o, sel!("openDocumentWithContentsOfURL:display:completionHandler:"), u, 1, 0);
        }
    }
}
extern "sysv64" fn do_init(o: Id, _s: Sel) -> Id {
    o
}
extern "sysv64" fn do_init_type(o: Id, _s: Sel, t: Id, _e: *mut Id) -> Id {
    let o = send0(o, sel!("init"));
    if o != 0 {
        send1(o, sel!("setFileType:"), t);
    }
    o
}
extern "sysv64" fn do_init_url(o: Id, _s: Sel, u: Id, t: Id, e: *mut Id) -> Id {
    let o = send0(o, sel!("init"));
    if o == 0 {
        return 0;
    }
    send1(o, sel!("setFileURL:"), u);
    send1(o, sel!("setFileType:"), t);
    if send3(o, sel!("readFromURL:ofType:error:"), u, t, e as usize) & 0xFF == 0 {
        release(o);
        return 0;
    }
    o
}
extern "sysv64" fn do_read_url(o: Id, _s: Sel, u: Id, t: Id, e: *mut Id) -> i8 {
    match std::fs::read(to_win(&url_path(u))) {
        Ok(b) => send3(o, sel!("readFromData:ofType:error:"), sysfw::data_ar(b), t, e as usize) as i8,
        Err(x) => {
            if !e.is_null() {
                // SAFETY: out-pointer of the guest.
                unsafe { *e = found2::make_error("NSCocoaErrorDomain", 260, &x.to_string()) };
            }
            0
        }
    }
}
fn controllers(o: Id) -> Id {
    match get(o, "windowControllers") {
        0 => {
            put(o, "windowControllers", list());
            get(o, "windowControllers")
        }
        a => a,
    }
}
extern "sysv64" fn do_controllers(o: Id, _s: Sel) -> Id {
    controllers(o)
}
extern "sysv64" fn do_add_controller(o: Id, _s: Sel, c: Id) {
    send1(controllers(o), sel!("addObject:"), c);
    send1(c, sel!("setDocument:"), o);
}
extern "sysv64" fn do_remove_controller(o: Id, _s: Sel, c: Id) {
    send1(controllers(o), sel!("removeObjectIdenticalTo:"), c);
}
extern "sysv64" fn do_make_controllers(o: Id, _s: Sel) {
    let n = send0(o, sel!("windowNibName"));
    if n != 0 {
        let c = ar(send2(alloc_of("NSWindowController"), sel!("initWithWindowNibName:owner:"), n, o));
        send1(o, sel!("addWindowController:"), c);
    }
}
extern "sysv64" fn do_show(o: Id, _s: Sel) {
    for c in array_items(controllers(o)) {
        send1(c, sel!("showWindow:"), o);
        send0(c, sel!("synchronizeWindowTitleWithDocumentName"));
    }
}
extern "sysv64" fn do_window(o: Id, _s: Sel) -> Id {
    array_items(controllers(o)).first().map_or(0, |&c| send0(c, sel!("window")))
}
extern "sysv64" fn do_name(o: Id, _s: Sel) -> Id {
    match get(o, "displayName") {
        0 => {
            let u = send0(o, sel!("fileURL"));
            if u != 0 { str_ar(url_path(u).rsplit('/').next().unwrap_or("")) } else { str_ar("Ohne Titel") }
        }
        n => n,
    }
}
extern "sysv64" fn do_set_name(o: Id, _s: Sel, n: Id) {
    put(o, "displayName", n)
}
extern "sysv64" fn do_undo(o: Id, _s: Sel) -> Id {
    if get(o, "undoManager") == 0 {
        put(o, "undoManager", make("NSUndoManager"));
    }
    get(o, "undoManager")
}
extern "sysv64" fn do_change(o: Id, _s: Sel, kind: u64) {
    let edited = !matches!(kind, 2 | 4); // cleared, read otherwise
    set_prop(o, "documentEdited", int(edited as i64));
    let w = do_window(o, 0);
    if w != 0 {
        send1(w, sel!("setDocumentEdited:"), edited as usize);
    }
}
extern "sysv64" fn do_edited(o: Id, _s: Sel) -> i8 {
    let p = prop(o, "documentEdited");
    (p != 0 && send0(p, sel!("boolValue")) & 0xFF != 0) as i8
}
extern "sysv64" fn do_close(o: Id, _s: Sel) {
    for c in array_items(controllers(o)) {
        send0(c, sel!("close"));
    }
    let d = documents();
    if d != 0 {
        send1(d, sel!("removeDocument:"), o);
    }
}
extern "sysv64" fn yes(_o: Id, _s: Sel) -> i8 {
    1
}
extern "sysv64" fn no(_o: Id, _s: Sel) -> i8 {
    0
}
extern "sysv64" fn nothing(_o: Id, _s: Sel) {}
extern "sysv64" fn nil(_o: Id, _s: Sel) -> Id {
    0
}

extern "sysv64" fn dock_tile(_o: Id, _s: Sel) -> Id {
    found2::shared("dockTile", || retain(make("NSDockTile")))
}
extern "sysv64" fn bar_add(o: Id, _s: Sel, c: Id) {
    let a = match get(o, "accessories") {
        0 => {
            put(o, "accessories", list());
            get(o, "accessories")
        }
        a => a,
    };
    send1(a, sel!("addObject:"), c);
}
extern "sysv64" fn bar_list(o: Id, _s: Sel) -> Id {
    match get(o, "accessories") {
        0 => sysfw::arr(&[]),
        a => a,
    }
}
extern "sysv64" fn no_panel(_c: usize, _s: Sel) -> Id {
    0
}

// ---------------------------------------------------------------- segmented control, tabs

fn per_segment(o: Id, what: &str, i: i64) -> &'static str {
    let _ = o;
    sysfw::leak(format!("segment:{what}:{i}"))
}
extern "sysv64" fn sg_set_tip(o: Id, _s: Sel, t: Id, i: i64) {
    set_prop(o, per_segment(o, "tip", i), t);
}
extern "sysv64" fn sg_tip(o: Id, _s: Sel, i: i64) -> Id {
    prop(o, per_segment(o, "tip", i))
}
extern "sysv64" fn sg_with_labels(c: usize, _s: Sel, labels: Id, mode: u64, target: Id, action: Sel) -> Id {
    let o = ar(send0(create_instance(c, 0), sel!("init")));
    let l = array_items(labels);
    send1(o, sel!("setSegmentCount:"), l.len());
    for (i, t) in l.into_iter().enumerate() {
        send2(o, sel!("setLabel:forSegment:"), t, i);
    }
    send1(o, sel!("setTrackingMode:"), mode as usize);
    send1(o, sel!("setTarget:"), target);
    send1(o, sel!("setAction:"), action);
    o
}
extern "sysv64" fn tab_index(o: Id, _s: Sel, id: Id) -> i64 {
    let v = array_items(send0(o, sel!("tabViewItems")));
    v.iter().position(|&i| foundation::objects_equal(send0(i, sel!("identifier")), id)).map_or(i64::MAX, |i| i as i64)
}
extern "sysv64" fn slider_make(c: usize, _s: Sel, v: f64, lo: f64, hi: f64, target: Id, action: Sel) -> Id {
    let o = ar(send0(create_instance(c, 0), sel!("init")));
    send_f64(o, sel!("setMinValue:"), lo);
    send_f64(o, sel!("setMaxValue:"), hi);
    send_f64(o, sel!("setDoubleValue:"), v);
    send1(o, sel!("setTarget:"), target);
    send1(o, sel!("setAction:"), action);
    o
}
fn send_f64(o: Id, s: Sel, v: f64) {
    let ir = imp_for(o, s);
    // SAFETY: setter that takes one number.
    let f: extern "sysv64" fn(Id, Sel, f64) = unsafe { std::mem::transmute(ir.imp) };
    f(ir.recv, s, v)
}

// ---------------------------------------------------------------- Foundation

fn base64(b: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    b.chunks(3)
        .flat_map(|c| {
            let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
            let mut o = [18, 12, 6, 0].map(|s| T[(n >> s & 63) as usize] as char);
            if c.len() < 3 {
                o[3] = '=';
            }
            if c.len() < 2 {
                o[2] = '=';
            }
            o
        })
        .collect()
}
fn unbase64(t: &[u8]) -> Option<Vec<u8>> {
    let (mut v, mut n, mut k) = (Vec::new(), 0u32, 0);
    for &c in t {
        let d = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            b'\r' | b'\n' | b' ' => continue,
            _ => return None,
        };
        n = n << 6 | d as u32;
        k += 1;
        if k == 4 {
            v.extend(&n.to_be_bytes()[1..]);
            (n, k) = (0, 0);
        }
    }
    match k {
        2 => v.push((n >> 4) as u8),
        3 => v.extend(&((n >> 2) as u16).to_be_bytes()),
        1 => return None,
        _ => {}
    }
    Some(v)
}
extern "sysv64" fn da_b64(o: Id, _s: Sel, _opt: u64) -> Id {
    str_ar(&base64(&data_bytes(o)))
}
extern "sysv64" fn da_b64_data(o: Id, _s: Sel, _opt: u64) -> Id {
    sysfw::data_ar(base64(&data_bytes(o)).into_bytes())
}
extern "sysv64" fn da_from_b64(o: Id, _s: Sel, t: Id, _opt: u64) -> Id {
    release(o);
    let b = if foundation::is_str(t) { nsstr(t).into_bytes() } else { data_bytes(t) };
    unbase64(&b).map_or(0, |v| retain(sysfw::data_ar(v)))
}
extern "sysv64" fn da_write_url(o: Id, _s: Sel, u: Id, _a: u64) -> i8 {
    std::fs::write(to_win(&url_path(u)), data_bytes(o)).is_ok() as i8
}
fn write_plist(o: Id, p: &str) -> i8 {
    found2::to_plist(o).is_some_and(|v| plist::to_file_xml(to_win(p), &v).is_ok()) as i8
}
extern "sysv64" fn pl_write(o: Id, _s: Sel, p: Id, _a: u64) -> i8 {
    write_plist(o, &nsstr(p))
}
extern "sysv64" fn pl_write_url(o: Id, _s: Sel, u: Id, _a: u64) -> i8 {
    write_plist(o, &url_path(u))
}
extern "sysv64" fn ar_from_file(_c: usize, _s: Sel, p: Id) -> Id {
    read_array(&nsstr(p))
}
extern "sysv64" fn ar_from_url(_c: usize, _s: Sel, u: Id) -> Id {
    read_array(&url_path(u))
}
fn read_array(p: &str) -> Id {
    match plist::Value::from_file(to_win(p)) {
        Ok(v @ plist::Value::Array(_)) => ar(foundation::plist_to_obj(&v)),
        _ => 0,
    }
}
extern "sysv64" fn ar_passing(o: Id, _s: Sel, _opt: u64, b: usize) -> Id {
    let set = send0(host_class("NSMutableIndexSet"), sel!("indexSet"));
    let mut stop = 0u8;
    for (i, x) in array_items(o).into_iter().enumerate() {
        // SAFETY: block (object, index, stop) -> BOOL of the guest.
        let g: extern "sysv64" fn(usize, Id, usize, *mut u8) -> u8 = unsafe { std::mem::transmute(*((b + 16) as *const usize)) };
        if g(b, x, i, &mut stop) != 0 {
            send1(set, sel!("addIndex:"), i);
        }
        if stop != 0 {
            break;
        }
    }
    set
}
/// Binary search; option 1<<10 asks for the place to insert.
extern "sysv64" fn ar_search(o: Id, _s: Sel, x: Id, at: u64, n: u64, opt: u64, cmp: usize) -> u64 {
    let v = array_items(o);
    let (a, e) = ((at as usize).min(v.len()), ((at + n) as usize).min(v.len()));
    let order = |y: Id| call2(cmp, y, x) as i64;
    let p = a + v[a..e].partition_point(|&y| if opt & (1 << 9) != 0 { order(y) <= 0 } else { order(y) < 0 });
    if opt & (1 << 10) != 0 {
        return p as u64;
    }
    let hit = if opt & (1 << 9) != 0 { p.wrapping_sub(1) } else { p };
    if hit < e && hit >= a && order(v[hit]) == 0 { hit as u64 } else { i64::MAX as u64 }
}
extern "sysv64" fn di_keys_for(o: Id, _s: Sel, v: Id) -> Id {
    sysfw::arr(&foundation::dict_entries(o).into_iter().filter(|e| foundation::objects_equal(e.1, v)).map(|e| e.0).collect::<Vec<_>>())
}
extern "sysv64" fn bu_preferred(_o: Id, _s: Sel) -> Id {
    let l = send0(host_class("NSLocale"), sel!("preferredLanguages"));
    let have: Vec<String> = array_items(send0(send0(host_class("NSBundle"), sel!("mainBundle")), sel!("localizations"))).into_iter().map(nsstr).collect();
    for p in array_items(l).into_iter().map(nsstr) {
        let short = p.split('-').next().unwrap_or("").to_string();
        if let Some(h) = have.iter().find(|h| **h == p || **h == short) {
            return sysfw::arr(&[str_ar(h)]);
        }
    }
    sysfw::arr(&[str_ar(have.iter().find(|h| *h != "Base").map_or("en", |h| h.as_str()))])
}
extern "sysv64" fn fm_url_for(o: Id, _s: Sel, dir: u64, domain: u64, _near: Id, create: u64, _e: *mut Id) -> Id {
    let v = array_items(send2(o, sel!("URLsForDirectory:inDomains:"), dir as usize, domain as usize));
    let Some(&u) = v.first() else { return 0 };
    if sysfw::on(create) {
        let _ = std::fs::create_dir_all(to_win(&url_path(u)));
    }
    u
}
extern "sysv64" fn bg_init(o: Id, _s: Sel, id: Id) -> Id {
    set_prop(o, "identifier", id);
    o
}
/// Runs once after the interval (and again, if it repeats).
extern "sysv64" fn bg_schedule(o: Id, _s: Sel, b: usize) {
    let t: f64 = {
        let n = prop(o, "interval");
        if n == 0 { 0.0 } else { foundation::num_of(n).map_or(0.0, |n| n.f()) }
    };
    let b = copy_block(b);
    retain(o);
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs_f64(t.clamp(5.0, 86_400.0)));
        later(move || {
            if prop(o, "stopped") == 0 {
                let done = sysfw::copy_block(0);
                call1(b, done);
            }
        });
    });
}
extern "sysv64" fn bg_stop(o: Id, _s: Sel) {
    set_prop(o, "stopped", int(1));
}
static PROVIDERS: Mutex<Vec<(String, usize)>> = Mutex::new(Vec::new());
extern "sysv64" fn er_set_provider(_c: usize, _s: Sel, d: Id, b: usize) {
    let d = nsstr(d);
    let b = copy_block(b);
    PROVIDERS.lock().unwrap_or_else(|e| e.into_inner()).push((d, b));
}
extern "sysv64" fn er_provider(_c: usize, _s: Sel, d: Id) -> usize {
    let d = nsstr(d);
    PROVIDERS.lock().unwrap_or_else(|e| e.into_inner()).iter().rev().find(|p| p.0 == d).map_or(0, |p| p.1)
}
extern "sysv64" fn ur_set_value(_o: Id, _s: Sel, _v: Id, _k: Id, _e: *mut Id) -> i8 {
    1
}
extern "sysv64" fn fo_user(_c: usize, _s: Sel, z: f64) -> Id {
    let ir = imp_for(host_class("NSFont"), sel!("monospacedSystemFontOfSize:weight:"));
    // SAFETY: class method (size, weight).
    let g: extern "sysv64" fn(Id, Sel, f64, f64) -> Id = unsafe { std::mem::transmute(ir.imp) };
    g(ir.recv, sel!("monospacedSystemFontOfSize:weight:"), if z <= 0.0 { 12.0 } else { z }, 0.0)
}
extern "sysv64" fn wc_load(o: Id, _s: Sel) {
    send0(o, sel!("window"));
}

extern "sysv64" fn cf_bundle() -> Id {
    send0(host_class("NSBundle"), sel!("mainBundle"))
}
extern "sysv64" fn cf_bundle_url(b: Id) -> Id {
    if b == 0 { 0 } else { retain(send0(b, sel!("bundleURL"))) }
}
extern "sysv64" fn cf_url_path(u: Id, _style: i64) -> Id {
    if u == 0 { 0 } else { retain(str_ar(&url_path(u))) }
}
/// Modifier keys held right now, in the order of the old Carbon flags.
extern "sysv64" fn key_flags() -> u32 {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetKeyState;
    // SAFETY: reads the state of single keys.
    let down = |k: i32| unsafe { GetKeyState(k) } < 0;
    [(0x11, 1 << 8), (0x10, 1 << 9), (0x12, 1 << 11)].into_iter().filter(|k| down(k.0)).map(|k| k.1).sum()
}
extern "sysv64" fn po_with(_c: usize, _s: Sel, n: i64) -> Id {
    let o = make("NSProgress");
    set_prop(o, "totalUnitCount", int(n));
    o
}
fn po_counts(o: Id) -> (f64, f64) {
    let n = |k| foundation::num_of(prop(o, k)).map_or(0.0, |n| n.f());
    (n("completedUnitCount"), n("totalUnitCount"))
}
extern "sysv64" fn po_part(o: Id, _s: Sel) -> f64 {
    let (a, b) = po_counts(o);
    if b > 0.0 { (a / b).clamp(0.0, 1.0) } else { 0.0 }
}
extern "sysv64" fn po_done(o: Id, _s: Sel) -> i8 {
    let (a, b) = po_counts(o);
    (b > 0.0 && a >= b) as i8
}
extern "sysv64" fn po_unknown(o: Id, _s: Sel) -> i8 {
    (po_counts(o).1 <= 0.0) as i8
}
extern "sysv64" fn po_cancel(o: Id, _s: Sel) {
    set_prop(o, "cancelled", foundation::num_ar(foundation::Num::B(true)));
    let b = prop(o, "cancellationHandler");
    if b != 0 {
        sysfw::call0(b as usize);
    }
}
extern "sysv64" fn po_of(o: Id, _s: Sel) -> Id {
    if get(o, "progress") == 0 {
        put(o, "progress", po_with(0, 0, 100));
    }
    get(o, "progress")
}
extern "sysv64" fn sy_any(c: usize, _s: Sel) -> Id {
    ar(create_instance(c, 0))
}
extern "sysv64" fn itself(o: Id, _s: Sel) -> Id {
    o
}
extern "sysv64" fn pr_format_list(c: usize, _s: Sel, fmt: Id, ap: *mut crate::macrt::shims::fmt::VaList) -> Id {
    // SAFETY: SysV va_list argument (pointer to the tag) that matches the format.
    unsafe { sysfw::predicate_va(c, fmt, &mut *ap) }
}
extern "sysv64" fn tz_names(_c: usize, _s: Sel) -> Id {
    let v: Vec<Id> = ["UTC", "GMT", "Europe/Berlin", "Europe/Vienna", "Europe/Zurich", "Europe/London", "Europe/Paris", "Europe/Madrid", "Europe/Rome", "Europe/Athens", "Europe/Istanbul",
        "Europe/Moscow", "America/New_York", "America/Chicago", "America/Denver", "America/Los_Angeles", "America/Sao_Paulo", "Asia/Dubai", "Asia/Kolkata", "Asia/Shanghai", "Asia/Tokyo",
        "Asia/Seoul", "Asia/Singapore", "Australia/Sydney", "Pacific/Auckland"].iter().map(|n| str_ar(n)).collect();
    sysfw::arr(&v)
}
pub fn symbol(name: &str) -> Option<usize> {
    Some(match name {
        "CFAllocatorGetDefault" => crate::macrt::arm::sig::note(file!(), stringify!(cf_allocator), cf_allocator as *const () as usize),
        "CFDataCreateMutable" => crate::macrt::arm::sig::note(file!(), stringify!(cf_data_new), cf_data_new as *const () as usize),
        "CFDataCreateMutableCopy" => crate::macrt::arm::sig::note(file!(), stringify!(cf_data_mcopy), cf_data_mcopy as *const () as usize),
        "CFDataCreateCopy" => crate::macrt::arm::sig::note(file!(), stringify!(cf_data_copy), cf_data_copy as *const () as usize),
        "CFDataSetLength" => crate::macrt::arm::sig::note(file!(), stringify!(cf_data_len), cf_data_len as *const () as usize),
        "CFDataIncreaseLength" => crate::macrt::arm::sig::note(file!(), stringify!(cf_data_more), cf_data_more as *const () as usize),
        "CFDataAppendBytes" => crate::macrt::arm::sig::note(file!(), stringify!(cf_data_append), cf_data_append as *const () as usize),
        "CFDataGetBytes" => crate::macrt::arm::sig::note(file!(), stringify!(cf_data_get), cf_data_get as *const () as usize),
        "CFNumberGetTypeID" => crate::macrt::arm::sig::note(file!(), stringify!(type_22), type_22 as *const () as usize),
        "CFArrayGetTypeID" => crate::macrt::arm::sig::note(file!(), stringify!(type_19), type_19 as *const () as usize),
        "CFDictionaryGetTypeID" => crate::macrt::arm::sig::note(file!(), stringify!(type_18), type_18 as *const () as usize),
        "CFDataGetTypeID" => crate::macrt::arm::sig::note(file!(), stringify!(type_20), type_20 as *const () as usize),
        "CFDateGetTypeID" => crate::macrt::arm::sig::note(file!(), stringify!(type_42), type_42 as *const () as usize),
        "CFURLGetTypeID" => crate::macrt::arm::sig::note(file!(), stringify!(type_29), type_29 as *const () as usize),
        "CFUUIDGetTypeID" => crate::macrt::arm::sig::note(file!(), stringify!(type_43), type_43 as *const () as usize),
        "CFSetGetTypeID" => crate::macrt::arm::sig::note(file!(), stringify!(type_17), type_17 as *const () as usize),
        "CFNumberIsFloatType" => crate::macrt::arm::sig::note(file!(), stringify!(cf_is_float), cf_is_float as *const () as usize),
        "CFPreferencesCopyKeyList" => crate::macrt::arm::sig::note(file!(), stringify!(cf_key_list), cf_key_list as *const () as usize),
        "CFPreferencesRemoveSuitePreferencesFromApp" | "CFPreferencesAddSuitePreferencesToApp" => crate::macrt::arm::sig::note(file!(), stringify!(nothing), nothing as *const () as usize),
        "NXGetLocalArchInfo" | "NXGetArchInfoFromCpuType" | "NXGetArchInfoFromName" => crate::macrt::arm::sig::note(file!(), stringify!(arch_info), arch_info as *const () as usize),
        "CFBundleGetMainBundle" => crate::macrt::arm::sig::note(file!(), stringify!(cf_bundle), cf_bundle as *const () as usize),
        "CFBundleCopyBundleURL" => crate::macrt::arm::sig::note(file!(), stringify!(cf_bundle_url), cf_bundle_url as *const () as usize),
        "CFURLCopyFileSystemPath" => crate::macrt::arm::sig::note(file!(), stringify!(cf_url_path), cf_url_path as *const () as usize),
        "GetCurrentKeyModifiers" | "GetCurrentEventKeyModifiers" => crate::macrt::arm::sig::note(file!(), stringify!(key_flags), key_flags as *const () as usize),
        _ => return None,
    })
}

pub fn reset() {
    *DOCUMENTS.lock().unwrap_or_else(|e| e.into_inner()) = 0;
    PROVIDERS.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

#[repr(C)]
struct ArchInfo(*const std::ffi::c_char, i32, i32, i32, *const std::ffi::c_char);
// SAFETY: constant strings.
unsafe impl Sync for ArchInfo {}
extern "sysv64" fn arch_info() -> *const ArchInfo {
    static I: ArchInfo = ArchInfo(c"x86_64".as_ptr(), 0x0100_0007, 3, 1, c"Intel x86-64".as_ptr());
    &I
}
extern "sysv64" fn cf_allocator() -> usize {
    0
}
extern "sysv64" fn cf_data_new(_a: usize, _n: i64) -> Id {
    found2::new_data(host_class("NSMutableData"), Vec::new())
}
extern "sysv64" fn cf_data_mcopy(_a: usize, _n: i64, d: Id) -> Id {
    found2::new_data(host_class("NSMutableData"), data_bytes(d))
}
extern "sysv64" fn cf_data_copy(_a: usize, d: Id) -> Id {
    found2::new_data(host_class("NSData"), data_bytes(d))
}
extern "sysv64" fn cf_data_len(d: Id, n: i64) {
    send1(d, sel!("setLength:"), n.max(0) as usize);
}
extern "sysv64" fn cf_data_more(d: Id, n: i64) {
    cf_data_len(d, data_bytes(d).len() as i64 + n)
}
extern "sysv64" fn cf_data_append(d: Id, p: usize, n: i64) {
    send2(d, sel!("appendBytes:length:"), p, n.max(0) as usize);
}
extern "sysv64" fn cf_data_get(d: Id, at: usize, n: usize, to: *mut u8) {
    let b = data_bytes(d);
    if let Some(s) = at.checked_add(n).and_then(|e| b.get(at..e)) {
        // SAFETY: the guest's buffer has room for `n` bytes.
        unsafe { std::ptr::copy_nonoverlapping(s.as_ptr(), to, n) };
    }
}
macro_rules! types {
    ($($f:ident $n:literal),*) => { $(extern "sysv64" fn $f() -> u64 { $n })* };
}
types!(type_17 17, type_18 18, type_19 19, type_20 20, type_22 22, type_29 29, type_42 42, type_43 43);
extern "sysv64" fn cf_is_float(n: Id) -> u8 {
    matches!(foundation::num_of(n), Some(foundation::Num::D(_))) as u8
}
extern "sysv64" fn cf_key_list(_app: Id, _user: Id, _host: Id) -> Id {
    let d = send0(send0(host_class("NSUserDefaults"), sel!("standardUserDefaults")), sel!("dictionaryRepresentation"));
    retain(send0(d, sel!("allKeys")))
}
extern "sysv64" fn ms_replace(o: Id, _s: Sel, at: usize, n: usize, t: Id) {
    let mut u: Vec<u16> = nsstr(o).encode_utf16().collect();
    let a = at.min(u.len());
    let b = a.saturating_add(n).min(u.len());
    u.splice(a..b, nsstr(t).encode_utf16());
    send1(o, sel!("setString:"), str_ar(&String::from_utf16_lossy(&u)));
}
extern "sysv64" fn s_fs_rep(o: Id, _s: Sel) -> usize {
    send0(o, sel!("UTF8String"))
}
extern "sysv64" fn cs_superset(o: Id, _s: Sel, other: Id) -> i8 {
    (0..0x11_0000u32).all(|c| super::found2::cf_member(other, c) == 0 || super::found2::cf_member(o, c) != 0) as i8
}
extern "sysv64" fn s_path_with(_c: usize, _s: Sel, l: Id) -> Id {
    let parts: Vec<String> = array_items(l).into_iter().map(nsstr).filter(|p| !p.is_empty()).collect();
    let mut t = String::new();
    for p in parts {
        if !t.is_empty() && !t.ends_with('/') && p != "/" {
            t.push('/');
        }
        t += if t.ends_with('/') { p.trim_start_matches('/') } else { &p };
    }
    str_ar(&t)
}
// ---------------------------------------------------------------- undo

#[derive(Clone, Copy)]
enum UndoStep {
    /// target, selector, retained object
    Send(Id, Sel, Id),
    /// target, copied block
    Block(Id, usize),
}
#[derive(Default, Clone)]
struct UndoGroup {
    steps: Vec<UndoStep>,
    name: String,
}
#[derive(Default)]
struct Undo {
    undo: Vec<UndoGroup>,
    redo: Vec<UndoGroup>,
    open: Vec<UndoGroup>,
    /// The outermost open group belongs to the current event.
    by_event: bool,
    off: usize,
    /// 1 while undoing, 2 while redoing
    mode: u8,
}
fn undo_state<R: Default>(o: Id, f: impl FnOnce(&mut Undo) -> R) -> R {
    if any(o, |_: &mut Undo| ()).is_none() {
        set_any(o, Undo::default());
    }
    any(o, f).unwrap_or_default()
}
fn undo_drop(g: Vec<UndoGroup>) {
    for s in g.into_iter().flat_map(|g| g.steps) {
        match s {
            UndoStep::Send(_, _, x) => release(x),
            UndoStep::Block(_, b) => release(b),
        }
    }
}
fn undo_add(o: Id, step: UndoStep) {
    let (gone, event) = undo_state(o, |u| {
        if u.off > 0 {
            return (vec![UndoGroup { steps: vec![step], ..Default::default() }], false);
        }
        let event = u.open.is_empty();
        if event {
            u.open.push(UndoGroup::default());
            u.by_event = true;
        }
        if let Some(g) = u.open.last_mut() {
            g.steps.push(step);
        }
        (if u.mode == 0 { std::mem::take(&mut u.redo) } else { Vec::new() }, event)
    });
    undo_drop(gone);
    if event && undo_state(o, |u| u.mode) == 0 {
        retain(o);
        later(move || {
            undo_close_event(o);
            release(o);
        });
    }
}
fn undo_close_event(o: Id) {
    if undo_state(o, |u| std::mem::take(&mut u.by_event)) {
        while undo_state(o, |u| !u.open.is_empty()) {
            undo_end(o, 0);
        }
    }
}
extern "sysv64" fn undo_begin(o: Id, _s: Sel) {
    undo_state(o, |u| u.open.push(UndoGroup::default()))
}
extern "sysv64" fn undo_end(o: Id, _s: Sel) {
    undo_state(o, |u| {
        let Some(g) = u.open.pop() else { return };
        if let Some(outer) = u.open.last_mut() {
            outer.steps.extend(g.steps);
            if outer.name.is_empty() {
                outer.name = g.name;
            }
        } else {
            u.by_event = false;
            if !g.steps.is_empty() {
                if u.mode == 1 { u.redo.push(g) } else { u.undo.push(g) }
            }
        }
    })
}
fn undo_run(o: Id, redo: bool) {
    undo_close_event(o);
    let Some(g) = undo_state(o, |u| {
        let g = if redo { u.redo.pop() } else { u.undo.pop() }?;
        u.mode = 1 + redo as u8;
        u.open.push(UndoGroup { name: g.name.clone(), ..Default::default() });
        Some(g)
    }) else {
        return;
    };
    let note = |n: &str| send2(send0(host_class("NSNotificationCenter"), sel!("defaultCenter")), sel!("postNotificationName:object:"), str_ar(n), o);
    note(if redo { "NSUndoManagerWillRedoChangeNotification" } else { "NSUndoManagerWillUndoChangeNotification" });
    for s in g.steps.iter().rev() {
        match *s {
            UndoStep::Send(t, s, x) => {
                send1(t, s, x);
            }
            UndoStep::Block(t, b) => {
                call1(b, t);
            }
        }
    }
    undo_drop(vec![g]);
    undo_end(o, 0);
    undo_state(o, |u| u.mode = 0);
    note(if redo { "NSUndoManagerDidRedoChangeNotification" } else { "NSUndoManagerDidUndoChangeNotification" });
}
extern "sysv64" fn undo_undo(o: Id, _s: Sel) {
    undo_run(o, false)
}
extern "sysv64" fn undo_redo(o: Id, _s: Sel) {
    undo_run(o, true)
}
extern "sysv64" fn undo_can(o: Id, _s: Sel) -> i8 {
    undo_state(o, |u| !u.undo.is_empty() || u.open.iter().any(|g| !g.steps.is_empty())) as i8
}
extern "sysv64" fn undo_can_redo(o: Id, _s: Sel) -> i8 {
    undo_state(o, |u| !u.redo.is_empty()) as i8
}
extern "sysv64" fn undo_undoing(o: Id, _s: Sel) -> i8 {
    undo_state(o, |u| u.mode == 1) as i8
}
extern "sysv64" fn undo_redoing(o: Id, _s: Sel) -> i8 {
    undo_state(o, |u| u.mode == 2) as i8
}
extern "sysv64" fn undo_register(o: Id, _s: Sel, target: Id, s: Sel, x: Id) {
    undo_add(o, UndoStep::Send(target, s, retain(x)))
}
extern "sysv64" fn undo_handler(o: Id, _s: Sel, target: Id, b: usize) {
    undo_add(o, UndoStep::Block(target, copy_block(b)))
}
extern "sysv64" fn undo_off(o: Id, _s: Sel) {
    undo_state(o, |u| u.off += 1)
}
extern "sysv64" fn undo_on(o: Id, _s: Sel) {
    undo_state(o, |u| u.off = u.off.saturating_sub(1))
}
extern "sysv64" fn undo_is_on(o: Id, _s: Sel) -> i8 {
    undo_state(o, |u| u.off == 0) as i8
}
extern "sysv64" fn undo_level(o: Id, _s: Sel) -> i64 {
    undo_state(o, |u| u.open.len()) as i64
}
extern "sysv64" fn undo_clear(o: Id, _s: Sel) {
    let g = undo_state(o, |u| {
        let mut g = std::mem::take(&mut u.undo);
        g.append(&mut u.redo);
        for x in &mut u.open {
            g.push(std::mem::take(x));
        }
        g
    });
    undo_drop(g)
}
extern "sysv64" fn undo_clear_target(o: Id, _s: Sel, t: Id) {
    let gone = undo_state(o, |u| {
        let mut gone = UndoGroup::default();
        for g in u.undo.iter_mut().chain(&mut u.redo).chain(&mut u.open) {
            g.steps.retain(|s| {
                let (UndoStep::Send(x, ..) | UndoStep::Block(x, _)) = *s;
                if x == t {
                    gone.steps.push(*s);
                }
                x != t
            });
        }
        u.undo.retain(|g| !g.steps.is_empty());
        u.redo.retain(|g| !g.steps.is_empty());
        gone
    });
    undo_drop(vec![gone])
}
extern "sysv64" fn undo_set_name(o: Id, _s: Sel, n: Id) {
    let n = if n == 0 { String::new() } else { nsstr(n) };
    undo_state(o, |u| {
        let g = if u.open.is_empty() { u.undo.last_mut() } else { u.open.last_mut() };
        if let Some(g) = g {
            g.name = n;
        }
    })
}
fn undo_name_of(o: Id, redo: bool) -> String {
    undo_state(o, |u| if redo { u.redo.last() } else { u.open.last().or(u.undo.last()) }.map(|g| g.name.clone()).unwrap_or_default())
}
extern "sysv64" fn undo_name(o: Id, _s: Sel) -> Id {
    str_ar(&undo_name_of(o, false))
}
extern "sysv64" fn undo_redo_name(o: Id, _s: Sel) -> Id {
    str_ar(&undo_name_of(o, true))
}
extern "sysv64" fn undo_title(o: Id, _s: Sel) -> Id {
    str_ar(format!("{} widerrufen", undo_name_of(o, false)).trim())
}
extern "sysv64" fn undo_redo_title(o: Id, _s: Sel) -> Id {
    str_ar(format!("{} wiederholen", undo_name_of(o, true)).trim())
}

// ---------------------------------------------------------------- file wrappers

extern "sysv64" fn fw_data(o: Id, _s: Sel, d: Id) -> Id {
    set_prop(o, "regularFileContents", d);
    o
}
extern "sysv64" fn fw_dir(o: Id, _s: Sel, d: Id) -> Id {
    let m = send1(host_class("NSMutableDictionary"), sel!("dictionaryWithDictionary:"), d);
    set_prop(o, "fileWrappers", m);
    for k in array_items(send0(d, sel!("allKeys"))) {
        send1(send1(d, sel!("objectForKey:"), k), sel!("setPreferredFilename:"), k);
    }
    o
}
extern "sysv64" fn fw_url(o: Id, _s: Sel, u: Id, _opt: u64, err: *mut Id) -> Id {
    let path = std::path::PathBuf::from(to_win(&url_path(u)));
    let name = send0(u, sel!("lastPathComponent"));
    if path.is_dir() {
        let m = list_dict();
        for e in std::fs::read_dir(&path).into_iter().flatten().flatten() {
            let n = str_ar(&e.file_name().to_string_lossy());
            let w = send3(make_raw("NSFileWrapper"), sel!("initWithURL:options:error:"), send1(u, sel!("URLByAppendingPathComponent:"), n), 0, 0);
            if w != 0 {
                send2(m, sel!("setObject:forKey:"), ar(w), n);
            }
        }
        set_prop(o, "fileWrappers", m);
    } else {
        let d = send3(host_class("NSData"), sel!("dataWithContentsOfURL:options:error:"), u, 0, err as usize);
        if d == 0 {
            release(o);
            return 0;
        }
        set_prop(o, "regularFileContents", d);
    }
    set_prop(o, "filename", name);
    set_prop(o, "preferredFilename", name);
    o
}
fn list_dict() -> Id {
    send0(host_class("NSMutableDictionary"), sel!("dictionary"))
}
fn make_raw(c: &str) -> Id {
    create_instance(host_class(c), 0)
}
extern "sysv64" fn fw_of_data(c: usize, _s: Sel, d: Id) -> Id {
    ar(fw_data(create_instance(c, 0), 0, d))
}
extern "sysv64" fn fw_of_url(c: usize, _s: Sel, u: Id) -> Id {
    let o = fw_url(create_instance(c, 0), 0, u, 0, std::ptr::null_mut());
    ar(if o == 0 { create_instance(c, 0) } else { o })
}
extern "sysv64" fn fw_is_dir(o: Id, _s: Sel) -> i8 {
    (prop(o, "fileWrappers") != 0) as i8
}
extern "sysv64" fn fw_is_file(o: Id, _s: Sel) -> i8 {
    (prop(o, "fileWrappers") == 0) as i8
}
extern "sysv64" fn fw_write(o: Id, _s: Sel, u: Id, opt: u64, _orig: Id, err: *mut Id) -> i8 {
    let all = prop(o, "fileWrappers");
    if all == 0 {
        let d = prop(o, "regularFileContents");
        let d = if d == 0 { send0(host_class("NSData"), sel!("data")) } else { d };
        return (send3(d, sel!("writeToURL:options:error:"), u, (opt & 1) as usize, err as usize) & 0xFF) as i8;
    }
    let _ = std::fs::create_dir_all(to_win(&url_path(u)));
    for k in array_items(send0(all, sel!("allKeys"))) {
        let to = send1(u, sel!("URLByAppendingPathComponent:"), k);
        if fw_write(send1(all, sel!("objectForKey:"), k), 0, to, opt, 0, err) == 0 {
            return 0;
        }
    }
    1
}
extern "sysv64" fn fw_add(o: Id, _s: Sel, w: Id) -> Id {
    let name = send0(w, sel!("preferredFilename"));
    if name != 0 {
        send2(prop(o, "fileWrappers"), sel!("setObject:forKey:"), w, name);
    }
    name
}
extern "sysv64" fn fw_remove(o: Id, _s: Sel, w: Id) {
    let all = prop(o, "fileWrappers");
    for k in array_items(send0(all, sel!("allKeys"))) {
        if send1(all, sel!("objectForKey:"), k) == w {
            send1(all, sel!("removeObjectForKey:"), k);
        }
    }
}
fn extend_undo(d: &mut Vec<ClassDef>) {
    use super::appkit::more::add;
    add(d, "NSUndoManager", "NSObject", &[], l! {
        "beginUndoGrouping" => undo_begin, "endUndoGrouping" => undo_end, "undo" => undo_undo, "undoNestedGroup" => undo_undo, "redo" => undo_redo, "canUndo" => undo_can, "canRedo" => undo_can_redo,
        "isUndoing" => undo_undoing, "isRedoing" => undo_redoing, "registerUndoWithTarget:selector:object:" => undo_register, "registerUndoWithTarget:handler:" => undo_handler,
        "disableUndoRegistration" => undo_off, "enableUndoRegistration" => undo_on, "isUndoRegistrationEnabled" => undo_is_on, "groupingLevel" => undo_level,
        "removeAllActions" => undo_clear, "removeAllActionsWithTarget:" => undo_clear_target, "setActionName:" => undo_set_name, "undoActionName" => undo_name, "redoActionName" => undo_redo_name,
        "undoMenuItemTitle" => undo_title, "redoMenuItemTitle" => undo_redo_title, "groupsByEvent" => yes,
    });
    props(d, "NSUndoManager", "NSObject", &[("levelsOfUndo", 'q'), ("runLoopModes", 'o')]);
    props(d, "NSFileWrapper", "NSObject", &[("filename preferredFilename fileAttributes regularFileContents fileWrappers", 'o')]);
    add(d, "NSFileWrapper", "NSObject", l! { "wmFileWithData:" => fw_of_data, "wmFileAtURL:" => fw_of_url }, l! {
        "initRegularFileWithContents:" => fw_data, "initDirectoryWithFileWrappers:" => fw_dir, "initWithURL:options:error:" => fw_url, "isDirectory" => fw_is_dir, "isRegularFile" => fw_is_file,
        "isSymbolicLink" => no, "writeToURL:options:originalContentsURL:error:" => fw_write, "addFileWrapper:" => fw_add, "removeFileWrapper:" => fw_remove,
    });
}

pub fn extend(d: &mut Vec<ClassDef>) {
    extend_undo(d);
    use super::appkit::more::add;
    add(d, "NSCharacterSet", "NSObject", &[], l! { "isSupersetOfSet:" => cs_superset });
    add(d, "NSString", "NSObject", l! { "pathWithComponents:" => s_path_with }, l! { "fileSystemRepresentation" => s_fs_rep });
    add(d, "NSMutableString", "NSString", &[], l! { "replaceCharactersInRange:withString:" => ms_replace });
    add(d, "NSBundle", "NSObject", &[], l! { "appStoreReceiptURL" => nil });
    add(d, "NSMenu", "NSObject", &[], l! {
        "setItemArray:" => mn_set_items, "supermenu" => mn_super, "insertItemWithTitle:action:keyEquivalent:atIndex:" => mn_insert, "cancelTrackingWithoutAnimation" => nothing,
    });
    add(d, "NSDocumentController", "NSObject", l! { "sharedDocumentController" => dc_shared }, l! {
        "init" => dc_init, "documents" => dc_documents, "addDocument:" => dc_add, "removeDocument:" => dc_remove, "currentDocument" => dc_current, "defaultType" => dc_default_type,
        "documentClassForType:" => dc_class, "documentClassNames" => dc_class_names, "openUntitledDocumentAndDisplay:error:" => dc_open_untitled, "newDocument:" => dc_new,
        "makeUntitledDocumentOfType:error:" => dc_make_untitled, "makeDocumentWithContentsOfURL:ofType:error:" => dc_make_from, "typeForContentsOfURL:error:" => dc_type_of,
        "openDocumentWithContentsOfURL:display:completionHandler:" => dc_open_url, "openDocument:" => dc_open, "recentDocumentURLs" => empty_array,
        "clearRecentDocuments:" => nothing, "noteNewRecentDocumentURL:" => nothing, "noteNewRecentDocument:" => nothing, "maximumRecentDocumentCount" => nil,
        "hasEditedDocuments" => no, "beginOpenPanelWithCompletionHandler:" => nothing,
    });
    props(d, "NSDocumentController", "NSObject", &[("autosavingDelay", 'f')]);
    add(d, "NSDocument", "NSObject", l! { "autosavesInPlace" => no, "preservesVersions" => no, "canConcurrentlyReadDocumentsOfType:" => no, "readableTypes" => empty_array, "writableTypes" => empty_array }, l! {
        "init" => do_init, "initWithType:error:" => do_init_type, "initWithContentsOfURL:ofType:error:" => do_init_url, "readFromURL:ofType:error:" => do_read_url,
        "writeToURL:ofType:error:" => super::docs::do_write_url, "windowControllers" => do_controllers, "addWindowController:" => do_add_controller, "removeWindowController:" => do_remove_controller,
        "makeWindowControllers" => do_make_controllers, "showWindows" => do_show, "windowForSheet" => do_window, "displayName" => do_name, "setDisplayName:" => do_set_name,
        "undoManager" => do_undo, "updateChangeCount:" => do_change, "isDocumentEdited" => do_edited, "hasUnautosavedChanges" => do_edited, "saveDocument:" => super::docs::do_save,
        "saveDocumentAs:" => super::docs::do_save_as, "close" => do_close, "windowNibName" => nil, "windowControllerDidLoadNib:" => nothing, "windowControllerWillLoadNib:" => nothing,
        "isInViewingMode" => no, "isDraft" => no, "isLocked" => no, "isEntireFileLoaded" => yes,
    });
    props(d, "NSDocument", "NSObject", &[("fileURL fileType fileModificationDate autosavedContentsFileURL lastComponentOfFileName printInfo", 'o'), ("hasUndoManager fileNameExtensionWasHiddenInLastRunSavePanel", 'b')]);
    add(d, "NSApplication", "NSResponder", &[], l! {
        "dockTile" => dock_tile, "disableRelaunchOnLogin" => nothing, "enableRelaunchOnLogin" => nothing, "registerForRemoteNotificationTypes:" => nothing, "registerForRemoteNotifications" => nothing,
        "unregisterForRemoteNotifications" => nothing, "registerUserInterfaceItemSearchHandler:" => nothing,
    });
    props(d, "NSApplication", "NSResponder", &[("servicesProvider dockMenu helpMenu touchBar", 'o'), ("automaticCustomizeTouchBarMenuItemEnabled", 'b')]);
    add(d, "NSDockTile", "NSObject", &[], l! { "display" => nothing });
    props(d, "NSDockTile", "NSObject", &[("badgeLabel contentView owner", 'o'), ("showsApplicationBadge", 'b')]);
    props(d, "NSToolbarItem", "NSObject", &[("menuFormRepresentation possibleLabels paletteLabel", 'o'), ("autovalidates bordered navigational", 'b'), ("visibilityPriority tag style", 'i')]);
    add(d, "NSToolbarItem", "NSObject", &[], l! { "target" => appkit::more::ti_target, "action" => appkit::more::ti_action });
    add(d, "NSSegmentedControl", "NSControl", &[], l! { "setImage:forSegment:" => appkit::more::sg_set_image, "imageForSegment:" => appkit::more::sg_image });
    props(d, "NSToolbarItemGroup", "NSToolbarItem", &[("subitems", 'o'), ("selectionMode controlRepresentation selectedIndex", 'i')]);
    add(d, "NSToolbar", "NSObject", &[], l! { "validateVisibleItems" => nothing, "runCustomizationPalette:" => nothing, "visibleItems" => tb_visible });
    props(d, "NSToolbar", "NSObject", &[("centeredItemIdentifier selectedItemIdentifier", 'o'), ("allowsExtensionItems visible", 'b')]);
    props(d, "NSTitlebarAccessoryViewController", "NSViewController", &[("layoutAttribute", 'i'), ("automaticallyAdjustsSize hidden", 'b'), ("fullScreenMinHeight", 'f')]);
    add(d, "NSWindow", "NSResponder", &[], l! {
        "addTitlebarAccessoryViewController:" => bar_add, "titlebarAccessoryViewControllers" => bar_list, "registerForDraggedTypes:" => nothing, "unregisterDraggedTypes" => nothing,
    });
    props(d, "NSWindow", "NSResponder", &[("excludedFromWindowsMenu documentEdited preventsApplicationTerminationWhenModal", 'b'), ("colorSpace appearance tab tabGroup subtitle representedURL representedFilename", 'o'), ("tabbingMode toolbarStyle titlebarSeparatorStyle", 'i')]);
    props(d, "NSView", "NSResponder", &[("canDrawConcurrently canDrawSubviewsIntoLayer", 'b'), ("appearance touchBar", 'o')]);
    props(d, "NSButton", "NSControl", &[("highlightsBy showsStateBy", 'i')]);
    props(d, "NSTextField", "NSControl", &[("allowsEditingTextAttributes allowsDefaultTighteningForTruncation automaticTextCompletionEnabled", 'b'), ("backgroundStyle", 'i')]);
    props(d, "NSPopUpButton", "NSButton", &[("preferredEdge", 'i')]);
    props(d, "NSImageView", "NSControl", &[("symbolConfiguration contentTintColor", 'o')]);
    props(d, "NSTabView", "NSView", &[("tabViewBorderType tabPosition", 'i')]);
    props(d, "NSResponder", "NSObject", &[("touchBar userActivity", 'o')]);
    props(d, "CALayer", "NSObject", &[("contentsFormat minificationFilter magnificationFilter", 'o'), ("minificationFilterBias", 'f')]);
    props(d, "CAShapeLayer", "CALayer", &[("fillRule", 'o')]);
    add(d, "NSWorkspace", "NSObject", &[], l! { "isVoiceOverEnabled" => no, "isSwitchControlEnabled" => no });
    add(d, "NSWindowController", "NSResponder", &[], l! { "loadWindow" => wc_load });
    add(d, "NSSegmentedControl", "NSControl", l! { "segmentedControlWithLabels:trackingMode:target:action:" => sg_with_labels }, l! {
        "setTag:forSegment:" => appkit::more::sg_set_tag, "tagForSegment:" => appkit::more::sg_tag, "setToolTip:forSegment:" => sg_set_tip, "toolTipForSegment:" => sg_tip,
    });
    add(d, "NSTabView", "NSView", &[], l! { "indexOfTabViewItemWithIdentifier:" => tab_index });
    add(d, "NSSlider", "NSControl", l! { "sliderWithValue:minValue:maxValue:target:action:" => slider_make }, &[]);
    for c in ["QLPreviewPanel", "NSFontPanel"] {
        add(d, c, "NSPanel", l! { "sharedPreviewPanel" => no_panel, "sharedPreviewPanelExists" => no_panel, "sharedFontPanelExists" => no_panel }, &[]);
    }
    add(d, "NSFont", "NSObject", l! { "userFontOfSize:" => fo_user, "userFixedPitchFontOfSize:" => fo_user }, &[]);

    add(d, "NSData", "NSObject", &[], l! {
        "base64EncodedStringWithOptions:" => da_b64, "base64EncodedDataWithOptions:" => da_b64_data, "initWithBase64EncodedString:options:" => da_from_b64,
        "initWithBase64EncodedData:options:" => da_from_b64, "writeToURL:atomically:" => da_write_url,
    });
    add(d, "NSArray", "NSObject", l! { "arrayWithContentsOfFile:" => ar_from_file, "arrayWithContentsOfURL:" => ar_from_url }, l! {
        "writeToFile:atomically:" => pl_write, "writeToURL:atomically:" => pl_write_url, "indexesOfObjectsWithOptions:passingTest:" => ar_passing,
        "indexOfObject:inSortedRange:options:usingComparator:" => ar_search,
    });
    add(d, "NSDictionary", "NSObject", &[], l! { "writeToFile:atomically:" => pl_write, "writeToURL:atomically:" => pl_write_url, "allKeysForObject:" => di_keys_for });
    add(d, "NSBundle", "NSObject", &[], l! { "preferredLocalizations" => bu_preferred });
    add(d, "NSFileManager", "NSObject", &[], l! { "URLForDirectory:inDomain:appropriateForURL:create:error:" => fm_url_for });
    props(d, "NSByteCountFormatter", "NSFormatter", &[("includesCount allowsNonnumericFormatting includesUnit includesActualByteCount adaptive zeroPadsFractionDigits", 'b'), ("allowedUnits countStyle formattingContext", 'i')]);
    props(d, "NSMeasurementFormatter", "NSFormatter", &[("locale", 'o')]);
    add(d, "NSBackgroundActivityScheduler", "NSObject", &[], l! { "initWithIdentifier:" => bg_init, "scheduleWithBlock:" => bg_schedule, "invalidate" => bg_stop, "shouldDefer" => no });
    props(d, "NSBackgroundActivityScheduler", "NSObject", &[("identifier", 'o'), ("repeats", 'b'), ("interval tolerance", 'f'), ("qualityOfService", 'i')]);
    add(d, "NSError", "NSObject", l! { "setUserInfoValueProviderForDomain:provider:" => er_set_provider, "userInfoValueProviderForDomain:" => er_provider }, &[]);
    add(d, "NSURL", "NSObject", &[], l! { "setResourceValue:forKey:error:" => ur_set_value });
    add(d, "UNNotificationAction", "NSObject", l! { "actionWithIdentifier:title:options:" => un_action }, &[]);
    add(d, "UNNotificationCategory", "NSObject", l! { "categoryWithIdentifier:actions:intentIdentifiers:options:" => un_action }, &[]);
    props(d, "LAContext", "NSObject", &[("interactionNotAllowed", 'b'), ("localizedFallbackTitle localizedCancelTitle localizedReason", 'o')]);
    props(d, "NSHTTPCookieStorage", "NSObject", &[("cookieAcceptPolicy", 'i')]);
    add(d, "NSHTTPCookieStorage", "NSObject", l! { "sharedHTTPCookieStorage" => ck_shared }, l! { "setCookie:" => ck_set, "deleteCookie:" => ck_delete, "cookies" => ck_all, "cookiesForURL:" => ck_for });
    add(d, "NSHTTPCookie", "NSObject", l! { "cookieWithProperties:" => ck_with }, l! { "initWithProperties:" => ck_init, "properties" => ck_props, "name" => ck_name, "value" => ck_value, "domain" => ck_domain, "path" => ck_path });
    props(d, "NSProgress", "NSObject", &[
        ("totalUnitCount completedUnitCount", 'i'),
        ("cancelled paused cancellable pausable finished", 'b'),
        ("localizedDescription localizedAdditionalDescription kind fileURL fileOperationKind cancellationHandler pausingHandler resumingHandler", 'o'),
    ]);
    add(d, "NSProgress", "NSObject", l! { "progressWithTotalUnitCount:" => po_with, "discreteProgressWithTotalUnitCount:" => po_with, "currentProgress" => nil }, l! {
        "fractionCompleted" => po_part, "isFinished" => po_done, "isIndeterminate" => po_unknown, "addChild:withPendingUnitCount:" => nothing,
        "becomeCurrentWithPendingUnitCount:" => nothing, "resignCurrent" => nothing, "publish" => nothing, "unpublish" => nothing, "cancel" => po_cancel,
    });
    add(d, "NSURLSessionTask", "NSObject", &[], l! { "progress" => po_of });
    props(d, "NSMetadataQuery", "NSObject", &[("delegate searchScopes predicate sortDescriptors valueListAttributes operationQueue searchItems", 'o'), ("notificationBatchingInterval", 'f')]);
    add(d, "NSMetadataQuery", "NSObject", &[], l! { "startQuery" => no, "stopQuery" => nothing, "disableUpdates" => nothing, "enableUpdates" => nothing, "results" => empty_array, "resultCount" => nil });
    add(d, "NSUbiquitousKeyValueStore", "NSObject", l! { "defaultStore" => nil }, &[]);
    add(d, "NSImageSymbolConfiguration", "NSObject", l! {
        "configurationWithPointSize:weight:" => sy_any, "configurationWithPointSize:weight:scale:" => sy_any, "configurationWithTextStyle:" => sy_any,
        "configurationWithTextStyle:scale:" => sy_any, "configurationWithScale:" => sy_any, "configurationWithHierarchicalColor:" => sy_any,
        "configurationWithPaletteColors:" => sy_any, "configurationPreferringMulticolor" => sy_any, "configurationPreferringMonochrome" => sy_any,
        "configurationPreferringHierarchical" => sy_any,
    }, l! { "configurationByApplyingConfiguration:" => itself });
    add(d, "NSKeyedUnarchiver", "NSCoder", l! { "setClass:forClassName:" => nothing }, l! { "setClass:forClassName:" => nothing });
    add(d, "NSTimeZone", "NSObject", l! { "knownTimeZoneNames" => tz_names }, &[]);
    props(d, "NSCache", "NSObject", &[("countLimit totalCostLimit", 'i'), ("evictsObjectsWithDiscardedContent", 'b')]);
    props(d, "NSControl", "NSView", &[("wraps truncatesLastVisibleLine scrollable", 'b')]);
    props(d, "NSTableColumn", "NSObject", &[("headerCell dataCell", 'o')]);
    props(d, "NSSegmentedControl", "NSControl", &[("segmentDistribution", 'i')]);
    props(d, "NSColorSpace", "NSObject", &[("localizedName", 'o')]);
    props(d, "SPUUpdater", "NSObject", &[("allowsAutomaticUpdates", 'b')]);
    add(d, "SPUUpdater", "NSObject", &[], l! { "clearFeedURLFromUserDefaults" => nil });
    add(d, "NSPredicate", "NSObject", l! { "predicateWithFormat:arguments:" => pr_format_list }, &[]);
}
extern "sysv64" fn empty_array(_o: Id, _s: Sel) -> Id {
    sysfw::arr(&[])
}
extern "sysv64" fn tb_visible(o: Id, _s: Sel) -> Id {
    send0(o, sel!("items"))
}
extern "sysv64" fn un_action(c: usize, _s: Sel, id: Id, _t: Id, _o: u64) -> Id {
    let o = ar(create_instance(c, 0));
    set_prop(o, "identifier", id);
    o
}
extern "sysv64" fn ck_shared(_c: usize, _s: Sel) -> Id {
    found2::shared("cookies", || retain(make("NSHTTPCookieStorage")))
}
fn ck_list(o: Id) -> Id {
    match get(o, "list") {
        0 => {
            put(o, "list", list());
            get(o, "list")
        }
        a => a,
    }
}
fn ck_prop(o: Id, k: &str) -> Id {
    let p = get(o, "properties");
    if p == 0 { 0 } else { send1(p, sel!("objectForKey:"), str_ar(k)) }
}
extern "sysv64" fn ck_set(o: Id, s: Sel, c: Id) {
    let same = |x: &Id| nsstr(ck_name(*x, s)) == nsstr(ck_name(c, s)) && nsstr(ck_domain(*x, s)) == nsstr(ck_domain(c, s));
    for x in array_items(ck_list(o)).into_iter().filter(same) {
        send1(ck_list(o), sel!("removeObjectIdenticalTo:"), x);
    }
    send1(ck_list(o), sel!("addObject:"), c);
}
extern "sysv64" fn ck_delete(o: Id, _s: Sel, c: Id) {
    send1(ck_list(o), sel!("removeObjectIdenticalTo:"), c);
}
extern "sysv64" fn ck_all(o: Id, _s: Sel) -> Id {
    ck_list(o)
}
extern "sysv64" fn ck_for(o: Id, s: Sel, u: Id) -> Id {
    let h = nsstr(send0(u, sel!("host")));
    sysfw::arr(&array_items(ck_list(o)).into_iter().filter(|&c| h.ends_with(nsstr(ck_domain(c, s)).trim_start_matches('.'))).collect::<Vec<_>>())
}
extern "sysv64" fn ck_init(o: Id, _s: Sel, p: Id) -> Id {
    put(o, "properties", p);
    o
}
extern "sysv64" fn ck_with(c: usize, s: Sel, p: Id) -> Id {
    ar(ck_init(create_instance(c, 0), s, p))
}
extern "sysv64" fn ck_props(o: Id, _s: Sel) -> Id {
    get(o, "properties")
}
extern "sysv64" fn ck_name(o: Id, _s: Sel) -> Id {
    ck_prop(o, "Name")
}
extern "sysv64" fn ck_value(o: Id, _s: Sel) -> Id {
    ck_prop(o, "Value")
}
extern "sysv64" fn ck_domain(o: Id, _s: Sel) -> Id {
    ck_prop(o, "Domain")
}
extern "sysv64" fn ck_path(o: Id, _s: Sel) -> Id {
    ck_prop(o, "Path")
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64_goes_both_ways() {
        for t in ["", "a", "ab", "abc", "Hallo Welt!"] {
            assert_eq!(super::unbase64(super::base64(t.as_bytes()).as_bytes()).unwrap(), t.as_bytes());
        }
        assert_eq!(super::base64(b"ab"), "YWI=");
    }
}
