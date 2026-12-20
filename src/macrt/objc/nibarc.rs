//! "NIBArchive", the compact form of interface files, rewritten as a keyed archive: the keys
//! inside are the same, only the container differs.

use plist::{Dictionary, Uid, Value};

struct Reader<'a> {
    b: &'a [u8],
    p: usize,
}
impl Reader<'_> {
    fn bytes(&mut self, n: usize) -> Option<&[u8]> {
        let v = self.b.get(self.p..self.p.checked_add(n)?)?;
        self.p += n;
        Some(v)
    }
    fn fixed<const N: usize>(&mut self) -> Option<[u8; N]> {
        self.bytes(N)?.try_into().ok()
    }
    /// 7 bits per byte, the last byte has the top bit.
    fn var(&mut self) -> Option<usize> {
        let mut v = 0u64;
        for s in (0..35).step_by(7) {
            let [c] = self.fixed()?;
            v |= ((c & 0x7F) as u64) << s;
            if c & 0x80 != 0 {
                return Some(v as usize);
            }
        }
        None
    }
    fn blob(&mut self) -> Option<Vec<u8>> {
        let n = self.var()?;
        Some(self.bytes(n)?.to_vec())
    }
}
fn uid(i: usize) -> Value {
    Value::Uid(Uid::new(i as u64))
}
fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).trim_end_matches('\0').to_string()
}

/// The archive as the dictionary a keyed archive has (`$objects`, `$top`).
pub fn convert(b: &[u8]) -> Option<Value> {
    let mut r = Reader { b, p: 18 };
    let mut tables = [(0usize, 0usize); 4];
    for t in &mut tables {
        *t = (u32::from_le_bytes(r.fixed()?) as usize, u32::from_le_bytes(r.fixed()?) as usize);
        // every entry takes at least one byte
        if t.0 > b.len() {
            return None;
        }
    }
    let [objects, keys, values, classes] = tables;

    r.p = keys.1;
    let names = (0..keys.0).map(|_| Some(text(&r.blob()?))).collect::<Option<Vec<_>>>()?;
    r.p = classes.1;
    let class_names = (0..classes.0)
        .map(|_| {
            let (n, extra) = (r.var()?, r.var()?);
            r.bytes(extra.checked_mul(4)?)?;
            Some(text(r.bytes(n)?))
        })
        .collect::<Option<Vec<_>>>()?;
    r.p = values.1;
    let vals = (0..values.0)
        .map(|_| {
            let k = r.var()?;
            let [ty] = r.fixed()?;
            let v = match ty {
                0 => Value::from(i8::from_le_bytes(r.fixed()?) as i64),
                1 => Value::from(i16::from_le_bytes(r.fixed()?) as i64),
                2 => Value::from(i32::from_le_bytes(r.fixed()?) as i64),
                3 => Value::from(i64::from_le_bytes(r.fixed()?)),
                4 | 5 => Value::Boolean(ty == 5),
                6 => Value::Real(f32::from_le_bytes(r.fixed()?) as f64),
                7 => Value::Real(f64::from_le_bytes(r.fixed()?)),
                8 => Value::Data(r.blob()?),
                9 => uid(0),
                // object 0 of a keyed archive is "nil"
                10 => uid(u32::from_le_bytes(r.fixed()?) as usize + 1),
                _ => return None,
            };
            Some((names.get(k)?.as_str(), v))
        })
        .collect::<Option<Vec<_>>>()?;

    r.p = objects.1;
    let mut out = vec![Value::String("$null".into())];
    for _ in 0..objects.0 {
        let (class, first, n) = (r.var()?, r.var()?, r.var()?);
        let name = class_names.get(class)?.as_str();
        let mut d = Dictionary::new();
        let mut list = Vec::new();
        for (k, v) in vals.get(first..first.checked_add(n)?)? {
            if *k == "UINibEncoderEmptyKey" { list.push(v.clone()) } else { drop(d.insert(k.to_string(), v.clone())) };
        }
        let bytes = d.get("NS.bytes").and_then(|v| v.as_data()).map(<[u8]>::to_vec);
        let number = || ["NS.intval", "NS.dblval", "NS.boolval"].iter().find_map(|k| d.get(k)).cloned();
        out.push(match (name, bytes) {
            ("NSString" | "NSMutableString", b) => Value::String(text(&b.unwrap_or_default())),
            ("NSNumber", _) => number().unwrap_or(Value::from(0)),
            (_, b) => {
                match b {
                    Some(b) if name.ends_with("Data") => d.insert("NS.data".into(), Value::Data(b)),
                    Some(b) => d.insert("NS.string".into(), Value::String(text(&b))),
                    None => None,
                };
                if name.ends_with("Dictionary") {
                    d.insert("NS.keys".into(), Value::Array(list.iter().step_by(2).cloned().collect()));
                    list = list.into_iter().skip(1).step_by(2).collect();
                }
                if ["Array", "Set", "Dictionary"].iter().any(|s| name.ends_with(s)) {
                    d.insert("NS.objects".into(), Value::Array(list));
                }
                d.insert("$class".into(), uid(objects.0 + 1 + class));
                Value::Dictionary(d)
            }
        });
    }
    let top = out.get(1)?.as_dictionary()?.clone();
    for n in class_names {
        let mut d = Dictionary::new();
        d.insert("$classname".into(), Value::String(n));
        out.push(Value::Dictionary(d));
    }
    let mut all = Dictionary::new();
    all.insert("$objects".into(), Value::Array(out));
    all.insert("$top".into(), Value::Dictionary(top));
    Some(Value::Dictionary(all))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One object of class "A" with the number 5 and a reference to itself.
    #[test]
    fn reads_a_small_archive() {
        let mut b = b"NIBArchive".to_vec();
        let body: [&[u8]; 4] = [&[0x80, 0x80, 0x82], &[0x81, b'k', 0x81, b'o'], &[0x80, 0, 5, 0x81, 10, 0, 0, 0, 0], &[0x82, 0x80, b'A', 0]];
        let head = [1u32, 10].into_iter().chain([1u32, 2, 2, 1].into_iter().zip(body).scan(50u32, |p, (n, t)| {
            let at = *p;
            *p += t.len() as u32;
            Some([n, at])
        }).flatten());
        b.extend(head.flat_map(u32::to_le_bytes));
        b.extend(body.concat());
        let v = convert(&b).unwrap();
        let objs = v.as_dictionary().unwrap()["$objects"].as_array().unwrap();
        let o = objs[1].as_dictionary().unwrap();
        assert_eq!(o["k"].as_signed_integer(), Some(5));
        assert_eq!(o["o"], uid(1));
        assert_eq!(objs[2].as_dictionary().unwrap()["$classname"].as_string(), Some("A"));
        // cut or damaged files are refused, never a crash
        for n in 0..b.len() {
            assert!(convert(&b[..n]).is_none());
        }
    }
}
