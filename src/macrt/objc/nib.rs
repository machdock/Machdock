//! Interface files: compiled nibs (keyed archives) and storyboards.
//!
//! The archive describes views, menus, windows and controllers plus the connections
//! between them. Views keep the frames stored in the file (no Auto Layout solver).

use super::*;
use crate::macrt::objc::found2::{put, set_any};
use plist::{Dictionary, Value};
use std::path::{Path, PathBuf};

pub struct Loaded {
    /// `sceneController` of a storyboard scene.
    pub scene: Id,
    pub windows: Vec<Id>,
    /// Views without a superview.
    pub top: Vec<Id>,
}

struct Nib<'a> {
    objs: &'a [Value],
    made: HashMap<usize, Id>,
    cons: Vec<(Id, usize, usize, extra::Constraint)>,
    /// Creation order, for `awakeFromNib`.
    order: Vec<Id>,
    owner: Id,
    root: usize,
    externals: &'a [(String, Id)],
    /// Table with translations (`Main.strings`).
    table: String,
    dir: PathBuf,
    storyboard: Id,
}

fn class_by_name(n: &str) -> usize {
    rt(|r| r.class_named(n))
}
fn is_guest(cls: usize) -> bool {
    rt(|r| r.classes.get(&cls).is_some_and(|c| !c.host))
}

pub fn parse_nums(s: &str) -> Vec<f64> {
    s.split(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | 'e' | 'E' | '+')))
        .filter(|p| !p.is_empty())
        .filter_map(|p| p.parse().ok())
        .collect()
}

