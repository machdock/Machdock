//! Pictures for symbol names from the icon font that Windows brings along.

use tiny_skia as ts;
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::*;

/// Glyph for a symbol name (without `.fill`, `.circle` …). Endings that are not known are left
/// out one by one: `externaldrive.badge.checkmark` is shown as `externaldrive`.
pub fn code(name: &str) -> Option<u16> {
    let mut n = name;
    loop {
        if let Some(c) = exact(n) {
            return Some(c);
        }
        n = n.rsplit_once('.')?.0;
    }
}

fn exact(n: &str) -> Option<u16> {
    Some(match n {
        "record" | "circle.inset.filled" | "smallcircle.filled" | "dot" => 0xECCB,
        "tv" | "play.tv" | "display" | "desktopcomputer" | "macwindow.on.rectangle.display" => 0xE7F4,
        "pc" | "macpro" | "macmini" | "macstudio" => 0xE977,
        "laptopcomputer" | "macbook" => 0xE7F8,
        "iphone" | "ipod" | "candybarphone" => 0xE8EA,
        "ipad" => 0xE70A,
        "applewatch" | "stopwatch" | "timer" => 0xE916,
        "display.2" | "rectangle.on.rectangle" | "macwindow.on.rectangle" | "square.on.square" => 0xE8B9,
        "opticaldiscdrive" | "opticaldisc" => 0xE958,
        "externaldrive" | "internaldrive" | "opticaldisc.drive" => 0xEDA2,
        "server" | "server.rack" | "xserve" | "cylinder" | "cylinder.split.1x2" => 0xEE94,
        "network" | "globe" | "safari" => 0xE774,
        "point.3.filled.connected.trianglepath.dotted" | "point.3.connected.trianglepath.dotted" | "link.badge.plus" => 0xF0B9,
        "memorychip" => 0xE964,
        "cpu" => 0xE950,
        "wrench" | "wrench.adjustable" => 0xE90F,
        "wrench.and.screwdriver" | "hammer" | "screwdriver" => 0xEC7A,
        "sunglasses" | "eyeglasses" | "eye" => 0xE7B3,
        "eye.slash" => 0xED1A,
        "square.grid.3x3" | "square.grid.3x2" | "tablecells" | "circle.grid.3x3" => 0xE80A,
        "square.grid.2x2" | "rectangle.grid.2x2" => 0xF0E2,
        "sparkles" | "wand.and.stars" | "wand.and.rays" | "sparkle" => 0xF4A5,
        "person.2" | "person.3" => 0xE716,
        "person.badge.plus" | "person.crop.circle.badge.plus" => 0xE8FA,
        "person.crop" => 0xE77B,
        "paintbrush" | "paintpalette" | "eyedropper.halffull" => 0xE790,
        "paintbrush.pointed" | "highlighter" => 0xED63,
        "eyedropper" => 0xEF3C,
        "nosign" | "slash" => 0xF140,
        "fanblades" | "fan" | "wind" => 0xE9F5,
        "door.left.hand.closed" | "door.left.hand.open" | "rectangle.portrait.and.arrow.right" => 0xF3B1,
        "doc.on.doc" | "doc.on.clipboard.fill" => 0xE8C8,
        "doc.on.clipboard" | "clipboard" | "list.clipboard" | "list.bullet.clipboard" => 0xE77F,
        "doc.badge.plus" => 0xE8A5,
        "doc.richtext" | "doc.plaintext" | "newspaper" => 0xF000,
        "doc.zipper" | "archivebox" | "tray.full" => 0xE7B8,
        "tray" | "tray.and.arrow.down" | "tray.2" => 0xE896,
        "battery.100" | "battery.100percent" => 0xEBAA,
        "battery.75" | "battery.75percent" => 0xEBA7,
        "battery.50" | "battery.50percent" => 0xEBA5,
        "battery.25" | "battery.25percent" => 0xEBA2,
        "battery.0" | "battery.0percent" | "battery" | "minus.plus.batteryblock" => 0xEBA0,
        "battery.100.bolt" | "battery.100percent.bolt" | "powerplug" => 0xEBB5,
        "arrowshape.left" => 0xE72B,
        "arrowshape.right" => 0xE72A,
        "antenna.radiowaves.left.and.right" | "dot.radiowaves.left.and.right" | "wave.3.right" => 0xE704,
        "xmark.octagon" | "exclamationmark.octagon" => 0xEA39,
        "exclamationmark.triangle" => 0xE7BA,
        "text.bubble" | "bubble" | "bubble.left" | "bubble.right" | "message" | "captions.bubble" => 0xE8BD,
        "bubble.left.and.bubble.right" => 0xE8F2,
        "terminal" | "apple.terminal" => 0xE756,
        "square.and.pencil" | "rectangle.and.pencil.and.ellipsis" => 0xE932,
        "square.and.arrow.down" | "arrow.down.to.line" | "arrow.down.doc" => 0xE896,
        "square.and.arrow.up.on.square" | "square.and.arrow.up.on" => 0xEE71,
        "arrow.up.to.line" | "arrow.up.doc" => 0xE898,
        "slider.horizontal.3" | "slider.horizontal.2.square" | "switch.2" | "slider.vertical.3" => 0xE9E9,
        "sidebar.right" | "sidebar.trailing" => 0xE90D,
        "sidebar.left" | "sidebar.leading" | "sidebar.squares.left" => 0xE90C,
        "menubar.rectangle" | "macwindow" | "menubar.dock.rectangle" | "dock.rectangle" | "uiwindow.split.2x1" => 0xE737,
        "shippingbox" | "cube" | "cube.transparent" => 0xF158,
        "mug" | "cup.and.saucer" => 0xEC32,
        "lock.shield" | "checkmark.shield" | "shield" => 0xEA18,
        "exclamationmark.shield" => 0xE730,
        "lock.open" => 0xE785,
        "lock.rotation" => 0xE755,
        "key" | "key.horizontal" => 0xE8D7,
        "keyboard" | "command" | "option" => 0xE765,
        "inset.filled.center.rectangle" | "rectangle.inset.filled" | "rectangle.center.inset.filled" => 0xE91B,
        "rectangle.split.2x1" | "rectangle.lefthalf.inset.filled" => 0xE746,
        "rectangle.split.2x2" => 0xE8A9,
        "rectangle" | "rectangle.dashed" => 0xE7FB,
        "gauge" | "speedometer" | "gauge.high" | "gauge.with.dots.needle.67percent" => 0xEC4A,
        "gauge.medium" | "gauge.with.dots.needle.50percent" => 0xEC49,
        "gauge.low" | "gauge.with.dots.needle.33percent" => 0xEC48,
        "gamecontroller" => 0xE7FC,
        "chevron.up.chevron.down" | "arrow.up.and.down.text.horizontal" => 0xEC8F,
        "chevron.left.slash.chevron.right" | "chevron.left.forwardslash.chevron.right" | "curlybraces" => 0xE943,
        "chevron.compact.right" => 0xE974,
        "chevron.compact.left" => 0xE973,
        "chevron.compact.up" => 0xE971,
        "chevron.compact.down" => 0xE972,
        "arrow.trianglehead.2.counterclockwise" | "arrow.trianglehead.2.clockwise" | "arrow.triangle.2.circlepath" | "arrow.2.circlepath" => 0xE895,
        "arrow.trianglehead.counterclockwise" | "arrow.uturn.backward" | "arrow.uturn.left" => 0xE7A7,
        "arrow.uturn.forward" | "arrow.uturn.right" => 0xE7A6,
        "arrow.trianglehead.clockwise" => 0xE72C,
        "arrow.up.arrow.down" | "arrow.up.and.down" => 0xE8CB,
        "arrow.left.arrow.right" | "arrow.left.and.right" | "arrow.triangle.swap" => 0xE8AB,
        "arrow.up.left.and.arrow.down.right" | "arrow.up.backward.and.arrow.down.forward" | "arrow.down.left.and.arrow.up.right" => 0xE740,
        "arrow.down.right.and.arrow.up.left" | "arrow.up.right.and.arrow.down.left" => 0xE73F,
        "arrow.up.and.down.and.arrow.left.and.right" | "move.3d" | "hand.draw" => 0xE7C2,
        "arrow.up.right" | "arrow.up.forward" => 0xE8AD,
        "arrow.up.right.square" | "arrow.up.forward.app" | "arrow.up.forward.square" => 0xE8A7,
        "arrow.down.right" => 0xE741,
        "arrow.up.left" => 0xE742,
        "camera" | "camera.viewfinder" => 0xE722,
        "video" => 0xE714,
        "photo" | "photo.on.rectangle" => 0xEB9F,
        "film" => 0xE8B2,
        "music.note" | "music.note.list" | "music.quarternote.3" => 0xE8D6,
        "headphones" => 0xE7F6,
        "airpods" | "airpodspro" => 0xF4C0,
        "hifispeaker" | "homepod" => 0xE7F5,
        "speaker" | "speaker.zzz" => 0xE992,
        "speaker.wave.1" => 0xE993,
        "speaker.wave.2" => 0xE994,
        "speaker.wave.3" => 0xE995,
        "speaker.slash" => 0xE74F,
        "mic" => 0xE720,
        "mic.slash" => 0xF781,
        "waveform" | "waveform.path.ecg" | "waveform.path" => 0xE9D9,
        "wifi" => 0xE701,
        "wifi.slash" => 0xEB5E,
        "bluetooth" | "logo.bluetooth" => 0xE702,
        "airplane" => 0xE709,
        "car" => 0xE804,
        "bus" => 0xE806,
        "tram" => 0xE7C0,
        "figure.walk" | "figure.run" => 0xE805,
        "sun.max" | "light.max" => 0xE706,
        "sun.min" | "light.min" => 0xEC8A,
        "circle.lefthalf.filled" | "circle.righthalf.filled" => 0xF08C,
        "moon" | "moon.stars" | "moon.zzz" => 0xE708,
        "cloud" | "icloud" => 0xE753,
        "icloud.and.arrow.down" => 0xEBD3,
        "thermometer" | "thermometer.medium" => 0xE9CA,
        "drop" | "humidity" => 0xEB42,
        "flame" => 0xECAD,
        "leaf" => 0xE8BE,
        "heart.slash" => 0xEA92,
        "heart.text.square" => 0xE95E,
        "flag" => 0xE7C1,
        "flag.checkered" => 0xE7C1,
        "pin" | "mappin" => 0xE718,
        "pin.slash" => 0xE77A,
        "map" => 0xE707,
        "location" => 0xE724,
        "paperplane" => 0xE724,
        "paperclip" => 0xE723,
        "link" => 0xE71B,
        "tag" => 0xE8EC,
        "cart" => 0xE7BF,
        "bag" | "storefront" => 0xE719,
        "creditcard" | "banknote" | "dollarsign" => 0xE8C7,
        "giftcard" | "gift" => 0xF133,
        "briefcase" | "suitcase" | "case" => 0xE821,
        "building" | "building.2" => 0xE731,
        "building.columns" => 0xE825,
        "graduationcap" => 0xE7BE,
        "book" | "book.closed" => 0xE82D,
        "books.vertical" => 0xE8F1,
        "text.book.closed" => 0xE82D,
        "phone" => 0xE717,
        "printer" => 0xE749,
        "scanner" => 0xE8FE,
        "scissors" => 0xE8C6,
        "ruler" => 0xECC6,
        "crop" => 0xE7A8,
        "lightbulb" => 0xEA80,
        "lightbulb.slash" => 0xEA80,
        "power" | "poweroff" | "togglepower" => 0xE7E8,
        "restart" => 0xE777,
        "sleep" | "zzz" => 0xE708,
        "cursorarrow" | "cursorarrow.rays" | "cursorarrow.click" => 0xE8B0,
        "hand.tap" | "hand.point.up.left" | "hand.point.up" => 0xE815,
        "hand.raised" => 0xED5F,
        "hand.thumbsup" => 0xE8E1,
        "hand.thumbsdown" => 0xE8E0,
        "computermouse" | "magicmouse" => 0xE962,
        "rectangle.and.hand.point.up.left" => 0xE815,
        "textformat" | "character" | "textformat.size" | "textformat.abc" => 0xE8D2,
        "textformat.alt" | "a" => 0xE8D3,
        "bold" => 0xE8DD,
        "italic" => 0xE8DB,
        "underline" => 0xE8DC,
        "strikethrough" => 0xEDE0,
        "text.alignleft" => 0xE8E4,
        "text.aligncenter" => 0xE8E3,
        "text.alignright" => 0xE8E2,
        "text.cursor" | "character.cursor.ibeam" | "cursor.ibeam" => 0xE933,
        "text.quote" | "quote.bubble" => 0xE90A,
        "list.number" | "checklist" => 0xE9D5,
        "list.star" => 0xE728,
        "filemenu.and.selection" | "contextualmenu.and.cursorarrow" => 0xE8A1,
        "magnifyingglass.plus" | "plus.magnifyingglass" => 0xE8A3,
        "magnifyingglass.minus" | "minus.magnifyingglass" => 0xE71F,
        "bell.slash" => 0xE7ED,
        "bell.badge" => 0xEA8F,
        "app" | "app.dashed" | "app.badge" => 0xE71D,
        "puzzlepiece" | "puzzlepiece.extension" => 0xEA86,
        "square.stack" | "square.stack.3d.up" | "square.3.layers.3d" | "square.2.layers.3d" => 0xE81E,
        "chart.bar" | "chart.bar.xaxis" => 0xE9F9,
        "chart.line.uptrend.xyaxis" | "chart.xyaxis.line" => 0xEAFC,
        "chart.pie" => 0xEB05,
        "function" | "sum" | "x.squareroot" => 0xE8EF,
        "ant" | "ladybug" => 0xEBE8,
        "qrcode" => 0xED14,
        "barcode" | "barcode.viewfinder" => 0xEE6F,
        "person.crop.rectangle" | "person.text.rectangle" => 0xE779,
        "signature" | "pencil.and.outline" => 0xEE56,
        "theatermasks" => 0xE8F1,
        "face.smiling" => 0xE76E,
        "delete.left" | "delete.backward" | "clear" => 0xE750,
        "delete.right" => 0xE750,
        "return" => 0xE751,
        "space" => 0xE75D,
        "shift" => 0xE752,
        "equal" => 0xE76F,
        "percent" => 0xE94C,
        "divide" => 0xE94A,
        "at" => 0xE910,
        "asterisk" => 0xEA38,
        "forward" | "forward.end" => 0xE893,
        "backward" | "backward.end" => 0xE892,
        "repeat" => 0xE8EE,
        "repeat.1" => 0xE8ED,
        "shuffle" => 0xE8B1,
        "playpause" => 0xE768,
        "pip" | "pip.enter" => 0xE944,
        "rectangle.expand.vertical" => 0xE740,
        "camera.macro" | "seal" | "checkmark.seal" => 0xE930,
        "clock.arrow.circlepath" => 0xE81C,
        "hourglass" => 0xE916,
        "alarm" => 0xE916,
        "calendar.badge.clock" => 0xEC92,
        "ticket" => 0xE8EC,
        "testtube.2" | "flask" => 0xE9D9,
        _ => return None,
    })
}

