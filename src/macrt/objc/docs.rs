//! Documents the way AppKit drives them (the chain of save methods a program may
//! override at any link), error sheets, and small parts editors ask for.

use super::foundation::{array_items, nsstr, str_ar};
use super::found2::{self, get, to_win, url_path};
use super::sysfw::{self, call1, props};
use super::*;

fn f(p: *const ()) -> usize {
    p as usize
}
macro_rules! l {
    ($($n:literal => $f:expr),* $(,)?) => { &[$(($n, crate::macrt::arm::sig::note(file!(), stringify!($f), $f as *const () as usize))),*] };
}
/// Message with any number of pointer-sized arguments.
macro_rules! say {
    ($o:expr, $s:literal $(, $a:expr)*) => {{
        let (o, s): (Id, Sel) = ($o, sel!($s));
        if o == 0 {
            0usize
        } else {
            let ir = imp_for(o, s);
            // SAFETY: the documented signature of the method, all arguments pointer-sized.
            let g: extern "sysv64" fn(Id, Sel $(, say!(@t $a))*) -> usize = unsafe { std::mem::transmute(ir.imp) };
            g(ir.recv, s $(, $a as usize)*)
        }
    }};
    (@t $a:expr) => { usize };
}

// ---------------------------------------------------------------- blocks made here

#[repr(C)]
struct HostBlock {
    isa: usize,
    flags: i32,
    reserved: i32,
    invoke: usize,
    desc: usize,
    run: Box<dyn Fn([usize; 4]) + Send + Sync>,
}
static DESC: [usize; 2] = [0, std::mem::size_of::<HostBlock>()];
extern "sysv64" fn hb_invoke(b: *const HostBlock, a: usize, b2: usize, c: usize, d: usize) {
    // SAFETY: a block made by `block`, never freed.
    unsafe { ((*b).run)([a, b2, c, d]) }
}
/// A block the guest may call, copy and keep. It is never freed: use it for rare things.
pub fn block(run: impl Fn([usize; 4]) + Send + Sync + 'static) -> usize {
    let b = HostBlock { isa: host_class("__NSGlobalBlock__"), flags: 1 << 28, reserved: 0, invoke: crate::macrt::arm::sig::note(file!(), stringify!(hb_invoke), hb_invoke as *const () as usize), desc: DESC.as_ptr() as usize, run: Box::new(run) };
    Box::into_raw(Box::new(b)) as usize
}

// ---------------------------------------------------------------- errors

fn alert(message: &str, info: &str, buttons: &[&str]) -> usize {
    let a = sysfw::make("NSAlert");
    send0(a, sel!("init"));
    send1(a, sel!("setMessageText:"), str_ar(message));
    send1(a, sel!("setInformativeText:"), str_ar(info));
    for b in buttons {
        send1(a, sel!("addButtonWithTitle:"), str_ar(b));
    }
    (send0(a, sel!("runModal")) as i64 - 1000).max(0) as usize
}
fn present(o: Id, e: Id) {
    if e == 0 {
        return;
    }
    let e = match send1(o, sel!("willPresentError:"), e) {
        0 => e,
        x => x,
    };
    // "the user cancelled" is not shown
    if nsstr(send0(e, sel!("domain"))) == "NSCocoaErrorDomain" && send0(e, sel!("code")) == 3072 {
        return;
    }
    let text = |s: Sel| if responds(e, s) { nsstr(send0(e, s)) } else { String::new() };
    alert(&text(sel!("localizedDescription")), &text(sel!("localizedRecoverySuggestion")), &["OK"]);
}
extern "sysv64" fn r_present(o: Id, _s: Sel, e: Id) -> i8 {
    present(o, e);
    0
}
extern "sysv64" fn r_present_modal(o: Id, _s: Sel, e: Id, _w: Id, del: Id, done: Sel, ctx: usize) {
    present(o, e);
    if del != 0 && done != 0 {
        let ir = imp_for(del, done);
        // SAFETY: (didRecover, contextInfo) as documented.
        let g: extern "sysv64" fn(Id, Sel, u8, usize) = unsafe { std::mem::transmute(ir.imp) };
        g(ir.recv, done, 0, ctx);
    }
}
extern "sysv64" fn r_will_present(_o: Id, _s: Sel, e: Id) -> Id {
    e
}

// ---------------------------------------------------------------- NSDocument