impl Nib<'_> {
    fn uid(v: Option<&Value>) -> Option<usize> {
        match v? {
            Value::Uid(u) => Some(u.get() as usize).filter(|&i| i != 0),
            _ => None,
        }
    }
    fn val(&self, d: &Dictionary, key: &str) -> Option<Value> {
        let v = d.get(key)?;
        match v {
            Value::Uid(u) => self.objs.get(u.get() as usize).filter(|_| u.get() != 0).cloned(),
            v => Some(v.clone()),
        }
    }
    fn dict(&self, i: usize) -> Option<&Dictionary> {
        self.objs.get(i)?.as_dictionary()
    }
    fn class_of(&self, d: &Dictionary) -> String {
        Self::uid(d.get("$class"))
            .and_then(|c| self.dict(c))
            .and_then(|c| c.get("$classname")?.as_string().map(String::from))
            .unwrap_or_default()
    }
    fn list(&self, d: &Dictionary, key: &str) -> Vec<usize> {
        if let Some(Value::Array(a)) = d.get(key) {
            return a.iter().map(|v| Self::uid(Some(v)).unwrap_or(0)).collect();
        }
        Self::uid(d.get(key)).map(|i| self.items(i)).unwrap_or_default()
    }
    fn items(&self, i: usize) -> Vec<usize> {
        self.dict(i)
            .and_then(|d| d.get("NS.objects")?.as_array())
            .map(|a| a.iter().map(|v| Self::uid(Some(v)).unwrap_or(0)).collect())
            .unwrap_or_default()
    }
    fn int(&self, d: &Dictionary, key: &str) -> i64 {
        match self.val(d, key) {
            Some(Value::Integer(i)) => i.as_signed().unwrap_or(i.as_unsigned().unwrap_or(0) as i64),
            Some(Value::Boolean(b)) => b as i64,
            Some(Value::Real(f)) => f as i64,
            _ => 0,
        }
    }
    fn float(&self, d: &Dictionary, key: &str) -> f64 {
        match self.val(d, key) {
            Some(Value::Real(f)) => f,
            Some(Value::Integer(i)) => i.as_signed().unwrap_or(0) as f64,
            _ => 0.0,
        }
    }
    fn flag(&self, d: &Dictionary, key: &str) -> bool {
        self.int(d, key) != 0
    }
    /// Text of a string value, translated when the app ships a matching language.
    fn text_of(&self, v: &Value) -> Option<String> {
        match v {
            Value::String(s) if s != "$null" => Some(s.clone()),
            Value::Dictionary(d) => {
                let s = self.val(d, "NS.string")?.into_string()?;
                let Some(Value::String(key)) = self.val(d, "NSKey") else { return Some(s) };
                Some(nsstr(send3(
                    send0(host_class("NSBundle"), sel!("mainBundle")),
                    sel!("localizedStringForKey:value:table:"),
                    str_ar(&key),
                    str_ar(&s),
                    str_ar(&self.table),
                )))
                .map(|t| if t == key { s } else { t })
            }
            _ => None,
        }
    }
    fn text(&self, d: &Dictionary, key: &str) -> String {
        self.val(d, key).and_then(|v| self.text_of(&v)).unwrap_or_default()
    }
    fn font(&self, d: &Dictionary) -> Option<FontSpec> {
        let Some(Value::Dictionary(f)) = self.val(d, "NSSupport") else { return None };
        let name = self.text(&f, "NSName").to_lowercase();
        let size = self.float(&f, "NSSize");
        Some(FontSpec {
            size: if size > 0.0 { size } else { 13.0 },
            bold: ["bold", "semibold", "heavy", "black", "emphasized"].iter().any(|b| name.contains(b)),
            mono: ["menlo", "monaco", "courier", "mono"].iter().any(|b| name.contains(b)),
        })
    }
    fn color(&self, d: &Dictionary, key: &str) -> Option<[f64; 4]> {
        match self.val(d, key) {
            Some(Value::Dictionary(c)) => self.color_value(&c, 0),
            _ => None,
        }
    }
    fn color_value(&self, c: &Dictionary, depth: u32) -> Option<[f64; 4]> {
        let name = self.text(c, "NSColorName");
        if !name.is_empty() && responds(host_class("NSColor"), sel_intern(name.as_bytes())) {
            return color_of(send0(host_class("NSColor"), sel_intern(name.as_bytes())));
        }
        let nums = |key: &str| match c.get(key) {
            Some(Value::Data(b)) => parse_nums(&String::from_utf8_lossy(b)),
            _ => Vec::new(),
        };
        match (nums("NSRGB").as_slice(), nums("NSWhite").as_slice()) {
            ([r, g, b, rest @ ..], _) => Some([*r, *g, *b, rest.first().copied().unwrap_or(1.0)]),
            (_, [w, rest @ ..]) => Some([*w, *w, *w, rest.first().copied().unwrap_or(1.0)]),
            _ if depth < 4 => match self.val(c, "NSColor") {
                Some(Value::Dictionary(n)) => self.color_value(&n, depth + 1),
                _ => None,
            },
            _ => None,
        }
    }
    fn rect(&self, d: &Dictionary) -> Rect {
        let n = parse_nums(&self.text(d, "NSFrame"));
        if let [x, y, w, h] = n[..] {
            return Rect { x, y, w, h };
        }
        match parse_nums(&self.text(d, "NSFrameSize"))[..] {
            [w, h] => Rect { x: 0.0, y: 0.0, w, h },
            _ => Rect::default(),
        }
    }

    // ------------------------------------------------------------ objects

    fn obj(&mut self, i: usize) -> Id {
        if i == 0 {
            return 0;
        }
        if i == self.root {
            return self.owner;
        }
        if let Some(&o) = self.made.get(&i) {
            return o;
        }
        let o = match self.objs.get(i) {
            Some(Value::String(s)) => str_ar(s),
            Some(Value::Dictionary(d)) => {
                let d = d.clone();
                self.build(i, &d)
            }
            Some(v) => foundation::plist_to_obj(v),
            None => 0,
        };
        self.made.entry(i).or_insert(o);
        o
    }
    fn obj_at(&mut self, d: &Dictionary, key: &str) -> Id {
        match Self::uid(d.get(key)) {
            Some(i) => self.obj(i),
            None => 0,
        }
    }

    /// Allocates the object; `fill` gives it its native state before `initWithCoder:`.
    fn alloc(&mut self, i: usize, d: &Dictionary, default: &str, fill: impl FnOnce(&mut Self, Id)) -> Id {
        let mut cls = 0;
        for key in ["NSClassName", "NSOriginalClassName"] {
            if cls == 0 {
                cls = class_by_name(&self.text(d, key));
            }
        }
        if cls == 0 || cls == class_by_name("NSWindowTemplate") {
            cls = host_class(default);
        }
        let o = ar(send0(cls, sel!("alloc")));
        self.made.insert(i, o);
        fill(self, o);
        if is_guest(cls) && guest_implements(o, sel!("initWithCoder:")) {
            let coder = ar(create_instance(host_class("NSKeyedUnarchiver"), 0));
            let n = send1(o, sel!("initWithCoder:"), coder);
            if n == 0 {
                fatal(&format!("„{}“ ließ sich nicht aus der Oberflächendatei erzeugen (initWithCoder: gab nil).", class_name(cls)));
            }
        }
        self.order.push(o);
        // created objects stay alive as long as the interface
        retain(o);
        o
    }

    fn build(&mut self, i: usize, d: &Dictionary) -> Id {
        let archived = self.class_of(d);
        let kind = if archived == "NSClassSwapper" { self.text(d, "NSOriginalClassName") } else { archived };
        match kind.as_str() {
            "NSNibExternalObjectPlaceholder" => {
                let id = self.text(d, "NSExternalObjectPlaceholderIdentifier");
                if id == "NSStoryboardPlaceholder" {
                    return self.storyboard;
                }
                self.externals.iter().find(|e| e.0 == id).map_or(0, |e| e.1)
            }
            "NSLocalizableString" => str_ar(&self.text_of(&Value::Dictionary(d.clone())).unwrap_or_default()),
            "NSCustomResource" | "NSImage" => {
                let name = self.text(d, "NSResourceName");
                if name.is_empty() { 0 } else { more::image_named(&name) }
            }
            "NSColor" => self.color_value(d, 0).map_or(0, new_color_ar),
            "NSFont" => {
                let mut w = Dictionary::new();
                w.insert("NSSupport".into(), Value::Dictionary(d.clone()));
                self.font(&w).map_or(0, new_font_ar)
            }
            "NSArray" | "NSMutableArray" | "NSSet" | "NSMutableSet" => {
                let v: Vec<Id> = self.items(i).into_iter().map(|x| self.obj(x)).filter(|&o| o != 0).collect();
                ar(foundation::new_array(&v))
            }
            "NSWindowTemplate" => self.window(i, d),
            "NSMenu" => self.menu(i, d),
            "NSMenuItem" => self.menu_item(i, d),
            "NSToolbar" => self.toolbar(i, d),
            k if k.ends_with("SegueTemplate") => {
                let o = self.alloc(i, d, "NSStoryboardSegueTemplate", |_, _| {});
                put(o, "identifier", str_ar(&self.text(d, "NSIdentifier")));
                put(o, "dest", str_ar(&self.text(d, "NSDestinationControllerIdentifier")));
                let a = self.obj_at(d, "NSAnchorView");
                put(o, "anchor", a);
                let a = self.obj_at(d, "NSContainerView");
                put(o, "container", a);
                let i = extra::SegueInfo { kind: k.to_string(), edge: self.int(d, "NSPreferredEdge") as u64, behavior: self.int(d, "NSPopoverBehavior") };
                set_any(o, i);
                o
            }
            "NSTabViewItem" => {
                let o = self.alloc(i, d, "NSTabViewItem", |_, _| {});
                for (key, name) in [("identifier", "NSIdentifier"), ("image", "NSImage"), ("view", "NSView")] {
                    let x = self.obj_at(d, name);
                    put(o, key, x);
                }
                let l = self.text(d, "NSLabel");
                if !l.is_empty() {
                    put(o, "label", str_ar(&l));
                }
                o
            }
            "NSTableColumn" => {
                let o = self.alloc(i, d, "NSTableColumn", |_, _| {});
                put(o, "identifier", str_ar(&self.text(d, "NSIdentifier")));
                let title = match self.val(d, "NSHeaderCell") {
                    Some(Value::Dictionary(h)) => self.text(&h, "NSContents"),
                    _ => String::new(),
                };
                let (w, hidden) = (self.float(d, "NSWidth"), self.flag(d, "NSHidden"));
                extra::col(o, |c| *c = extra::Col { w, title, hidden });
                o
            }
            "NSNib" => {
                let o = ar(create_instance(host_class("NSNib"), 0));
                let data = match self.val(d, "NSNibFileData") {
                    Some(Value::Data(b)) => b,
                    Some(Value::Dictionary(n)) => match self.val(&n, "NS.data") {
                        Some(Value::Data(b)) => b,
                        _ => Vec::new(),
                    },
                    _ => Vec::new(),
                };
                set_any(o, data);
                o
            }
            k if k.ends_with("ViewController") => self.view_controller(i, d),
            k if k.ends_with("WindowController") => {
                let o = self.alloc(i, d, "NSWindowController", |_, o| {
                    rt(|r| r.payload.insert(o, Payload::WinController { window: 0 }));
                });
                let w = self.obj_at(d, "IBWindowTemplate");
                if w != 0 {
                    send1(o, sel!("setWindow:"), w);
                    let vc = self.obj_at(d, "IBWindowTemplateContentViewController");
                    if vc != 0 {
                        send1(w, sel!("setContentViewController:"), vc);
                    }
                }
                o
            }
            "NSCustomObject" | "NSObject" => {
                let name = self.text(d, "NSClassName");
                if name == "FirstResponder" {
                    return 0;
                }
                if name == "NSApplication" {
                    let a = send0(host_class("NSApplication"), sel!("sharedApplication"));
                    self.made.insert(i, a);
                    let m = self.obj_at(d, "IBMainMenu");
                    if m != 0 {
                        send1(a, sel!("setMainMenu:"), m);
                    }
                    return a;
                }
                if matches!(name.as_str(), "NSFontManager" | "NSDocumentController") && class_by_name(&name) == 0 {
                    return 0;
                }
                let o = self.alloc(i, d, "NSObject", |_, _| {});
                send0(o, sel!("init"));
                o
            }
            "NSLayoutConstraint" => {
                let (a, b) = (self.obj_at(d, "NSFirstItem"), self.obj_at(d, "NSSecondItem"));
                let at = |k: &str| self.int(d, k);
                let (at_a, at_b, rel) = (at("NSFirstAttribute"), at("NSSecondAttribute"), at("NSRelation"));
                let mul = if d.contains_key("NSMultiplier") { self.float(d, "NSMultiplier") } else { 1.0 };
                let prio = if d.contains_key("NSPriority") { self.float(d, "NSPriority") } else { 1000.0 };
                let k = match ["NSConstantV2", "NSConstant"].into_iter().find(|k| d.contains_key(*k)) {
                    Some(k) => self.float(d, k),
                    // the standard distance: to the edge of the superview or to a neighbour
                    None if d.contains_key("NSSymbolicConstant") => if at_a == at_b { 20.0 } else { 8.0 },
                    None => 0.0,
                };
                let o = extra::loaded_constraint(a, at_a, rel, b, at_b, mul, k, prio as f32);
                let idx = |x: &str| Nib::uid(d.get(x)).unwrap_or(0);
                self.cons.push((o, idx("NSFirstItem"), idx("NSSecondItem"), extra::Constraint { a, at_a, b, at_b, rel, mul, c: k, prio: prio as f32, ..Default::default() }));
                let id = self.text(d, "NSLayoutIdentifier");
                if !id.is_empty() {
                    put(o, "identifier", str_ar(&id));
                }
                self.made.insert(i, o);
                retain(o);
                o
            }
            "NSSplitViewItem" => {
                let b = self.int(d, "NSSplitViewItemBehavior");
                let vc = self.obj_at(d, "NSSplitViewItemViewController");
                let o = self.alloc(i, d, "NSSplitViewItem", |_, _| {});
                crate::macrt::objc::sysfw::set_prop(o, "behavior", foundation::num_ar(foundation::Num::I(b)));
                if vc != 0 {
                    set_key(o, "viewController", vc);
                }
                o
            }
            _ if d.contains_key("NSvFlags") || d.contains_key("NSFrame") => self.view(i, d, &kind),
            _ => 0,
        }
    }

    fn view(&mut self, i: usize, d: &Dictionary, kind: &str) -> Id {
        let frame = self.rect(d);
        let flags = self.int(d, "NSvFlags") as u64;
        let cell = match self.val(d, "NSCell") {
            Some(Value::Dictionary(c)) => Some(c),
            _ => None,
        };
        let enabled = !d.contains_key("NSEnabled") || self.flag(d, "NSEnabled");
        // unknown view classes keep their place as plain views
        let default = if class_by_name(kind) != 0 { kind.to_string() } else { "NSView".into() };
        self.alloc(i, d, &default, |me, o| {
            let k = kind_for(o);
            if k == Kind::Split {
                for (key, name) in [("vertical", "NSIsVertical"), ("dividerStyle", "NSDividerStyle")] {
                    crate::macrt::objc::sysfw::set_prop(o, key, foundation::num_ar(foundation::Num::I(me.int(d, name).max(me.flag(d, name) as i64))));
                }
            }
            let mut v = new_view_data(k, frame);
            v.hidden = flags & 0x8000_0000 != 0;
            v.autoresize = flags & 0x3F;
            v.autoresizes_subviews = flags & 0x100 != 0;
            v.secure = is_kind(o, "NSSecureTextField");
            v.tag = me.int(d, "NSTag");
            v.enabled = enabled;
            if let Some(c) = &cell {
                me.cell(&mut v, c);
            }
            if k == Kind::Box {
                me.box_style(&mut v, d);
            }
            if k == Kind::Image {
                if let Some(c) = &cell {
                    v.image = retain(me.obj_at(c, "NSContents"));
                    v.state = me.int(c, "NSScale");
                }
            }
            if k == Kind::Progress {
                v.num = [me.float(d, "NSDoubleValue"), me.float(d, "NSMinValue"), me.float(d, "NSMaxValue"), 1.0];
            }
            if matches!(k, Kind::Text | Kind::TextView) {
                me.text_view(&mut v, d);
            }
            rt(|r| r.payload.insert(o, Payload::View(Box::new(v))));
            if k == Kind::Table {
                me.table_view(o, d);
            }
            if k == Kind::PopUp
                && let Some(c) = &cell
            {
                let m = me.obj_at(c, "NSMenu");
                let pull = me.flag(c, "NSPullDown");
                let sel_item = me.obj_at(c, "NSMenuItem");
                let items = mread(m, |m| m.items.clone());
                for &it in &items {
                    iwrite(it, |x| {
                        if sel_name(x.action) == "_popUpItemAction:" {
                            x.action = 0;
                            x.target = 0;
                        }
                    });
                }
                let at = items.iter().position(|&x| x == sel_item).map_or(0, |p| p as i64);
                retain(m);
                vwrite(o, |v| {
                    v.menu = m;
                    v.selected = if items.is_empty() { -1 } else { at };
                    v.pulls_down = pull;
                });
            }
            let subs = me.list(d, "NSSubviews");
            for s in subs {
                let c = me.obj(s);
                if c != 0 && is_view(c) {
                    add_subview(o, c);
                }
            }
            // a box names its content view separately; scroll and tab views likewise
            for key in ["NSContentView", "NSDocView"] {
                let c = me.obj_at(d, key);
                if c != 0 && is_view(c) && vread(c, |v| v.superview) == 0 {
                    add_subview(o, c);
                }
            }
            if is_kind(o, "NSTabView") {
                let items: Vec<Id> = me.list(d, "NSTabViewItems").into_iter().map(|x| me.obj(x)).filter(|&x| x != 0).collect();
                let plain = matches!(me.int(d, "NSTvFlags") & 7, 4..=6);
                extra::tab_view_ready(o, &items, plain);
            }
        })
    }

    fn text_view(&mut self, v: &mut ViewData, d: &Dictionary) {
        let sub = |me: &Self, d: &Dictionary, key: &str| match me.val(d, key) {
            Some(Value::Dictionary(x)) => x,
            _ => Dictionary::new(),
        };
        let store = sub(self, &sub(self, &sub(self, d, "NSTextContainer"), "NSLayoutManager"), "NSTextStorage");
        v.text = self.text(&store, "NSString");
        let mut f = Dictionary::new();
        let attrs = sub(self, &store, "NSAttributes");
        for (k, o) in self.list(&attrs, "NS.keys").into_iter().zip(self.list(&attrs, "NS.objects")) {
            if self.objs.get(k).and_then(|k| k.as_string()) == Some("NSFont")
                && let Some(x) = self.dict(o)
            {
                f.insert("NSSupport".into(), Value::Dictionary(x.clone()));
            }
        }
        v.font = self.font(&f);
        let flags = self.int(&sub(self, d, "NSSharedData"), "NSFlags");
        v.editable = flags & 2 != 0;
        v.selectable = true;
        v.bezeled = false;
    }

    fn table_view(&mut self, o: Id, d: &Dictionary) {
        let cols: Vec<Id> = self.list(d, "NSTableColumns").into_iter().map(|x| self.obj(x)).filter(|&x| x != 0).collect();
        let mut nibs = Vec::new();
        if let Some(Value::Dictionary(t)) = self.val(d, "NSTableViewArchivedReusableViewsKey") {
            for (k, v) in self.list(&t, "NS.keys").into_iter().zip(self.list(&t, "NS.objects")) {
                let key = self.objs.get(k).and_then(|k| k.as_string()).unwrap_or_default().to_string();
                nibs.push((key, retain(self.obj(v))));
            }
        }
        let (rh, gw, gh) = (self.float(d, "NSRowHeight"), self.float(d, "NSIntercellSpacingWidth"), self.float(d, "NSIntercellSpacingHeight"));
        let double = self.text(d, "NSDoubleAction");
        for &c in &cols {
            retain(c);
        }
        let fill = self.color(d, "NSBackgroundColor").filter(|c| c[3] > 0.0);
        extra::table(o, |t| {
            t.cols = cols;
            t.nibs = nibs;
            t.row_h = if rh > 0.0 { rh } else { 24.0 };
            t.gap = (gw, gh);
            t.double = if double.is_empty() { 0 } else { sel_intern(double.as_bytes()) };
        });
        vwrite(o, |v| v.fill = fill);
        let head = self.obj_at(d, "NSHeaderView");
        if head != 0 {
            put(head, "table", o);
        }
    }

    fn cell(&mut self, v: &mut ViewData, c: &Dictionary) {
        let f1 = self.int(c, "NSCellFlags") as u32;
        let f2 = self.int(c, "NSCellFlags2") as u32;
        v.enabled &= f1 & 0x2000_0000 == 0;
        v.font = self.font(c);
        v.alignment = ((f2 >> 26) & 7) as u64;
        if v.kind != Kind::Image {
            v.text = self.text(c, "NSContents");
        }
        v.text_color = match v.kind {
            Kind::TextField => self.color(c, "NSTextColor"),
            _ => self.color(c, "NSContentTintColor"),
        };
        match v.kind {
            Kind::TextField => {
                v.editable = f1 & 0x1000_0000 != 0;
                v.selectable = f1 & 0x0020_0000 != 0;
                v.bezeled = f1 & 0x0040_0000 != 0;
                v.bordered = f1 & 0x0080_0000 != 0;
                v.draws_bg = self.flag(c, "NSDrawsBackground");
                v.placeholder = self.text(c, "NSPlaceholderString");
            }
            Kind::Button => {
                let b1 = self.int(c, "NSButtonFlags") as u32;
                let b2 = self.int(c, "NSButtonFlags2") as u32;
                v.bordered = b1 & 0x0080_0000 != 0;
                v.bezel = ((b2 & 7) | ((b2 & 0x20) >> 2)) as u64;
                let aux = self.int(c, "NSAuxButtonType") as u64;
                let radio = match self.val(c, "NSAlternateImage") {
                    Some(Value::Dictionary(a)) => {
                        let n = self.text(&a, "NSImageName") + &self.text(&a, "NSResourceName");
                        n.contains("Radio")
                    }
                    _ => false,
                };
                v.btn_type = if radio { 4 } else { aux };
                v.state = (f1 & 0x8000_0000 != 0) as i64;
                v.key_equiv = self.text(c, "NSKeyEquivalent");
                v.image = retain(self.obj_at(c, "NSNormalImage"));
                if matches!(v.btn_type, 3 | 4) {
                    release(std::mem::take(&mut v.image));
                }
            }
            Kind::Slider | Kind::Stepper => {
                let inc = self.float(c, "NSIncrement");
                v.num = [self.float(c, "NSValue"), self.float(c, "NSMinValue"), self.float(c, "NSMaxValue"), if inc != 0.0 { inc } else { 1.0 }];
                v.ticks = self.int(c, "NSNumberOfTickMarks");
            }
            Kind::Segmented => {
                let segs = self.list(c, "NSSegmentImages");
                for (n, s) in segs.into_iter().enumerate() {
                    let Some(s) = self.dict(s).cloned() else { continue };
                    if self.flag(&s, "NSSegmentItemSelected") {
                        v.selected = n as i64;
                    }
                    let image = retain(self.obj_at(&s, "NSSegmentItemImage"));
                    v.segments.push(Segment {
                        label: self.text(&s, "NSSegmentItemLabel"),
                        width: self.float(&s, "NSSegmentItemWidth"),
                        tag: self.int(&s, "NSSegmentItemTag"),
                        image,
                    });
                }
            }
            _ => {}
        }
        // action and target of older nibs live in the cell
        let action = self.text(c, "NSAction");
        if !action.is_empty() {
            v.action = sel_intern(action.as_bytes());
        }
    }

    fn box_style(&mut self, v: &mut ViewData, d: &Dictionary) {
        v.box_type = self.int(d, "NSBoxType") as u64;
        let transparent = self.flag(d, "NSTransparent");
        v.fill = if v.box_type == 4 && !transparent { self.color(d, "NSFillColor2") } else { None };
        v.bordered = self.int(d, "NSBorderType") != 0 && !transparent;
        if self.int(d, "NSTitlePosition") != 0
            && let Some(Value::Dictionary(t)) = self.val(d, "NSTitleCell")
        {
            v.text = self.text(&t, "NSContents");
            v.font = self.font(&t);
        }
    }

    fn view_controller(&mut self, i: usize, d: &Dictionary) -> Id {
        let nib = self.text(d, "NSNibName");
        let kind = match self.class_of(d) {
            k if k == "NSClassSwapper" => self.text(d, "NSOriginalClassName"),
            k => k,
        };
        let kind = if class_by_name(&kind) != 0 { kind } else { "NSViewController".into() };
        let o = self.alloc(i, d, &kind, |me, o| {
            more::vc_set_nib(o, &me.dir, &nib);
            put(o, "storyboard", me.storyboard);
            let t = me.text(d, "NSTitle");
            if !t.is_empty() {
                put(o, "title", str_ar(&t));
            }
            if d.contains_key("NSSplitView") {
                let v = me.obj_at(d, "NSSplitView");
                set_key(o, "splitView", v);
            }
            if d.contains_key("NSTabView") {
                let v = me.obj_at(d, "NSTabView");
                put(o, "tabView", v);
                put(o, "tabStyle", foundation::num_ar(foundation::Num::I(me.int(d, "NSViewControllerTabStyle"))));
                put(o, "startTab", foundation::num_ar(foundation::Num::I(me.int(d, "NSSelectedTabViewItemIndex"))));
            }
        });
        // objects of this scene that the controller's view file refers to
        if let Some(t) = Self::uid(d.get("NSExternalObjectsTableForViewLoading")).and_then(|t| self.dict(t).cloned()) {
            let keys = self.list(&t, "NS.keys");
            let vals = self.list(&t, "NS.objects");
            let mut e = Vec::new();
            for (k, v) in keys.into_iter().zip(vals) {
                let key = self.objs.get(k).and_then(|k| k.as_string()).unwrap_or_default().to_string();
                e.push((str_ar(&key), self.obj(v)));
            }
            more::vc_set_externals(o, e);
        }
        o
    }

    fn window(&mut self, i: usize, d: &Dictionary) -> Id {
        let n = parse_nums(&self.text(d, "NSWindowRect"));
        let mut r = match n[..] {
            [x, y, w, h] => Rect { x, y, w, h },
            _ => Rect { x: 100.0, y: 100.0, w: 480.0, h: 270.0 },
        };
        let (sw, sh, _) = win::screen_rects();
        r.x = ((sw - r.w) / 2.0).max(0.0);
        r.y = ((sh - r.h) * 0.6).max(0.0);
        let style = if d.contains_key("NSWindowStyleMask") { self.int(d, "NSWindowStyleMask") as u64 } else { 15 };
        let cls_name = self.text(d, "NSWindowClass");
        let cls = match class_by_name(&cls_name) {
            0 => host_class("NSWindow"),
            c => c,
        };
        let o = send0(cls, sel!("alloc"));
        let o = more::w_init_content_msg(o, r, style);
        self.made.insert(i, o);
        self.order.push(o);
        send1(o, sel!("setTitle:"), str_ar(&self.text(d, "NSWindowTitle")));
        for key in ["NSWindowContentMinSize", "NSMinSize"] {
            if let [w, h] = parse_nums(&self.text(d, key))[..] {
                wwrite(o, |x| x.min_size = Size { w, h });
                break;
            }
        }
        let v = self.obj_at(d, "NSWindowView");
        if v != 0 {
            send1(o, sel!("setContentView:"), v);
        }
        let tb = self.obj_at(d, "NSViewClass");
        if tb != 0 && is_kind(tb, "NSToolbar") {
            send1(o, sel!("setToolbar:"), tb);
        }
        o
    }

    fn toolbar(&mut self, i: usize, d: &Dictionary) -> Id {
        let o = self.alloc(i, d, "NSToolbar", |_, _| {});
        let mut items = Vec::new();
        for x in self.list(d, "NSToolbarIBDefaultItems") {
            let Some(t) = self.dict(x).cloned() else { continue };
            let id = self.text(&t, "NSToolbarItemIdentifier");
            let item = match self.made.get(&x) {
                Some(&m) => m,
                None => {
                    let label = self.text(&t, "NSToolbarItemLabel");
                    let m = self.alloc(x, &t, "NSToolbarItem", |_, _| {});
                    put(m, "identifier", str_ar(&id));
                    put(m, "label", str_ar(&label));
                    let v = self.obj_at(&t, "NSToolbarItemView");
                    put(m, "view", v);
                    let img = self.obj_at(&t, "NSToolbarItemImage");
                    put(m, "image", img);
                    let a = self.text(&t, "NSToolbarItemAction");
                    if !a.is_empty() {
                        send1(m, sel!("setAction:"), sel_intern(a.as_bytes()));
                    }
                    m
                }
            };
            items.push(item);
        }
        put(o, "items", ar(foundation::new_array(&items)));
        o
    }

    fn menu(&mut self, i: usize, d: &Dictionary) -> Id {
        let title = self.text(d, "NSTitle");
        let o = self.alloc(i, d, "NSMenu", |_, o| {
            rt(|r| r.payload.insert(o, Payload::Menu(Box::new(MenuData { title, items: Vec::new() }))));
        });
        for x in self.list(d, "NSMenuItems") {
            let it = self.obj(x);
            if it != 0 {
                retain(it);
                mwrite(o, |m| m.items.push(it));
            }
        }
        if self.text(d, "NSName") == "_NSMainMenu" {
            send1(send0(host_class("NSApplication"), sel!("sharedApplication")), sel!("setMainMenu:"), o);
        }
        o
    }

    fn menu_item(&mut self, i: usize, d: &Dictionary) -> Id {
        let mut x = new_item_data();
        x.title = self.text(d, "NSTitle");
        x.separator = self.flag(d, "NSIsSeparator");
        x.key = self.text(d, "NSKeyEquiv");
        if !x.key.is_empty() {
            x.mods = self.int(d, "NSKeyEquivModMask") as u64;
        }
        x.tag = self.int(d, "NSTag");
        x.state = self.int(d, "NSState");
        x.enabled = !self.flag(d, "NSIsDisabled");
        x.hidden = self.flag(d, "NSIsHidden");
        let a = self.text(d, "NSAction");
        if !a.is_empty() && a != "submenuAction:" {
            x.action = sel_intern(a.as_bytes());
        }
        let o = self.alloc(i, d, "NSMenuItem", |_, o| {
            rt(|r| r.payload.insert(o, Payload::MenuItem(Box::new(x))));
        });
        let sub = self.obj_at(d, "NSSubmenu");
        if sub != 0 {
            retain(sub);
            iwrite(o, |x| x.submenu = sub);
        }
        o
    }

    // ------------------------------------------------------------ connections

    fn connect(&mut self, i: usize, scene: &mut Id) {
        let Some(d) = self.dict(i).cloned() else { return };
        match self.class_of(&d).as_str() {
            "NSNibOutletConnector" => {
                let label = self.text(&d, "NSLabel");
                let (s, t) = (self.obj_at(&d, "NSSource"), self.obj_at(&d, "NSDestination"));
                if label == "sceneController" {
                    *scene = t;
                } else if s != 0 && t != 0 {
                    set_key(s, &label, t);
                }
            }
            "NSNibControlConnector" => {
                let (s, t) = (self.obj_at(&d, "NSSource"), self.obj_at(&d, "NSDestination"));
                let a = sel_intern(self.text(&d, "NSLabel").as_bytes());
                if s != 0 {
                    send1(s, sel!("setTarget:"), t);
                    send1(s, sel!("setAction:"), a);
                }
            }
            "NSNibBindingConnector" => {
                let (s, t) = (self.obj_at(&d, "NSSource"), self.obj_at(&d, "NSDestination"));
                let opt = self.obj_at(&d, "NSOptions");
                crate::macrt::objc::kvc::bind(s, &self.text(&d, "NSBinding"), t, &self.text(&d, "NSKeyPath"), opt);
            }
            "NSIBUserDefinedRuntimeAttributesConnector" => {
                let o = self.obj_at(&d, "NSObject");
                let keys = self.list(&d, "NSKeyPaths");
                let vals = self.list(&d, "NSValues");
                for (k, v) in keys.into_iter().zip(vals) {
                    let key = self.objs.get(k).and_then(|k| k.as_string()).unwrap_or_default().to_string();
                    let v = self.obj(v);
                    set_key(o, &key, v);
                }
            }
            _ => {}
        }
    }
}

