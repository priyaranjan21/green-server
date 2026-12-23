//! The only way out for a server that may use the web. Servers have no network
//! route of their own. This filter connects to public internet addresses on the
//! web ports, and never to this computer or to devices on its network.
use crate::{Error, Result};
use std::{
    io::{Read, Write},
    net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread::JoinHandle,
    time::Duration,
};

const HEADER_LIMIT: usize = 64 * 1024;
const CONNECTIONS: usize = 512;
const PORTS: [u16; 2] = [80, 443];
/// Long silences are normal, for example while a registry prepares a download.
const QUIET: Duration = Duration::from_secs(15 * 60);

/// Starts the filter on a free loopback port and returns that port. With `only`,
/// it reaches these names and no others.
pub fn start(only: Option<&'static [&'static str]>) -> Result<u16> {
    let failed =
        |error: std::io::Error| Error::new("proxy", "The internet filter could not start.", error);
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(failed)?;
    let port = listener.local_addr().map_err(failed)?.port();
    let open = Arc::new(AtomicUsize::new(0));
    std::thread::spawn(move || {
        for client in listener.incoming().flatten() {
            if open.load(Ordering::Relaxed) >= CONNECTIONS {
                continue;
            }
            open.fetch_add(1, Ordering::Relaxed);
            let open = open.clone();
            std::thread::spawn(move || {
                let _ = serve(client, only);
                open.fetch_sub(1, Ordering::Relaxed);
            });
        }
    });
    Ok(port)
}

/// IPv4 only: a home device can have a public IPv6 address, which would look
/// the same as an internet address.
fn public(address: Ipv4Addr) -> bool {
    let [a, b, c, _] = address.octets();
    !(address.is_private()
        || address.is_loopback()
        || address.is_link_local()
        || address.is_documentation()
        || a == 0
        || a >= 224
        || (a == 100 && (64..128).contains(&b))
        || (a == 192 && b == 0 && c == 0)
        || (a == 198 && (b == 18 || b == 19)))
}

struct Head {
    host: String,
    port: u16,
    /// What to send on, for plain HTTP. Absent for CONNECT.
    forward: Option<Vec<u8>>,
    /// Bytes that follow the head. None means that the length is not known.
    body: Option<u64>,
}

fn split_host(authority: &str, default: Option<u16>) -> Option<(String, u16)> {
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) => (host, port.parse().ok()?),
        None => (authority, default?),
    };
    let valid = !host.is_empty()
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b));
    valid.then(|| (host.to_owned(), port))
}

