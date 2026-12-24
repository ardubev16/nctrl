//! A tiny web server that hands the app to FBI's "Scan QR Code" installer.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use qrcode::{Color, EcLevel, QrCode};

const FILE: &str = "/nctrl.cia";
/// Requests longer than this are not from FBI.
const MAX_REQUEST: u64 = 8 * 1024;

/// The address of this PC on the network it would use to reach `target`. Sends nothing.
pub fn local_ip(target: Option<IpAddr>) -> Result<IpAddr> {
    let target = target.unwrap_or(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1)));
    let socket = UdpSocket::bind("0.0.0.0:0")?;
    socket
        .connect((target, 9))
        .and_then(|()| socket.local_addr())
        .map(|address| address.ip())
        .context("could not find this PC's address: pass it with --address")
}

pub fn url(address: SocketAddr) -> String {
    format!("http://{address}{FILE}")
}

/// Draws a QR code that scans on dark and light terminals alike.
pub fn qr(text: &str) -> Result<String> {
    const MARGIN: usize = 4;
    let code = QrCode::with_error_correction_level(text, EcLevel::L)?;
    let width = code.width();
    let is_dark = |x: usize, y: usize| {
        let inside = |v: usize| (MARGIN..MARGIN + width).contains(&v);
        inside(x) && inside(y) && code[(x - MARGIN, y - MARGIN)] == Color::Dark
    };
    let mut out = String::new();
    for y in (0..width + 2 * MARGIN).step_by(2) {
        out.push_str("\x1b[38;2;0;0;0;48;2;255;255;255m");
        for x in 0..width + 2 * MARGIN {
            out.push(match (is_dark(x, y), is_dark(x, y + 1)) {
                (true, true) => '█',
                (true, false) => '▀',
                (false, true) => '▄',
                (false, false) => ' ',
            });
        }
        out.push_str("\x1b[0m\n");
    }
    Ok(out)
}

/// Serves the file until the process is stopped.
pub fn serve(listener: &TcpListener, cia: Vec<u8>) -> Result<()> {
    let cia = Arc::new(cia);
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        let cia = Arc::clone(&cia);
        std::thread::spawn(move || {
            let peer = stream
                .peer_addr()
                .map(|a| a.ip().to_string())
                .unwrap_or_default();
            match answer(stream, &cia) {
                Ok(Some(sent)) => println!("Sent {sent} bytes to {peer}."),
                Ok(None) => {}
                Err(e) => eprintln!("Transfer to {peer} failed: {e}"),
            }
        });
    }
    Ok(())
}

/// Answers one request. Returns how much of the file was sent.
fn answer(mut stream: TcpStream, cia: &[u8]) -> std::io::Result<Option<usize>> {
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    stream.set_write_timeout(Some(Duration::from_secs(60)))?;
    let mut lines = BufReader::new(Read::by_ref(&mut stream).take(MAX_REQUEST)).lines();
    let request = lines.next().transpose()?.unwrap_or_default();
    let mut range = None;
    for line in lines {
        let line = line?;
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("range")
        {
            range = parse_range(value.trim(), cia.len());
        }
    }

    let mut words = request.split(' ');
    let (method, path) = (
        words.next().unwrap_or_default(),
        words.next().unwrap_or_default(),
    );
    if path != FILE || !matches!(method, "GET" | "HEAD") {
        stream.write_all(
            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        )?;
        return Ok(None);
    }
    let (status, content_range, body) = match range {
        Some((start, end)) => {
            let header = format!("Content-Range: bytes {start}-{end}/{}\r\n", cia.len());
            ("206 Partial Content", header, &cia[start..=end])
        }
        None => ("200 OK", String::new(), cia),
    };
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: application/octet-stream\r\n\
         Content-Length: {}\r\n{content_range}Accept-Ranges: bytes\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    if method == "HEAD" {
        return Ok(None);
    }
    stream.write_all(body)?;
    Ok(Some(body.len()))
}

/// Understands `bytes=A-B` and `bytes=A-`. Anything else gets the whole file.
fn parse_range(value: &str, len: usize) -> Option<(usize, usize)> {
    let (start, end) = value.strip_prefix("bytes=")?.split_once('-')?;
    let start: usize = start.parse().ok()?;
    let last = len.checked_sub(1)?;
    let end = if end.is_empty() {
        last
    } else {
        end.parse::<usize>().ok()?.min(last)
    };
    (start <= end).then_some((start, end))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(text: &str) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        client.write_all(text.as_bytes()).unwrap();
        answer(listener.accept().unwrap().0, b"0123456789").unwrap();
        let mut out = String::new();
        client.read_to_string(&mut out).unwrap();
        out
    }

    #[test]
    fn serves_only_the_app() {
        let whole = request("GET /nctrl.cia HTTP/1.1\r\nHost: x\r\n\r\n");
        assert!(whole.starts_with("HTTP/1.1 200 OK\r\n") && whole.ends_with("\r\n\r\n0123456789"));
        assert!(whole.contains("Content-Length: 10\r\n"));
        let head = request("HEAD /nctrl.cia HTTP/1.1\r\n\r\n");
        assert!(head.contains("Content-Length: 10\r\n") && head.ends_with("\r\n\r\n"));
        assert!(request("GET /etc/passwd HTTP/1.1\r\n\r\n").starts_with("HTTP/1.1 404"));
    }

    #[test]
    fn supports_ranges() {
        let part = request("GET /nctrl.cia HTTP/1.1\r\nRange: bytes=2-4\r\n\r\n");
        assert!(part.contains("Content-Range: bytes 2-4/10") && part.ends_with("\r\n\r\n234"));
        assert_eq!(parse_range("bytes=5-", 10), Some((5, 9)));
        assert_eq!(parse_range("bytes=5-99", 10), Some((5, 9)));
        assert_eq!(parse_range("bytes=10-", 10), None);
        assert_eq!(parse_range("bytes=0-", 0), None);
    }

    #[test]
    fn the_qr_code_has_a_quiet_margin() {
        let code = qr("http://192.168.1.10:8080/nctrl.cia").unwrap();
        let first = code.lines().next().unwrap();
        assert!(!first.contains(['█', '▀', '▄']));
    }
}
