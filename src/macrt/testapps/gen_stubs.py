"""Generate the .tbd link stubs in stubs/ from the Machdock runtime sources.

The stubs only give the linker the real install names and the symbol lists of the
frameworks; the implementations come from Machdock (src/macrt/objc) at run time.
Usage: python gen_stubs.py
"""
import os
import re

HERE = os.path.dirname(os.path.abspath(__file__))
OBJC = os.path.join(HERE, "..", "objc")


def read(name):
    with open(os.path.join(OBJC, name), encoding="utf-8") as f:
        return f.read()


def classes(src):
    return re.findall(r'ClassDef::new\("([A-Za-z_0-9]+)"', src)


def fn_names(src, start):
    i = src.index(start)
    j = src.index("\n}\n", i)
    return re.findall(r'"([A-Za-z_][A-Za-z_0-9]*)"\s*(?:\||=>)', src[i:j])


mod, fnd, app = read("mod.rs"), read("foundation.rs"), read("appkit.rs")
consts = re.findall(r'"([A-Za-z]+)"', fnd[fnd.index("pub const STRING_CONSTS"):fnd.index("];", fnd.index("pub const STRING_CONSTS"))])
appkit_consts = [c for c in consts if c.startswith(("NSApplication", "NSWindow", "NSControl", "NSFont", "NSForeground", "NSBackground", "NSModalPanel"))]
fnd_consts = [c for c in consts if c not in appkit_consts]

objc_fns = [n for n in fn_names(mod, "fn function_symbol") if not n.startswith("CF")]
cf_fns = [n for n in fn_names(mod, "fn function_symbol") if n.startswith("CF")]
libs = {
    "libobjc.tbd": ("/usr/lib/libobjc.A.dylib", objc_fns + ["_objc_empty_cache", "_objc_empty_vtable"], ["NSObject", "Protocol"]),
    "Foundation.tbd": (
        "/System/Library/Frameworks/Foundation.framework/Versions/C/Foundation",
        fn_names(fnd, "pub fn function_symbol") + fnd_consts,
        [c for c in classes(fnd) if c not in ("NSObject", "Protocol", "__NSCFConstantString")] + ["NSUserDefaults", "NSTimer", "NSRunLoop"],
    ),
    "AppKit.tbd": (
        "/System/Library/Frameworks/AppKit.framework/Versions/C/AppKit",
        fn_names(app, "pub fn function_symbol") + appkit_consts + ["NSApp"],
        [c for c in classes(app) if c not in ("NSUserDefaults", "NSTimer", "NSRunLoop")],
    ),
    "CoreFoundation.tbd": (
        "/System/Library/Frameworks/CoreFoundation.framework/Versions/A/CoreFoundation",
        cf_fns + ["__CFConstantStringClassReference"],
        [],
    ),
}
for fname, (install, syms, cls) in libs.items():
    syms = sorted(set("_" + s for s in syms))
    out = [
        "--- !tapi-tbd",
        "tbd-version:     4",
        "targets:         [ x86_64-macos ]",
        f"install-name:    '{install}'",
        "exports:",
        "  - targets:         [ x86_64-macos ]",
        f"    symbols:         [ {', '.join(syms)} ]",
    ]
    if cls:
        out.append(f"    objc-classes:    [ {', '.join(sorted(set(cls)))} ]")
    out.append("...")
    with open(os.path.join(HERE, "stubs", fname), "w", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(out) + "\n")
    print(fname, len(syms), "Symbole,", len(cls), "Klassen")