/// Tells `delegate` how something went: `-document:didX:contextInfo:`.
fn report(del: Id, done: Sel, doc: Id, ok: bool, ctx: usize) {
    if del != 0 && done != 0 {
        let ir = imp_for(del, done);
        // SAFETY: (document, flag, contextInfo) as documented.
        let g: extern "sysv64" fn(Id, Sel, Id, u8, usize) = unsafe { std::mem::transmute(ir.imp) };
        g(ir.recv, done, doc, ok as u8, ctx);
    }
}
fn edited(o: Id) -> bool {
    send0(o, sel!("isDocumentEdited")) & 0xFF != 0
}
fn save_to(o: Id, u: Id, t: Id, op: usize, del: Id, done: Sel, ctx: usize) {
    retain(del);
    let b = block(move |a| {
        if a[0] != 0 {
            present(o, a[0]);
        }
        report(del, done, o, a[0] == 0, ctx);
    });
    say!(o, "saveToURL:ofType:forSaveOperation:completionHandler:", u, t, op, b);
}
pub extern "sysv64" fn do_save(o: Id, _s: Sel, _x: Id) {
    say!(o, "saveDocumentWithDelegate:didSaveSelector:contextInfo:", 0, 0, 0);
}
pub extern "sysv64" fn do_save_as(o: Id, _s: Sel, _x: Id) {
    say!(o, "runModalSavePanelForSaveOperation:delegate:didSaveSelector:contextInfo:", 1, 0, 0, 0);
}
extern "sysv64" fn do_save_to_op(o: Id, _s: Sel, _x: Id) {
    say!(o, "runModalSavePanelForSaveOperation:delegate:didSaveSelector:contextInfo:", 2, 0, 0, 0);
}
extern "sysv64" fn do_save_with(o: Id, _s: Sel, del: Id, done: Sel, ctx: usize) {
    let u = send0(o, sel!("fileURL"));
    if u == 0 {
        say!(o, "runModalSavePanelForSaveOperation:delegate:didSaveSelector:contextInfo:", 1, del, done, ctx);
    } else {
        save_to(o, u, send0(o, sel!("fileType")), 0, del, done, ctx);
    }
}
extern "sysv64" fn do_run_panel(o: Id, _s: Sel, op: usize, del: Id, done: Sel, ctx: usize) {
    let p = send0(host_class("NSSavePanel"), sel!("savePanel"));
    let mut t = send0(o, sel!("fileType"));
    if t == 0 {
        t = send0(send0(host_class("NSDocumentController"), sel!("sharedDocumentController")), sel!("defaultType"));
    }
    let mut name = nsstr(send0(o, sel!("displayName")));
    let ext = nsstr(say!(o, "fileNameExtensionForType:saveOperation:", t, op));
    if !ext.is_empty() && !name.contains('.') {
        name = format!("{name}.{ext}");
    }
    send1(p, sel!("setNameFieldStringValue:"), str_ar(&name));
    if send1(o, sel!("prepareSavePanel:"), p) & 0xFF == 0 || send0(p, sel!("runModal")) != 1 {
        return report(del, done, o, false, ctx);
    }
    save_to(o, send0(p, sel!("URL")), t, op, del, done, ctx);
}
extern "sysv64" fn do_save_done(o: Id, _s: Sel, u: Id, t: Id, op: usize, b: usize) {
    let mut err: Id = 0;
    let ok = say!(o, "saveToURL:ofType:forSaveOperation:error:", u, t, op, &raw mut err) & 0xFF != 0;
    if !ok && err == 0 {
        err = found2::make_error("NSCocoaErrorDomain", 512, "Das Dokument konnte nicht gesichert werden.");
    }
    call1(b, if ok { 0 } else { err });
}
extern "sysv64" fn do_save_err(o: Id, _s: Sel, u: Id, t: Id, op: usize, err: *mut Id) -> i8 {
    if say!(o, "writeSafelyToURL:ofType:forSaveOperation:error:", u, t, op, err) & 0xFF == 0 {
        return 0;
    }
    // "save to" and autosaving elsewhere leave the document where it was
    if op != 2 && op != 3 {
        send1(o, sel!("setFileURL:"), u);
        send1(o, sel!("setFileType:"), t);
        send1(o, sel!("setFileModificationDate:"), send0(host_class("NSDate"), sel!("date")));
        send1(o, sel!("updateChangeCount:"), 2);
        for c in array_items(send0(o, sel!("windowControllers"))) {
            send0(c, sel!("synchronizeWindowTitleWithDocumentName"));
        }
    }
    1
}
extern "sysv64" fn do_write_safely(o: Id, _s: Sel, u: Id, t: Id, op: usize, err: *mut Id) -> i8 {
    say!(o, "writeToURL:ofType:forSaveOperation:originalContentsURL:error:", u, t, op, send0(o, sel!("fileURL")), err) as i8
}
extern "sysv64" fn do_write_op(o: Id, _s: Sel, u: Id, t: Id, _op: usize, _from: Id, err: *mut Id) -> i8 {
    send3(o, sel!("writeToURL:ofType:error:"), u, t, err as usize) as i8
}
pub extern "sysv64" fn do_write_url(o: Id, _s: Sel, u: Id, t: Id, err: *mut Id) -> i8 {
    let w = send2(o, sel!("fileWrapperOfType:error:"), t, err as usize);
    if w == 0 {
        return 0;
    }
    let ok = say!(w, "writeToURL:options:originalContentsURL:error:", u, 1, 0, err) & 0xFF != 0;
    if !ok && !err.is_null() {
        // SAFETY: out-pointer of the guest.
        unsafe {
            if *err == 0 {
                *err = found2::make_error("NSCocoaErrorDomain", 512, &format!("Die Datei „{}“ konnte nicht geschrieben werden.", to_win(&url_path(u)).display()));
            }
        }
    }
    ok as i8
}
extern "sysv64" fn do_wrapper(o: Id, _s: Sel, t: Id, err: *mut Id) -> Id {
    let d = send2(o, sel!("dataOfType:error:"), t, err as usize);
    if d == 0 {
        return 0;
    }
    ar(send1(create_instance(host_class("NSFileWrapper"), 0), sel!("initRegularFileWithContents:"), d))
}
extern "sysv64" fn do_no_data(_o: Id, _s: Sel, _t: Id, err: *mut Id) -> Id {
    sysfw::out(err, found2::make_error("NSCocoaErrorDomain", 3328, "Dieses Dokument kann nicht gesichert werden."));
    0
}
extern "sysv64" fn do_read_wrapper(o: Id, _s: Sel, w: Id, t: Id, err: *mut Id) -> i8 {
    send3(o, sel!("readFromData:ofType:error:"), send0(w, sel!("regularFileContents")), t, err as usize) as i8
}
extern "sysv64" fn do_no_read(_o: Id, _s: Sel, _d: Id, _t: Id, err: *mut Id) -> i8 {
    sysfw::out(err, found2::make_error("NSCocoaErrorDomain", 3328, "Dieses Dokument kann nicht gelesen werden."));
    0
}
extern "sysv64" fn do_revert_to(o: Id, _s: Sel, u: Id, t: Id, err: *mut Id) -> i8 {
    let ok = send3(o, sel!("readFromURL:ofType:error:"), u, t, err as usize) & 0xFF != 0;
    if ok {
        send1(o, sel!("updateChangeCount:"), 2);
    }
    ok as i8
}
extern "sysv64" fn do_revert(o: Id, _s: Sel, _x: Id) {
    let u = send0(o, sel!("fileURL"));
    if u == 0 {
        return;
    }
    let mut err: Id = 0;
    if send3(o, sel!("revertToContentsOfURL:ofType:error:"), u, send0(o, sel!("fileType")), &raw mut err as usize) & 0xFF == 0 {
        present(o, err);
    }
}
/// Asks about unsaved changes. True if the document may go.
fn may_close(o: Id) -> bool {
    if !edited(o) {
        return true;
    }
    let name = nsstr(send0(o, sel!("displayName")));
    match alert(&format!("Möchtest du die Änderungen am Dokument „{name}“ sichern?"), "Deine Änderungen gehen verloren, wenn du sie nicht sicherst.", &["Sichern", "Abbrechen", "Nicht sichern"]) {
        0 => {
            send1(o, sel!("saveDocument:"), 0);
            !edited(o)
        }
        2 => true,
        _ => false,
    }
}
extern "sysv64" fn do_can_close(o: Id, _s: Sel, del: Id, done: Sel, ctx: usize) {
    let ok = may_close(o);
    report(del, done, o, ok, ctx);
}
extern "sysv64" fn do_should_close(_o: Id, _s: Sel, doc: Id, ok: u8, _ctx: usize) {
    if ok != 0 {
        send0(doc, sel!("close"));
    }
}
/// The close button of a document window. True if the document took care of it.
pub fn close_window(w: Id) -> bool {
    let c = send0(w, sel!("windowController"));
    let doc = if c != 0 { send0(c, sel!("document")) } else { 0 };
    if doc == 0 || !is_kind(doc, "NSDocument") {
        return false;
    }
    say!(doc, "canCloseDocumentWithDelegate:shouldCloseSelector:contextInfo:", doc, sel!("wmDocument:shouldClose:contextInfo:"), 0);
    true
}
/// Before the program ends: every changed document is asked about. False to stay.
pub fn review_unsaved() -> bool {
    let c = gaps::document_controller();
    if c == 0 || appkit::test_mode() {
        return true;
    }
    array_items(send0(c, sel!("documents"))).into_iter().all(may_close)
}
extern "sysv64" fn do_activity(_o: Id, _s: Sel, _wait: u64, b: usize) {
    call1(b, block(|_| ()));
}
extern "sysv64" fn do_call(_o: Id, _s: Sel, b: usize) {
    call1(b, block(|_| ()));
}
extern "sysv64" fn do_ext(_o: Id, _s: Sel, t: Id, _op: usize) -> Id {
    let t = nsstr(t);
    str_ar(&uti::extension_of(&t).unwrap_or_default())
}
extern "sysv64" fn do_types(o: Id, _s: Sel, _op: usize) -> Id {
    send0(class_of(o), sel!("writableTypes"))
}

