//! DNS messages as multicast DNS uses them (reading with name compression, writing without).

use std::net::{Ipv4Addr, Ipv6Addr};

pub const PTR: u16 = 12;
pub const TXT: u16 = 16;
pub const A: u16 = 1;
pub const AAAA: u16 = 28;
pub const SRV: u16 = 33;
pub const ANY: u16 = 255;

#[derive(Debug, Clone, PartialEq)]
pub enum Data {
    Ptr(String),
    Srv { port: u16, target: String },
    Txt(Vec<String>),
    A(Ipv4Addr),
    Aaaa(Ipv6Addr),
    Other,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Record {
    pub name: String,
    pub ttl: u32,
    /// Unique to its owner: other caches drop what they had under this name.
    pub flush: bool,
    pub data: Data,
}

#[derive(Debug, Default)]
pub struct Message {
    pub response: bool,
    pub questions: Vec<(String, u16)>,
    pub records: Vec<Record>,
}

/// Names compare without case and without the dot at the end.
pub fn same(a: &str, b: &str) -> bool {
    a.trim_end_matches('.').eq_ignore_ascii_case(b.trim_end_matches('.'))
}

fn put_name(out: &mut Vec<u8>, name: &str) {
    for label in name.trim_end_matches('.').split('.').filter(|l| !l.is_empty()) {
        let b = &label.as_bytes()[..label.len().min(63)];
        out.push(b.len() as u8);
        out.extend_from_slice(b);
    }
    out.push(0);
}

fn put_record(out: &mut Vec<u8>, r: &Record) {
    let (ty, mut data) = (
        match r.data {
            Data::Ptr(_) => PTR,
            Data::Srv { .. } => SRV,
            Data::Txt(_) => TXT,
            Data::A(_) => A,
            Data::Aaaa(_) => AAAA,
            Data::Other => return,
        },
        Vec::new(),
    );
    match &r.data {
        Data::Ptr(n) => put_name(&mut data, n),
        Data::Srv { port, target } => {
            data.extend_from_slice(&[0, 0, 0, 0]);
            data.extend_from_slice(&port.to_be_bytes());
            put_name(&mut data, target);
        }
        Data::Txt(items) => {
            for t in items {
                let b = &t.as_bytes()[..t.len().min(255)];
                data.push(b.len() as u8);
                data.extend_from_slice(b);
            }
            if items.is_empty() {
                data.push(0);
            }
        }
        Data::A(a) => data.extend_from_slice(&a.octets()),
        Data::Aaaa(a) => data.extend_from_slice(&a.octets()),
        Data::Other => {}
    }
    put_name(out, &r.name);
    out.extend_from_slice(&ty.to_be_bytes());
    out.extend_from_slice(&(1u16 | if r.flush { 0x8000 } else { 0 }).to_be_bytes());
    out.extend_from_slice(&r.ttl.to_be_bytes());
    out.extend_from_slice(&(data.len() as u16).to_be_bytes());
    out.extend_from_slice(&data);
}

pub fn query(questions: &[(&str, u16)]) -> Vec<u8> {
    let mut out = vec![0, 0, 0, 0];
    out.extend_from_slice(&(questions.len() as u16).to_be_bytes());
    out.extend_from_slice(&[0; 6]);
    for (name, ty) in questions {
        put_name(&mut out, name);
        out.extend_from_slice(&ty.to_be_bytes());
        out.extend_from_slice(&1u16.to_be_bytes());
    }
    out
}

pub fn response(answers: &[Record]) -> Vec<u8> {
    let mut out = vec![0, 0, 0x84, 0, 0, 0];
    out.extend_from_slice(&(answers.len() as u16).to_be_bytes());
    out.extend_from_slice(&[0; 4]);
    for r in answers {
        put_record(&mut out, r);
    }
    out
}

fn name_at(b: &[u8], mut at: usize) -> Option<(String, usize)> {
    let (mut out, mut end, mut jumps) = (String::new(), None, 0);
    loop {
        let len = *b.get(at)? as usize;
        if len & 0xC0 == 0xC0 {
            let to = (len & 0x3F) << 8 | *b.get(at + 1)? as usize;
            end.get_or_insert(at + 2);
            jumps += 1;
            if jumps > 32 || to >= b.len() {
                return None;
            }
            at = to;
        } else if len == 0 {
            return Some((out, end.unwrap_or(at + 1)));
        } else {
            let label = b.get(at + 1..at + 1 + len)?;
            if !out.is_empty() {
                out.push('.');
            }
            out.push_str(&String::from_utf8_lossy(label));
            if out.len() > 1024 {
                return None;
            }
            at += 1 + len;
        }
    }
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*b.get(at)?, *b.get(at + 1)?]))
}

