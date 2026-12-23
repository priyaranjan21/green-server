//! First-boot settings and SSH access. Each server gets its own keys, and its
//! host key is made here, so the first connection is already verified.
use crate::{Error, Result, backend::Machine, helpers::Helper, iso, qemu::quiet};
use serde_json::json;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Child, Stdio},
};

pub const USER: &str = "ubuntu";

pub struct Output {
    pub code: Option<i32>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

fn tool(name: &str) -> PathBuf {
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    Path::new(&windows).join(r"System32\OpenSSH").join(name)
}

fn setup(error: impl ToString) -> Error {
    Error::new(
        "setup",
        "The server's access keys could not be prepared.",
        error,
    )
}

fn new_key(path: &Path) -> Result<(String, String)> {
    let output = quiet(tool("ssh-keygen.exe"))
        .args(["-q", "-t", "ed25519", "-N", "", "-C", "localserver", "-f"])
        .arg(path)
        .stdin(Stdio::null())
        .output()
        .map_err(setup)?;
    if !output.status.success() {
        return Err(setup(String::from_utf8_lossy(&output.stderr)));
    }
    let public = fs::read_to_string(path.with_extension("pub")).map_err(setup)?;
    Ok((
        fs::read_to_string(path).map_err(setup)?,
        public.trim().to_owned(),
    ))
}

/// Removes the old server's identity before anyone can log in to its copy.
const FORGET: &str = "rm -rf /home/*/.ssh/authorized_keys /root/.ssh/authorized_keys \
    /etc/ssh/ssh_host_* /var/lib/green-server/tailscale*";

/// `copy` is for a disk that was another server before.
pub fn prepare(machine: &Machine, id: &str, hostname: &str, copy: bool) -> Result<()> {
    let (_, login) = new_key(&machine.folder.join("login"))?;
    let host_file = machine.folder.join("host");
    let (host_private, host_public) = new_key(&host_file)?;
    // The server keeps its own copy, so this computer does not need one.
    fs::remove_file(&host_file).map_err(setup)?;
    fs::write(
        machine.folder.join("known_hosts"),
        format!("{id} {host_public}\n"),
    )
    .map_err(setup)?;
    // JSON is valid YAML, so nothing here can break out of its field.
    let mut user = json!({
        "hostname": hostname,
        "disable_root": true,
        "ssh_pwauth": false,
        "users": [{
            "name": USER,
            "shell": "/bin/bash",
            "sudo": "ALL=(ALL) NOPASSWD:ALL",
            "lock_passwd": true,
            "ssh_authorized_keys": [login],
        }],
        "ssh_keys": { "ed25519_private": host_private, "ed25519_public": host_public },
    });
    if copy {
        let step = [
            "cloud-init-per",
            "instance",
            "green-server",
            "sh",
            "-c",
            FORGET,
        ];
        user["bootcmd"] = json!([step]);
    }
    let meta = json!({ "instance-id": id, "local-hostname": hostname });
    // Ubuntu 26.04 waits for a DNS server at every start, for up to two minutes, unless
    // its network is optional. Isolated servers never get one. The name in front keeps
    // the file names that k3s.sh relies on.
    let network = json!({
        "version": 2,
        "ethernets": { "enp0s1": {
            "match": { "name": "en*" },
            "dhcp4": true,
            "optional": true,
        } },
    });
    let seed = iso::image(
        "cidata",
        &[
            ("meta-data", &meta.to_string()),
            ("network-config", &network.to_string()),
            ("user-data", &format!("#cloud-config\n{user}\n")),
        ],
    );
    fs::write(machine.seed(), seed).map_err(setup)
}

/// SSH passes one string to the remote shell, so every argument is quoted.
fn quote(argv: &[&str]) -> String {
    argv.iter()
        .map(|part| format!("'{}'", part.replace('\'', r"'\''")))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The arguments every connection uses. Only this server's own keys count.
fn connection(machine: &Machine, id: &str) -> Vec<String> {
    let mut arguments: Vec<String> = [
        "-F",
        "none",
        "-p",
        &machine.ssh_port.to_string(),
        "-i",
        &machine.folder.join("login").to_string_lossy(),
    ]
    .map(str::to_owned)
    .into();
    let known = machine.folder.join("known_hosts");
    for option in [
        format!("UserKnownHostsFile=\"{}\"", known.display()),
        format!("HostKeyAlias={id}"),
        "StrictHostKeyChecking=yes".into(),
        "GlobalKnownHostsFile=none".into(),
        "IdentitiesOnly=yes".into(),
        "IdentityAgent=none".into(),
        "BatchMode=yes".into(),
        "ConnectTimeout=5".into(),
        "LogLevel=ERROR".into(),
    ] {
        arguments.extend(["-o".into(), option]);
    }
    arguments.push(format!("{USER}@127.0.0.1"));
    arguments
}

/// Where a server finds the internet filter, on its own loopback address.
const WEB: u16 = 3128;

/// Starts a program inside the server with its input and output connected here.
pub fn pipe(machine: &Machine, id: &str, argv: &[&str]) -> std::io::Result<Child> {
    quiet(tool("ssh.exe"))
        .args(["-T", "-o", "ServerAliveInterval=15"])
        .args(connection(machine, id))
        .arg(quote(argv))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?
        .helping()
}

/// Runs a program that reaches ports of this computer at its own 127.0.0.1. Each
/// door is a port inside the server and the port here that it leads to. `first` is
/// its first line of input, where a secret is not visible to other programs. It ends
/// when this program ends, if it waits on its input.
pub fn with_doors(
    machine: &Machine,
    id: &str,
    doors: &[(u16, u16)],
    argv: &[&str],
    first: &str,
) -> std::io::Result<Child> {
    let mut command = quiet(tool("ssh.exe"));
    command.args([
        "-T",
        "-o",
        "ExitOnForwardFailure=yes",
        "-o",
        "ServerAliveInterval=15",
    ]);
    for (inside, here) in doors {
        command.args(["-R", &format!("127.0.0.1:{inside}:127.0.0.1:{here}")]);
    }
    let mut child = command
        .args(connection(machine, id))
        .arg(quote(argv))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()?
        .helping()?;
    if let Some(input) = child.stdin.as_mut() {
        writeln!(input, "{first}")?;
    }
    Ok(child)
}

/// Carries web requests to the filter. It ends when this program ends, because
/// the remote side waits on the input that this program holds open.
pub fn tunnel(machine: &Machine, id: &str, filter: u16) -> Result<Child> {
    quiet(tool("ssh.exe"))
        .args([
            "-T",
            "-o",
            "ExitOnForwardFailure=yes",
            "-o",
            "ServerAliveInterval=15",
            "-R",
        ])
        .arg(format!("127.0.0.1:{WEB}:127.0.0.1:{filter}"))
        .args(connection(machine, id))
        .arg("cat >/dev/null")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .and_then(Helper::helping)
        .map_err(|error| Error::new("ssh", "The server could not be given web access.", error))
}

/// The filter's address inside a server. It exists only there, and containers
/// and pods can use it too, which they could not do with a loopback address.
pub const WEB_ADDRESS: &str = "10.213.0.1";

/// Tells Ubuntu's programs and services to use the filter, or to stop using it.
pub fn use_web(machine: &Machine, id: &str, on: bool) -> Result<()> {
    let script = include_str!("web.sh");
    let argument = if on { "on" } else { "off" };
    let settings = [WEB_ADDRESS, &WEB.to_string()].join(":");
    let output = run(
        machine,
        id,
        &["sudo", "bash", "-s", argument, &settings],
        script.as_bytes(),
    )?;
    if output.code == Some(0) {
        return Ok(());
    }
    Err(Error::new(
        "web",
        "The server's web access could not be changed.",
        String::from_utf8_lossy(&output.stderr),
    ))
}

/// The program and arguments of an interactive login.
pub fn login(machine: &Machine, id: &str) -> (PathBuf, Vec<String>) {
    let mut arguments = vec!["-tt".to_owned()];
    arguments.extend(connection(machine, id));
    (tool("ssh.exe"), arguments)
}

pub fn run(machine: &Machine, id: &str, argv: &[&str], stdin: &[u8]) -> Result<Output> {
    let failed =
        |error: std::io::Error| Error::new("ssh", "The server could not be reached.", error);
    let mut child = quiet(tool("ssh.exe"))
        .arg("-T")
        .args(connection(machine, id))
        .arg(quote(argv))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .and_then(Helper::helping)
        .map_err(failed)?;
    let mut input = child.stdin.take();
    let bytes = stdin.to_vec();
    // A separate thread avoids a deadlock when both sides have much to say.
    let writer = std::thread::spawn(move || {
        if let Some(pipe) = input.as_mut() {
            let _ = pipe.write_all(&bytes);
        }
    });
    let output = child.wait_with_output().map_err(failed)?;
    let _ = writer.join();
    if output.status.code() == Some(255) {
        return Err(failed(std::io::Error::other(
            String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        )));
    }
    Ok(Output {
        code: output.status.code(),
        stdout: output.stdout,
        stderr: output.stderr,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn arguments_cannot_become_shell_commands() {
        assert_eq!(
            super::quote(&["echo", "a'; rm -rf /"]),
            r"'echo' 'a'\''; rm -rf /'"
        );
    }
}