// ---------------------------------------------------------------- NSWindowController

fn wc_doc(o: Id) -> Id {
    appkit::extra::textkit::wk(o, "document")
}
extern "sysv64" fn wc_document(o: Id, _s: Sel) -> Id {
    wc_doc(o)
}
extern "sysv64" fn wc_set_document(o: Id, _s: Sel, d: Id) {
    appkit::extra::textkit::set_wk(o, "document", d);
    wc_sync(o, 0);
}
extern "sysv64" fn wc_title_for(_o: Id, _s: Sel, n: Id) -> Id {
    n
}
extern "sysv64" fn wc_sync(o: Id, _s: Sel) {
    let d = wc_doc(o);
    if d == 0 || send0(o, sel!("isWindowLoaded")) & 0xFF == 0 {
        return;
    }
    let w = send0(o, sel!("window"));
    if w != 0 {
        send1(w, sel!("setTitle:"), send1(o, sel!("windowTitleForDocumentDisplayName:"), send0(d, sel!("displayName"))));
        send1(w, sel!("setRepresentedURL:"), send0(d, sel!("fileURL")));
        send1(w, sel!("setDocumentEdited:"), edited(d) as usize);
    }
}
extern "sysv64" fn wc_loaded(o: Id, _s: Sel) -> i8 {
    (rt(|r| matches!(r.payload.get(&o), Some(Payload::WinController { window }) if *window != 0))) as i8
}
extern "sysv64" fn a_ordered_docs(_o: Id, _s: Sel) -> Id {
    match gaps::document_controller() {
        0 => sysfw::arr(&[]),
        c => send0(c, sel!("documents")),
    }
}

