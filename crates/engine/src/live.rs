//! Puts one website port of a server on the internet through a tunnel provider.
//! The provider's program runs inside the server. It has no network of its own,
//! so all it can reach are the doors that are opened here, and closing them ends
//! the link whatever happens inside the server.
mod cloudflare;
mod domain;
mod tailscale;
mod tool;

use crate::{
    Error, Result,
    backend::Machine,
    pending::{Account, Live, LiveState, Provider},
};
use std::{
    io::{BufRead, BufReader, Read},
    net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream},
    path::Path,
    process::Child,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

const CONNECT_LIMIT: Duration = Duration::from_secs(90);

fn held<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn failed(detail: impl ToString) -> Error {
    Error::new(
        "live",
        "The public link could not be made.",
        readable(&detail.to_string()),
    )
}

/// Error text for people. Some companies answer with a whole web page. Of that, only
/// the first plain sentence stays, after the words that came before it.
fn readable(text: &str) -> String {
    const LONGEST: usize = 300;
    let text = text.replace("\\u003c", "<").replace("\\u003e", ">");
    // Lower case for ASCII only, so that every position stays the same.
    let small = text.to_ascii_lowercase();
    let marks = [
        "<!doctype",
        "<html",
        "<head",
        "<body",
        "<svg",
        "<img",
        "<style",
        "<script",
        "<div",
        "<p>",
        "<h1",
        "<title",
        "data:image",
    ];
    let Some(start) = marks.iter().filter_map(|mark| small.find(mark)).min() else {
        return text;
    };
    let (mut words, mut at) = (String::new(), start);
    while at < text.len() {
        let rest = &small[at..];
        if rest.starts_with('<') {
            // The content of these is code, or the title of a browser tab.
            let hidden = ["head", "style", "script", "svg", "title"]
                .iter()
                .find(|name| {
                    let after = rest[1..].strip_prefix(**name);
                    after.is_some_and(|after| after.starts_with([' ', '>', '\n', '\t', '\r']))
                });
            let end = match hidden {
                Some(name) => rest.find(&format!("</{name}")).unwrap_or(rest.len()),
                None => 0,
            };
            at += rest[end..]
                .find('>')
                .map_or(rest.len(), |close| end + close + 1);
            words.push(' ');
        } else {
            let end = rest.find('<').unwrap_or(rest.len());
            words.push_str(&text[at..at + end]);
            at += end;
        }
    }
    // Very long words are pictures or keys.
    let words: Vec<&str> = words
        .split_whitespace()
        .filter(|word| word.len() <= 60 && !word.contains("data:image"))
        .collect();
    let words = words.join(" ");
    let sentence = words
        .find(". ")
        .map_or(words.as_str(), |end| &words[..=end]);
    let before = text[..start].trim();
    let mut short = match (before.is_empty(), sentence.is_empty()) {
        (true, true) => "The answer was a web page without a message.".to_owned(),
        (false, true) => before.to_owned(),
        (true, false) => sentence.to_owned(),
        (false, false) => format!("{before} {sentence}"),
    };
    if short.chars().count() > LONGEST {
        short = short.chars().take(LONGEST).collect::<String>() + "...";
    }
    short
}

/// A company that carries public links. Each one brings its own program and rules.
pub trait Tunnel: Send + Sync {
    fn about(&self) -> Provider;
    /// The person's own addresses that were made here and still exist.
    fn addresses(&self) -> Vec<String> {
        Vec::new()
    }
    /// Removes one of `addresses` from the person's account.
    fn remove_address(&self, address: &str) -> Result<()> {
        Err(Error::new(
            "address",
            "This provider has no addresses to remove.",
            address,
        ))
    }
    /// Works until the link ends. An error is the reason why it ended.
    fn run(&self, job: &Job) -> Result<()>;
    /// Starts connecting an account for all servers, and returns the page to open.
    fn connect(&self) -> Result<String> {
        Err(Error::new(
            "sign_in",
            "This provider has no account to connect here.",
            self.about().name,
        ))
    }
    fn account(&self) -> Account {
        Account::default()
    }
    fn disconnect(&self) -> Result<()> {
        Ok(())
    }
    /// Removes a running server from the person's account.
    fn sign_out(&self, _machine: &Machine, _id: &str) -> Result<()> {
        Ok(())
    }
}

