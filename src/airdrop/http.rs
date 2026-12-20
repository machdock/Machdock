//! The small part of HTTP/1.1 AirDrop uses: POST requests with a fixed-length or chunked body, kept-alive.

use std::io::{self, BufRead, Read, Write};

fn bad(m: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, m.to_string())
}

/// First line and headers (names in lower case). `None` when the other side closed the connection.
pub struct Head {
    pub line: String,
    pub headers: Vec<(String, String)>,
}

impl Head {
    pub fn get(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }
    /// The body that follows this head.
    pub fn body<'a, R: BufRead>(&self, r: &'a mut R) -> Body<'a, R> {
        let chunked = self.get("transfer-encoding").is_some_and(|v| v.to_ascii_lowercase().contains("chunked"));
        let len = self.get("content-length").and_then(|v| v.trim().parse().ok()).unwrap_or(0);
        Body { r, left: if chunked { 0 } else { len }, chunked, end: !chunked && len == 0, first: true }
    }
}

fn line<R: BufRead>(r: &mut R) -> io::Result<Option<String>> {
    let mut b = Vec::new();
    let n = r.by_ref().take(16 * 1024).read_until(b'\n', &mut b)?;
    if n == 0 {
        return Ok(None);
    }
    if b.last() != Some(&b'\n') {
        return Err(bad("Zeile zu lang"));
    }
    Ok(Some(String::from_utf8_lossy(&b).trim_end().to_string()))
}

pub fn read_head<R: BufRead>(r: &mut R) -> io::Result<Option<Head>> {
    let Some(first) = line(r)? else { return Ok(None) };
    let mut headers = Vec::new();
    loop {
        let l = line(r)?.ok_or_else(|| bad("Verbindung mitten in den Kopfzeilen beendet"))?;
        if l.is_empty() {
            return Ok(Some(Head { line: first, headers }));
        }
        if headers.len() > 200 {
            return Err(bad("zu viele Kopfzeilen"));
        }
        if let Some((k, v)) = l.split_once(':') {
            headers.push((k.trim().to_ascii_lowercase(), v.trim().to_string()));
        }
    }
}

/// Reads one message body and stops at its end, so the next request can follow on the same connection.
pub struct Body<'a, R: BufRead> {
    r: &'a mut R,
    left: u64,
    chunked: bool,
    end: bool,
    first: bool,
}

impl<R: BufRead> Body<'_, R> {
    /// Reads and drops what is left of the body.
    pub fn drain(&mut self) -> io::Result<()> {
        io::copy(self, &mut io::sink()).map(|_| ())
    }
}

impl<R: BufRead> Read for Body<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.end || buf.is_empty() {
            return Ok(0);
        }
        if self.left == 0 {
            // chunked: the size line of the next chunk
            if !self.first {
                line(self.r)?; // the line break after the chunk before
            }
            self.first = false;
            let l = line(self.r)?.ok_or_else(|| bad("Verbindung mitten im Inhalt beendet"))?;
            let size = u64::from_str_radix(l.split(';').next().unwrap_or("").trim(), 16).map_err(|_| bad("beschädigter Inhalt"))?;
            if size == 0 {
                while line(self.r)?.is_some_and(|l| !l.is_empty()) {}
                self.end = true;
                return Ok(0);
            }
            self.left = size;
        }
        let want = self.left.min(buf.len() as u64) as usize;
        let n = self.r.read(&mut buf[..want])?;
        if n == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        self.left -= n as u64;
        if self.left == 0 && !self.chunked {
            self.end = true;
        }
        Ok(n)
    }
}

/// Writes a body in chunks; `finish` ends it.
pub struct Chunked<W: Write>(pub W);

impl<W: Write> Chunked<W> {
    pub fn finish(mut self) -> io::Result<W> {
        self.0.write_all(b"0\r\n\r\n")?;
        self.0.flush()?;
        Ok(self.0)
    }
}

impl<W: Write> Write for Chunked<W> {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        if b.is_empty() {
            return Ok(0);
        }
        write!(self.0, "{:x}\r\n", b.len())?;
        self.0.write_all(b)?;
        self.0.write_all(b"\r\n")?;
        Ok(b.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

pub fn status_of(line: &str) -> u16 {
    line.split_whitespace().nth(1).and_then(|s| s.parse().ok()).unwrap_or(0)
}

pub fn write_response<W: Write>(w: &mut W, status: u16, body: &[u8]) -> io::Result<()> {
    let text = match status {
        200 => "OK",
        401 => "Unauthorized",
        404 => "Not Found",
        _ => "Error",
    };
    write!(w, "HTTP/1.1 {status} {text}\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: keep-alive\r\n\r\n", body.len())?;
    w.write_all(body)?;
    w.flush()
}

pub fn write_request_head<W: Write>(w: &mut W, path: &str, host: &str, content_type: &str, length: Option<usize>) -> io::Result<()> {
    write!(w, "POST {path} HTTP/1.1\r\nHost: {host}\r\nContent-Type: {content_type}\r\nConnection: keep-alive\r\nAccept: */*\r\nUser-Agent: AirDrop/1.0\r\nAccept-Language: en-us\r\n")?;
    match length {
        Some(n) => write!(w, "Content-Length: {n}\r\n\r\n"),
        None => write!(w, "Transfer-Encoding: chunked\r\n\r\n"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::BufReader;

    #[test]
    fn airdrop_http_two_requests_on_one_connection() {
        let mut wire = Vec::new();
        write_request_head(&mut wire, "/Ask", "h", "application/octet-stream", Some(3)).unwrap();
        wire.extend_from_slice(b"abc");
        write_request_head(&mut wire, "/Upload", "h", "application/x-cpio", None).unwrap();
        let mut c = Chunked(Vec::new());
        c.write_all(b"Hallo ").unwrap();
        c.write_all(&vec![b'x'; 70_000]).unwrap();
        wire.extend(c.finish().unwrap());
        let mut r = BufReader::with_capacity(512, &wire[..]);
        let h = read_head(&mut r).unwrap().unwrap();
        assert_eq!(h.line, "POST /Ask HTTP/1.1");
        let mut b = Vec::new();
        h.body(&mut r).read_to_end(&mut b).unwrap();
        assert_eq!(b, b"abc");
        let h = read_head(&mut r).unwrap().unwrap();
        assert!(h.line.starts_with("POST /Upload"));
        let mut b = Vec::new();
        h.body(&mut r).read_to_end(&mut b).unwrap();
        assert_eq!(b.len(), 70_006);
        assert!(read_head(&mut r).unwrap().is_none());
    }
}
