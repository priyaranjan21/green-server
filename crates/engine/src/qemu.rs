use crate::{
    Error, Result,
    backend::{Backend, Info, Job, Machine},
    pending::Port,
    process::Mark,
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// A busy computer needs longer than an idle one.
const ANSWER_LIMIT: Duration = Duration::from_secs(30);

pub struct Qemu {
    folder: PathBuf,
    fewer_rights: bool,
    /// QEMU listens to one caller at a time, so callers of one machine wait here.
    talking: Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>,
}

/// Names the process that runs a machine.
fn mark_file(machine: &Machine) -> PathBuf {
    machine.folder.join("process.json")
}

/// Starts a program without flashing a console window.
pub fn quiet(program: impl AsRef<std::ffi::OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut command = Command::new(program);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);
    command
}

/// QEMU splits options at commas, and a doubled comma stands for one.
fn path(value: &Path) -> String {
    value.to_string_lossy().replace(',', ",,")
}

/// The only folder that a server with fewer rights may write to. Its name is short
/// because a socket's path has a limit.
fn open_folder(machine: &Machine) -> PathBuf {
    machine.folder.join("r")
}

fn socket(machine: &Machine) -> PathBuf {
    let open = open_folder(machine).join("q.sock");
    if open.exists() {
        return open;
    }
    machine.folder.join("q.sock")
}

fn arguments(machine: &Machine, socket: &Path) -> Vec<String> {
    let mut network = "user,id=net,restrict=on,ipv6=off".to_owned();
    for (host, guest) in std::iter::once((machine.ssh_port, 22)).chain(
        machine
            .ports
            .iter()
            .map(|port| (port.host_port, port.guest_port)),
    ) {
        network += &format!(",hostfwd=tcp:127.0.0.1:{host}-:{guest}");
    }
    let mut arguments: Vec<String> = [
        "-nodefaults",
        "-no-user-config",
        "-display",
        "none",
        "-machine",
        "q35,accel=whpx",
        "-device",
        "virtio-net-pci,netdev=net",
        "-device",
        "virtio-rng-pci",
        "-object",
        "monitor-qmp,id=monitor,chardev=control",
    ]
    .map(str::to_owned)
    .into();
    arguments.extend([
        "-smp".into(),
        machine.vcpus.to_string(),
        "-m".into(),
        format!("{}M", machine.memory_mib),
        "-drive".into(),
        format!("file={},if=virtio,format=qcow2", path(&machine.disk())),
        "-drive".into(),
        format!(
            "file={},if=virtio,format=raw,readonly=on",
            path(&machine.seed())
        ),
        "-netdev".into(),
        network,
        "-chardev".into(),
        format!("socket,id=control,path={},server=on,wait=off", path(socket)),
        "-serial".into(),
        format!("file:{}", machine.console().display()),
    ]);
    arguments
}

impl Qemu {
    pub fn new(folder: PathBuf, fewer_rights: bool) -> Self {
        Self {
            folder,
            fewer_rights,
            talking: Mutex::default(),
        }
    }

    fn program(&self, name: &str) -> PathBuf {
        self.folder.join("bin").join(name)
    }

    fn command(&self, machine: &Machine, request: Value) -> Result<Value> {
        let turn = {
            let mut talking = held(&self.talking);
            talking.entry(machine.folder.clone()).or_default().clone()
        };
        let _turn = held(&turn);
        control(&socket(machine), &request)
            .map_err(|error| Error::new("backend", "QEMU did not accept the command.", error))
    }

    /// The process that runs this machine now. It does not have to answer for this.
    fn process(&self, machine: &Machine) -> std::io::Result<Option<Mark>> {
        let file = mark_file(machine);
        let saved = match fs::read(&file) {
            Ok(text) => serde_json::from_slice::<Mark>(&text).ok(),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(error),
        };
        match saved.map(|mark| (mark, mark.exists())) {
            Some((mark, Ok(true))) => return Ok(Some(mark)),
            Some((_, Ok(false))) => return Ok(None),
            // Another user's program may have the number now. The search decides.
            Some((_, Err(_))) | None => {}
        }
        // Started by an older version, or the app ended before it could save this.
        let found = search(machine)?;
        if let Some(mark) = &found {
            let text = serde_json::to_vec(mark)?;
            crate::write_whole(&file, &text)?;
        }
        Ok(found)
    }