/// `tools` is where downloaded programs are kept. They only run inside servers.
pub fn tunnels(tools: &Path) -> Vec<Arc<dyn Tunnel>> {
    let cloudflare = Arc::new(cloudflare::Cloudflare::new(tools.to_owned()));
    vec![
        cloudflare.clone(),
        Arc::new(tailscale::Tailscale::new(tools.to_owned())),
        Arc::new(domain::Domain::new(tools.to_owned(), cloudflare)),
    ]
}

/// What one link is for.
pub struct Job {
    machine: Machine,
    id: String,
    port: u16,
    allowed: Vec<String>,
    /// The address that the person chose, for providers with `own_address`.
    address: Option<String>,
    shared: Arc<Shared>,
    note: Box<dyn Fn(String) + Send + Sync>,
    /// Remembers that this server may now be in an account.
    account: Box<dyn Fn() + Send + Sync>,
}

impl Job {
    fn connected(&self) {
        if let Some(url) = self.shared.connected() {
            (self.note)(format!("Port {} is public at {url}.", self.port));
        }
    }
}

/// Free port numbers inside a server for the doors, below the range that Linux and
/// Kubernetes hand out themselves. A taken number makes the link fail, not leak.
fn door_numbers<const N: usize>() -> [u16; N] {
    let first = 20000 + (uuid::Uuid::new_v4().as_u128() % 9900) as u16;
    std::array::from_fn(|index| first + index as u16)
}

fn lines(output: impl Read) -> impl Iterator<Item = String> {
    BufReader::new(output)
        .split(b'\n')
        .map_while(std::io::Result::ok)
        .map(|line| String::from_utf8_lossy(&line).trim().to_owned())
        .filter(|line| !line.is_empty())
}

/// Why a program ended, in its own words.
fn last_words(words: &[String]) -> Error {
    let words = readable(&words.join("\n"));
    let lines: Vec<&str> = words.lines().collect();
    let last = &lines[lines.len().saturating_sub(10)..];
    Error::new("live", "The public link stopped.", last.join("\n"))
}

pub use domain::check_address;

/// Checks invited people. A bad entry is an error, because dropping it could turn
/// a link for invited people into a link for everyone.
pub fn check_mail(allowed: &[String]) -> Result<()> {
    for entry in allowed {
        let valid = entry.split_once('@').is_some_and(|(name, domain)| {
            let plain = |text: &str, extra: &[u8]| {
                !text.is_empty()
                    && text
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || extra.contains(&b))
            };
            (name == "*" || plain(name, b".!#$%&'+/=?^_`{|}~-"))
                && plain(domain, b".-")
                && domain.contains('.')
        });
        if !valid {
            return Err(Error::new(
                "mail",
                "Enter an email address, or *@ and a domain for everyone there.",
                entry,
            ));
        }
    }
    Ok(())
}

struct Status {
    state: LiveState,
    url: Option<String>,
    /// A page that the person has to open first, for example to sign in.
    visit: Option<String>,
    error: Option<Error>,
    /// Since when the tunnel program has been trying to connect.
    connecting: Option<Instant>,
}

struct Shared {
    status: Mutex<Status>,
    closed: AtomicBool,
    process: Mutex<Option<Child>>,
    doors: Mutex<Vec<SocketAddr>>,
    streams: Mutex<Vec<TcpStream>>,
}

