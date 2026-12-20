//! NSOutlineView on top of the table: the visible items are the rows of the table.

use super::*;
use std::collections::HashSet;

#[derive(Default)]
pub struct Outline {
    /// Item, depth, can be opened, parent.
    pub rows: Vec<(Id, i64, bool, Id)>,
    open: HashSet<Id>,
    pub indent: Option<f64>,
}

fn outline<R: Default>(o: Id, f: impl FnOnce(&mut Outline) -> R) -> R {
    table(o, |t| t.outline.as_mut().map(|x| f(x)).unwrap_or_default())
}
pub fn is(o: Id) -> bool {
    table(o, |t| t.outline.is_some())
}
/// Every outline view gets its state with the first message.
fn ensure(o: Id) {
    table(o, |t| {
        t.outline.get_or_insert_default();
    });
}
fn children(src: Id, o: Id, item: Id) -> i64 {
    if responds(src, sel!("outlineView:numberOfChildrenOfItem:")) { send2(src, sel!("outlineView:numberOfChildrenOfItem:"), o, item) as i64 } else { 0 }
}
fn collect(src: Id, o: Id, item: Id, depth: i64, out: &mut Vec<(Id, i64, bool, Id)>) {
    for i in 0..children(src, o, item).clamp(0, 3000) {
        let c = send3(src, sel!("outlineView:child:ofItem:"), o, i as usize, item);
        if c == 0 || out.len() > 5000 {
            return;
        }
        let more = send2(src, sel!("outlineView:isItemExpandable:"), o, c) & 0xFF != 0;
        out.push((c, depth, more, item));
        if more && depth < 60 && outline(o, |x| x.open.contains(&c)) {
            collect(src, o, c, depth + 1, out);
        }
    }
}
/// Asks the data source again; returns the number of rows.
pub fn rows(o: Id, src: Id) -> i64 {
    let mut v = Vec::new();
    if src != 0 {
        collect(src, o, 0, 0, &mut v);
    }
    for r in &v {
        retain(r.0);
    }
    let n = v.len() as i64;
    let old = outline(o, |x| std::mem::replace(&mut x.rows, v));
    for r in old {
        super::super::super::autorelease(r.0);
    }
    n
}
pub fn item(o: Id, row: i64) -> Id {
    outline(o, |x| x.rows.get(row.max(0) as usize).filter(|_| row >= 0).map_or(0, |r| r.0))
}
pub fn level(o: Id, row: i64) -> i64 {
    outline(o, |x| x.rows.get(row.max(0) as usize).map_or(0, |r| r.1))
}
pub fn indent(o: Id, row: i64) -> f64 {
    let (step, l, any) = outline(o, |x| (x.indent.unwrap_or(16.0), x.rows.get(row as usize).map_or(0, |r| r.1), x.rows.iter().any(|r| r.2)));
    step * l as f64 + if any { 16.0 } else { 0.0 }
}
/// ▸ or ▾ in front of rows that can be opened.
pub fn arrow(o: Id, row: i64) -> Option<&'static str> {
    outline(o, |x| x.rows.get(row as usize).filter(|r| r.2).map(|r| if x.open.contains(&r.0) { "▾" } else { "▸" }))
}
pub fn is_group(o: Id, del: Id, row: i64) -> bool {
    responds(del, sel!("outlineView:isGroupItem:")) && send2(del, sel!("outlineView:isGroupItem:"), o, item(o, row)) & 0xFF != 0
}
/// A click on the arrow opens or closes the row.
pub fn click(o: Id, row: i64, x: f64) -> bool {
    if row < 0 || arrow(o, row).is_none() || x > indent(o, row) {
        return false;
    }
    let i = item(o, row);
    set_open(o, i, !outline(o, |x| x.open.contains(&i)), false);
    true
}
fn set_open(o: Id, i: Id, open: bool, deep: bool) {
    ensure(o);
    if i == 0 && deep {
        for r in outline(o, |x| x.rows.clone()) {
            set_open(o, r.0, open, true);
        }
        return;
    }
    let changed = outline(o, |x| if open { x.open.insert(i) } else { x.open.remove(&i) });
    if !changed {
        return;
    }
    reload(o);
    let del = vread(o, |d| d.delegate);
    if responds(del, if open { sel!("outlineViewItemDidExpand:") } else { sel!("outlineViewItemDidCollapse:") }) {
        let key = foundation::str_ar("NSObject");
        let (sel, name) = if open { (sel!("outlineViewItemDidExpand:"), "NSOutlineViewItemDidExpandNotification") } else { (sel!("outlineViewItemDidCollapse:"), "NSOutlineViewItemDidCollapseNotification") };
        let n = ar(foundation::new_notification(foundation::str_ar(name), o, ar(foundation::new_dict(&[(key, i)]))));
        send1(del, sel, n);
    }
    if deep && open {
        for r in outline(o, |x| x.rows.iter().filter(|r| r.3 == i).map(|r| r.0).collect::<Vec<_>>()) {
            set_open(o, r, true, true);
        }
    }
}