/// Key-value coding: setter, then instance variable.
pub fn set_key(o: Id, key: &str, v: Id) {
    if o == 0 || key.is_empty() {
        return;
    }
    if let Some((first, rest)) = key.split_once('.') {
        let g = sel_intern(first.as_bytes());
        if responds(o, g) {
            set_key(send0(o, g), rest, v);
        }
        return;
    }
    let mut c = key.chars();
    let cap: String = c.next().into_iter().flat_map(|f| f.to_uppercase()).chain(c).collect();
    let s = sel_intern(format!("set{cap}:").as_bytes());
    if responds(o, s) {
        // host setters take plain values for numbers
        let raw = if !guest_implements(o, s) && is_kind(v, "NSNumber") { send_i64_0(v, sel!("integerValue")) as usize } else { v };
        send1(o, s, raw);
        return;
    }
    if let Some(slot) = ivar(o, key).or_else(|| ivar(o, &format!("_{key}"))) {
        retain(v);
        // SAFETY: pointer-sized instance variable found in the class's own list.
        let old = unsafe { std::ptr::replace(slot, v) };
        release(old);
        return;
    }
    if std::env::var_os("MACHDOCK_MACRT_TRACE").is_some() {
        eprintln!("[nib] {} kennt „{key}“ nicht", class_name(class_of(o)));
    }
}