// ---------------------------------------------------------------- small things

extern "sysv64" fn nothing(_o: Id, _s: Sel) {}
extern "sysv64" fn nil(_o: Id, _s: Sel) -> Id {
    0
}
extern "sysv64" fn yes(_o: Id, _s: Sel) -> i8 {
    1
}
extern "sysv64" fn no(_o: Id, _s: Sel) -> i8 {
    0
}
extern "sysv64" fn two(_o: Id, _s: Sel) -> i64 {
    2
}
extern "sysv64" fn one(_o: Id, _s: Sel) -> i64 {
    1
}
extern "sysv64" fn zero_rect(_o: Id, _s: Sel) -> Rect {
    Rect::default()
}
extern "sysv64" fn same_size(_o: Id, _s: Sel, z: Size, _v: Id) -> Size {
    z
}
extern "sysv64" fn v_show_rect(o: Id, _s: Sel, r: Rect, _avoid: u64) {
    send_v_rect(o, sel!("setNeedsDisplayInRect:"), r);
}
extern "sysv64" fn vc_if_loaded(o: Id, _s: Sel) -> Id {
    if send0(o, sel!("isViewLoaded")) & 0xFF != 0 { send0(o, sel!("view")) } else { 0 }
}
extern "sysv64" fn pop_index_of(o: Id, _s: Sel, x: Id) -> i64 {
    let same = |i: &Id| {
        let r = send0(*i, sel!("representedObject"));
        r == x || r != 0 && x != 0 && send_bool1(r, sel!("isEqual:"), x)
    };
    array_items(send0(o, sel!("itemArray"))).iter().position(same).map_or(-1, |i| i as i64)
}
static ZOOM: Mutex<Option<HashMap<(Id, u8), f64>>> = Mutex::new(None);
fn zoom(o: Id, k: u8, default: f64) -> f64 {
    ZOOM.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(&(o, k)).copied()).unwrap_or(default)
}
fn set_zoom(o: Id, k: u8, v: f64) {
    ZOOM.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert((o, k), v);
}
pub fn forget(o: Id) {
    if let Some(m) = ZOOM.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        for k in 0..3 {
            m.remove(&(o, k));
        }
    }
}
extern "sysv64" fn sv_mag(o: Id, _s: Sel) -> f64 {
    zoom(o, 0, 1.0)
}
extern "sysv64" fn sv_set_mag(o: Id, _s: Sel, v: f64) {
    set_zoom(o, 0, v)
}
extern "sysv64" fn sv_min_mag(o: Id, _s: Sel) -> f64 {
    zoom(o, 1, 0.25)
}
extern "sysv64" fn sv_set_min_mag(o: Id, _s: Sel, v: f64) {
    set_zoom(o, 1, v)
}
extern "sysv64" fn sv_max_mag(o: Id, _s: Sel) -> f64 {
    zoom(o, 2, 4.0)
}
extern "sysv64" fn sv_set_max_mag(o: Id, _s: Sel, v: f64) {
    set_zoom(o, 2, v)
}
extern "sysv64" fn sv_scroller(o: Id, _s: Sel) -> Id {
    appkit::vread(o, |d| d.subviews.clone()).into_iter().find(|c| is_kind(*c, "NSScroller")).unwrap_or(0)
}
extern "sysv64" fn fo_fixed(o: Id, _s: Sel) -> i8 {
    appkit::font_spec(o).mono as i8
}
extern "sysv64" fn fo_advance(o: Id, _s: Sel, glyph: u16) -> Size {
    let mut w = Vec::new();
    appkit::extra::textkit::advances(&[glyph], appkit::font_spec(o), &mut w);
    Size { w: w.first().copied().unwrap_or(0.0) as f64, h: 0.0 }
}
extern "sysv64" fn da_of_url_opt(c: usize, _s: Sel, u: Id, opt: u64, err: *mut Id) -> Id {
    ar(send3(send0(c, sel!("alloc")), sel!("initWithContentsOfURL:options:error:"), u, opt as usize, err as usize))
}
extern "sysv64" fn da_of_file_opt(c: usize, _s: Sel, p: Id, opt: u64, err: *mut Id) -> Id {
    ar(send3(send0(c, sel!("alloc")), sel!("initWithContentsOfFile:options:error:"), p, opt as usize, err as usize))
}

