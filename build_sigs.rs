//! Reads the signatures of the runtime's `extern "sysv64"` functions from the sources and writes a
//! table of those that pass structures (rectangles, points, ranges …). The ARM64 emulator needs them:
//! such values travel differently on arm64 and on x86-64.

use std::collections::HashMap;
use std::fmt::Write;
use std::path::Path;

#[derive(Clone, Copy, PartialEq)]
enum K {
    Void,
    I(u8),
    F,
    D,
    Hfa(u8),
    Ints(u8),
    Mem(u32),
    /// A `va_list`: a structure on x86-64, a plain pointer to the arguments on arm64.
    Va,
}

struct Src {
    /// `objc/appkit.rs`
    key: String,
    text: String,
}

fn collect(dir: &Path, out: &mut Vec<Src>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            println!("cargo:rerun-if-changed={}", p.display());
            let Ok(text) = std::fs::read_to_string(&p) else { continue };
            let parts: Vec<String> = p.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
            let key = parts[parts.len().saturating_sub(2)..].join("/");
            out.push(Src { key, text });
        }
    }
}

/// Splits at top-level commas.
fn split(s: &str) -> Vec<&str> {
    let (mut depth, mut start, mut out) = (0i32, 0, Vec::new());
    let b = s.as_bytes();
    for (i, c) in b.iter().enumerate() {
        match c {
            b'(' | b'[' | b'<' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            b'>' if i > 0 && b[i - 1] != b'-' => depth -= 1,
            b',' if depth == 0 => {
                out.push(&s[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    if !s[start..].trim().is_empty() {
        out.push(&s[start..]);
    }
    out
}

struct Types {
    /// name -> (file, field types)
    structs: HashMap<String, Vec<(String, Vec<String>)>>,
    aliases: HashMap<String, Vec<(String, String)>>,
}

fn ident_at(s: &str) -> &str {
    let end = s.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(s.len());
    &s[..end]
}

fn scan_types(srcs: &[Src]) -> Types {
    let mut t = Types { structs: HashMap::new(), aliases: HashMap::new() };
    for src in srcs {
        let s = &src.text;
        let mut at = 0;
        while let Some(i) = s[at..].find("struct ") {
            let start = at + i + 7;
            at = start;
            if at >= 8 && s.as_bytes()[at - 8].is_ascii_alphanumeric() {
                continue;
            }
            let name = ident_at(&s[start..]);
            if name.is_empty() {
                continue;
            }
            let rest = &s[start + name.len()..];
            let rest_t = rest.trim_start();
            let fields: Vec<String> = if let Some(body) = rest_t.strip_prefix('{') {
                let Some(end) = body.find('}') else { continue };
                split(&body[..end])
                    .iter()
                    .filter_map(|f| {
                        let f = f.lines().filter(|l| !l.trim_start().starts_with("//") && !l.trim_start().starts_with("#[")).collect::<Vec<_>>().join(" ");
                        f.split_once(':').map(|x| x.1.trim().to_string())
                    })
                    .collect()
            } else if let Some(body) = rest_t.strip_prefix('(') {
                let Some(end) = body.find(");") else { continue };
                split(&body[..end]).iter().map(|f| f.trim().trim_start_matches("pub(super) ").trim_start_matches("pub(crate) ").trim_start_matches("pub ").to_string()).collect()
            } else {
                continue;
            };
            t.structs.entry(name.to_string()).or_default().push((src.key.clone(), fields));
        }
        for line in s.lines() {
            let l = line.trim_start().trim_start_matches("pub(super) ").trim_start_matches("pub(crate) ").trim_start_matches("pub ");
            if let Some(r) = l.strip_prefix("type ") {
                if let Some((n, ty)) = r.split_once('=') {
                    t.aliases.entry(n.trim().to_string()).or_default().push((src.key.clone(), ty.trim().trim_end_matches(';').to_string()));
                }
            }
        }
    }
    t
}

fn pick<'a, T>(v: &'a [(String, T)], file: &str) -> &'a T {
    &v.iter().find(|x| x.0 == file).unwrap_or(&v[0]).1
}

/// Flattened scalar fields (size, floating point) of a type; `None` for something this cannot size.
fn flat(ty: &str, file: &str, t: &Types, depth: u32, out: &mut Vec<(u8, bool)>) -> Option<()> {
    let ty = ty.trim();
    if depth > 8 {
        return None;
    }
    match ty {
        "" | "()" | "!" => return Some(()),
        "f64" => out.push((8, true)),
        "f32" => out.push((4, true)),
        "bool" | "u8" | "i8" => out.push((1, false)),
        "u16" | "i16" => out.push((2, false)),
        "u32" | "i32" | "char" => out.push((4, false)),
        "u64" | "i64" | "usize" | "isize" => out.push((8, false)),
        _ => {
            if ty.starts_with('*') || ty.starts_with('&') || ty.starts_with("extern") || ty.starts_with("unsafe") || ty.starts_with("fn") || ty.starts_with("Option<") || ty.starts_with("NonNull") {
                out.push((8, false));
            } else if let Some(inner) = ty.strip_prefix('[').and_then(|x| x.strip_suffix(']')) {
                let (el, n) = inner.rsplit_once(';')?;
                let n: usize = n.trim().parse().ok()?;
                for _ in 0..n.min(64) {
                    flat(el, file, t, depth + 1, out)?;
                }
            } else {
                let name = ty.rsplit("::").next().unwrap_or(ty);
                let name = ident_at(name);
                if let Some(v) = t.structs.get(name) {
                    for f in pick(v, file) {
                        flat(f, file, t, depth + 1, out)?;
                    }
                } else if let Some(v) = t.aliases.get(name) {
                    flat(pick(v, file), file, t, depth + 1, out)?;
                } else {
                    // an enum with a small representation, a handle …: one register
                    out.push((8, false));
                }
            }
        }
    }
    Some(())
}

fn kind(ty: &str, file: &str, t: &Types) -> K {
    let ty = ty.trim();
    if ty.starts_with('*') && ty.ends_with("VaList") {
        return K::Va;
    }
    let mut f = Vec::new();
    if flat(ty, file, t, 0, &mut f).is_none() {
        return K::I(8);
    }
    if f.is_empty() {
        return K::Void;
    }
    let name = ident_at(ty.rsplit("::").next().unwrap_or(ty));
    let aggregate = ty.starts_with('[') || t.structs.contains_key(name) && !ty.starts_with('*') && !ty.starts_with('&') && !ty.starts_with("Option<");
    if !aggregate {
        return match f[0] {
            (4, true) => K::F,
            (8, true) => K::D,
            (s, _) => K::I(s),
        };
    }
    let (mut size, mut align) = (0usize, 1usize);
    for (s, _) in &f {
        let s = *s as usize;
        size = size.div_ceil(s) * s + s;
        align = align.max(s);
    }
    let size = size.div_ceil(align) * align;
    if f.len() <= 4 && f.iter().all(|x| *x == (8, true)) {
        K::Hfa(f.len() as u8)
    } else if size <= 16 && f.iter().all(|x| !x.1) {
        K::Ints(size as u8)
    } else {
        K::Mem(size as u32)
    }
}

fn show(k: K) -> String {
    match k {
        K::Void => "K::Void".into(),
        K::I(n) => format!("K::I({n})"),
        K::F => "K::F".into(),
        K::D => "K::D".into(),
        K::Hfa(n) => format!("K::Hfa({n})"),
        K::Ints(n) => format!("K::Ints({n})"),
        K::Mem(n) => format!("K::Mem({n})"),
        K::Va => "K::Va".into(),
    }
}

pub fn generate(src_dir: &Path, out_file: &Path) {
    let mut srcs = Vec::new();
    collect(src_dir, &mut srcs);
    srcs.sort_by(|a, b| a.key.cmp(&b.key));
    let types = scan_types(&srcs);
    let mut out = String::from("pub static TAB: &[(&str, &str, K, &[K])] = &[\n");
    const MARK: &str = "extern \"sysv64\" fn ";
    for src in &srcs {
        let s = &src.text;
        let mut at = 0;
        while let Some(i) = s[at..].find(MARK) {
            let start = at + i + MARK.len();
            at = start;
            let name = ident_at(&s[start..]);
            if name.is_empty() {
                continue;
            }
            let mut p = start + name.len();
            // generic functions are not registered by address
            if s.as_bytes().get(p) != Some(&b'(') {
                continue;
            }
            let open = p;
            let mut depth = 0;
            let b = s.as_bytes();
            while p < b.len() {
                match b[p] {
                    b'(' => depth += 1,
                    b')' => {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    _ => {}
                }
                p += 1;
            }
            if p >= b.len() {
                continue;
            }
            let args = &s[open + 1..p];
            let Some(end) = s[p..].find(['{', ';']) else { continue };
            let tail = s[p + 1..p + end].trim();
            let ret = tail.strip_prefix("->").map(str::trim).unwrap_or("");
            let ret = ret.split(" where ").next().unwrap_or(ret);
            let rk = kind(ret, &src.key, &types);
            let aks: Vec<K> = split(args)
                .iter()
                .filter_map(|a| {
                    let a = a.trim();
                    if a.is_empty() || a == "..." {
                        return None;
                    }
                    Some(kind(a.split_once(':').map(|x| x.1).unwrap_or(a), &src.key, &types))
                })
                .collect();
            let simple = |k: &K| matches!(k, K::Void | K::I(_) | K::F | K::D);
            let ints = aks.iter().filter(|k| matches!(k, K::I(_))).count();
            let floats = aks.iter().filter(|k| matches!(k, K::F | K::D)).count();
            let plain = aks.iter().all(simple) && (simple(&rk) || matches!(rk, K::Ints(_) | K::Hfa(1 | 2))) && ints <= 6 && floats <= 8;
            if plain {
                continue;
            }
            let list: Vec<String> = aks.iter().map(|k| show(*k)).collect();
            let _ = writeln!(out, "    ({:?}, {:?}, {}, &[{}]),", src.key, name, show(rk), list.join(", "));
        }
    }
    out.push_str("];\n");
    if std::fs::read_to_string(out_file).ok().as_deref() != Some(out.as_str()) {
        std::fs::write(out_file, out).expect("write signature table");
    }
}