fn parse(head: &str) -> Option<Head> {
    let mut lines = head.split("\r\n");
    let mut first = lines.next()?.split(' ');
    let (method, target, version) = (first.next()?, first.next()?, first.next()?);
    if method == "CONNECT" {
        let (host, port) = split_host(target, None)?;
        return Some(Head {
            host,
            port,
            forward: None,
            body: None,
        });
    }
    let rest = target.strip_prefix("http://")?;
    let (authority, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let (host, port) = split_host(authority, Some(80))?;
    let path = if path.is_empty() { "/" } else { path };
    let mut forward = format!("{method} {path} {version}\r\n");
    let mut body = Some(0);
    for line in lines.filter(|line| !line.is_empty()) {
        let (name, value) = line.split_once(':')?;
        match name.to_ascii_lowercase().as_str() {
            "proxy-connection" | "proxy-authorization" => continue,
            "content-length" => body = Some(value.trim().parse().ok()?),
            "transfer-encoding" | "upgrade" => body = None,
            _ => {}
        }
        forward += line;
        forward += "\r\n";
    }
    Some(Head {
        host,
        port,
        forward: Some((forward + "\r\n").into()),
        body,
    })
}

fn refuse(client: &mut TcpStream, status: &str, reason: &str) -> std::io::Result<()> {
    write!(
        client,
        "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{reason}",
        reason.len()
    )
}

/// Reads up to the end of the next request head. None means that the client left.
pub fn next_head(client: &mut TcpStream, held: &mut Vec<u8>) -> std::io::Result<Option<Vec<u8>>> {
    loop {
        if let Some(at) = held.windows(4).position(|part| part == b"\r\n\r\n") {
            let rest = held.split_off(at + 4);
            return Ok(Some(std::mem::replace(held, rest)));
        }
        let mut buffer = [0; 4096];
        let count = client.read(&mut buffer)?;
        if count == 0 || held.len() + count > HEADER_LIMIT {
            return Ok(None);
        }
        held.extend(&buffer[..count]);
    }
}

/// Connects to a name's public IPv4 address, whatever the port.
pub fn connect_public(host: &str, port: u16) -> std::io::Result<TcpStream> {
    (host, port)
        .to_socket_addrs()?
        .filter(|a| matches!(a.ip(), IpAddr::V4(ip) if public(ip)))
        .find_map(|address| TcpStream::connect_timeout(&address, Duration::from_secs(10)).ok())
        .ok_or_else(|| std::io::ErrorKind::NotConnected.into())
}

/// The checked address is the one that gets connected, so a name cannot change
/// its meaning in between. An error is the answer for the client.
fn reach(host: &str, port: u16) -> std::result::Result<TcpStream, (&'static str, &'static str)> {
    if !PORTS.contains(&port) {
        return Err((
            "403 Forbidden",
            "Green Server only allows web ports 80 and 443.\n",
        ));
    }
    let addresses: Vec<SocketAddr> = (host, port)
        .to_socket_addrs()
        .map(|found| {
            found
                .filter(|a| matches!(a.ip(), IpAddr::V4(ip) if public(ip)))
                .collect()
        })
        .unwrap_or_default();
    if addresses.is_empty() {
        return Err((
            "403 Forbidden",
            "Green Server found no public internet address for this name.\n",
        ));
    }
    addresses
        .iter()
        .find_map(|address| TcpStream::connect_timeout(address, Duration::from_secs(10)).ok())
        .ok_or(("502 Bad Gateway", "The website did not answer.\n"))
}

/// One website connection and the thread that carries its answers back.
struct Website {
    host: String,
    port: u16,
    stream: TcpStream,
    answers: JoinHandle<()>,
    /// True once the end of this connection is our own wish.
    ending: Arc<AtomicBool>,
}

impl Website {
    fn open(
        client: &TcpStream,
        host: String,
        port: u16,
        stream: TcpStream,
    ) -> std::io::Result<Self> {
        stream.set_nodelay(true)?;
        stream.set_read_timeout(Some(QUIET))?;
        let (mut from, mut to) = (stream.try_clone()?, client.try_clone()?);
        let ending = Arc::new(AtomicBool::new(false));
        let ours = ending.clone();
        let answers = std::thread::spawn(move || {
            let _ = std::io::copy(&mut from, &mut to);
            if !ours.load(Ordering::SeqCst) {
                // The website hung up, so a client still waiting must hear of it.
                let _ = to.shutdown(Shutdown::Both);
            }
        });
        Ok(Self {
            host,
            port,
            stream,
            answers,
            ending,
        })
    }

    /// Asks for nothing more and waits for the answers that are still due.
    fn finish(self) {
        self.ending.store(true, Ordering::SeqCst);
        let _ = self.stream.shutdown(Shutdown::Write);
        let _ = self.answers.join();
    }
}

/// A name in the list that starts with a dot stands for every name below it.
fn listed(names: &[&str], host: &str) -> bool {
    names.iter().any(|name| {
        host == *name || (name.starts_with('.') && host.to_ascii_lowercase().ends_with(name))
    })
}

fn serve(mut client: TcpStream, only: Option<&'static [&'static str]>) -> std::io::Result<()> {
    client.set_nodelay(true)?;
    client.set_read_timeout(Some(QUIET))?;
    let mut held = Vec::new();
    let mut website: Option<Website> = None;
    // Requests are passed on as they arrive, without waiting for earlier answers.
    while let Some(head) = next_head(&mut client, &mut held)? {
        let request = std::str::from_utf8(&head).ok().and_then(parse);
        let Some(request) = request else {
            if let Some(open) = website.take() {
                open.finish();
            }
            return refuse(
                &mut client,
                "400 Bad Request",
                "Green Server did not understand this request.\n",
            );
        };
        // A website may end an idle connection. The client then has to start again,
        // because an answer that was already due could be missing.
        if website
            .as_ref()
            .is_some_and(|open| open.answers.is_finished())
        {
            break;
        }
        let same = website
            .as_ref()
            .is_some_and(|open| open.host == request.host && open.port == request.port);
        if !same || request.forward.is_none() {
            if let Some(open) = website.take() {
                open.finish();
            }
            if only.is_some_and(|names| !listed(names, &request.host)) {
                return refuse(
                    &mut client,
                    "403 Forbidden",
                    "Green Server does not allow this name here.\n",
                );
            }
            let stream = match reach(&request.host, request.port) {
                Ok(stream) => stream,
                Err((status, reason)) => return refuse(&mut client, status, reason),
            };
            if request.forward.is_none() {
                client.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")?;
            }
            website = Some(Website::open(&client, request.host, request.port, stream)?);
        }
        let Some(open) = website.as_mut() else { break };
        if let Some(forward) = &request.forward {
            open.stream.write_all(forward)?;
        }
        match request.body {
            Some(length) => {
                let ready = held
                    .len()
                    .min(usize::try_from(length).unwrap_or(usize::MAX));
                open.stream.write_all(&held[..ready])?;
                held.drain(..ready);
                std::io::copy(&mut (&client).take(length - ready as u64), &mut open.stream)?;
            }
            None => {
                open.stream.write_all(&held)?;
                // The website may finish first. Closing then ends this copy too.
                let ended = open.stream.try_clone()?;
                let mut from = client.try_clone()?;
                let mut to = open.stream.try_clone()?;
                let upload = std::thread::spawn(move || {
                    let _ = std::io::copy(&mut from, &mut to);
                    let _ = to.shutdown(Shutdown::Write);
                });
                if let Some(open) = website.take() {
                    let _ = open.answers.join();
                }
                let _ = client.shutdown(Shutdown::Both);
                let _ = ended.shutdown(Shutdown::Both);
                let _ = upload.join();
                return Ok(());
            }
        }
    }
    if let Some(open) = website.take() {
        open.finish();
    }
    let _ = client.shutdown(Shutdown::Both);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_internet_addresses_are_public() {
        for text in [
            "127.0.0.1",
            "10.0.2.2",
            "192.168.1.1",
            "172.16.0.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "224.0.0.1",
            "255.255.255.255",
            "198.18.0.1",
        ] {
            assert!(!public(text.parse().unwrap()), "{text}");
        }
        assert!(public("1.1.1.1".parse().unwrap()) && public("185.125.190.36".parse().unwrap()));
    }

    #[test]
    fn requests_are_understood_and_rewritten() {
        let connect = parse("CONNECT example.com:443 HTTP/1.1\r\n\r\n").unwrap();
        assert_eq!((connect.host.as_str(), connect.port), ("example.com", 443));
        let head = "GET http://example.com/a?b HTTP/1.1\r\nHost: example.com\r\nProxy-Connection: x\r\n\r\n";
        let sent = String::from_utf8(parse(head).unwrap().forward.unwrap()).unwrap();
        assert_eq!(sent, "GET /a?b HTTP/1.1\r\nHost: example.com\r\n\r\n");
        for bad in [
            "GET / HTTP/1.1\r\n\r\n",
            "CONNECT [::1]:443 HTTP/1.1\r\n\r\n",
            "CONNECT a b\r\n\r\n",
            "",
        ] {
            assert!(parse(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn this_computer_is_refused() {
        let secret = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        for target in [
            format!("127.0.0.1:{secret}"),
            "127.0.0.1:80".into(),
            "localhost:443".into(),
        ] {
            let mut client = TcpStream::connect(("127.0.0.1", start(None).unwrap())).unwrap();
            write!(client, "CONNECT {target} HTTP/1.1\r\n\r\n").unwrap();
            let mut answer = String::new();
            client.read_to_string(&mut answer).unwrap();
            assert!(answer.starts_with("HTTP/1.1 403"), "{target}: {answer}");
        }
    }

    #[test]
    fn a_filter_for_a_few_names_refuses_every_other_name() {
        let port = start(Some(&["allowed.invalid", ".below.invalid"])).unwrap();
        let ask = |request: &str| {
            let mut client = TcpStream::connect(("127.0.0.1", port)).unwrap();
            client.write_all(request.as_bytes()).unwrap();
            let mut answer = String::new();
            client.read_to_string(&mut answer).unwrap();
            answer
        };
        for request in [
            "CONNECT example.com:443 HTTP/1.1\r\n\r\n",
            "GET http://example.com/ HTTP/1.1\r\n\r\n",
            "CONNECT notbelow.invalid:443 HTTP/1.1\r\n\r\n",
            "CONNECT allowed.invalid.example.com:443 HTTP/1.1\r\n\r\n",
        ] {
            assert!(
                ask(request).contains("does not allow this name"),
                "{request}"
            );
        }
        // An allowed name gets past that rule. This one does not exist.
        let answer = ask("CONNECT allowed.invalid:443 HTTP/1.1\r\n\r\n");
        assert!(answer.contains("no public internet address"), "{answer}");
    }
}