// ---------------------------------------------------------------- C functions

extern "sysv64" fn host_uuid(out: *mut u8, _wait: usize) -> i32 {
    // a stable number for this user on this computer, not the machine's own id
    let seed = format!("{}\\{}", std::env::var("COMPUTERNAME").unwrap_or_default(), std::env::var("USERNAME").unwrap_or_default());
    let mut h = [0xcbf29ce484222325u64, 0x84222325cbf29ce4];
    for (i, b) in seed.bytes().enumerate() {
        h[i & 1] = (h[i & 1] ^ b as u64).wrapping_mul(0x100000001b3);
    }
    if !out.is_null() {
        // SAFETY: a uuid_t (16 bytes) of the guest.
        unsafe {
            std::ptr::copy_nonoverlapping(h.as_ptr() as *const u8, out, 16);
            *out.add(6) = *out.add(6) & 0x0F | 0x40;
            *out.add(8) = *out.add(8) & 0x3F | 0x80;
        }
    }
    0
}
#[repr(C)]
struct Passwd {
    name: usize,
    passwd: usize,
    uid: u32,
    gid: u32,
    change: i64,
    class: usize,
    gecos: usize,
    dir: usize,
    shell: usize,
    expire: i64,
}
extern "sysv64" fn getpwuid(_uid: u32) -> usize {
    static ONE: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *ONE.get_or_init(|| {
        let c = |s: String| std::ffi::CString::new(s).unwrap_or_default().into_raw() as usize;
        let name = std::env::var("USERNAME").unwrap_or_default();
        let home = std::env::var("USERPROFILE").unwrap_or_default().replace('\\', "/");
        let p = Passwd { name: c(name.clone()), passwd: c("*".into()), uid: 501, gid: 20, change: 0, class: c(String::new()), gecos: c(name), dir: c(home), shell: c("/bin/zsh".into()), expire: 0 };
        Box::into_raw(Box::new(p)) as usize
    })
}
extern "sysv64" fn zero() -> usize {
    0
}
extern "sysv64" fn t3_concat(a: sysc::Matrix, b: sysc::Matrix) -> sysc::Matrix {
    let mut m = [0.0; 16];
    for r in 0..4 {
        for c in 0..4 {
            m[r * 4 + c] = (0..4).map(|k| a.0[r * 4 + k] * b.0[k * 4 + c]).sum();
        }
    }
    sysc::Matrix(m)
}
pub fn symbol(name: &str) -> Option<usize> {
    Some(match name {
        "gethostuuid" => crate::macrt::arm::sig::note(file!(), stringify!(host_uuid), host_uuid as *const () as usize),
        "getpwuid" | "getpwnam" => crate::macrt::arm::sig::note(file!(), stringify!(getpwuid), getpwuid as *const () as usize),
        "AudioServicesPlaySystemSound" | "AudioServicesPlayAlertSound" => crate::macrt::arm::sig::note(file!(), stringify!(zero), zero as *const () as usize),
        "CATransform3DConcat" => crate::macrt::arm::sig::note(file!(), stringify!(t3_concat), t3_concat as *const () as usize),
        _ => return None,
    })
}