    /// QEMU changes ports only through its text commands, which answer with
    /// nothing when they succeed.
    fn text_command(&self, machine: &Machine, line: String) -> Result<()> {
        let request = json!({
            "execute": "human-monitor-command",
            "arguments": { "command-line": line },
        });
        let answer = self.command(machine, request)?;
        match answer.as_str().unwrap_or_default().trim() {
            "" => Ok(()),
            text => Err(Error::new("port", "The port could not be changed.", text)),
        }
    }
}

impl Backend for Qemu {
    fn info(&self, hypervisor: bool) -> Option<Info> {
        let output = quiet(self.program("qemu-system-x86_64.exe"))
            .arg("--version")
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&output.stdout);
        Some(Info {
            name: "QEMU",
            version: text
                .lines()
                .next()
                .and_then(|line| line.strip_prefix("QEMU emulator version "))
                .map(|version| version.trim().to_owned()),
            accelerated: hypervisor,
        })
    }

    fn create_disk(&self, machine: &Machine, base: &Path, gib: u16) -> Result<()> {
        let mut command = quiet(self.program("qemu-img.exe"));
        command
            .args(["create", "-q", "-f", "qcow2", "-F", "qcow2", "-b"])
            .arg(base);
        image_tool(command.arg(machine.disk()).arg(format!("{gib}G"))).map(drop)
    }

    fn grow_disk(&self, machine: &Machine, gib: u16) -> Result<()> {
        let mut command = quiet(self.program("qemu-img.exe"));
        command.args(["resize", "-q", "-f", "qcow2"]);
        image_tool(command.arg(machine.disk()).arg(format!("{gib}G"))).map(drop)
    }

    fn export_size(&self, machine: &Machine) -> Result<u64> {
        let mut command = quiet(self.program("qemu-img.exe"));
        command.args(["measure", "--output=json", "-f", "qcow2", "-O", "qcow2"]);
        let found: Value =
            serde_json::from_slice(&image_tool(command.arg(machine.disk()))?).unwrap_or_default();
        found["required"]
            .as_u64()
            .ok_or_else(|| Error::new("disk", "The size of the server's disk is unknown.", found))
    }

    fn export(&self, machine: &Machine, target: &Path, job: &Job) -> Result<()> {
        let mut command = quiet(self.program("qemu-img.exe"));
        command.args(["convert", "-p", "-c", "-W", "-f", "qcow2", "-O", "qcow2"]);
        command.args(["-o", "compression_type=zstd"]);
        followed(command.arg(machine.disk()).arg(target), job, "copying")?;
        let mut command = quiet(self.program("qemu-img.exe"));
        command.args(["compare", "-p", "-f", "qcow2", "-F", "qcow2"]);
        followed(command.arg(machine.disk()).arg(target), job, "checking")
    }

    fn check_import(&self, machine: &Machine) -> Result<()> {
        let mut command = quiet(self.program("qemu-img.exe"));
        command.args(["info", "--output=json", "-f", "qcow2"]);
        let text = image_tool(command.arg(machine.disk()))?;
        check_alone(&serde_json::from_slice(&text).unwrap_or_default())
    }

    fn power_on(&self, machine: &Machine) -> Result<()> {
        let failed =
            |error: std::io::Error| Error::new("backend", "QEMU could not be started.", error);
        // A second QEMU on the same disk would destroy it.
        if self.running(machine)? {
            return Err(Error::new("state", "The server is still on.", ""));
        }
        // If the app ends before the new process is saved, there must be no old mark.
        match fs::remove_file(mark_file(machine)) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                return Err(failed(error));
            }
            _ => {}
        }
        let _ = fs::remove_file(open_folder(machine).join("q.sock"));
        let _ = fs::remove_file(machine.folder.join("q.sock"));
        let socket = if self.fewer_rights {
            prepare(machine).map_err(failed)?;
            open_folder(machine).join("q.sock")
        } else {
            socket(machine)
        };
        let log = File::create(machine.folder.join("qemu.log")).map_err(failed)?;
        let mut command = quiet(self.program("qemu-system-x86_64.exe"));
        command
            .args(arguments(machine, &socket))
            .stdin(Stdio::null())
            .stdout(log.try_clone().map_err(failed)?)
            .stderr(log);
        let mut child = if self.fewer_rights {
            restricted(&mut command)
        } else {
            command.spawn()
        }
        .map_err(failed)?;
        // Without the file, `process` searches for it.
        if let Ok(Some(mark)) = Mark::of(child.id())
            && let Ok(text) = serde_json::to_vec(&mark)
        {
            let _ = crate::write_whole(&mark_file(machine), &text);
        }
        let started = Instant::now();
        let mut last = String::new();
        while started.elapsed() < ANSWER_LIMIT {
            if let Some(status) = child.try_wait().map_err(failed)? {
                return Err(Error::new(
                    "backend",
                    "QEMU stopped right after it started.",
                    format!("{status}: {}", self.messages(machine)),
                ));
            }
            match self.command(machine, json!({ "execute": "query-status" })) {
                Ok(_) => return Ok(()),
                Err(error) => last = error.detail,
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let _ = child.kill();
        let _ = child.wait();
        Err(Error::new(
            "backend",
            "QEMU did not answer after it started.",
            format!("{last} {}", self.messages(machine)),
        ))
    }

    fn running(&self, machine: &Machine) -> Result<bool> {
        self.process(machine)
            .map(|found| found.is_some())
            .map_err(|error| {
                Error::new(
                    "state",
                    "It is not clear whether the server is still on.",
                    error,
                )
            })
    }

    fn power_button(&self, machine: &Machine) -> Result<()> {
        self.command(machine, json!({ "execute": "system_powerdown" }))
            .map(|_| ())
    }

    fn cut_power(&self, machine: &Machine) -> Result<()> {
        let failed =
            |error: std::io::Error| Error::new("backend", "QEMU could not be ended.", error);
        let Some(mark) = self.process(machine).map_err(failed)? else {
            return Ok(());
        };
        let gone = |limit: u64| -> Result<bool> {
            let started = Instant::now();
            while mark.exists().map_err(failed)? {
                if started.elapsed() > Duration::from_secs(limit) {
                    return Ok(false);
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Ok(true)
        };
        // Asked first, because QEMU then writes out what it still holds.
        let asked = self.command(machine, json!({ "execute": "quit" }));
        if asked.is_ok() && gone(5)? {
            return Ok(());
        }
        mark.end().map_err(failed)?;
        if gone(10)? {
            return Ok(());
        }
        Err(Error::new(
            "backend",
            "QEMU could not be ended.",
            "It still runs.",
        ))
    }

    fn open_port(&self, machine: &Machine, port: Port) -> Result<()> {
        self.text_command(
            machine,
            format!(
                "hostfwd_add net tcp:127.0.0.1:{}-:{}",
                port.host_port, port.guest_port
            ),
        )
    }

    fn close_port(&self, machine: &Machine, port: Port) -> Result<()> {
        // This command reports success in words, so only its failure is checked.
        let result = self.text_command(
            machine,
            format!("hostfwd_remove net tcp:127.0.0.1:{}", port.host_port),
        );
        match result {
            Err(error) if error.detail.ends_with("removed") => Ok(()),
            other => other,
        }
    }

    fn memory_used(&self, machine: &Machine) -> Option<u64> {
        let system = programs();
        system
            .processes()
            .values()
            .find(|process| runs(process, machine))
            .map(|process| process.memory() / (1024 * 1024))
    }

    fn messages(&self, machine: &Machine) -> String {
        let text = fs::read(machine.folder.join("qemu.log")).unwrap_or_default();
        String::from_utf8_lossy(&text).trim().to_owned()
    }
}

fn held<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// All programs on this computer, with their memory and start words.
fn programs() -> sysinfo::System {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    let mut system = System::new();
    let kind = ProcessRefreshKind::nothing()
        .with_memory()
        .with_cmd(UpdateKind::Always);
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
    system
}

fn runs(process: &sysinfo::Process, machine: &Machine) -> bool {
    let drive = format!("file={},", path(&machine.disk()));
    let mut words = process.cmd().iter();
    words.any(|word| word.to_string_lossy().starts_with(&drive))
}

/// Looks for the machine's process by its start words.
fn search(machine: &Machine) -> std::io::Result<Option<Mark>> {
    let system = programs();
    let mut unclear = false;
    for process in system.processes().values() {
        if runs(process, machine) {
            return Mark::of(process.pid().as_u32());
        }
        let name = process.name().to_string_lossy();
        unclear |= name.starts_with("qemu-system") && process.cmd().is_empty();
    }
    // A QEMU whose start words cannot be read may be this one. If nobody listens at
    // the control socket, it is not.
    let socket = socket(machine);
    if !unclear || !socket.exists() {
        return Ok(None);
    }
    match connect(&socket) {
        Err(error) if error.kind() == std::io::ErrorKind::ConnectionRefused => Ok(None),
        _ => Err(std::io::Error::other(
            "a QEMU program is running that could not be identified",
        )),
    }
}

/// Opens the few files that QEMU changes while a server runs.
#[cfg(windows)]
fn prepare(machine: &Machine) -> std::io::Result<()> {
    fs::create_dir_all(open_folder(machine))?;
    File::create(machine.console())?;
    crate::rights::allow(&open_folder(machine))?;
    crate::rights::allow(&machine.console())?;
    crate::rights::allow(&machine.disk())
}

#[cfg(windows)]
fn restricted(command: &mut Command) -> std::io::Result<std::process::Child> {
    crate::rights::spawn(command)
}

#[cfg(not(windows))]
fn prepare(_: &Machine) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}

#[cfg(not(windows))]
fn restricted(_: &mut Command) -> std::io::Result<std::process::Child> {
    Err(std::io::ErrorKind::Unsupported.into())
}

/// A disk file can name other files on this computer, which the server could then
/// read. Backups made here never do.
fn check_alone(info: &Value) -> Result<()> {
    let own = &info["format-specific"]["data"];
    if info["format"] == "qcow2"
        && info.get("backing-filename").is_none()
        && own.get("data-file").is_none()
        && own["compat"] == "1.1"
    {
        return Ok(());
    }
    Err(Error::new(
        "backup_damaged",
        "This backup does not come from Green Server, so it was not restored.",
        info,
    ))
}

/// Finds the last "(12.34/100%)" in what the disk tool has written.
fn percent(text: &str) -> Option<f32> {
    let (before, _) = text.rsplit_once("/100%)")?;
    before.rsplit_once('(')?.1.trim().parse().ok()
}

/// Runs the disk tool, reports its progress, and ends it when the job is cancelled.
fn followed(command: &mut Command, job: &Job, step: &'static str) -> Result<()> {
    let failed = |detail: String| Error::new("disk", "The disk could not be copied.", detail);
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| failed(error.to_string()))?;
    job.show(step, 0.0);
    let (output, errors) = (child.stdout.take(), child.stderr.take());
    std::thread::scope(|scope| {
        scope.spawn(move || {
            let mut text = String::new();
            let mut buffer = [0; 256];
            let Some(mut output) = output else { return };
            while let Ok(count @ 1..) = output.read(&mut buffer) {
                text += &String::from_utf8_lossy(&buffer[..count]);
                if let Some(done) = percent(&text) {
                    job.show(step, done);
                    text.clear();
                }
            }
        });
        let errors = scope.spawn(move || {
            let mut text = Vec::new();
            if let Some(mut errors) = errors {
                let _ = errors.read_to_end(&mut text);
            }
            String::from_utf8_lossy(&text).trim().to_owned()
        });
        let status = loop {
            if let Err(error) = job.check() {
                let _ = child.kill();
                let _ = child.wait();
                return Err(error);
            }
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) => std::thread::sleep(Duration::from_millis(50)),
                Err(error) => return Err(failed(error.to_string())),
            }
        };
        let errors = errors.join().unwrap_or_default();
        if status.success() {
            Ok(())
        } else {
            Err(failed(format!("{status}: {errors}")))
        }
    })
}