/// Object instance variable of a guest class.
fn ivar(o: Id, name: &str) -> Option<*mut Id> {
    let mut cls = class_of(o);
    while cls != 0 && is_guest(cls) {
        // SAFETY: class_t / class_ro_t / ivar_list_t of a registered guest class.
        unsafe {
            let ro = *((cls + 32) as *const usize) & !7;
            let list = if ro == 0 { 0 } else { *((ro + 48) as *const usize) };
            if list != 0 {
                let (size, n) = (*(list as *const u32) as usize, *((list + 4) as *const u32) as usize);
                for k in 0..n.min(10_000) {
                    let e = list + 8 + k * size;
                    let (off, nm, ty) = (*(e as *const usize), *((e + 8) as *const usize), *((e + 16) as *const usize));
                    if off == 0 || nm == 0 {
                        continue;
                    }
                    let is_obj = ty != 0 && *(ty as *const u8) == b'@';
                    if is_obj && std::ffi::CStr::from_ptr(nm as *const _).to_bytes() == name.as_bytes() {
                        return Some((o + *(off as *const u32) as usize) as *mut Id);
                    }
                }
            }
        }
        cls = rt(|r| r.classes.get(&cls).map_or(0, |c| c.sup));
    }
    None
}

/// `name.nib`: a file, or an old-style folder.
pub fn nib_file(dir: &Path, name: &str) -> Option<PathBuf> {
    let base = dir.join(format!("{}.nib", name.trim_end_matches(".nib")));
    [base.join("keyedobjects-101300.nib"), base.join("keyedobjects.nib"), base].into_iter().find(|p| p.is_file())
}

