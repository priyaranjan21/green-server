//! Cloudflare quick tunnels. The program is `cloudflared`.
use super::{Job, Shared, Tunnel, door_numbers, failed, held, last_words, lines, tool::Tool};
use crate::{Error, Result, download, guest, pending::Provider, proxy};
use std::{
    io::Write,
    net::{Shutdown, TcpStream},
    path::PathBuf,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

const SERVICE: &str = "https://api.trycloudflare.com/tunnel";
const EDGES: [&str; 2] = ["region1.v2.argotunnel.com", "region2.v2.argotunnel.com"];
const EDGE_PORT: u16 = 7844;
const NAME_LIMIT: Duration = Duration::from_secs(180);
/// Sign-in keys for invited visitors, and the tunnel program's start settings.
const NAMES: &[&str] = &["login.trycloudflare.com", "api.cftunnel.com"];

/// Quick tunnels: a temporary address without an account.
pub struct Cloudflare {
    tool: Tool,
    /// Reaches only `NAMES`. Started once it is needed.
    filter: Mutex<Option<u16>>,
}

/// A tunnel that belongs to someone's account.
pub struct Named {
    pub address: String,
    pub tunnel: String,
    /// What the tunnel program needs to carry this one tunnel, as JSON.
    pub credentials: String,
}

impl Cloudflare {
    pub fn new(folder: PathBuf) -> Self {
        Self {
            tool: Tool {
                folder,
                file: "cloudflared-2026.12.2",
                url: "https://github.com/cloudflare/cloudflared/releases/download/2026.12.2/cloudflared-linux-amd64",
                sha256: "758796d8fdea3c095a6899865e50a7a80b99d12d63a6e0e881ac14dcb1da51c2",
                loading: Mutex::default(),
            },
            filter: Mutex::default(),
        }
    }

    /// Works until the link ends. Without `named`, Cloudflare gives a new address.
    pub fn carry(&self, job: &Job, named: Option<&Named>) -> Result<()> {
        let path = self.tool.place(&job.machine, &job.id, &job.shared.closed)?;
        let web = {
            let mut filter = held(&self.filter);
            match *filter {
                Some(port) => port,
                None => *filter.insert(proxy::start(Some(NAMES))?),
            }
        };
        let protected = !job.allowed.is_empty();
        let service = job
            .shared
            .door(move |shared, client| address(shared, client, protected))?;
        let edge = job.shared.door(edge)?;
        let inside: [u16; 4] = door_numbers();
        let doors = [(inside[0], edge), (inside[1], service), (inside[2], web)];
        let numbers = [job.port, inside[0], inside[1], inside[2]].map(|number| number.to_string());
        let mail = job.allowed.join(",");
        let script = include_str!("cloudflare.sh");
        let mut argv = vec!["sudo", "bash", "-c", script, "cloudflare.sh", &path];
        argv.extend(numbers.iter().map(String::as_str));
        argv.push(&mail);
        let own = inside[3].to_string();
        if let Some(named) = named {
            argv.extend([
                &named.tunnel,
                &own,
                include_str!("https.py"),
                &named.address,
            ]);
        }
        let key = named.map_or("", |named| &named.credentials);
        if let Some(named) = named {
            job.shared.has_address(format!("https://{}", named.address));
        }
        let mut process =
            guest::with_doors(&job.machine, &job.id, &doors, &argv, key).map_err(failed)?;
        let output = process.stderr.take().ok_or_else(|| failed("no output"))?;
        if !job.shared.started(process) {
            return Ok(());
        }
        let mut words = Vec::new();
        let ended = AtomicBool::new(false);
        std::thread::scope(|scope| {
            let mut watching = false;
            for line in lines(output) {
                if line.contains("Registered tunnel connection") {
                    if !watching {
                        watching = true;
                        scope.spawn(|| watch_name(job, &ended));
                    }
                } else if !line.contains(" INF ") {
                    words.push(line);
                }
            }
            ended.store(true, Ordering::SeqCst);
        });
        Err(last_words(&words))
    }
}

impl Tunnel for Cloudflare {
    fn about(&self) -> Provider {
        Provider {
            id: "cloudflare",
            name: "Cloudflare",
            terms: "https://www.cloudflare.com/website-terms/",
            privacy: "https://www.cloudflare.com/privacypolicy/",
            invitations: true,
            needs_account: false,
            devices: None,
            own_address: false,
            cost: "Free",
            warning: None,
        }
    }

    fn run(&self, job: &Job) -> Result<()> {
        self.carry(job, None)
    }
}

/// Calls the link live only when its public name exists. Cloudflare connects the
/// tunnel first, and in December 2026 some new names never appeared.
fn watch_name(job: &Job, ended: &AtomicBool) {
    job.shared.answered();
    let started = Instant::now();
    let over = || ended.load(Ordering::SeqCst) || job.shared.closed.load(Ordering::SeqCst);
    while !over() {
        let url = job.shared.address().unwrap_or_default();
        if name_exists(url.trim_start_matches("https://")) {
            return job.connected();
        }
        if started.elapsed() > NAME_LIMIT {
            let error = Error::new(
                "name",
                "Cloudflare connected the link, but its new address does not work. Try again later.",
                format!("no public name after {} seconds", NAME_LIMIT.as_secs()),
            );
            (job.note)(error.to_string());
            return job.shared.fail(error);
        }
        for _ in 0..20 {
            if over() {
                return;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }
}

/// Asks a public resolver directly. This computer's own resolver would remember a
/// "no such name" for a while, and the link would then seem broken here.
fn name_exists(host: &str) -> bool {
    let url = format!("https://cloudflare-dns.com/dns-query?name={host}&type=A");
    let answer = download::agent()
        .get(url)
        .header("accept", "application/dns-json")
        .config()
        .timeout_global(Some(Duration::from_secs(10)))
        .build()
        .call();
    answer
        .ok()
        .and_then(|mut answer| answer.body_mut().read_to_vec().ok())
        .is_some_and(|text| has_answer(&text))
}

fn has_answer(text: &[u8]) -> bool {
    serde_json::from_slice::<serde_json::Value>(text)
        .is_ok_and(|found| found["Status"] == 0 && found["Answer"].is_array())
}

/// Asks Cloudflare for an address. The tunnel program would do this itself, but
/// it ignores proxy settings for this one request. The engine also decides here
/// whether visitors must sign in, not the server.
fn address(shared: &Shared, mut client: TcpStream, protected: bool) -> std::io::Result<()> {
    client.set_read_timeout(Some(Duration::from_secs(10)))?;
    let mut held_bytes = Vec::new();
    let head = proxy::next_head(&mut client, &mut held_bytes)?.unwrap_or_default();
    let head = String::from_utf8_lossy(&head);
    if !head.starts_with("POST /tunnel HTTP/1.1\r\n") {
        return client.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
    }
    let body: &[u8] = if protected {
        br#"{"auth_mode":"otp"}"#
    } else {
        b""
    };
    let answer = download::agent()
        .post(SERVICE)
        .config()
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(14)))
        .build()
        .header("Content-Type", "application/json")
        .header("User-Agent", "cloudflared/2026.12.2")
        .send(body)
        .map_err(std::io::Error::other);
    let mut answer = match answer {
        Ok(answer) => answer,
        Err(error) => {
            shared.fail(failed(error));
            return Ok(());
        }
    };
    let code = answer.status().as_u16();
    let text = answer
        .body_mut()
        .with_config()
        .limit(1 << 20)
        .read_to_vec()
        .map_err(std::io::Error::other)?;
    if let Some(host) = hostname(&text) {
        shared.has_address(format!("https://{host}"));
    }
    write!(
        client,
        "HTTP/1.1 {code} Answer\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        text.len()
    )?;
    client.write_all(&text)
}

/// Carries the tunnel's encrypted connection. The program checks Cloudflare's
/// certificate itself, so nothing here can read or change what passes.
fn edge(shared: &Shared, client: TcpStream) -> std::io::Result<()> {
    let server = EDGES
        .iter()
        .find_map(|name| proxy::connect_public(name, EDGE_PORT).ok())
        .ok_or(std::io::ErrorKind::NotConnected)?;
    server.set_nodelay(true)?;
    client.set_nodelay(true)?;
    shared.keep(&client)?;
    shared.keep(&server)?;
    let (mut from, mut to) = (server.try_clone()?, client.try_clone()?);
    let answers = std::thread::spawn(move || {
        let _ = std::io::copy(&mut from, &mut to);
        let _ = to.shutdown(Shutdown::Both);
    });
    let _ = std::io::copy(&mut &client, &mut &server);
    let _ = server.shutdown(Shutdown::Both);
    let _ = answers.join();
    Ok(())
}

/// The address in Cloudflare's answer, if it is one that people can be shown.
fn hostname(answer: &[u8]) -> Option<String> {
    let answer: serde_json::Value = serde_json::from_slice(answer).ok()?;
    let host = answer["result"]["hostname"].as_str()?;
    let host = host.strip_prefix("https://").unwrap_or(host);
    let name = host.strip_suffix(".trycloudflare.com")?;
    let valid = !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    valid.then(|| host.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_quick_tunnel_addresses_are_shown() {
        let answer = |host: &str| format!(r#"{{"success":true,"result":{{"hostname":"{host}"}}}}"#);
        assert_eq!(
            hostname(answer("green-tea-one.trycloudflare.com").as_bytes()).as_deref(),
            Some("green-tea-one.trycloudflare.com")
        );
        for bad in [
            "evil.example.com",
            ".trycloudflare.com",
            "a/b.trycloudflare.com",
        ] {
            assert_eq!(hostname(answer(bad).as_bytes()), None, "{bad}");
        }
        assert_eq!(hostname(b"{}"), None);
    }

    #[test]
    fn a_missing_name_is_not_an_answer() {
        assert!(has_answer(
            br#"{"Status":0,"Answer":[{"data":"104.16.0.1"}]}"#
        ));
        assert!(!has_answer(br#"{"Status":3,"Authority":[{"data":"ns"}]}"#));
        assert!(!has_answer(br#"{"Status":0}"#));
        assert!(!has_answer(b"<html>"));
    }
}