fn image_tool(command: &mut Command) -> Result<Vec<u8>> {
    let failed =
        |detail: String| Error::new("disk", "The server's disk could not be prepared.", detail);
    let output = command
        .output()
        .map_err(|error| failed(error.to_string()))?;
    if output.status.success() {
        return Ok(output.stdout);
    }
    Err(failed(format!(
        "{}: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr).trim()
    )))
}

/// Sends one command over QEMU's control socket, which only this Windows user can open.
fn control(path: &Path, request: &Value) -> std::io::Result<Value> {
    let mut stream = connect(path)?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    let mut lines = BufReader::new(stream.try_clone()?).lines();
    let mut answer = |wanted: &str| -> std::io::Result<Value> {
        for line in lines.by_ref() {
            let value: Value = serde_json::from_str(&line?)?;
            if let Some(error) = value.get("error") {
                return Err(std::io::Error::other(error.to_string()));
            }
            if let Some(found) = value.get(wanted) {
                return Ok(found.clone());
            }
        }
        Err(std::io::ErrorKind::UnexpectedEof.into())
    };
    answer("QMP")?;
    writeln!(stream, "{}", json!({ "execute": "qmp_capabilities" }))?;
    answer("return")?;
    writeln!(stream, "{request}")?;
    answer("return")
}

