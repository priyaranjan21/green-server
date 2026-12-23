use crate::{
    Error, Result,
    backend::{Backend, Job, Machine},
    backup, components, guest, host,
    live::{self, Link, Tunnel, Wish},
    pending::{
        Account, Backup, BackupProgress, Component, Live, LogLine, ModeSize, Port, Protocol,
        Provider, Slot,
    },
    proxy, schedule,
    shell::{Shell, ShellOutput},
    udp::Relay,
};
use serde::{Deserialize, Serialize};
use std::{
    cmp::Ordering,
    collections::{BTreeMap, HashMap},
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Child,
    sync::{Arc, Mutex, MutexGuard, atomic},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Creating,
    Stopped,
    /// Off, while a backup is made.
    Copying,
    Starting,
    Running,
    Stopping,
    Failed,
}

impl State {
    pub fn is_on(self) -> bool {
        matches!(self, Self::Starting | Self::Running | Self::Stopping)
    }

    /// True while something is still happening to the server.
    fn is_changing(self) -> bool {
        !matches!(self, Self::Stopped | Self::Running | Self::Failed)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NewServer {
    pub name: String,
    pub image: String,
    pub vcpus: u8,
    pub memory_mib: u32,
    pub disk_gib: u16,
    /// Off by default. On allows public websites and downloads, over HTTP and HTTPS
    /// only, while this program is open. Home devices stay out of reach either way.
    #[serde(default)]
    pub internet: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Server {
    pub id: String,
    #[serde(flatten)]
    pub settings: NewServer,
    pub state: State,
    pub ssh_user: &'static str,
    pub ssh_port: u16,
    /// Where the private key for `ssh -i` is. Never its content.
    pub ssh_key: PathBuf,
    /// Tunnel providers to sign out of before this server can be deleted.
    pub accounts: Vec<String>,
    /// Seconds from power on to a working login, for the latest start.
    pub boot_seconds: Option<f32>,
    pub error: Option<Error>,
}

#[derive(Debug, Serialize)]
pub struct Output {
    pub exit_code: Option<i32>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Record {
    settings: NewServer,
    ssh_port: u16,
    #[serde(default)]
    ports: Vec<Port>,
    /// The name inside the server, if a restored server has another one here.
    #[serde(default)]
    hostname: Option<String>,
    /// Tunnel providers whose account this server may be in.
    #[serde(default)]
    accounts: Vec<String>,
    #[serde(default)]
    schedule: Vec<Slot>,
    /// The local minute up to which the schedule was followed.
    #[serde(default)]
    schedule_seen: i64,
}

struct Entry {
    record: Record,
    state: State,
    boot_seconds: Option<f32>,
    error: Option<Error>,
    log: Vec<LogLine>,
    /// Where the log is kept, so that it is still there when the app opens again.
    log_file: PathBuf,
}

/// Lines of a server's log that are kept.
const KEPT: usize = 1000;

impl Entry {
    fn new(record: Record, state: State, folder: &Path) -> Self {
        let log_file = folder.join("events.log");
        let text = fs::read(&log_file).unwrap_or_default();
        let mut log: Vec<LogLine> = String::from_utf8_lossy(&text)
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect();
        if log.len() > KEPT {
            log.drain(..log.len() - KEPT);
            let lines = log
                .iter()
                .filter_map(|line| serde_json::to_string(line).ok());
            let text: String = lines.map(|line| line + "\n").collect();
            let _ = crate::write_whole(&log_file, text.as_bytes());
        }
        Self {
            record,
            state,
            boot_seconds: None,
            error: None,
            log,
            log_file,
        }
    }

    fn note(&mut self, text: impl Into<String>) {
        if self.log.len() == KEPT {
            self.log.remove(0);
        }
        let line = LogLine {
            seq: self.log.last().map_or(1, |line| line.seq + 1),
            time: crate::stats::local_time(),
            source: "engine".into(),
            text: text.into(),
        };
        // The log is a convenience, so a full disk must not stop anything here.
        if let Ok(text) = serde_json::to_string(&line)
            && let Ok(mut file) = fs::File::options()
                .create(true)
                .append(true)
                .open(&self.log_file)
        {
            let _ = file.write_all(format!("{text}\n").as_bytes());
        }
        self.log.push(line);
    }

    fn enter(&mut self, state: State) {
        self.state = state;
        self.note(format!("{state:?}"));
    }
}

struct Shared {
    folder: PathBuf,
    backend: Arc<dyn Backend>,
    entries: Mutex<BTreeMap<String, Entry>>,
    /// The internet filter's port, once a server has needed it.
    filter: Mutex<Option<u16>>,
    tunnels: Mutex<HashMap<String, Child>>,
    /// Open UDP ports by server and by port on this computer.
    relays: Mutex<HashMap<(String, u16), Relay>>,
    /// Public links by server and by port inside it. Never saved.
    links: Mutex<BTreeMap<(String, u16), Link>>,
    providers: Vec<Arc<dyn Tunnel>>,
    /// Downloaded tunnel programs, and which providers' terms were accepted.
    tools: PathBuf,
    /// Tools being installed, or the error of the last attempt.
    installs: Mutex<HashMap<(String, String), Option<Error>>>,
    backups: backup::Store,
    /// Backups that are being made, by server.
    copies: Mutex<HashMap<String, Arc<Job>>>,
    /// When a server was last switched off.
    freed: Mutex<Option<Instant>>,
}

pub struct Manager(Arc<Shared>);

/// Generous, because a slow computer with Kubernetes on a server needs minutes.
const BOOT_LIMIT: Duration = Duration::from_secs(600);
const FREEING: Duration = Duration::from_secs(20);
const STOP_LIMIT: Duration = Duration::from_secs(120);

fn disk(error: std::io::Error) -> Error {
    Error::new("disk", "The server's files could not be saved.", error)
}

fn busy(state: State) -> Error {
    Error::new(
        "state",
        "The server cannot do this right now.",
        format!("the server is {state:?}"),
    )
}

fn check(request: &NewServer) -> Result<()> {
    let name = request.name.as_bytes();
    let valid = (1..=40).contains(&name.len())
        && name
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
        && !name.starts_with(b"-")
        && !name.ends_with(b"-");
    if !valid {
        return Err(Error::new(
            "name",
            "Use 1 to 40 lowercase letters, digits or hyphens for the name.",
            &request.name,
        ));
    }
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    let size = |what, detail: String| Err(Error::new("size", what, detail));
    if request.vcpus == 0 || usize::from(request.vcpus) > cores {
        return size(
            "This computer does not have that many CPU threads.",
            format!("{} of {cores}", request.vcpus),
        );
    }
    if !(512..=1024 * 1024).contains(&request.memory_mib) {
        return size(
            "A server needs at least 512 MiB of memory.",
            request.memory_mib.to_string(),
        );
    }
    let total = host::memory().0;
    if u64::from(request.memory_mib) > total {
        return size(
            "This computer does not have that much memory.",
            format!("{} of {total} MiB", request.memory_mib),
        );
    }
    if !(5..=2048).contains(&request.disk_gib) {
        return size(
            "Choose a disk between 5 and 2048 GiB.",
            request.disk_gib.to_string(),
        );
    }
    Ok(())
}

fn free_port() -> Result<u16> {
    std::net::TcpListener::bind("127.0.0.1:0")
        .and_then(|listener| listener.local_addr())
        .map(|address| address.port())
        .map_err(|error| Error::new("port", "No free port was found.", error))
}

/// MiB that a start must leave for Windows. A second server has to leave more, because
/// both may grow into what they were given.
fn spare(others: bool) -> u64 {
    if others { 2048 } else { 1024 }
}

/// For a server that was on a moment ago with at least this size.
const LEAST_SPARE: u64 = 512;

/// Refuses a start that would leave Windows without memory.
fn check_memory(wanted: u32, available: u64, spare: u64) -> Result<()> {
    if available >= u64::from(wanted) + spare {
        return Ok(());
    }
    let gib = |mib: u64| mib as f64 / 1024.0;
    Err(Error::new(
        "memory",
        format!(
            "This server needs {:.1} GB of memory, and {:.1} GB must stay free. Now {:.1} GB \
             is free. Close some programs or give the server less memory.",
            gib(wanted.into()),
            gib(spare),
            gib(available)
        ),
        "",
    ))
}

/// Sizes that a server can have now. `now` is the memory of a server that is on, and
/// `available` then includes what that server gives back. Hosting is never smaller than
/// a server that is on, Balanced is at most half of Hosting, and a size that doesn't fit
/// or is below 1 GiB is left out.
fn sizes(cores: usize, total: u64, available: u64, now: Option<u32>) -> Vec<ModeSize> {
    let now = now.map(u64::from);
    let most = (total / 2).min(available.saturating_sub(2048)) / 256 * 256;
    let hosting = most.max(now.unwrap_or(0));
    let balanced = (total / 4).min(hosting / 2) / 256 * 256;
    let size = |mode, share: u64, memory: u64| {
        // The same rule as in `change_size`: not growing needs less spare memory.
        let spare = now.map_or(2048, |now| if memory > now { 2048 } else { LEAST_SPARE });
        let fits = memory >= 1024 && available >= memory + spare;
        fits.then_some(ModeSize {
            mode,
            vcpus: (cores as u64 / share).clamp(1, 64) as u8,
            memory_mib: u32::try_from(memory).ok()?,
        })
    };
    [size("hosting", 2, hosting), size("balanced", 4, balanced)]
        .into_iter()
        .flatten()
        .collect()
}

fn free_udp_port() -> Result<u16> {
    std::net::UdpSocket::bind("127.0.0.1:0")
        .and_then(|socket| socket.local_addr())
        .map(|address| address.port())
        .map_err(|error| Error::new("port", "No free port was found.", error))
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, BTreeMap<String, Entry>> {
        self.entries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn machine(&self, id: &str, record: &Record) -> Machine {
        Machine {
            folder: self.folder.join(id),
            vcpus: record.settings.vcpus,
            memory_mib: record.settings.memory_mib,
            ssh_port: record.ssh_port,
            ports: record
                .ports
                .iter()
                .copied()
                .filter(|port| port.protocol == Protocol::Tcp)
                .collect(),
        }
    }

    fn save(&self, id: &str, record: &Record) -> Result<()> {
        let text = serde_json::to_vec_pretty(record).map_err(|error| disk(error.into()))?;
        crate::write_whole(&self.folder.join(id).join("server.json"), &text).map_err(disk)
    }

    fn note(&self, id: &str, text: String) {
        if let Some(entry) = self.lock().get_mut(id) {
            entry.note(text);
        }
    }

    fn finish(&self, id: &str, state: State, error: Option<Error>) {
        if let Some(entry) = self.lock().get_mut(id) {
            if let Some(error) = &error {
                entry.note(error.to_string());
            }
            if entry.state.is_on() && !state.is_on() {
                *held(&self.freed) = Some(Instant::now());
            }
            entry.enter(state);
            entry.error = error;
        }
    }

    /// Checks the memory, and waits for it if a server has just been switched off,
    /// because Windows needs some seconds to get it back.
    fn wait_for_memory(&self, wanted: u32, spare: u64) -> Result<()> {
        loop {
            let result = check_memory(wanted, host::memory().1, spare);
            let recent = held(&self.freed).is_some_and(|freed| freed.elapsed() < FREEING);
            if result.is_ok() || !recent {
                return result;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    }

    /// Whether the server is on. If that is not known, it counts as on, because a second
    /// start or a deletion would destroy a running server.
    fn on(&self, id: &str, machine: &Machine) -> bool {
        let error = match self.backend.running(machine) {
            Ok(on) => return on,
            Err(error) => error.to_string(),
        };
        if let Some(entry) = self.lock().get_mut(id)
            && entry.log.last().is_none_or(|line| line.text != error)
        {
            entry.note(error);
        }
        true
    }

    /// Refuses to touch a server that is on although it is listed as stopped, and
    /// corrects the list.
    fn surely_off(&self, id: &str, machine: &Machine) -> Result<()> {
        if !self.on(id, machine) {
            return Ok(());
        }
        if let Some(entry) = self.lock().get_mut(id)
            && matches!(entry.state, State::Stopped | State::Failed)
        {
            entry.note("The server is still on, so nothing was changed.");
            entry.enter(State::Running);
        }
        Err(busy(State::Running))
    }

    /// Moves a server to `next` if it is in one of the `from` states.
    fn claim(&self, id: &str, from: &[State], next: State) -> Result<Machine> {
        let mut entries = self.lock();
        let entry = entries.get_mut(id).ok_or_else(|| missing(id))?;
        if !from.contains(&entry.state) {
            return Err(busy(entry.state));
        }
        entry.enter(next);
        entry.error = None;
        Ok(self.machine(id, &entry.record))
    }

    fn boot(&self, id: &str, machine: &Machine, record: &Record) -> Result<f32> {
        let started = Instant::now();
        self.backend.power_on(machine)?;
        while started.elapsed() < BOOT_LIMIT {
            if guest::run(machine, id, &["true"], b"").is_ok_and(|output| output.code == Some(0)) {
                let seconds = started.elapsed().as_secs_f32();
                self.apply_web(id, machine, record.settings.internet)?;
                self.relay(id, machine, &record.ports)?;
                return Ok(seconds);
            }
            if !self.on(id, machine) {
                return Err(Error::new(
                    "stopped_early",
                    "The server switched off while it was starting.",
                    self.backend.messages(machine),
                ));
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        Err(Error::new(
            "no_login",
            "The server is on, but it did not accept a login in time.",
            self.backend.messages(machine),
        ))
    }
}

impl Shared {
    fn filter(&self) -> Result<u16> {
        let mut filter = held(&self.filter);
        match *filter {
            Some(port) => Ok(port),
            None => Ok(*filter.insert(proxy::start(None)?)),
        }
    }

    fn connect_web(&self, id: &str, machine: &Machine) -> Result<()> {
        let filter = self.filter()?;
        let mut tunnels = held(&self.tunnels);
        if let Some(tunnel) = tunnels.get_mut(id)
            && matches!(tunnel.try_wait(), Ok(None))
        {
            return Ok(());
        }
        let tunnel = guest::tunnel(machine, id, filter)?;
        tunnels.insert(id.to_owned(), tunnel);
        Ok(())
    }

    /// Starts the UDP ports that are not open yet.
    fn relay(&self, id: &str, machine: &Machine, ports: &[Port]) -> Result<()> {
        let mut relays = held(&self.relays);
        for port in ports.iter().filter(|port| port.protocol == Protocol::Udp) {
            let key = (id.to_owned(), port.host_port);
            if relays.get(&key).is_some_and(Relay::alive) {
                continue;
            }
            // The old one still holds the port.
            relays.remove(&key);
            relays.insert(key, Relay::start(machine, id, *port)?);
        }
        Ok(())
    }

    /// Saves whether a server may be in a provider's account.
    fn remember(&self, id: &str, provider: &str, signed_in: bool) -> Result<()> {
        let mut entries = self.lock();
        let entry = entries.get_mut(id).ok_or_else(|| missing(id))?;
        let before = entry.record.accounts.len();
        entry.record.accounts.retain(|name| name != provider);
        if signed_in {
            entry.record.accounts.push(provider.to_owned());
        }
        if entry.record.accounts.len() == before {
            return Ok(());
        }
        self.save(id, &entry.record)
    }

    /// Takes every port of a server off the internet.
    fn offline(&self, id: &str) {
        held(&self.links).retain(|(server, _), _| server != id);
    }

    fn disconnect(&self, id: &str) {
        if let Some(mut tunnel) = held(&self.tunnels).remove(id) {
            let _ = tunnel.kill();
            let _ = tunnel.wait();
        }
        held(&self.relays).retain(|(server, _), _| server != id);
    }

    /// Applies the saved internet choice to a server that is on.
    fn apply_web(&self, id: &str, machine: &Machine, on: bool) -> Result<()> {
        guest::use_web(machine, id, on)?;
        if on {
            self.connect_web(id, machine)
        } else {
            Ok(())
        }
    }
}

fn held<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn missing(id: &str) -> Error {
    Error::new("unknown_server", "This server does not exist.", id)
}

/// A TCP and a UDP port may share a number.
fn same(one: &Port, other: &Port) -> bool {
    one.host_port == other.host_port && one.protocol == other.protocol
}

impl Manager {
    pub fn open(
        folder: PathBuf,
        tools: PathBuf,
        backups: backup::Store,
        backend: Arc<dyn Backend>,
    ) -> Result<Self> {
        fs::create_dir_all(&folder).map_err(disk)?;
        let shared = Shared {
            folder,
            backend,
            entries: Mutex::default(),
            filter: Mutex::default(),
            tunnels: Mutex::default(),
            relays: Mutex::default(),
            links: Mutex::default(),
            providers: live::tunnels(&tools),
            tools,
            installs: Mutex::default(),
            backups,
            copies: Mutex::default(),
            freed: Mutex::default(),
        };
        for item in fs::read_dir(&shared.folder).map_err(disk)? {
            let item = item.map_err(disk)?;
            let Ok(text) = fs::read(item.path().join("server.json")) else {
                continue;
            };
            let record: Record =
                serde_json::from_slice(&text).map_err(|error| disk(error.into()))?;
            let id = item.file_name().to_string_lossy().into_owned();
            // Servers keep running when the app closes, so ask instead of assuming.
            let running = shared.backend.running(&shared.machine(&id, &record));
            let unknown = running.as_ref().err().map(ToString::to_string);
            let state = if running.unwrap_or(true) {
                State::Running
            } else {
                State::Stopped
            };
            let mut entry = Entry::new(record, state, &item.path());
            if let Some(unknown) = unknown {
                entry.note(unknown);
            }
            shared.lock().insert(id, entry);
        }
        Ok(Self(Arc::new(shared)))
    }

    pub fn list(&self) -> Vec<Server> {
        // A server can switch itself off, for example with "sudo poweroff".
        let running: Vec<_> = self
            .0
            .lock()
            .iter()
            .filter(|(_, entry)| entry.state == State::Running)
            .map(|(id, entry)| {
                (
                    id.clone(),
                    self.0.machine(id, &entry.record),
                    entry.record.clone(),
                )
            })
            .collect();
        for (id, machine, record) in running {
            if !self.0.on(&id, &machine)
                && let Some(entry) = self.0.lock().get_mut(&id)
                && entry.state == State::Running
            {
                entry.note("The server switched itself off.");
                entry.enter(State::Stopped);
                self.0.offline(&id);
            } else {
                // Also reconnects a server that kept running while the app was closed.
                if record.settings.internet {
                    let _ = self.0.connect_web(&id, &machine);
                }
                let _ = self.0.relay(&id, &machine, &record.ports);
            }
        }
        self.0
            .lock()
            .iter()
            .map(|(id, entry)| Server {
                id: id.clone(),
                settings: entry.record.settings.clone(),
                state: entry.state,
                ssh_user: guest::USER,
                ssh_port: entry.record.ssh_port,
                ssh_key: self.0.folder.join(id).join("login"),
                accounts: entry.record.accounts.clone(),
                boot_seconds: entry.boot_seconds,
                error: entry.error.clone(),
            })
            .collect()
    }

    pub fn create(&self, request: NewServer, base: PathBuf) -> Result<String> {
        check(&request)?;
        let record = Record {
            settings: request,
            ssh_port: free_port()?,
            ports: Vec::new(),
            hostname: None,
            accounts: Vec::new(),
            schedule: Vec::new(),
            schedule_seen: 0,
        };
        let NewServer { name, disk_gib, .. } = record.settings.clone();
        self.build(record, move |shared, machine, id| {
            guest::prepare(machine, id, &name, false)?;
            shared.backend.create_disk(machine, &base, disk_gib)
        })
    }

    /// Adds a server and prepares its files with `fill`, without waiting for it.
    fn build(
        &self,
        record: Record,
        fill: impl FnOnce(&Shared, &Machine, &str) -> Result<()> + Send + 'static,
    ) -> Result<String> {
        let id = uuid::Uuid::new_v4().simple().to_string()[..8].to_owned();
        fs::create_dir(self.0.folder.join(&id)).map_err(disk)?;
        let machine = self.0.machine(&id, &record);
        self.0.lock().insert(
            id.clone(),
            Entry::new(record.clone(), State::Creating, &machine.folder),
        );
        let (shared, key) = (self.0.clone(), id.clone());
        std::thread::spawn(move || {
            let result = fill(&shared, &machine, &key).and_then(|()| shared.save(&key, &record));
            match result {
                Ok(()) => shared.finish(&key, State::Stopped, None),
                Err(error) => shared.finish(&key, State::Failed, Some(error)),
            }
        });
        Ok(id)
    }

    /// Copies a stopped server. It is `Copying` until the backup is in `backups`, or
    /// has an error afterwards.
    pub fn backup(&self, id: &str, folder: Option<&Path>) -> Result<()> {
        let folder = self.0.backups.folder(folder)?;
        let machine = self.0.claim(id, &[State::Stopped], State::Copying)?;
        let job = Arc::new(Job::default());
        held(&self.0.copies).insert(id.to_owned(), job.clone());
        let (shared, id) = (self.0.clone(), id.to_owned());
        std::thread::spawn(move || {
            let record = shared.lock().get(&id).map(|entry| entry.record.clone());
            let result = record.ok_or_else(|| missing(&id)).and_then(|record| {
                shared.surely_off(&id, &machine)?;
                let contents = backup::Contents {
                    hostname: record.hostname.unwrap_or(record.settings.name.clone()),
                    settings: record.settings,
                    ports: record.ports,
                };
                let backend = shared.backend.as_ref();
                shared
                    .backups
                    .make(backend, &machine, &id, contents, &folder, &job)
            });
            held(&shared.copies).remove(&id);
            let on = shared.on(&id, &machine);
            let text = match &result {
                Ok(()) => Some("The backup is finished and checked."),
                Err(error) if error.code == "cancelled" => Some("The backup was cancelled."),
                Err(_) => None,
            };
            if let Some(text) = text {
                shared.note(&id, text.into());
            }
            shared.finish(
                &id,
                if on { State::Running } else { State::Stopped },
                result.err().filter(|error| error.code != "cancelled"),
            );
        });
        Ok(())
    }

    pub fn backup_progress(&self, id: &str) -> Option<BackupProgress> {
        held(&self.0.copies).get(id).and_then(|job| job.progress())
    }

    /// Fine to repeat, and when no backup is being made.
    pub fn cancel_backup(&self, id: &str) {
        if let Some(job) = held(&self.0.copies).get(id) {
            job.cancelled.store(true, atomic::Ordering::Relaxed);
        }
    }

    pub fn backups(&self) -> Vec<Backup> {
        self.0.backups.list()
    }

    pub fn delete_backup(&self, backup: &str) -> Result<()> {
        self.0.backups.delete(backup)
    }

    /// Makes a new, stopped server from a backup. It gets its own keys and ports, and
    /// belongs to no tunnel account.
    pub fn restore(&self, backup: &str, name: &str) -> Result<String> {
        let (contents, size) = self.0.backups.contents(backup)?;
        let cores = std::thread::available_parallelism().map_or(1, usize::from);
        let settings = NewServer {
            name: name.to_owned(),
            // The backup may come from a larger computer.
            vcpus: contents
                .settings
                .vcpus
                .min(cores.try_into().unwrap_or(u8::MAX)),
            ..contents.settings
        };
        check(&settings)?;
        check(&NewServer {
            name: contents.hostname.clone(),
            ..settings.clone()
        })?;
        backup::check_space(&self.0.folder, size)?;
        let ports = contents.ports.into_iter().map(|port| {
            Ok(Port {
                host_port: match port.protocol {
                    Protocol::Tcp => free_port()?,
                    Protocol::Udp => free_udp_port()?,
                },
                ..port
            })
        });
        let record = Record {
            settings,
            ssh_port: free_port()?,
            ports: ports.collect::<Result<_>>()?,
            hostname: Some(contents.hostname.clone()),
            accounts: Vec::new(),
            schedule: Vec::new(),
            schedule_seen: 0,
        };
        let backup = backup.to_owned();
        self.build(record, move |shared, machine, id| {
            guest::prepare(machine, id, &contents.hostname, true)?;
            let backend = shared.backend.as_ref();
            shared.backups.unpack(&backup, backend, machine)
        })
    }

    /// Applies `change` to a stopped server and saves it, or leaves it as it was.
    fn edit(
        &self,
        id: &str,
        change: impl FnOnce(&Machine, &mut NewServer) -> Result<()>,
    ) -> Result<()> {
        let (machine, state) = self.known(id)?;
        if state == State::Stopped {
            self.0.surely_off(id, &machine)?;
        }
        let mut entries = self.0.lock();
        let entry = entries.get_mut(id).ok_or_else(|| missing(id))?;
        if entry.state != State::Stopped {
            return Err(busy(entry.state));
        }
        let mut record = entry.record.clone();
        change(&self.0.machine(id, &entry.record), &mut record.settings)?;
        self.0.save(id, &record)?;
        entry.record = record;
        Ok(())
    }

    pub fn resize(&self, id: &str, vcpus: u8, memory_mib: u32, disk_gib: u16) -> Result<()> {
        self.edit(id, |machine, settings| {
            let previous = settings.disk_gib;
            *settings = NewServer {
                vcpus,
                memory_mib,
                disk_gib,
                ..settings.clone()
            };
            check(settings)?;
            match disk_gib.cmp(&previous) {
                Ordering::Less => Err(Error::new(
                    "size",
                    "A disk can grow but not shrink.",
                    previous,
                )),
                Ordering::Equal => Ok(()),
                Ordering::Greater => self.0.backend.grow_disk(machine, disk_gib),
            }
        })
    }

    pub fn set_internet(&self, id: &str, internet: bool) -> Result<()> {
        self.edit(id, |_, settings| {
            settings.internet = internet;
            Ok(())
        })
    }

    pub fn sizes(&self, id: &str) -> Result<Vec<ModeSize>> {
        let (machine, state) = self.known(id)?;
        let (total, mut available) = host::memory();
        if state.is_on() {
            available += self.0.backend.memory_used(&machine).unwrap_or(0);
        }
        let cores = std::thread::available_parallelism().map_or(1, usize::from);
        let now = state.is_on().then_some(machine.memory_mib);
        Ok(sizes(cores, total, available, now))
    }

    /// Waits until nothing is happening to the server.
    fn settle(&self, id: &str) -> Result<(State, Option<Error>)> {
        loop {
            if let Some(entry) = self.0.lock().get(id) {
                if !entry.state.is_changing() {
                    return Ok((entry.state, entry.error.clone()));
                }
            } else {
                return Err(missing(id));
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    fn start_and_wait(&self, id: &str, spare: Option<u64>) -> Result<()> {
        self.start_leaving(id, spare)?;
        match self.settle(id)? {
            (_, Some(error)) => Err(error),
            _ => Ok(()),
        }
    }

    /// Gives a server another size, with a restart if it is on. If it does not start
    /// with the new size, it gets the old one back.
    pub fn change_size(&self, id: &str, vcpus: u8, memory_mib: u32) -> Result<()> {
        let old = self
            .0
            .lock()
            .get(id)
            .map(|entry| entry.record.settings.clone())
            .ok_or_else(|| missing(id))?;
        check(&NewServer {
            vcpus,
            memory_mib,
            ..old.clone()
        })?;
        let (machine, state) = self.known(id)?;
        if (vcpus, memory_mib) == (old.vcpus, old.memory_mib) {
            return Ok(());
        }
        if state == State::Stopped {
            return self.resize(id, vcpus, memory_mib, old.disk_gib);
        }
        // Better to refuse now than after the server was switched off.
        let grows = memory_mib > old.memory_mib;
        let spare = if grows { self.spare(id) } else { LEAST_SPARE };
        let used = self.0.backend.memory_used(&machine).unwrap_or(0);
        check_memory(memory_mib, host::memory().1 + used, spare)?;
        self.stop(id)?;
        let (manager, id) = (Self(self.0.clone()), id.to_owned());
        std::thread::spawn(move || {
            match manager.settle(&id) {
                Ok((State::Stopped, _)) => {}
                // It did not shut down, and says so itself.
                _ => return,
            }
            let changed = manager
                .resize(&id, vcpus, memory_mib, old.disk_gib)
                .and_then(|()| manager.start_and_wait(&id, Some(spare)));
            let Err(error) = changed else {
                return;
            };
            if manager.known(&id).is_ok_and(|(_, state)| state.is_on()) {
                let _ = manager.kill(&id);
                let _ = manager.settle(&id);
            }
            let back = manager
                .resize(&id, old.vcpus, old.memory_mib, old.disk_gib)
                .and_then(|()| manager.start_and_wait(&id, Some(LEAST_SPARE)));
            if let Ok((_, state)) = manager.known(&id) {
                let (text, detail) = match back {
                    Ok(()) => (
                        "The new size did not work, so the server is on with its old size.",
                        error.to_string(),
                    ),
                    Err(second) => (
                        "The new size did not work. The server has its old size again, but it \
                         did not start.",
                        format!("{error}\nWith the old size: {second}"),
                    ),
                };
                manager
                    .0
                    .finish(&id, state, Some(Error::new("size", text, detail)));
            }
        });
        Ok(())
    }

    pub fn schedule(&self, id: &str) -> Result<Vec<Slot>> {
        let entries = self.0.lock();
        let entry = entries.get(id).ok_or_else(|| missing(id))?;
        Ok(entry.record.schedule.clone())
    }

    /// Changes nothing about the server now, also in the middle of a slot.
    pub fn set_schedule(&self, id: &str, slots: Vec<Slot>, now: i64) -> Result<()> {
        schedule::check(&slots)?;
        let mut entries = self.0.lock();
        let entry = entries.get_mut(id).ok_or_else(|| missing(id))?;
        let mut record = entry.record.clone();
        record.schedule = slots;
        record.schedule_seen = now;
        self.0.save(id, &record)?;
        entry.record = record;
        Ok(())
    }

    /// Starts and stops the servers whose time has come. Public links never come back
    /// by themselves.
    pub fn follow_schedules(&self, now: i64) {
        let due: Vec<_> = self
            .0
            .lock()
            .iter()
            .filter(|(_, entry)| !entry.state.is_changing())
            .filter_map(|(id, entry)| {
                let record = &entry.record;
                let on = schedule::due(&record.schedule, record.schedule_seen, now)?;
                Some((id.clone(), entry.state, on))
            })
            .collect();
        for (id, state, on) in due {
            if let Some(entry) = self.0.lock().get_mut(&id) {
                entry.record.schedule_seen = now;
                if let Err(error) = self.0.save(&id, &entry.record) {
                    entry.note(error.to_string());
                }
            }
            let result = match (state, on) {
                (State::Stopped, true) => {
                    self.0.note(&id, "Its schedule starts it now.".into());
                    self.start(&id)
                }
                (State::Running, false) => {
                    self.0.note(&id, "Its schedule stops it now.".into());
                    self.stop(&id)
                }
                _ => Ok(()),
            };
            if let Err(error) = result
                && let Some(entry) = self.0.lock().get_mut(&id)
            {
                entry.note(error.to_string());
                entry.error = Some(error);
            }
        }
    }

    /// Asks every server to shut down, without waiting. Returns how many are still on.
    pub fn stop_all(&self, reason: &str) -> usize {
        let on: Vec<_> = self
            .0
            .lock()
            .iter()
            .filter(|(_, entry)| entry.state.is_on())
            .map(|(id, _)| id.clone())
            .collect();
        for id in &on {
            if self.stop(id).is_ok() {
                self.0.note(id, reason.to_owned());
            }
        }
        on.len()
    }

    /// Sets the clock of each running server that is more than two seconds off.
    pub fn correct_clocks(&self) {
        let running: Vec<_> = self
            .0
            .lock()
            .iter()
            .filter(|(_, entry)| entry.state == State::Running)
            .map(|(id, entry)| (id.clone(), self.0.machine(id, &entry.record)))
            .collect();
        for (id, machine) in running {
            let shared = self.0.clone();
            std::thread::spawn(move || {
                let Ok(now) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
                else {
                    return;
                };
                let script = "off=$(($(date +%s) - $1)); \
                    [ ${off#-} -le 2 ] || { sudo date -s @$1 >/dev/null && echo $off; }";
                let now = now.as_secs().to_string();
                let argv = ["sh", "-c", script, "sh", &now];
                if let Ok(output) = guest::run(&machine, &id, &argv, b"") {
                    let off = String::from_utf8_lossy(&output.stdout).trim().to_owned();
                    if !off.is_empty() {
                        shared.note(&id, format!("Its clock was {off} seconds off. Corrected."));
                    }
                }
            });
        }
    }

    /// What must stay free when this server starts now.
    fn spare(&self, id: &str) -> u64 {
        let entries = self.0.lock();
        let mut others = entries.iter().filter(|(other, _)| *other != id);
        spare(others.any(|(_, entry)| entry.state.is_on()))
    }

    /// It can wait some seconds for the memory of a server that was just switched off.
    pub fn start(&self, id: &str) -> Result<()> {
        self.start_leaving(id, None)
    }

    fn start_leaving(&self, id: &str, spare: Option<u64>) -> Result<()> {
        let (machine, state) = self.known(id)?;
        if state != State::Stopped {
            return Err(busy(state));
        }
        self.0.surely_off(id, &machine)?;
        let spare = spare.unwrap_or_else(|| self.spare(id));
        self.0.wait_for_memory(machine.memory_mib, spare)?;
        let mut machine = self.0.claim(id, &[State::Stopped], State::Starting)?;
        // Another program may have taken the port since the last run.
        if std::net::TcpListener::bind(("127.0.0.1", machine.ssh_port)).is_err() {
            let changed = free_port().and_then(|port| {
                let mut entries = self.0.lock();
                let entry = entries.get_mut(id).ok_or_else(|| missing(id))?;
                entry.record.ssh_port = port;
                machine.ssh_port = port;
                self.0.save(id, &entry.record)
            });
            if let Err(error) = changed {
                self.0.finish(id, State::Stopped, Some(error.clone()));
                return Err(error);
            }
        }
        let record = self
            .0
            .lock()
            .get(id)
            .map(|entry| entry.record.clone())
            .ok_or_else(|| missing(id))?;
        let (shared, id) = (self.0.clone(), id.to_owned());
        std::thread::spawn(move || match shared.boot(&id, &machine, &record) {
            Ok(seconds) => {
                if let Some(entry) = shared.lock().get_mut(&id) {
                    entry.boot_seconds = Some(seconds);
                    entry.note(format!("Login worked {seconds:.1} seconds after power on."));
                }
                shared.finish(&id, State::Running, None);
            }
            Err(error) => {
                let on = shared.on(&id, &machine);
                shared.finish(
                    &id,
                    if on { State::Running } else { State::Stopped },
                    Some(error),
                );
            }
        });
        Ok(())
    }

    pub fn stop(&self, id: &str) -> Result<()> {
        let machine = self.0.claim(id, &[State::Running], State::Stopping)?;
        self.0.offline(id);
        let (shared, id) = (self.0.clone(), id.to_owned());
        std::thread::spawn(move || {
            let started = Instant::now();
            let mut result = shared.backend.power_button(&machine);
            while result.is_ok() && shared.on(&id, &machine) {
                if started.elapsed() > STOP_LIMIT {
                    result = Err(Error::new(
                        "stop_timeout",
                        "The server did not shut down in time. It is still on.",
                        shared.backend.messages(&machine),
                    ));
                }
                std::thread::sleep(Duration::from_millis(250));
            }
            let on = shared.on(&id, &machine);
            shared.finish(
                &id,
                if on { State::Running } else { State::Stopped },
                result.err(),
            );
        });
        Ok(())
    }

    pub fn kill(&self, id: &str) -> Result<()> {
        let from = [State::Running, State::Starting, State::Stopping];
        let machine = self.0.claim(id, &from, State::Stopping)?;
        self.0.offline(id);
        let result = self.0.backend.cut_power(&machine);
        let on = result.is_err() && self.0.on(id, &machine);
        self.0
            .finish(id, if on { State::Running } else { State::Stopped }, None);
        if on { result } else { Ok(()) }
    }

    pub fn delete(&self, id: &str) -> Result<()> {
        let accounts = self
            .0
            .lock()
            .get(id)
            .map(|entry| entry.record.accounts.join(", "))
            .ok_or_else(|| missing(id))?;
        if !accounts.is_empty() {
            return Err(Error::new(
                "signed_in",
                "Sign this server out first. Otherwise it stays listed in your account.",
                accounts,
            ));
        }
        let (machine, state) = self.known(id)?;
        if matches!(state, State::Stopped | State::Failed) {
            self.0.surely_off(id, &machine)?;
        }
        let machine = self
            .0
            .claim(id, &[State::Stopped, State::Failed], State::Stopping)?;
        if let Err(error) = fs::remove_dir_all(&machine.folder) {
            let error = disk(error);
            self.0.finish(id, State::Failed, Some(error.clone()));
            return Err(error);
        }
        self.0.lock().remove(id);
        self.0.disconnect(id);
        held(&self.0.installs).retain(|(server, _), _| server != id);
        Ok(())
    }

    fn known(&self, id: &str) -> Result<(Machine, State)> {
        let entries = self.0.lock();
        let entry = entries.get(id).ok_or_else(|| missing(id))?;
        Ok((self.0.machine(id, &entry.record), entry.state))
    }

    pub fn exec(&self, id: &str, argv: &[&str], stdin: &[u8]) -> Result<Output> {
        let (machine, state) = self.known(id)?;
        if state != State::Running {
            return Err(busy(state));
        }
        let output = guest::run(&machine, id, argv, stdin)?;
        Ok(Output {
            exit_code: output.code,
            stdout: output.stdout,
            stderr: output.stderr,
        })
    }

    pub fn components(&self, id: &str) -> Result<Vec<Component>> {
        let output = self.exec(id, &["sh", "-c", components::VERSIONS], b"")?;
        let installs = held(&self.0.installs);
        let mut found = components::parse(&output);
        for component in &mut found {
            match installs.get(&(id.to_owned(), component.name.clone())) {
                Some(None) => component.installing = true,
                Some(Some(error)) => component.error = Some(error.clone()),
                None => {}
            }
        }
        Ok(found)
    }

    pub fn install_component(&self, id: &str, name: &str) -> Result<()> {
        let script = components::script(name)?;
        let (machine, state) = self.known(id)?;
        if state != State::Running {
            return Err(busy(state));
        }
        if !self
            .0
            .lock()
            .get(id)
            .is_some_and(|entry| entry.record.settings.internet)
        {
            return Err(Error::new(
                "internet_off",
                "Turn on web access for this server first. The tool has to be downloaded.",
                name,
            ));
        }
        self.0.connect_web(id, &machine)?;
        let key = (id.to_owned(), name.to_owned());
        {
            let mut installs = held(&self.0.installs);
            // Two package installs at once would only wait for each other.
            if installs
                .iter()
                .any(|((server, _), error)| server == id && error.is_none())
            {
                return Err(Error::new(
                    "busy",
                    "Another tool is still being installed.",
                    name,
                ));
            }
            installs.insert(key.clone(), None);
        }
        let shared = self.0.clone();
        std::thread::spawn(move || {
            let (id, name) = &key;
            let started = Instant::now();
            shared.note(id, format!("Installing {name}."));
            // A login shell reads the proxy settings that were just written.
            let result = guest::run(&machine, id, &["sudo", "bash", "-c", &script], b"");
            let error = match result {
                Ok(output) if output.code == Some(0) => None,
                Ok(output) => {
                    let text = String::from_utf8_lossy(&output.stderr);
                    let tail: Vec<&str> = text.trim().lines().rev().take(15).collect();
                    let detail = tail.into_iter().rev().collect::<Vec<_>>().join("\n");
                    Some(Error::new(
                        "install",
                        format!("{name} could not be installed."),
                        detail,
                    ))
                }
                Err(error) => Some(error),
            };
            shared.note(
                id,
                match &error {
                    None => format!(
                        "Installed {name} in {} seconds.",
                        started.elapsed().as_secs()
                    ),
                    Some(error) => error.to_string(),
                },
            );
            let mut installs = held(&shared.installs);
            match error {
                None => drop(installs.remove(&key)),
                Some(error) => drop(installs.insert(key, Some(error))),
            }
        });
        Ok(())
    }

    pub fn log(&self, id: &str, after: u64) -> Result<Vec<LogLine>> {
        let entries = self.0.lock();
        let entry = entries.get(id).ok_or_else(|| missing(id))?;
        Ok(entry
            .log
            .iter()
            .filter(|line| line.seq > after)
            .cloned()
            .collect())
    }

    pub fn shell(&self, id: &str, cols: u16, rows: u16, output: ShellOutput) -> Result<Shell> {
        let (machine, state) = self.known(id)?;
        if state != State::Running {
            return Err(busy(state));
        }
        let (program, arguments) = guest::login(&machine, id);
        Shell::open(&program, &arguments, cols, rows, output)
    }

    pub fn ports(&self, id: &str) -> Result<Vec<Port>> {
        let entries = self.0.lock();
        Ok(entries
            .get(id)
            .ok_or_else(|| missing(id))?
            .record
            .ports
            .clone())
    }

    /// Changes the live server and the saved list together. A restart uses the list.
    fn change_ports(
        &self,
        id: &str,
        change: impl FnOnce(&mut Vec<Port>) -> Result<String>,
        apply: impl FnOnce(&Machine) -> Result<()>,
    ) -> Result<()> {
        let mut entries = self.0.lock();
        let entry = entries.get_mut(id).ok_or_else(|| missing(id))?;
        if !matches!(entry.state, State::Running | State::Stopped) {
            return Err(busy(entry.state));
        }
        let mut record = entry.record.clone();
        let text = change(&mut record.ports)?;
        if entry.state == State::Running {
            apply(&self.0.machine(id, &entry.record))?;
        }
        entry.record = record;
        entry.note(text);
        self.0.save(id, &entry.record)
    }

    pub fn publish(&self, id: &str, port: Port) -> Result<()> {
        let refused = |message, detail| Err(Error::new("port", message, detail));
        if port.guest_port == 0 || port.host_port == 0 {
            return refused("Choose a port from 1 to 65535.", String::new());
        }
        let here = ("127.0.0.1", port.host_port);
        // This also notices ports of other servers and other programs.
        let free = match port.protocol {
            Protocol::Tcp => std::net::TcpListener::bind(here).map(drop),
            Protocol::Udp => std::net::UdpSocket::bind(here).map(drop),
        };
        if let Err(error) = free {
            return refused("Another program already uses this port.", error.to_string());
        }
        let name = port.protocol.name();
        self.change_ports(
            id,
            |ports| {
                if ports.iter().any(|open| same(open, &port)) {
                    return Err(Error::new(
                        "port",
                        "This port is already open.",
                        port.host_port,
                    ));
                }
                ports.push(port);
                Ok(format!(
                    "Opened {name} 127.0.0.1:{} to port {}.",
                    port.host_port, port.guest_port
                ))
            },
            |machine| match port.protocol {
                Protocol::Tcp => self.0.backend.open_port(machine, port),
                Protocol::Udp => self.0.relay(id, machine, &[port]),
            },
        )
    }

    pub fn unpublish(&self, id: &str, host_port: u16, protocol: Protocol) -> Result<()> {
        let port = Port {
            guest_port: 0,
            host_port,
            protocol,
        };
        self.change_ports(
            id,
            |ports| {
                let before = ports.len();
                ports.retain(|open| !same(open, &port));
                if ports.len() == before {
                    return Err(Error::new("port", "This port is not open.", host_port));
                }
                Ok(format!("Closed {} 127.0.0.1:{host_port}.", protocol.name()))
            },
            |machine| match port.protocol {
                Protocol::Tcp => self.0.backend.close_port(machine, port),
                Protocol::Udp => {
                    held(&self.0.relays).remove(&(id.to_owned(), host_port));
                    Ok(())
                }
            },
        )
    }

    pub fn providers(&self) -> Vec<Provider> {
        self.0
            .providers
            .iter()
            .map(|tunnel| tunnel.about())
            .collect()
    }

    fn provider(&self, provider: &str) -> Result<&Arc<dyn Tunnel>> {
        self.0
            .providers
            .iter()
            .find(|tunnel| tunnel.about().id == provider)
            .ok_or_else(|| Error::new("provider", "This tunnel provider is not known.", provider))
    }

    fn terms_file(&self, about: &Provider) -> PathBuf {
        self.0.tools.join(format!("accepted-{}.txt", about.id))
    }

    /// Only for a person's own choice, after they could read both pages.
    pub fn accept_terms(&self, provider: &str) -> Result<()> {
        let about = self.provider(provider)?.about();
        fs::create_dir_all(&self.0.tools)
            .and_then(|()| crate::write_whole(&self.terms_file(&about), about.terms.as_bytes()))
            .map_err(disk)
    }

    pub fn terms_accepted(&self, provider: &str) -> Result<bool> {
        let about = self.provider(provider)?.about();
        // Another address means other terms.
        Ok(fs::read_to_string(self.terms_file(&about)).is_ok_and(|text| text == about.terms))
    }

    pub fn connect(&self, provider: &str) -> Result<String> {
        let tunnel = self.provider(provider)?;
        self.need_terms(&tunnel.about())?;
        tunnel.connect()
    }

    pub fn account(&self, provider: &str) -> Result<Account> {
        Ok(self.provider(provider)?.account())
    }

    pub fn addresses(&self, provider: &str) -> Result<Vec<String>> {
        Ok(self.provider(provider)?.addresses())
    }

    pub fn remove_address(&self, provider: &str, address: &str) -> Result<()> {
        self.provider(provider)?.remove_address(address)
    }

    pub fn disconnect_account(&self, provider: &str) -> Result<()> {
        self.provider(provider)?.disconnect()
    }

    fn need_terms(&self, about: &Provider) -> Result<()> {
        if self.terms_accepted(about.id)? {
            return Ok(());
        }
        Err(Error::new(
            "terms",
            format!("Accept the terms of {} first.", about.name),
            about.terms,
        ))
    }

    pub fn go_live(
        &self,
        id: &str,
        guest_port: u16,
        provider: &str,
        allowed_mail: &[String],
        address: Option<&str>,
    ) -> Result<()> {
        let refused = |message, detail| Err(Error::new("live", message, detail));
        let tunnel = self.provider(provider)?.clone();
        live::check_mail(allowed_mail)?;
        if guest_port == 0 {
            return refused("Choose a port from 1 to 65535.", String::new());
        }
        let about = tunnel.about();
        if !allowed_mail.is_empty() && !about.invitations {
            return refused(
                "This provider cannot limit a link to invited people.",
                about.name.to_owned(),
            );
        }
        match address {
            Some(address) if about.own_address => live::check_address(address)?,
            None if !about.own_address => {}
            Some(address) => {
                return refused("This provider chooses the address itself.", address.into());
            }
            None => return refused("Choose an address in your domain.", String::new()),
        }
        self.need_terms(&about)?;
        // Held to the end, so that a server cannot stop in between and stay public.
        let entries = self.0.lock();
        let entry = entries.get(id).ok_or_else(|| missing(id))?;
        if entry.state != State::Running {
            return Err(busy(entry.state));
        }
        let mut links = held(&self.0.links);
        let key = (id.to_owned(), guest_port);
        if links.get(&key).is_some_and(|link| !link.failed()) {
            return refused(
                "This port already has a public link.",
                guest_port.to_string(),
            );
        }
        let (shared, server) = (Arc::downgrade(&self.0), id.to_owned());
        let account = (shared.clone(), server.clone());
        let link = Link::start(
            self.0.machine(id, &entry.record),
            id.to_owned(),
            tunnel,
            Wish {
                port: guest_port,
                allowed: allowed_mail.to_vec(),
                address: address.map(str::to_owned),
            },
            move |text| {
                if let Some(shared) = shared.upgrade() {
                    shared.note(&server, text);
                }
            },
            move || {
                if let Some(shared) = account.0.upgrade() {
                    let _ = shared.remember(&account.1, about.id, true);
                }
            },
        );
        links.insert(key, link);
        Ok(())
    }

    /// Fine to repeat: afterwards the port is not public either way.
    pub fn go_offline(&self, id: &str, guest_port: u16) -> Result<()> {
        self.known(id)?;
        let link = held(&self.0.links).remove(&(id.to_owned(), guest_port));
        if link.is_some() {
            drop(link);
            self.0
                .note(id, format!("Port {guest_port} is no longer public."));
        }
        Ok(())
    }

    /// Takes the provider's links offline and removes the server from the account.
    pub fn sign_out(&self, id: &str, provider: &str) -> Result<()> {
        let tunnel = self.provider(provider)?;
        let (machine, state) = self.known(id)?;
        if state != State::Running {
            return Err(busy(state));
        }
        held(&self.0.links).retain(|(server, _), link| server != id || link.provider() != provider);
        tunnel.sign_out(&machine, id)?;
        self.0.remember(id, provider, false)?;
        self.0
            .note(id, format!("Signed out of {}.", tunnel.about().name));
        Ok(())
    }

    /// For a person who removes the server on the provider's own page instead.
    pub fn forget_account(&self, id: &str, provider: &str) -> Result<()> {
        let about = self.provider(provider)?.about();
        self.0.remember(id, about.id, false)
    }

    pub fn live(&self, id: &str) -> Result<Vec<Live>> {
        self.known(id)?;
        Ok(held(&self.0.links)
            .iter()
            .filter(|((server, _), _)| server == id)
            .map(|(_, link)| link.show())
            .collect())
    }

    pub fn console(&self, id: &str) -> Result<String> {
        let (machine, _) = self.known(id)?;
        let text = fs::read(machine.console()).unwrap_or_default();
        Ok(String::from_utf8_lossy(&text).into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(name: &str) -> NewServer {
        NewServer {
            name: name.into(),
            image: String::new(),
            vcpus: 1,
            memory_mib: 1024,
            disk_gib: 10,
            internet: false,
        }
    }

    #[test]
    fn names_and_sizes_are_checked() {
        assert!(check(&request("web-1")).is_ok());
        for name in ["", "-web", "Web", "a b", "a\n"] {
            assert_eq!(check(&request(name)).unwrap_err().code, "name");
        }
        let small = NewServer {
            memory_mib: 64,
            ..request("web")
        };
        assert_eq!(check(&small).unwrap_err().code, "size");
    }

    /// Says that every machine is off or on. The rules under test need no more.
    struct Machines(Mutex<Option<bool>>);

    impl Backend for Machines {
        fn info(&self, _: bool) -> Option<crate::backend::Info> {
            None
        }
        fn create_disk(&self, _: &Machine, _: &std::path::Path, _: u16) -> Result<()> {
            Ok(())
        }
        fn grow_disk(&self, _: &Machine, _: u16) -> Result<()> {
            Ok(())
        }
        fn export_size(&self, _: &Machine) -> Result<u64> {
            Ok(1)
        }
        fn export(&self, machine: &Machine, target: &Path, job: &Job) -> Result<()> {
            while machine.folder.join("slow").exists() {
                job.check()?;
            }
            fs::copy(machine.disk(), target).map(drop).map_err(disk)
        }
        fn check_import(&self, _: &Machine) -> Result<()> {
            Ok(())
        }
        fn power_on(&self, _: &Machine) -> Result<()> {
            Ok(())
        }
        fn running(&self, _: &Machine) -> Result<bool> {
            held(&self.0).ok_or_else(|| Error::new("state", "Not known.", "test"))
        }
        fn power_button(&self, _: &Machine) -> Result<()> {
            Ok(())
        }
        fn cut_power(&self, _: &Machine) -> Result<()> {
            Ok(())
        }
        fn open_port(&self, _: &Machine, _: Port) -> Result<()> {
            Ok(())
        }
        fn close_port(&self, _: &Machine, _: Port) -> Result<()> {
            Ok(())
        }
        fn memory_used(&self, _: &Machine) -> Option<u64> {
            None
        }
        fn messages(&self, _: &Machine) -> String {
            String::new()
        }
    }

    /// A data folder with one saved server, "one". It is removed again at the end.
    struct Folder(PathBuf);

    impl Folder {
        fn new(accounts: &[&str]) -> Self {
            let root = std::env::temp_dir().join(format!("green-{}", uuid::Uuid::new_v4()));
            fs::create_dir_all(root.join("servers/one")).unwrap();
            let record = Record {
                settings: request("web"),
                ssh_port: 1,
                ports: vec![Port {
                    guest_port: 80,
                    host_port: 8080,
                    protocol: Protocol::Tcp,
                }],
                hostname: None,
                accounts: accounts.iter().map(|name| (*name).to_owned()).collect(),
                schedule: Vec::new(),
                schedule_seen: 0,
            };
            let text = serde_json::to_vec(&record).unwrap();
            fs::write(root.join("servers/one/server.json"), text).unwrap();
            Self(root)
        }

        fn open(&self, on: bool) -> Manager {
            self.open_with(Arc::new(Machines(Mutex::new(Some(on)))))
        }

        fn open_with(&self, machines: Arc<Machines>) -> Manager {
            let (servers, tools) = (self.0.join("servers"), self.0.join("tools"));
            let backups = backup::Store::new(&self.0);
            Manager::open(servers, tools, backups, machines).unwrap()
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_signed_in_server_is_not_deleted_until_it_is_signed_out_or_forgotten() {
        let folder = Folder::new(&["tailscale"]);
        let manager = folder.open(false);
        assert_eq!(manager.delete("one").unwrap_err().code, "signed_in");
        assert_eq!(
            manager.sign_out("one", "tailscale").unwrap_err().code,
            "state"
        );
        // The choice survives a restart of the app.
        assert_eq!(folder.open(false).list()[0].accounts, ["tailscale"]);
        manager.forget_account("one", "tailscale").unwrap();
        assert!(folder.open(false).list()[0].accounts.is_empty());
        manager.delete("one").unwrap();
        assert!(!folder.0.join("servers/one").exists());
    }

    /// On 23 December 2026 a running server that did not answer was shown as stopped.
    #[test]
    fn a_server_that_may_be_on_is_never_started_changed_or_deleted() {
        let folder = Folder::new(&[]);
        let machines = Arc::new(Machines(Mutex::new(Some(true))));
        let set = |on: Option<bool>| *held(&machines.0) = on;
        let manager = folder.open_with(machines.clone());
        let state = || manager.list()[0].state;
        set(None);
        assert_eq!((state(), state()), (State::Running, State::Running));
        let log = manager.log("one", 0).unwrap();
        let unclear = log.iter().filter(|line| line.text.contains("Not known."));
        assert_eq!(unclear.count(), 1);
        set(Some(false));
        assert_eq!(state(), State::Stopped);
        // Listed as stopped by mistake. Everything is refused, and the list corrected.
        for on in [Some(true), None] {
            let wrong = || {
                let mut entries = manager.0.lock();
                entries.get_mut("one").unwrap().enter(State::Stopped);
            };
            for touch in [
                &(|| manager.start("one")) as &dyn Fn() -> Result<()>,
                &|| manager.delete("one"),
                &|| manager.resize("one", 1, 1024, 20),
                &|| manager.change_size("one", 1, 1536),
            ] {
                wrong();
                set(on);
                assert_eq!(touch().unwrap_err().code, "state");
                assert_eq!(state(), State::Running);
            }
            wrong();
            manager.backup("one", Some(&folder.0)).unwrap();
            assert_eq!(settled(&manager, "one").state, State::Running);
        }
        assert!(folder.0.join("servers/one/server.json").exists());
        assert!(folder.open_with(machines.clone()).list()[0].state == State::Running);
        set(Some(false));
        assert_eq!(state(), State::Stopped);
        manager.delete("one").unwrap();
    }

    fn settled(manager: &Manager, id: &str) -> Server {
        loop {
            let servers = manager.list();
            let server = servers.into_iter().find(|server| server.id == id).unwrap();
            if !matches!(server.state, State::Creating | State::Copying) {
                return server;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// The disk is a small text file here. `workloads` does this with a real server.
    #[test]
    fn a_restored_server_is_a_new_one_and_a_damaged_backup_is_refused() {
        let folder = Folder::new(&["tailscale"]);
        let manager = folder.open(false);
        fs::write(folder.0.join("servers/one/disk.qcow2"), "shop").unwrap();
        let drive = folder.0.join("drive");
        fs::create_dir(&drive).unwrap();
        fs::create_dir(drive.join("green-server-x.part")).unwrap();
        manager.backup("one", Some(&drive)).unwrap();
        assert!(settled(&manager, "one").error.is_none());
        // Another start finds the chosen folder again and removes unfinished copies.
        let manager = folder.open(false);
        assert!(!drive.join("green-server-x.part").exists());
        let backup = manager.backups().remove(0);
        assert_eq!((backup.server.as_str(), backup.bytes), ("one", 4));

        let id = manager.restore(&backup.id, "copy").unwrap();
        let server = settled(&manager, &id);
        assert_eq!(server.state, State::Stopped);
        assert!(server.error.is_none());
        assert!(server.accounts.is_empty());
        assert_ne!(server.ssh_port, 1);
        let port = manager.ports(&id).unwrap()[0];
        assert_eq!(port.guest_port, 80);
        assert_ne!(port.host_port, 8080);
        let restored = folder.0.join("servers").join(&id);
        assert_eq!(fs::read(restored.join("disk.qcow2")).unwrap(), b"shop");
        let seed = fs::read(restored.join("seed.iso")).unwrap();
        let has = |text: &str| seed.windows(text.len()).any(|part| part == text.as_bytes());
        assert!(has("cloud-init-per") && has(r#""local-hostname":"web""#));

        fs::write(folder.0.join("servers/one/slow"), "").unwrap();
        manager.backup("one", Some(&drive)).unwrap();
        assert_eq!(manager.backup("one", None).unwrap_err().code, "state");
        manager.cancel_backup("one");
        assert!(settled(&manager, "one").error.is_none());
        assert_eq!(manager.backups().len(), 1);
        assert_eq!(fs::read_dir(&drive).unwrap().count(), 1);

        fs::write(backup.folder.join("disk.qcow2"), "shoq").unwrap();
        let id = manager.restore(&backup.id, "bad").unwrap();
        let server = settled(&manager, &id);
        assert_eq!(server.error.unwrap().code, "backup_damaged");
        assert_eq!(manager.restore(&backup.id, "A").unwrap_err().code, "name");

        // Files that a person put there are not deleted.
        fs::write(backup.folder.join("mine.txt"), "").unwrap();
        manager.delete_backup(&backup.id).unwrap();
        assert!(backup.folder.join("mine.txt").exists());
        assert!(manager.backups().is_empty());
    }

    #[test]
    fn memory_stays_free_for_windows() {
        assert!(check_memory(1024, 2048, spare(false)).is_ok());
        let error = check_memory(1024, 2047, spare(false)).unwrap_err();
        assert_eq!(error.code, "memory");
        assert!(error.to_string().ends_with("less memory."));
        assert!(check_memory(1024, 2048, spare(true)).is_err());
        assert!(check_memory(1024, 3072, spare(true)).is_ok());

        let offered = |available, now| -> Vec<_> {
            let found = sizes(12, 16_000, available, now).into_iter();
            found.map(|size| (size.mode, size.memory_mib)).collect()
        };
        assert_eq!(sizes(12, 16_000, 9_000, None)[1].vcpus, 3);
        assert_eq!(
            offered(9_000, None),
            [("hosting", 6912), ("balanced", 3328)]
        );
        // Nothing below 1 GiB, and nothing at all when memory is short.
        assert_eq!(offered(3_600, None), [("hosting", 1536)]);
        assert_eq!(offered(2_500, None), []);
        // Two cases of 23 December 2026. A server with 3.8 GB that holds 1.3 GB:
        let found = offered(3_584 + 1_331, Some(3_840));
        assert_eq!(found, [("hosting", 3840), ("balanced", 1792)]);
        // One with 2.8 GB that holds 444 MB, next to another server. It would not get
        // its own size back after a restart.
        assert_eq!(offered(2_765 + 444, Some(2_816)), [("balanced", 1280)]);
    }

    #[test]
    fn a_schedule_is_kept_and_stops_a_server_once() {
        let folder = Folder::new(&[]);
        let manager = folder.open(true);
        let slot = Slot {
            day: 0,
            start: 60,
            stop: 120,
        };
        manager.set_schedule("one", vec![slot], 100).unwrap();
        let manager = folder.open(true);
        assert_eq!(manager.schedule("one").unwrap(), [slot]);
        let state = || manager.0.lock()["one"].state;
        let before = manager.log("one", 0).unwrap().len();
        manager.follow_schedules(119);
        assert_eq!(state(), State::Running);
        manager.follow_schedules(120);
        assert_eq!(state(), State::Stopping);
        assert_eq!(manager.0.lock()["one"].record.schedule_seen, 120);
        assert_eq!(manager.stop_all("test"), 1);
        // The log is still there for the next start of the app, and continues.
        let lines = folder.open(true).log("one", 0).unwrap();
        assert!(lines.len() > before);
        assert!(
            lines
                .iter()
                .any(|line| line.text.contains("schedule stops"))
        );
        assert!(lines.windows(2).all(|two| two[0].seq < two[1].seq));
    }

    #[test]
    fn a_server_that_is_on_is_not_copied() {
        let folder = Folder::new(&[]);
        let manager = folder.open(true);
        assert_eq!(manager.backup("one", None).unwrap_err().code, "state");
        let missing = Some(Path::new("missing"));
        assert_eq!(manager.backup("one", missing).unwrap_err().code, "folder");
        assert!(manager.backups().is_empty());
    }

    #[test]
    fn nothing_goes_live_without_accepted_terms_or_with_a_wrong_choice() {
        let folder = Folder::new(&[]);
        let manager = folder.open(true);
        let live = |port, provider: &str, mail: &[&str]| {
            let mail: Vec<String> = mail.iter().map(|text| (*text).to_owned()).collect();
            manager
                .go_live("one", port, provider, &mail, None)
                .unwrap_err()
                .code
        };
        assert_eq!(live(80, "cloudflare", &[]), "terms");
        assert_eq!(live(80, "tailscale", &[]), "terms");
        assert_eq!(live(80, "nobody", &[]), "provider");
        assert_eq!(live(80, "cloudflare", &[""]), "mail");
        assert_eq!(live(0, "cloudflare", &[]), "live");
        assert_eq!(live(80, "tailscale", &["ann@example.com"]), "live");
        assert_eq!(live(80, "cloudflare-domain", &[]), "live");
        let at = |provider: &str, address: &str| {
            let error = manager.go_live("one", 80, provider, &[], Some(address));
            error.unwrap_err().code
        };
        assert_eq!(at("cloudflare", "shop.example.com"), "live");
        assert_eq!(at("cloudflare-domain", "shop"), "address");
        assert_eq!(at("cloudflare-domain", "shop.example.com"), "terms");
        assert_eq!(
            manager.connect("cloudflare-domain").unwrap_err().code,
            "terms"
        );
        assert!(manager.live("one").unwrap().is_empty());
        // One provider's terms say nothing about another's.
        manager.accept_terms("tailscale").unwrap();
        assert!(manager.terms_accepted("tailscale").unwrap());
        assert!(!manager.terms_accepted("cloudflare").unwrap());
        // A server that is off stays offline, whatever was accepted.
        let off = folder.open(false);
        let error = off.go_live("one", 80, "tailscale", &[], None).unwrap_err();
        assert_eq!(error.code, "state");
    }
}