pub fn extend(d: &mut Vec<ClassDef>) {
    let add = appkit::more::add;
    for c in ["NSResponder", "NSDocument", "NSDocumentController"] {
        let sup = if c == "NSResponder" { "NSObject" } else if c == "NSDocument" { "NSObject" } else { "NSObject" };
        add(d, c, sup, &[], l! {
            "presentError:" => r_present, "presentError:modalForWindow:delegate:didPresentSelector:contextInfo:" => r_present_modal, "willPresentError:" => r_will_present,
        });
    }
    add(d, "NSResponder", "NSObject", &[], l! { "invalidateRestorableState" => nothing });
    add(d, "NSDocument", "NSObject", &[], l! {
        "saveDocumentTo:" => do_save_to_op, "saveDocumentWithDelegate:didSaveSelector:contextInfo:" => do_save_with,
        "runModalSavePanelForSaveOperation:delegate:didSaveSelector:contextInfo:" => do_run_panel,
        "saveToURL:ofType:forSaveOperation:completionHandler:" => do_save_done, "saveToURL:ofType:forSaveOperation:error:" => do_save_err,
        "writeSafelyToURL:ofType:forSaveOperation:error:" => do_write_safely, "writeToURL:ofType:forSaveOperation:originalContentsURL:error:" => do_write_op,
        "fileWrapperOfType:error:" => do_wrapper, "dataOfType:error:" => do_no_data, "readFromFileWrapper:ofType:error:" => do_read_wrapper,
        "readFromData:ofType:error:" => do_no_read, "revertToContentsOfURL:ofType:error:" => do_revert_to, "revertDocumentToSaved:" => do_revert,
        "canCloseDocumentWithDelegate:shouldCloseSelector:contextInfo:" => do_can_close, "wmDocument:shouldClose:contextInfo:" => do_should_close,
        "performActivityWithSynchronousWaiting:usingBlock:" => do_activity, "continueActivityUsingBlock:" => do_call,
        "continueAsynchronousWorkOnMainThreadUsingBlock:" => do_call, "performSynchronousFileAccessUsingBlock:" => do_call,
        "performAsynchronousFileAccessUsingBlock:" => do_call, "unblockUserInteraction" => nothing, "fileNameExtensionForType:saveOperation:" => do_ext,
        "writableTypesForSaveOperation:" => do_types, "prepareSavePanel:" => yes, "shouldRunSavePanelWithAccessoryView" => yes, "keepBackupFile" => no,
        "backupFileURL" => nil, "printDocument:" => nothing, "runPageLayout:" => nothing, "scheduleAutosaving" => nothing,
        "checkAutosavingSafetyAndReturnError:" => yes, "canAsynchronouslyWriteToURL:ofType:forSaveOperation:" => no, "invalidateRestorableState" => nothing,
        "fileNameExtensionWasHiddenInLastRunSavePanel" => no, "fileAccessController" => nil,
    });
    add(d, "NSWindowController", "NSResponder", &[], l! {
        "document" => wc_document, "setDocument:" => wc_set_document, "synchronizeWindowTitleWithDocumentName" => wc_sync,
        "windowTitleForDocumentDisplayName:" => wc_title_for, "isWindowLoaded" => wc_loaded, "setShouldCloseDocument:" => nothing, "shouldCloseDocument" => no,
    });
    add(d, "NSApplication", "NSResponder", &[], l! { "orderedDocuments" => a_ordered_docs, "registerServicesMenuSendTypes:returnTypes:" => nothing });
    props(d, "NSApplication", "NSResponder", &[("servicesMenu windowsMenu", 'o')]);
    add(d, "NSTouchBar", "NSObject", l! { "setAutomaticCustomizeTouchBarMenuItemEnabled:" => nothing, "isAutomaticCustomizeTouchBarMenuItemEnabled" => no }, &[]);
    add(d, "NSFileManager", "NSObject", &[], l! { "ubiquityIdentityToken" => nil, "URLForUbiquityContainerIdentifier:" => nil });
    add(d, "NSData", "NSObject", l! { "dataWithContentsOfURL:options:error:" => da_of_url_opt, "dataWithContentsOfFile:options:error:" => da_of_file_opt }, &[]);
    add(d, "NSPopUpButton", "NSButton", &[], l! { "indexOfItemWithRepresentedObject:" => pop_index_of });
    add(d, "NSView", "NSResponder", &[], l! {
        "convertSize:toView:" => same_size, "convertSize:fromView:" => same_size, "setNeedsDisplayInRect:avoidAdditionalLayout:" => v_show_rect,
    });
    add(d, "NSViewController", "NSResponder", &[], l! { "viewIfLoaded" => vc_if_loaded });
    add(d, "NSScrollView", "NSView", &[], l! {
        "magnification" => sv_mag, "setMagnification:" => sv_set_mag, "minMagnification" => sv_min_mag, "setMinMagnification:" => sv_set_min_mag,
        "maxMagnification" => sv_max_mag, "setMaxMagnification:" => sv_set_max_mag, "scrollerStyle" => one, "verticalScroller" => sv_scroller,
        "horizontalScroller" => nil, "hasHorizontalScroller" => no, "contentInsets" => zero_rect, "scrollerInsets" => zero_rect, "findBarPosition" => one,
    });
    props(d, "NSScrollView", "NSView", &[
        ("lineScroll pageScroll verticalLineScroll horizontalLineScroll verticalPageScroll horizontalPageScroll", 'f'),
        ("allowsMagnification usesPredominantAxisScrolling scrollsDynamically", 'b'),
    ]);
    add(d, "NSClipView", "NSView", &[], l! { "contentInsets" => zero_rect });
    props(d, "NSClipView", "NSView", &[("automaticallyAdjustsContentInsets copiesOnScroll", 'b')]);
    add(d, "NSFont", "NSObject", &[], l! { "isFixedPitch" => fo_fixed, "advancementForCGGlyph:" => fo_advance, "advancementForGlyph:" => fo_advance });
    add(d, "NSTextView", "NSText", &[], l! { "baseWritingDirection" => nil, "setAllowedWritingToolsResultOptions:" => nothing, "textLayoutManager" => nil, "textContentStorage" => nil });
    add(d, "NSTextContainer", "NSObject", &[], l! { "layoutOrientation" => nil });
    add(d, "NSGraphicsContext", "NSObject", l! { "currentContextDrawingToScreen" => yes }, l! {
        "compositingOperation" => two, "setCompositingOperation:" => nothing, "isDrawingToScreen" => yes,
    });
    let _ = get;
}