impl Shared {
    fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        for stream in held(&self.streams).drain(..) {
            let _ = stream.shutdown(Shutdown::Both);
        }
        for door in held(&self.doors).drain(..) {
            // Wakes the door's thread, which then sees that it is closed.
            let _ = TcpStream::connect_timeout(&door, Duration::from_secs(1));
        }
        if let Some(mut process) = held(&self.process).take() {
            let _ = process.kill();
            let _ = process.wait();
        }
    }

    fn fail(&self, error: Error) {
        let mut status = held(&self.status);
        if status.state != LiveState::Failed && !self.closed.load(Ordering::SeqCst) {
            status.state = LiveState::Failed;
            status.url = None;
            status.visit = None;
            status.error = Some(error);
        }
        drop(status);
        self.close();
    }

    /// Keeps a connection so that closing the link also ends it.
    fn keep(&self, stream: &TcpStream) -> std::io::Result<()> {
        let mut streams = held(&self.streams);
        if self.closed.load(Ordering::SeqCst) {
            return Err(std::io::ErrorKind::ConnectionAborted.into());
        }
        streams.push(stream.try_clone()?);
        Ok(())
    }

    /// Opens a door on this computer that only the server's connection leads to.
    fn door(
        self: &Arc<Self>,
        serve: impl Fn(&Self, TcpStream) -> std::io::Result<()> + Send + Sync + 'static,
    ) -> Result<u16> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(failed)?;
        let address = listener.local_addr().map_err(failed)?;
        held(&self.doors).push(address);
        let (shared, serve) = (self.clone(), Arc::new(serve));
        std::thread::spawn(move || {
            for client in listener.incoming().flatten() {
                if shared.closed.load(Ordering::SeqCst) {
                    return;
                }
                let (shared, serve) = (shared.clone(), serve.clone());
                std::thread::spawn(move || serve(&shared, client));
            }
        });
        Ok(address.port())
    }

    /// Hands over the running program, or stops it if the link was closed meanwhile.
    fn started(&self, mut process: Child) -> bool {
        let mut slot = held(&self.process);
        if self.closed.load(Ordering::SeqCst) {
            let _ = process.kill();
            let _ = process.wait();
            return false;
        }
        *slot = Some(process);
        held(&self.status).connecting = Some(Instant::now());
        true
    }

    fn needs_visit(&self, page: String) {
        let mut status = held(&self.status);
        status.visit = Some(page);
        // People need more time than programs.
        status.connecting = None;
    }

    fn address(&self) -> Option<String> {
        held(&self.status).url.clone()
    }

    /// The provider answered. From here on, its own code decides how long to wait.
    fn answered(&self) {
        held(&self.status).connecting = None;
    }

    fn has_address(&self, url: String) {
        held(&self.status).url = Some(url);
    }

    /// Marks the link as working and returns its address, the first time.
    fn connected(&self) -> Option<String> {
        let mut status = held(&self.status);
        if status.state != LiveState::Starting || status.url.is_none() {
            return None;
        }
        status.state = LiveState::Live;
        status.visit = None;
        status.url.clone()
    }
}

/// What the person chose for a link.
pub struct Wish {
    pub port: u16,
    pub allowed: Vec<String>,
    pub address: Option<String>,
}

/// One public link. Dropping it takes the port off the internet.
pub struct Link {
    port: u16,
    provider: &'static str,
    allowed: Vec<String>,
    shared: Arc<Shared>,
}

impl Link {
    pub fn start(
        machine: Machine,
        id: String,
        tunnel: Arc<dyn Tunnel>,
        wish: Wish,
        note: impl Fn(String) + Send + Sync + 'static,
        account: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        let Wish {
            port,
            allowed,
            address,
        } = wish;
        let shared = Arc::new(Shared {
            status: Mutex::new(Status {
                state: LiveState::Starting,
                url: None,
                visit: None,
                error: None,
                connecting: None,
            }),
            closed: AtomicBool::new(false),
            process: Mutex::default(),
            doors: Mutex::default(),
            streams: Mutex::default(),
        });
        let provider = tunnel.about().id;
        let job = Job {
            machine,
            id,
            port,
            allowed: allowed.clone(),
            address,
            shared: shared.clone(),
            note: Box::new(note),
            account: Box::new(account),
        };
        std::thread::spawn(move || {
            let result = tunnel.run(&job);
            if let Err(error) = result
                && !job.shared.closed.load(Ordering::SeqCst)
            {
                (job.note)(error.to_string());
                job.shared.fail(error);
            }
        });
        Self {
            port,
            provider,
            allowed,
            shared,
        }
    }