/// Code for the pictures AppKit provides under old names.
pub fn named(n: &str) -> Option<u16> {
    let n = n.strip_prefix("NSImageName").or_else(|| n.strip_prefix("NSTouchBar")).or_else(|| n.strip_prefix("NS")).unwrap_or(n);
    Some(match n {
        "ShareTemplate" => 0xEE71,
        "QuickLookTemplate" => 0xE7B3,
        "DownloadTemplate" => 0xE896,
        "RefreshTemplate" | "RefreshFreestandingTemplate" => 0xE72C,
        "SearchTemplate" => 0xE721,
        "PlayTemplate" => 0xE768,
        "PauseTemplate" => 0xE769,
        "RecordStartTemplate" => 0xE7C8,
        "RecordStopTemplate" => 0xE71A,
        "DeleteTemplate" | "TrashEmpty" | "TrashFull" => 0xE74D,
        "GetInfoTemplate" | "InfoTemplate" | "Info" => 0xE946,
        "ComposeTemplate" => 0xE70F,
        "FolderTemplate" => 0xE8B7,
        "NewFolderTemplate" => 0xE8F4,
        "BookmarksTemplate" => 0xE734,
        "IconViewTemplate" => 0xF0E2,
        "ColumnViewTemplate" | "FlowViewTemplate" => 0xE80A,
        "LockLockedTemplate" => 0xE72E,
        "LockUnlockedTemplate" => 0xE785,
        "FollowLinkFreestandingTemplate" => 0xE72A,
        "RevealFreestandingTemplate" => 0xE721,
        "InvalidDataFreestandingTemplate" => 0xE7BA,
        "EnterFullScreenTemplate" => 0xE740,
        "ExitFullScreenTemplate" => 0xE73F,
        "SmartBadgeTemplate" => 0xE713,
        "BluetoothTemplate" => 0xE702,
        "Bonjour" | "Network" | "DotMac" => 0xE774,
        "Computer" => 0xE7F4,
        "UserAccounts" | "UserGroup" | "UserGuest" | "Everyone" => 0xE716,
        "User" | "UserTemplate" => 0xE77B,
        "FontPanel" => 0xE8D2,
        "ColorPanel" => 0xE790,
        "HomeTemplate" => 0xE80F,
        "PathTemplate" => 0xE76C,
        "AudioOutputVolumeHighTemplate" => 0xE995,
        "AudioOutputMuteTemplate" => 0xE74F,
        _ => return None,
    })
}