/// The standard library has no Unix sockets on Windows, although Windows itself does.
#[cfg(windows)]
fn connect(path: &Path) -> std::io::Result<std::net::TcpStream> {
    use std::os::windows::io::{FromRawSocket, RawSocket};
    use windows_sys::Win32::Networking::WinSock::{
        AF_UNIX, INVALID_SOCKET, SOCK_STREAM, SOCKADDR_UN, WSA_FLAG_NO_HANDLE_INHERIT,
        WSA_FLAG_OVERLAPPED, WSASocketW, connect,
    };
    // Any standard library socket call starts Winsock for this process.
    drop(std::net::UdpSocket::bind("127.0.0.1:0")?);
    let text = path.to_string_lossy();
    // SAFETY: an all-zero SOCKADDR_UN is valid.
    let mut address: SOCKADDR_UN = unsafe { std::mem::zeroed() };
    if text.len() >= address.sun_path.len() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "the data folder's path is too long for a control socket",
        ));
    }
    address.sun_family = AF_UNIX;
    for (slot, byte) in address.sun_path.iter_mut().zip(text.bytes()) {
        *slot = byte as _;
    }
    // SAFETY: the address is initialized and its real size is passed. The new
    // socket is owned by the returned stream, which closes it.
    unsafe {
        let raw = WSASocketW(
            AF_UNIX.into(),
            SOCK_STREAM,
            0,
            std::ptr::null(),
            0,
            WSA_FLAG_OVERLAPPED | WSA_FLAG_NO_HANDLE_INHERIT,
        );
        if raw == INVALID_SOCKET {
            return Err(std::io::Error::last_os_error());
        }
        let stream = std::net::TcpStream::from_raw_socket(raw as RawSocket);
        let size = size_of::<SOCKADDR_UN>() as i32;
        if connect(raw, (&raw const address).cast(), size) != 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(stream)
    }
}