    pub fn provider(&self) -> &'static str {
        self.provider
    }

    pub fn failed(&self) -> bool {
        self.show().state == LiveState::Failed
    }

    pub fn show(&self) -> Live {
        let late = {
            let status = held(&self.shared.status);
            status.state == LiveState::Starting
                && status
                    .connecting
                    .is_some_and(|since| since.elapsed() > CONNECT_LIMIT)
        };
        if late {
            self.shared.fail(Error::new(
                "live",
                "The public link did not connect in time.",
                format!("{} seconds", CONNECT_LIMIT.as_secs()),
            ));
        }
        let status = held(&self.shared.status);
        Live {
            guest_port: self.port,
            provider: self.provider,
            state: status.state,
            // An address is only useful once it works.
            url: status
                .url
                .clone()
                .filter(|_| status.state == LiveState::Live),
            visit: status.visit.clone(),
            allowed_mail: self.allowed.clone(),
            error: status.error.clone(),
        }
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.shared.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bad_invitation_is_refused_and_never_dropped() {
        let check = |entry: &str| check_mail(&[entry.to_owned()]);
        for good in ["ann@example.com", "*@example.com", "a.b+c@mail.example.org"] {
            assert!(check(good).is_ok(), "{good}");
        }
        for bad in [
            "",
            " ",
            "ann",
            "ann@",
            "@example.com",
            "a@b,c@d.com",
            "*@*",
            "a b@c.de",
        ] {
            assert_eq!(check(bad).unwrap_err().code, "mail", "{bad}");
        }
        assert!(check_mail(&[]).is_ok());
    }

    #[test]
    fn a_web_page_becomes_one_sentence() {
        for same in ["", "exit code 1", "a < b\nsecond line", "address <nil>"] {
            assert_eq!(readable(same), same);
        }
        let picture = "iVBORw0KGgo".repeat(200);
        let page = format!(
            "<!DOCTYPE html><html><head><title>Oops</title><style>p {{ color: red }}</style>\
             </head>\n<body><img src=\"data:image/png;base64,{picture}\"><svg><text>x</text>\
             </svg><p>The service is\nnot  available.</p><p>Try later.</p></body></html>"
        );
        let short = readable(&format!("502 Bad Gateway:\n{page}"));
        assert_eq!(short, "502 Bad Gateway: The service is not available.");
        assert_eq!(readable(&page), "The service is not available.");
        // Go's programs write these signs differently inside JSON.
        let escaped = page.replace('<', "\\u003c").replace('>', "\\u003e");
        assert_eq!(readable(&escaped), "The service is not available.");
        // Broken pages and other alphabets must not stop anything.
        assert!(readable("<html><body").contains("web page without a message"));
        assert_eq!(readable("<p>Ünïcödé Größe.</p"), "Ünïcödé Größe.");
        assert!(
            readable(&format!("<p>{}</p>", "é ".repeat(900)))
                .chars()
                .count()
                < 310
        );
        let error = last_words(&["starting".into(), page]);
        assert_eq!(error.detail, "starting The service is not available.");
    }

    fn idle() -> Arc<Shared> {
        Arc::new(Shared {
            status: Mutex::new(Status {
                state: LiveState::Starting,
                url: None,
                visit: None,
                error: None,
                connecting: None,
            }),
            closed: AtomicBool::new(false),
            process: Mutex::default(),
            doors: Mutex::default(),
            streams: Mutex::default(),
        })
    }

    #[test]
    fn closing_a_link_cuts_open_connections_and_shuts_its_doors() {
        use std::io::{Read, Write};
        let shared = idle();
        let port = shared
            .door(|shared, client| {
                shared.keep(&client)?;
                std::io::copy(&mut &client, &mut &client).map(drop)
            })
            .unwrap();
        let mut visitor = TcpStream::connect(("127.0.0.1", port)).unwrap();
        visitor
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        visitor.write_all(b"hi").unwrap();
        let mut answer = [0; 2];
        visitor.read_exact(&mut answer).unwrap();
        assert_eq!(&answer, b"hi");
        shared.close();
        assert!(!matches!(visitor.read(&mut answer), Ok(1..)));
        std::thread::sleep(Duration::from_millis(200));
        assert!(TcpStream::connect(("127.0.0.1", port)).is_err());
    }

    #[test]
    fn a_link_is_live_only_with_an_address_and_never_after_a_failure() {
        let shared = idle();
        assert_eq!(shared.connected(), None);
        shared.has_address("https://a.example".into());
        assert_eq!(shared.connected().as_deref(), Some("https://a.example"));
        assert_eq!(shared.connected(), None);
        shared.fail(failed("gone"));
        assert_eq!(held(&shared.status).state, LiveState::Failed);
        assert_eq!(held(&shared.status).url, None);
        assert_eq!(shared.connected(), None);
    }

    /// Runs a provider's own script in a server, with a program that only waits.
    struct StandIn {
        script: &'static str,
        path: &'static str,
        port_first: bool,
    }

    impl Tunnel for StandIn {
        fn about(&self) -> Provider {
            tunnels(Path::new("unused"))[0].about()
        }

        fn run(&self, job: &Job) -> Result<()> {
            let echo = job.shared.door(|shared, client| {
                shared.keep(&client)?;
                std::io::copy(&mut &client, &mut &client).map(drop)
            })?;
            let [one, two, three] = door_numbers();
            let numbers = [job.port, one, two, three].map(|number| number.to_string());
            let mut argv = vec!["sudo", "bash", "-c", self.script, "script", self.path];
            argv.extend(numbers.iter().map(String::as_str));
            if self.port_first {
                argv.truncate(8);
                argv.push("green-test");
            }
            let doors = [(one, echo), (two, echo), (three, echo)];
            let mut process = crate::guest::with_doors(&job.machine, &job.id, &doors, &argv, "")
                .map_err(failed)?;
            let output = process.stderr.take().ok_or_else(|| failed("no output"))?;
            if !job.shared.started(process) {
                return Ok(());
            }
            let mut words = Vec::new();
            for line in lines(output) {
                if line.contains("stand-in is up") {
                    job.shared.has_address("https://stand-in.invalid".into());
                    job.connected();
                }
                words.push(line);
            }
            Err(last_words(&words))
        }
    }

    /// Nothing goes public here, and no provider's program or service is used.
    #[test]
    #[ignore = "needs a running server: GREEN_TEST_SERVER=<its folder>"]
    fn a_closed_link_leaves_nothing_behind_in_a_real_server() {
        let folder = std::path::PathBuf::from(std::env::var_os("GREEN_TEST_SERVER").unwrap());
        let id = folder.file_name().unwrap().to_string_lossy().into_owned();
        let saved = std::fs::read(folder.join("server.json")).unwrap();
        let saved: serde_json::Value = serde_json::from_slice(&saved).unwrap();
        let machine = || Machine {
            folder: folder.clone(),
            vcpus: 1,
            memory_mib: 512,
            ssh_port: saved["ssh_port"].as_u64().unwrap() as u16,
            ports: Vec::new(),
        };
        let sh = |script: &str| {
            let output = crate::guest::run(&machine(), &id, &["bash", "-c", script], b"").unwrap();
            String::from_utf8_lossy(&output.stdout).trim().to_owned()
        };
        sh(
            "sudo mkdir -p /usr/local/lib/green-server/box && cd /usr/local/lib/green-server && \
            printf '#!/bin/bash\\necho \"stand-in is up as $(id -u)\" >&2\\nexec -a stand-in sleep 900\\n' \
              | sudo tee stand-in box/tailscaled >/dev/null && \
            printf '#!/bin/bash\\nexec -a stand-in sleep 900\\n' | sudo tee box/tailscale >/dev/null && \
            sudo chmod -R 755 stand-in box && sudo tar -czf box.tgz box && sudo rm -r box",
        );
        let running = "pgrep -fc '^stand-in' || true";
        let open_doors = "ss -Hltn 'sport >= 20000 and sport < 30000' | wc -l";
        for (script, path, port_first) in [
            (
                include_str!("live/cloudflare.sh"),
                "/usr/local/lib/green-server/stand-in",
                false,
            ),
            (
                include_str!("live/tailscale.sh"),
                "/usr/local/lib/green-server/box.tgz",
                true,
            ),
        ] {
            let tunnel = Arc::new(StandIn {
                script,
                path,
                port_first,
            });
            let link = Link::start(
                machine(),
                id.clone(),
                tunnel,
                Wish {
                    port: 8000,
                    allowed: Vec::new(),
                    address: None,
                },
                |_| {},
                || {},
            );
            let started = Instant::now();
            // Tailscale's script keeps the daemon's words in a file, so look for the
            // process instead of the state.
            while sh(running) == "0" {
                assert!(
                    started.elapsed().as_secs() < 30,
                    "{path}: {:?}",
                    link.show()
                );
                std::thread::sleep(Duration::from_millis(300));
            }
            assert_eq!(sh(open_doors), "3", "{path}");
            let owner = sh("ps -o uid= -p $(pgrep -f '^stand-in' | head -1)");
            assert!(!["", "0"].contains(&owner.as_str()), "{path}: {owner}");
            drop(link);
            let closing = Instant::now();
            while sh(running) != "0" || sh(open_doors) != "0" {
                assert!(closing.elapsed().as_secs() < 15, "{path} is still there");
                std::thread::sleep(Duration::from_millis(300));
            }
            println!(
                "{path}: gone {:.1}s after closing",
                closing.elapsed().as_secs_f32()
            );
        }
    }
}