pub fn load(file: &Path, owner: Id, externals: &[(String, Id)], storyboard: Id, table: &str) -> Result<Loaded, String> {
    let shown = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let bytes = std::fs::read(file).map_err(|e| format!("„{shown}“ konnte nicht gelesen werden: {e}"))?;
    // `name.nib` can be a folder with the archive inside
    let mut dir = file.parent().unwrap_or(Path::new("."));
    if dir.extension().is_some_and(|e| e.eq_ignore_ascii_case("nib")) {
        dir = dir.parent().unwrap_or(dir);
    }
    load_bytes(&bytes, &shown, dir, owner, externals, storyboard, table)
}
pub fn load_bytes(bytes: &[u8], shown: &str, dir: &Path, owner: Id, externals: &[(String, Id)], storyboard: Id, table: &str) -> Result<Loaded, String> {
    let v = if bytes.starts_with(b"NIBArchive") {
        crate::macrt::objc::nibarc::convert(bytes).ok_or_else(|| format!("„{shown}“ ist beschädigt."))?
    } else {
        Value::from_reader(std::io::Cursor::new(bytes)).map_err(|e| format!("„{shown}“ ist beschädigt: {e}"))?
    };
    let top = v.as_dictionary().ok_or("Unbekanntes Nib-Format")?;
    let objs = top.get("$objects").and_then(|o| o.as_array()).ok_or("Unbekanntes Nib-Format")?;
    let root = top.get("$top").and_then(|t| Nib::uid(t.as_dictionary()?.get("IB.objectdata"))).ok_or("Unbekanntes Nib-Format")?;
    let mut n = Nib {
        objs,
        made: HashMap::new(),
        cons: Vec::new(),
        order: Vec::new(),
        owner,
        root: 0,
        externals,
        table: table.to_string(),
        dir: dir.to_path_buf(),
        storyboard,
    };
    let data = n.dict(root).cloned().ok_or("Unbekanntes Nib-Format")?;
    n.root = Nib::uid(data.get("NSRoot")).unwrap_or(0);
    for x in n.list(&data, "NSObjectsKeys") {
        n.obj(x);
    }
    let mut scene = 0;
    for c in n.list(&data, "NSConnections") {
        n.connect(c, &mut scene);
    }
    // panes of split view controllers in storyboards (their controllers are connected by now)
    for i in 0..n.objs.len() {
        let Some(d) = n.dict(i).filter(|d| d.contains_key("privateRelationshipSegueTrackingItems") && d.contains_key("NSSplitView")).cloned() else { continue };
        let Some(&o) = n.made.get(&i) else { continue };
        let l: Vec<Id> = n.list(&d, "privateRelationshipSegueTrackingItems").into_iter().map(|x| n.obj(x)).collect();
        send1(o, sel!("setSplitViewItems:"), ar(foundation::new_array(&l)));
    }
    let visible: Vec<usize> = n.list(&data, "NSVisibleWindows");
    let mut windows = Vec::new();
    for w in visible {
        let o = n.obj(w);
        if o != 0 {
            windows.push(o);
        }
    }
    let mut cons = Vec::new();
    for (o, i, j, mut c) in std::mem::take(&mut n.cons) {
        // a view that was still being made when its constraints were read
        c.a = if c.a == 0 { n.made.get(&i).copied().unwrap_or(0) } else { c.a };
        c.b = if c.b == 0 { n.made.get(&j).copied().unwrap_or(0) } else { c.b };
        extra::join(o, c.a, c.b);
        cons.push(c);
    }
    springs::from_constraints(&cons);
    let tops: Vec<Id> = n.order.iter().copied().filter(|&v| is_view(v) && vread(v, |d| d.superview == 0)).collect();
    tops.into_iter().for_each(extra::make_room);
    let mut awake = n.order.clone();
    if owner != 0 {
        awake.push(owner);
    }
    for o in awake {
        if guest_implements(o, sel!("awakeFromNib")) {
            send0(o, sel!("awakeFromNib"));
        }
    }
    let top = n.order.iter().copied().filter(|&v| is_view(v) && vread(v, |d| d.superview == 0 && d.window == 0)).collect();
    Ok(Loaded { scene, windows, top })
}