extern "sysv64" fn ov_item(o: Id, _s: Sel, row: i64) -> Id {
    ready(o);
    item(o, row)
}
fn ready(o: Id) {
    ensure(o);
    if table(o, |t| t.dirty) {
        reload(o);
    }
}
extern "sysv64" fn ov_row(o: Id, _s: Sel, i: Id) -> i64 {
    ready(o);
    outline(o, |x| x.rows.iter().position(|r| r.0 == i).map_or(0, |p| p as i64 + 1)) - 1
}
extern "sysv64" fn ov_level_row(o: Id, _s: Sel, row: i64) -> i64 {
    level(o, row)
}
extern "sysv64" fn ov_level(o: Id, s: Sel, i: Id) -> i64 {
    let r = ov_row(o, s, i);
    if r < 0 { -1 } else { level(o, r) }
}
extern "sysv64" fn ov_expanded(o: Id, _s: Sel, i: Id) -> i8 {
    outline(o, |x| x.open.contains(&i)) as i8
}
extern "sysv64" fn ov_expandable(o: Id, _s: Sel, i: Id) -> i8 {
    outline(o, |x| x.rows.iter().any(|r| r.0 == i && r.2)) as i8
}
extern "sysv64" fn ov_expand(o: Id, _s: Sel, i: Id) {
    ready(o);
    set_open(o, i, true, false)
}
extern "sysv64" fn ov_expand_all(o: Id, _s: Sel, i: Id, deep: u64) {
    ready(o);
    set_open(o, i, true, on(deep))
}
extern "sysv64" fn ov_collapse(o: Id, _s: Sel, i: Id) {
    set_open(o, i, false, false)
}
extern "sysv64" fn ov_collapse_all(o: Id, _s: Sel, i: Id, deep: u64) {
    set_open(o, i, false, on(deep))
}
extern "sysv64" fn ov_parent(o: Id, _s: Sel, i: Id) -> Id {
    outline(o, |x| x.rows.iter().find(|r| r.0 == i).map_or(0, |r| r.3))
}
extern "sysv64" fn ov_child_index(o: Id, _s: Sel, i: Id) -> i64 {
    outline(o, |x| {
        let p = x.rows.iter().find(|r| r.0 == i).map(|r| r.3)?;
        x.rows.iter().filter(|r| r.3 == p).position(|r| r.0 == i)
    })
    .map_or(-1, |i| i as i64)
}
extern "sysv64" fn ov_child(o: Id, _s: Sel, n: i64, i: Id) -> Id {
    send3(table(o, |t| t.source), sel!("outlineView:child:ofItem:"), o, n as usize, i)
}
extern "sysv64" fn ov_count(o: Id, _s: Sel, i: Id) -> i64 {
    children(table(o, |t| t.source), o, i)
}
extern "sysv64" fn ov_reload_item(o: Id, _s: Sel, _i: Id) {
    reload(o)
}
extern "sysv64" fn ov_reload_item2(o: Id, _s: Sel, _i: Id, _c: u64) {
    reload(o)
}
extern "sysv64" fn ov_changed(o: Id, _s: Sel) {
    ensure(o);
    reload_soon(o)
}
extern "sysv64" fn ov_set_indent(o: Id, _s: Sel, v: f64) {
    ensure(o);
    outline(o, |x| x.indent = Some(v));
}
extern "sysv64" fn ov_indent(o: Id, _s: Sel) -> f64 {
    outline(o, |x| x.indent).unwrap_or(16.0)
}
extern "sysv64" fn ov_set_source(o: Id, s: Sel, v: Id) {
    ensure(o);
    tv_set_source(o, s, v)
}
extern "sysv64" fn ov_set_delegate(o: Id, s: Sel, v: Id) {
    ensure(o);
    tv_set_delegate(o, s, v)
}
extern "sysv64" fn ov_reload(o: Id, _s: Sel) {
    ensure(o);
    reload(o)
}

// more of the plain table