pub fn parse(b: &[u8]) -> Option<Message> {
    let flags = u16_at(b, 2)?;
    let (qd, total) = (u16_at(b, 4)? as usize, u16_at(b, 6)? as usize + u16_at(b, 8)? as usize + u16_at(b, 10)? as usize);
    let mut m = Message { response: flags & 0x8000 != 0, ..Default::default() };
    let mut at = 12;
    for _ in 0..qd {
        let (name, next) = name_at(b, at)?;
        m.questions.push((name, u16_at(b, next)?));
        at = next + 4;
    }
    for _ in 0..total {
        let (name, next) = name_at(b, at)?;
        let (ty, class) = (u16_at(b, next)?, u16_at(b, next + 2)?);
        let ttl = u32::from_be_bytes(b.get(next + 4..next + 8)?.try_into().ok()?);
        let len = u16_at(b, next + 8)? as usize;
        let start = next + 10;
        let d = b.get(start..start + len)?;
        let data = match ty {
            PTR => Data::Ptr(name_at(b, start)?.0),
            SRV if len >= 7 => Data::Srv { port: u16_at(d, 4)?, target: name_at(b, start + 6)?.0 },
            TXT => {
                let (mut items, mut i) = (Vec::new(), 0);
                while i < d.len() {
                    let n = d[i] as usize;
                    let s = d.get(i + 1..i + 1 + n)?;
                    if n > 0 {
                        items.push(String::from_utf8_lossy(s).into_owned());
                    }
                    i += 1 + n;
                }
                Data::Txt(items)
            }
            A if len == 4 => Data::A(Ipv4Addr::new(d[0], d[1], d[2], d[3])),
            AAAA if len == 16 => Data::Aaaa(Ipv6Addr::from(<[u8; 16]>::try_from(d).ok()?)),
            _ => Data::Other,
        };
        m.records.push(Record { name, ttl, flush: class & 0x8000 != 0, data });
        at = start + len;
    }
    Some(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn airdrop_dns_round_trip() {
        let recs = vec![
            Record { name: "_airdrop._tcp.local".into(), ttl: 4500, flush: false, data: Data::Ptr("abc123._airdrop._tcp.local".into()) },
            Record { name: "abc123._airdrop._tcp.local".into(), ttl: 120, flush: true, data: Data::Srv { port: 8770, target: "pc.local".into() } },
            Record { name: "abc123._airdrop._tcp.local".into(), ttl: 4500, flush: true, data: Data::Txt(vec!["flags=136".into()]) },
            Record { name: "pc.local".into(), ttl: 120, flush: true, data: Data::A(Ipv4Addr::new(192, 168, 1, 7)) },
            Record { name: "pc.local".into(), ttl: 120, flush: true, data: Data::Aaaa("fe80::1".parse().unwrap()) },
        ];
        let m = parse(&response(&recs)).unwrap();
        assert!(m.response);
        assert_eq!(m.records, recs);
        let q = parse(&query(&[("_airdrop._tcp.local", PTR)])).unwrap();
        assert!(!q.response);
        assert_eq!(q.questions, vec![("_airdrop._tcp.local".to_string(), PTR)]);
    }

    #[test]
    fn airdrop_dns_reads_compressed_names_and_survives_garbage() {
        // one PTR answer whose data points back at the question's name
        let mut b = vec![0, 0, 0x84, 0, 0, 1, 0, 1, 0, 0, 0, 0];
        put_name(&mut b, "_airdrop._tcp.local");
        b.extend_from_slice(&[0, 12, 0, 1]);
        b.extend_from_slice(&[0xC0, 12, 0, 12, 0, 1, 0, 0, 0, 10, 0, 6, 3, b'a', b'b', b'c', 0xC0, 12]);
        let m = parse(&b).unwrap();
        assert_eq!(m.records[0].data, Data::Ptr("abc._airdrop._tcp.local".into()));
        // a pointer to itself must not loop
        let mut bad = vec![0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0xC0, 12];
        bad.extend_from_slice(&[0, 12, 0, 1]);
        assert!(parse(&bad).is_none());
        for n in 0..b.len() {
            let _ = parse(&b[..n]);
        }
        assert!(same("A.Local.", "a.local"));
    }
}