/// The glyph as black ink of varying strength, `size` pixels high and wide, or none if the font
/// is missing.
pub fn draw(code: u16, size: i32) -> Option<ts::Pixmap> {
    // SAFETY: plain GDI calls on objects made and released here; the DIB has size*size*4 bytes.
    unsafe {
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        if dc.is_null() {
            return None;
        }
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader = BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: size, biHeight: -size, biPlanes: 1, biBitCount: 32, ..std::mem::zeroed() };
        let mut bits = std::ptr::null_mut();
        let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        let mut found = false;
        let mut out = None;
        if !bmp.is_null() && !bits.is_null() {
            let old = SelectObject(dc, bmp);
            SetBkMode(dc, TRANSPARENT as _);
            SetTextColor(dc, 0x00FF_FFFF);
            for face in ["Segoe MDL2 Assets", "Segoe Fluent Icons"] {
                let w: Vec<u16> = face.encode_utf16().chain([0]).collect();
                let f = CreateFontW(-size, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET as _, OUT_TT_ONLY_PRECIS as _, 0, ANTIALIASED_QUALITY as _, 0, w.as_ptr());
                let oldf = SelectObject(dc, f);
                let mut g = 0u16;
                GetGlyphIndicesW(dc, &code, 1, &mut g, GGI_MARK_NONEXISTING_GLYPHS);
                if g != 0xFFFF {
                    let mut r = RECT { left: 0, top: 0, right: size, bottom: size };
                    DrawTextW(dc, &code, 1, &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_NOCLIP);
                    GdiFlush();
                    found = true;
                }
                SelectObject(dc, oldf);
                DeleteObject(f);
                if found {
                    break;
                }
            }
            if found {
                let px = std::slice::from_raw_parts(bits as *const u8, (size * size * 4) as usize);
                out = ts::Pixmap::new(size as u32, size as u32).map(|mut p| {
                    for (o, i) in p.data_mut().chunks_exact_mut(4).zip(px.chunks_exact(4)) {
                        o[3] = i[1];
                    }
                    p
                });
            }
            SelectObject(dc, old);
        }
        DeleteObject(bmp);
        DeleteDC(dc);
        out
    }
}