#[repr(C)]
pub struct Rows(u64, u64);
extern "sysv64" fn tv_rows_in(o: Id, _s: Sel, r: Rect) -> Rows {
    let (a, n) = table(o, |t| {
        let hit = |i: usize| t.ys[i] + t.heights[i] > r.y && t.ys[i] < r.y + r.h;
        let first = (0..t.ys.len()).find(|&i| hit(i));
        first.map(|f| (f as u64, (f..t.ys.len()).take_while(|&i| hit(i)).count() as u64)).unwrap_or_default()
    });
    Rows(a, n)
}
extern "sysv64" fn tv_row_at(o: Id, _s: Sel, p: Point) -> i64 {
    row_at(o, p.y)
}
extern "sysv64" fn tv_col_at(o: Id, _s: Sel, p: Point) -> i64 {
    table(o, |t| {
        let mut x = 0.0;
        t.widths.iter().position(|w| {
            x += w + t.gap.0;
            p.x < x
        })
        .map_or(0, |i| i as i64 + 1)
    }) - 1
}
extern "sysv64" fn tv_gap(o: Id, _s: Sel) -> Size {
    let (w, h) = table(o, |t| t.gap);
    Size { w, h }
}
extern "sysv64" fn tv_is_selected(o: Id, _s: Sel, r: i64) -> i8 {
    table(o, |t| t.sel.contains(&r)) as i8
}
extern "sysv64" fn tv_deselect_row(o: Id, _s: Sel, r: i64) {
    let s = table(o, |t| t.sel.iter().copied().filter(|&x| x != r).collect());
    select_rows(o, s)
}
extern "sysv64" fn tv_select_all(o: Id, _s: Sel, _x: Id) {
    let n = table(o, |t| if t.multi { t.rows } else { 0 });
    select_rows(o, (0..n).collect())
}
extern "sysv64" fn tv_each_row(o: Id, _s: Sel, b: usize) {
    for r in 0..table(o, |t| t.rows) {
        let c = tv_cell(o, 0, 0, r, 0);
        sysfw::call2(b, c, r as usize);
    }
}
extern "sysv64" fn tv_frame_cell(o: Id, s: Sel, c: i64, r: i64) -> Rect {
    let row = tv_row_rect(o, s, r);
    let (x, w) = table(o, |t| (t.widths.iter().take(c.max(0) as usize).map(|w| w + t.gap.0).sum::<f64>(), t.widths.get(c.max(0) as usize).copied().unwrap_or(0.0)));
    Rect { x, w, ..row }
}
extern "sysv64" fn tv_register(o: Id, _s: Sel, nib: Id, id: Id) {
    let name = nsstr(id);
    if nib != 0 {
        retain(nib);
        table(o, |t| t.nibs.push((name, nib)));
    }
}
extern "sysv64" fn tv_remove_col(o: Id, _s: Sel, c: Id) {
    table(o, |t| t.cols.retain(|&x| x != c));
    reload_soon(o)
}

pub fn extend(defs: &mut Vec<ClassDef>) {
    macro_rules! l {
        ($($n:literal => $f:expr),* $(,)?) => { &[$(($n, crate::macrt::arm::sig::note(file!(), stringify!($f), $f as *const () as usize))),*] };
    }
    more::add(defs, "NSTableView", "NSControl", &[], l! {
        "rowsInRect:" => tv_rows_in, "rowAtPoint:" => tv_row_at, "columnAtPoint:" => tv_col_at, "intercellSpacing" => tv_gap, "isRowSelected:" => tv_is_selected,
        "deselectRow:" => tv_deselect_row, "selectAll:" => tv_select_all, "insertRowsAtIndexes:withAnimation:" => tv_reload_some, "removeRowsAtIndexes:withAnimation:" => tv_reload_some,
        "moveRowAtIndex:toIndex:" => tv_reload_some, "enumerateAvailableRowViewsUsingBlock:" => tv_each_row, "frameOfCellAtColumn:row:" => tv_frame_cell,
        "registerNib:forIdentifier:" => tv_register, "removeTableColumn:" => tv_remove_col, "noteHeightOfRowsWithIndexesChanged:" => tv_reload_one,
    });
    more::add(defs, "NSOutlineView", "NSTableView", &[], l! {
        "itemAtRow:" => ov_item, "rowForItem:" => ov_row, "levelForRow:" => ov_level_row, "levelForItem:" => ov_level, "isItemExpanded:" => ov_expanded,
        "isExpandable:" => ov_expandable, "expandItem:" => ov_expand, "expandItem:expandChildren:" => ov_expand_all, "collapseItem:" => ov_collapse,
        "collapseItem:collapseChildren:" => ov_collapse_all, "parentForItem:" => ov_parent, "childIndexForItem:" => ov_child_index, "child:ofItem:" => ov_child,
        "numberOfChildrenOfItem:" => ov_count, "reloadItem:" => ov_reload_item, "reloadItem:reloadChildren:" => ov_reload_item2,
        "insertItemsAtIndexes:inParent:withAnimation:" => ov_changed, "removeItemsAtIndexes:inParent:withAnimation:" => ov_changed,
        "moveItemAtIndex:inParent:toIndex:inParent:" => ov_changed, "endUpdates" => ov_changed, "reloadData" => ov_reload,
        "setIndentationPerLevel:" => ov_set_indent, "indentationPerLevel" => ov_indent, "setDataSource:" => ov_set_source, "setDelegate:" => ov_set_delegate,
    });
    sysfw::props(defs, "NSTableView", "NSControl", &[("usesAutomaticRowHeights floatsGroupRows usesStaticContents allowsTypeSelect autosaveTableColumns", 'b'), ("gridColor sortDescriptors autosaveName highlightedTableColumn", 'o'), ("draggingDestinationFeedbackStyle rowSizeStyle", 'i')]);
    sysfw::props(defs, "NSOutlineView", "NSTableView", &[("outlineTableColumn", 'o'), ("autoresizesOutlineColumn indentationMarkerFollowsCell autosaveExpandedItems stronglyReferencesItems", 'b'), ("userInterfaceLayoutDirection", 'i')]);
}
extern "sysv64" fn tv_reload_one(o: Id, _s: Sel, _i: Id) {
    reload_soon(o)
}