#[cfg(unix)]
fn connect(path: &Path) -> std::io::Result<std::os::unix::net::UnixStream> {
    std::os::unix::net::UnixStream::connect(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn machine() -> Machine {
        Machine {
            folder: PathBuf::from("a,b"),
            vcpus: 2,
            memory_mib: 2048,
            ssh_port: 2222,
            ports: vec![Port {
                guest_port: 80,
                host_port: 8080,
                protocol: Default::default(),
            }],
        }
    }

    #[test]
    fn a_server_is_isolated_and_ssh_stays_on_loopback() {
        let line = arguments(&machine(), Path::new("q.sock")).join(" ");
        assert!(line.contains(
            "restrict=on,ipv6=off,hostfwd=tcp:127.0.0.1:2222-:22,hostfwd=tcp:127.0.0.1:8080-:80"
        ));
    }

    #[test]
    fn progress_is_the_last_complete_number() {
        assert_eq!(
            percent("    (0.00/100%)\r    (12.50/100%)\r    (13."),
            Some(12.5)
        );
        assert_eq!(percent("    (1"), None);
    }

    /// Needs GREEN_TEST_QEMU, a folder with QEMU in it. Starts no server.
    #[test]
    #[ignore = "needs QEMU"]
    fn a_real_disk_is_copied_alone_and_a_cancelled_copy_ends() {
        let qemu = Qemu::new(std::env::var_os("GREEN_TEST_QEMU").unwrap().into(), false);
        let folder = std::env::temp_dir().join(format!("green-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&folder).unwrap();
        let base = folder.join("base.qcow2");
        let mut machine = machine();
        machine.folder.clone_from(&folder);
        let tool = || quiet(qemu.program("qemu-img.exe"));
        // Bytes that do not repeat, so that the copy has something to do.
        let mut text = Vec::new();
        let mut number = 1u64;
        while text.len() < 64 << 20 {
            number = number
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            text.extend(number.rotate_left(29).to_le_bytes());
        }
        fs::write(folder.join("raw"), text).unwrap();
        image_tool(
            tool()
                .args(["convert", "-f", "raw", "-O", "qcow2"])
                .arg(folder.join("raw"))
                .arg(&base),
        )
        .unwrap();
        qemu.create_disk(&machine, &base, 1).unwrap();
        assert!(qemu.check_import(&machine).is_err());
        assert!(qemu.export_size(&machine).unwrap() > 64 << 20);
        let job = Job::default();
        let copy = folder.join("copy.qcow2");
        qemu.export(&machine, &copy, &job).unwrap();
        let progress = job.progress().unwrap();
        assert_eq!((progress.step, progress.percent), ("checking", 100.0));
        fs::remove_file(&base).unwrap();
        fs::rename(&copy, machine.disk()).unwrap();
        qemu.check_import(&machine).unwrap();
        job.cancelled
            .store(true, std::sync::atomic::Ordering::Relaxed);
        let error = qemu.export(&machine, &copy, &job).unwrap_err();
        assert_eq!(error.code, "cancelled");
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_disk_that_opens_other_files_is_refused() {
        let info = |more: Value| {
            let mut info = json!({
                "format": "qcow2", "format-specific": { "data": { "compat": "1.1" } },
            });
            info.as_object_mut()
                .unwrap()
                .extend(more.as_object().unwrap().clone());
            check_alone(&info).is_ok()
        };
        assert!(info(json!({})));
        assert!(!info(json!({ "backing-filename": "C:/secret" })));
        assert!(!info(json!({ "format-specific": { "data": {
            "compat": "1.1", "data-file": "C:/secret",
        } } })));
        assert!(check_alone(&Value::Null).is_err());
    }

    #[test]
    fn a_comma_in_a_path_cannot_add_options() {
        assert!(
            arguments(&machine(), Path::new("q.sock"))
                .join(" ")
                .contains("file=a,,b")
        );
    }
}
