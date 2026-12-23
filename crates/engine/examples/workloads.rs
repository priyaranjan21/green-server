//! Real programs on a real server, one step per run: `workloads <data folder> <step>...`.
//! The server stays on between steps. `docs` for each step are the functions below.
use engine::{
    Engine, NewServer, Server,
    pending::{Protocol, Slot},
    servers::State,
};
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream, UdpSocket},
    time::{Duration, Instant},
};

struct Test {
    engine: Engine,
    id: String,
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn request(port: u16, head: &str, body: &str) -> String {
    let mut text = Vec::new();
    if let Ok(mut stream) = TcpStream::connect(("127.0.0.1", port)) {
        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
        let _ = write!(
            stream,
            "{head} HTTP/1.0\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        let _ = stream.read_to_end(&mut text);
    }
    String::from_utf8_lossy(&text).into_owned()
}

/// What a visitor gets: the status line, headers and page. Windows' own curl asks
/// over the internet, as any browser would.
fn visit(url: &str) -> String {
    let output = std::process::Command::new(r"C:\Windows\System32\curl.exe")
        .args(["-sS", "-i", "-m", "15", url])
        .output()
        .unwrap();
    String::from_utf8_lossy(&[output.stdout, output.stderr].concat()).into_owned()
}

const SAMPLE: &str = "Green Server sample page";

impl Test {
    /// Puts the sample page on the internet and returns its address.
    fn open_link(&self, invited: &[String]) -> String {
        self.sh(&format!(
            "mkdir -p /tmp/sample && echo '<h1>{SAMPLE}</h1>' > /tmp/sample/index.html; \
             curl -sf 127.0.0.1:8000 >/dev/null || \
             systemd-run --user -q --unit sample python3 -m http.server 8000 --bind 127.0.0.1 -d /tmp/sample; \
             sleep 1; curl -sf 127.0.0.1:8000"
        ));
        self.engine
            .go_live(&self.id, 8000, "cloudflare", invited)
            .unwrap();
        loop {
            let link = self.engine.live(&self.id).unwrap().remove(0);
            if link.error.is_some() {
                let _ = self.engine.go_offline(&self.id, 8000);
                panic!("{:?}", link.error);
            }
            if let Some(url) = link.url {
                return url;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    }

    /// Changes the memory of a running server and back, and counts it inside.
    fn size(&self) {
        // All that this computer has. The server must stay on.
        let total = self.engine.host().memory_mib as u32;
        let error = self.engine.change_size(&self.id, 2, total).unwrap_err();
        println!("refused before switching off: {error}");
        assert_eq!(self.server().state, State::Running);
        // As in the window: the sizes that are offered at that moment. When memory is
        // short, a size may be missing or refused, but the server must be on afterwards.
        for mode in ["hosting", "balanced", "hosting"] {
            let offered = self.engine.sizes(&self.id).unwrap();
            println!("offered: {offered:?}");
            let Some(size) = offered.iter().find(|size| size.mode == mode) else {
                println!("{mode}: not offered");
                continue;
            };
            let started = Instant::now();
            if let Err(error) = self
                .engine
                .change_size(&self.id, size.vcpus, size.memory_mib)
            {
                println!("{mode}: refused: {error}");
                assert_eq!(self.server().state, State::Running);
                continue;
            }
            let (mut last, mut since) = (State::Running, Instant::now());
            loop {
                let state = self.server().state;
                if state != last {
                    (last, since) = (state, Instant::now());
                    println!("  {last:?} at {:.1}s", started.elapsed().as_secs_f32());
                }
                let quiet = since.elapsed();
                assert!(
                    last != State::Stopped || quiet < Duration::from_secs(60),
                    "it stayed off: {:?}",
                    self.server().error
                );
                if last == State::Running && quiet > Duration::from_secs(1) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            let server = self.server();
            let inside = self.sh("awk '/MemTotal/ {print int($2 / 1024)}' /proc/meminfo");
            println!(
                "{mode}: {} MiB wanted, {} MiB given, {inside} MiB inside, {:.1}s, error: {:?}",
                size.memory_mib,
                server.settings.memory_mib,
                started.elapsed().as_secs_f32(),
                server.error.map(|error| error.to_string())
            );
            assert!(inside.parse::<u32>().unwrap() <= server.settings.memory_mib);
        }
    }

    /// Freezes the server's QEMU, so that it answers nobody although it still exists.
    fn frozen(&self) {
        let freeze = |call: &str| {
            let script = format!(
                "$t = Add-Type -PassThru -Name N -Namespace G -MemberDefinition \
                 '[DllImport(\"ntdll.dll\")] public static extern int {call}(IntPtr h);'; \
                 $p = Get-CimInstance Win32_Process -Filter \"Name='qemu-system-x86_64.exe'\" | \
                 Where-Object {{ $_.CommandLine -like '*\\{}\\disk.qcow2*' }}; \
                 $t::{call}((Get-Process -Id $p.ProcessId).Handle)",
                self.id
            );
            let output = std::process::Command::new("powershell.exe")
                .args(["-NoProfile", "-c", &script])
                .output()
                .unwrap();
            let said = String::from_utf8_lossy(&output.stdout).trim().to_owned();
            assert_eq!(said, "0", "{}", String::from_utf8_lossy(&output.stderr));
        };
        freeze("NtSuspendProcess");
        let started = Instant::now();
        let mut last = State::Running;
        while started.elapsed() < Duration::from_secs(20) {
            let state = self.server().state;
            if state != last {
                last = state;
                println!(
                    "  shown as {last:?} at {:.1}s",
                    started.elapsed().as_secs_f32()
                );
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        freeze("NtResumeProcess");
        println!(
            "frozen for {:.1}s, shown as {last:?}",
            started.elapsed().as_secs_f32()
        );
        assert_eq!(last, State::Running);
        println!("awake again: {}", self.sh("uptime -p"));
    }

    /// Two short slots, a few minutes from now. Starts and ends with the server off.
    fn schedule(&self) {
        let minute = |offset: u64| {
            let output = std::process::Command::new("powershell.exe")
                .args(["-NoProfile", "-c"])
                .arg(format!(
                    "$d = (Get-Date).AddMinutes({offset}); \
                     \"$(([int]$d.DayOfWeek + 6) % 7) $($d.Hour * 60 + $d.Minute)\""
                ))
                .output()
                .unwrap();
            let text = String::from_utf8(output.stdout).unwrap();
            let (day, minute) = text.trim().split_once(' ').unwrap();
            (day.parse().unwrap(), minute.parse().unwrap())
        };
        let slot = |start, stop| {
            let ((day, start), (_, stop)) = (minute(start), minute(stop));
            Slot { day, start, stop }
        };
        self.engine
            .set_schedule(&self.id, vec![slot(1, 3), slot(4, 6)])
            .unwrap();
        let started = Instant::now();
        for wanted in [
            State::Running,
            State::Stopped,
            State::Running,
            State::Stopped,
        ] {
            self.wait(wanted);
            println!("{wanted:?} after {} s", started.elapsed().as_secs());
            assert!(started.elapsed() < Duration::from_secs(480));
        }
        self.engine.set_schedule(&self.id, Vec::new()).unwrap();
    }

    /// A second small server next to the first. Neither may reach the other.
    fn pair(&mut self) {
        let first = self.server();
        let mut second = first.settings.clone();
        (second.name, second.memory_mib, second.vcpus) = ("second".into(), 768, 1);
        let id = self.engine.create(second).unwrap();
        let original = std::mem::replace(&mut self.id, id);
        self.wait(State::Stopped);
        if let Err(error) = self.engine.start(&self.id) {
            println!("refused, as it should with little memory: {error}");
        } else {
            self.wait(State::Running);
            let reach = |port| {
                format!(
                    "for host in 10.0.2.2 10.0.2.15 10.0.2.3 127.0.0.1; do \
                     timeout 3 bash -c \"</dev/tcp/$host/{port}\" 2>/dev/null && echo $host; done; true"
                )
            };
            assert_eq!(self.sh(&reach(first.ssh_port)), "");
            let port = self.server().ssh_port;
            let other = std::mem::replace(&mut self.id, original.clone());
            assert_eq!(self.sh(&reach(port)), "");
            self.id = other;
            println!("both on, and neither reaches the other");
            self.engine.stop(&self.id).unwrap();
            self.wait(State::Stopped);
        }
        self.engine.delete(&self.id).unwrap();
        self.id = original;
    }

    /// Shows how far the server's clock is from this computer's.
    fn clock(&self) {
        let inside: f64 = self.sh("date +%s.%N").parse().unwrap();
        let here = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs_f64();
        println!("the server's clock is {:.2}s off", inside - here);
        assert!((inside - here).abs() < 2.0);
    }

    /// Saves an entry, copies the server, deletes the entry and finds it in the copy.
    /// Starts with the server on and ends with it on. The copy is deleted again.
    fn backup(&mut self) {
        let keys = "cat /etc/ssh/ssh_host_*.pub ~/.ssh/authorized_keys | cut -d' ' -f2 | sort";
        self.sh(
            "python3 -c \"import sqlite3; d = sqlite3.connect('/home/ubuntu/shop.db'); \
             d.execute('create table if not exists orders(item)'); \
             d.execute('insert into orders values(?)', ('green tea',)); d.commit()\"",
        );
        let old_keys = self.sh(keys);
        self.engine.stop(&self.id).unwrap();
        self.wait(State::Stopped);
        let started = Instant::now();
        self.engine.backup(&self.id, None).unwrap();
        while self.server().state == State::Copying {
            std::thread::sleep(Duration::from_secs(2));
            if let Some(now) = self.engine.backup_progress(&self.id) {
                println!("  {} {:.0}%", now.step, now.percent);
            }
        }
        self.wait(State::Stopped);
        let backup = self.engine.backups().remove(0);
        println!(
            "copied and compared: {} MiB in {:.1}s",
            backup.bytes >> 20,
            started.elapsed().as_secs_f32()
        );
        self.engine.start(&self.id).unwrap();
        self.wait(State::Running);
        self.sh("rm shop.db");
        self.engine.stop(&self.id).unwrap();
        self.wait(State::Stopped);

        let original = self.id.clone();
        let started = Instant::now();
        self.id = self.engine.restore(&backup.id, "restored").unwrap();
        self.wait(State::Stopped);
        println!("restored in {:.1}s", started.elapsed().as_secs_f32());
        self.engine.start(&self.id).unwrap();
        self.wait(State::Running);
        let read = "python3 -c \"import sqlite3; \
             print(sqlite3.connect('/home/ubuntu/shop.db').execute('select item from orders').fetchone()[0])\"";
        assert_eq!(self.sh(read), "green tea");
        let new_keys = self.sh(keys);
        assert!(!new_keys.is_empty());
        for key in new_keys.lines() {
            assert!(
                !old_keys.contains(key),
                "a key of the old server still works"
            );
        }
        println!("the deleted entry is in the new server, and no key is shared");
        println!(
            "failed units: {:?}",
            self.sh("systemctl --failed --no-legend")
        );
        self.engine.stop(&self.id).unwrap();
        self.wait(State::Stopped);
        self.engine.delete(&self.id).unwrap();
        self.engine.delete_backup(&backup.id).unwrap();
        self.id = original;
        self.engine.start(&self.id).unwrap();
        self.wait(State::Running);
        assert_eq!(self.sh("ls shop.db 2>/dev/null || echo gone"), "gone");
    }

    fn close_link(&self, url: &str) {
        self.engine.go_offline(&self.id, 8000).unwrap();
        assert!(self.engine.live(&self.id).unwrap().is_empty());
        std::thread::sleep(Duration::from_secs(3));
        assert_eq!(self.sh("pgrep -c cloudflared || true"), "0");
        let after = visit(url);
        assert!(!after.contains(SAMPLE), "{after}");
        println!(
            "closed: cloudflared is gone, a visitor gets: {}",
            after.lines().next().unwrap_or_default()
        );
    }

    /// Public for as long as the file `keep` exists, at most four minutes.
    fn live(&self, keep: &std::path::Path) {
        let started = Instant::now();
        let url = self.open_link(&[]);
        println!("live after {:.1}s", started.elapsed().as_secs_f32());
        std::fs::write(keep, &url).unwrap();
        let mut page = visit(&url);
        while !page.contains(SAMPLE) && started.elapsed().as_secs() < 120 {
            std::thread::sleep(Duration::from_secs(3));
            page = visit(&url);
        }
        let opened = page.contains(SAMPLE);
        println!(
            "opened over the internet: {opened}, after {:.1}s",
            started.elapsed().as_secs_f32()
        );
        self.web();
        println!(
            "tunnel program runs as: {}",
            self.sh("ps -o user= -p $(pgrep -d, cloudflared)")
        );
        while keep.exists() && started.elapsed().as_secs() < 240 {
            std::thread::sleep(Duration::from_secs(1));
        }
        self.close_link(&url);
        let _ = std::fs::remove_file(keep);
        assert!(opened, "{page}");
    }

    /// The invited address does not exist, and no code is asked for.
    fn invited(&self) {
        let url = self.open_link(&["nobody@green-server.invalid".into()]);
        let mut page = visit(&url);
        for _ in 0..20 {
            if page.contains("HTTP/") && !page.contains(" 530") {
                break;
            }
            std::thread::sleep(Duration::from_secs(3));
            page = visit(&url);
        }
        let head: Vec<&str> = page.lines().take(1).collect();
        let place = page
            .lines()
            .find(|line| line.to_ascii_lowercase().starts_with("location:"))
            .and_then(|line| line.split('/').nth(2));
        println!("a stranger gets: {head:?}, sent to {place:?}");
        self.close_link(&url);
        assert!(!page.contains(SAMPLE), "a stranger saw the page");
        assert!(page.contains("HTTP/") && !page.contains(" 530"), "{page}");
    }

    fn server(&self) -> Server {
        self.engine
            .servers()
            .into_iter()
            .find(|server| server.id == self.id)
            .unwrap()
    }

    fn wait(&self, wanted: State) {
        loop {
            let server = self.server();
            assert!(server.error.is_none(), "{:?}", server.error);
            if server.state == wanted {
                return;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    fn sh(&self, script: &str) -> String {
        let output = self
            .engine
            .exec(&self.id, &["bash", "-c", script], b"")
            .unwrap();
        let text = String::from_utf8_lossy(&[output.stdout, output.stderr].concat())
            .trim()
            .to_owned();
        assert_eq!(output.exit_code, Some(0), "{script}\n{text}");
        text
    }

    fn save(&self, path: &str, text: &str) {
        let script = format!("mkdir -p \"$(dirname {path})\" && cat > {path}");
        let output = self
            .engine
            .exec(&self.id, &["bash", "-c", &script], text.as_bytes())
            .unwrap();
        assert_eq!(output.exit_code, Some(0));
    }

    /// Opens a port and asks until the answer contains `wanted`.
    fn answers(&self, guest: u16, path: &str, wanted: &str) -> u16 {
        let open = self.engine.ports(&self.id).unwrap();
        let known = open
            .iter()
            .find(|port| port.guest_port == guest && port.protocol == Protocol::Tcp);
        let host = known.map_or_else(free_port, |port| port.host_port);
        if known.is_none() {
            self.engine.publish(&self.id, guest, host).unwrap();
        }
        let mut last = String::new();
        for _ in 0..60 {
            last = request(host, &format!("GET {path}"), "");
            if last.contains(wanted) {
                return host;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        panic!("port {guest} did not answer with {wanted}: {last}");
    }

    /// Runs `command` as a service, so that it also starts with the server.
    fn service(&self, name: &str, folder: &str, command: &str) {
        let unit = format!(
            "[Unit]\nAfter=network.target\n[Service]\nUser=ubuntu\nWorkingDirectory={folder}\nExecStart={command}\nRestart=on-failure\n[Install]\nWantedBy=multi-user.target\n"
        );
        self.save(&format!("/tmp/{name}.service"), &unit);
        self.sh(&format!(
            "sudo install -m 644 /tmp/{name}.service /etc/systemd/system/ && sudo systemctl daemon-reload && sudo systemctl enable --now {name} 2>&1"
        ));
    }

    fn apt(&self, packages: &str) {
        self.sh(&format!(
            "sudo apt-get -q -o DPkg::Lock::Timeout=300 update >/dev/null && sudo DEBIAN_FRONTEND=noninteractive apt-get -q -y -o DPkg::Lock::Timeout=300 install {packages} 2>&1 | tail -1"
        ));
    }

    fn install(&self, name: &str) {
        self.engine.install_component(&self.id, name).unwrap();
        loop {
            std::thread::sleep(Duration::from_secs(1));
            let found = self.engine.components(&self.id).unwrap();
            let one = found.into_iter().find(|one| one.name == name).unwrap();
            assert!(one.error.is_none(), "{:?}", one.error);
            if !one.installing {
                return println!("{name} {:?}", one.version);
            }
        }
    }

    fn web(&self) {
        assert!(
            self.sh("curl -sS -m 20 -o /dev/null -w '%{http_code}' https://ubuntu.com")
                .starts_with(['2', '3'])
        );
        for target in [
            "127.0.0.1:80",
            "10.0.2.2:80",
            "192.168.1.1:80",
            "169.254.169.254:80",
            "localhost:443",
        ] {
            let code = self.sh(&format!(
                "curl -sS -m 10 --noproxy '' -x http://10.213.0.1:3128 -o /dev/null -w '%{{http_code}}' http://{target}"
            ));
            assert_eq!(code, "403", "{target}");
        }
        self.sh("! timeout 4 bash -c '</dev/tcp/1.1.1.1/443' 2>/dev/null");
        println!("public web works, private addresses are refused, no way around the filter");
    }

    /// Express from npm, with a stored value to prove that requests change something.
    fn node(&self) {
        self.apt("nodejs npm");
        self.save(
            "node-app/package.json",
            r#"{"name":"notes","version":"1.0.0","dependencies":{"express":"^4"}}"#,
        );
        self.save(
            "node-app/index.js",
            r#"const fs = require("fs");
const express = require("express");
const app = express();
app.use(express.json());
const load = () => { try { return JSON.parse(fs.readFileSync("notes.json")); } catch { return []; } };
app.get("/", (_, res) => res.json({ runtime: "node " + process.version, notes: load() }));
app.post("/", (req, res) => {
  const notes = [...load(), req.body.text];
  fs.writeFileSync("notes.json", JSON.stringify(notes));
  res.status(201).json(notes);
});
app.listen(3000);
"#,
        );
        println!(
            "{}",
            self.sh("cd node-app && npm install --no-fund --no-audit 2>&1 | tail -2")
        );
        self.service(
            "node-app",
            "/home/ubuntu/node-app",
            "/usr/bin/node index.js",
        );
        let port = self.answers(3000, "/", "\"runtime\":\"node v");
        assert!(
            request(port, "POST /", r#"{"text":"written-by-node"}"#).contains("written-by-node")
        );
        println!("Node.js: Express answered on 127.0.0.1:{port} and saved a note");
    }

    /// FastAPI from pip, storing rows in SQLite.
    fn python(&self) {
        self.apt("python3-venv");
        self.save(
            "python-app/main.py",
            r#"import sqlite3, platform
from fastapi import FastAPI
from pydantic import BaseModel

app = FastAPI()
db = sqlite3.connect("items.db", check_same_thread=False)
db.execute("create table if not exists items (name text)")

class Item(BaseModel):
    name: str

@app.get("/")
def read():
    return {"runtime": "python " + platform.python_version(),
            "items": [row[0] for row in db.execute("select name from items")]}

@app.post("/")
def add(item: Item):
    with db:
        db.execute("insert into items values (?)", (item.name,))
    return read()
"#,
        );
        self.sh(
            "cd python-app && python3 -m venv .venv && .venv/bin/pip install -q fastapi uvicorn",
        );
        self.service(
            "python-app",
            "/home/ubuntu/python-app",
            "/home/ubuntu/python-app/.venv/bin/uvicorn main:app --host 0.0.0.0 --port 8000",
        );
        let port = self.answers(8000, "/", "\"runtime\":\"python 3");
        assert!(
            request(port, "POST /", r#"{"name":"written-by-python"}"#)
                .contains("written-by-python")
        );
        println!("Python: FastAPI answered on 127.0.0.1:{port} and saved a row in SQLite");
    }

    /// Luanti (Minetest), an open source game server. It speaks UDP.
    fn game(&self) {
        self.apt("minetest-server");
        self.sh("systemctl is-active minetest-server || sudo systemctl enable --now minetest-server 2>&1");
        let host = self.udp_port(30000);
        self.game_answers(host);
        // The way back and forth must be quick enough to play.
        let started = Instant::now();
        for _ in 0..20 {
            self.game_answers(host);
        }
        println!("20 round trips took {:?}", started.elapsed());
        println!("Game server: Luanti answered a player's first packet on UDP 127.0.0.1:{host}");
    }

    fn udp_port(&self, guest: u16) -> u16 {
        let open = self.engine.ports(&self.id).unwrap();
        if let Some(port) = open
            .iter()
            .find(|p| p.guest_port == guest && p.protocol == Protocol::Udp)
        {
            return port.host_port;
        }
        let host = free_port();
        self.engine
            .publish_as(&self.id, guest, host, Protocol::Udp)
            .unwrap();
        host
    }

    /// Sends the packet a game client starts with. The server must assign a player number.
    fn game_answers(&self, host: u16) {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(1)))
            .unwrap();
        for _ in 0..30 {
            socket
                .send_to(
                    b"\x4f\x45\x74\x03\x00\x00\x00\x03\xff\xdc\x01",
                    ("127.0.0.1", host),
                )
                .unwrap();
            let mut answer = [0; 512];
            if let Ok((count, _)) = socket.recv_from(&mut answer) {
                assert!(
                    count >= 14 && answer.starts_with(b"\x4f\x45\x74\x03"),
                    "{:?}",
                    &answer[..count]
                );
                return;
            }
        }
        panic!(
            "the game server did not answer: {}",
            self.sh("systemctl status minetest-server --no-pager | head -20")
        );
    }

    /// Sends 64 MiB in, compares the checksum there, and brings it back.
    fn files(&self) {
        let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
        let mut bytes = Vec::with_capacity(64 << 20);
        while bytes.len() < 64 << 20 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            bytes.extend(seed.to_le_bytes());
        }
        let started = Instant::now();
        let sent = self
            .engine
            .exec(&self.id, &["sh", "-c", "cat > big.bin"], &bytes)
            .unwrap();
        assert_eq!(sent.exit_code, Some(0));
        let (up, started) = (started.elapsed(), Instant::now());
        let back = self
            .engine
            .exec(&self.id, &["cat", "big.bin"], b"")
            .unwrap();
        assert!(back.stdout == bytes, "the file changed on the way");
        println!(
            "Files: 64 MiB in {up:.1?}, back in {:.1?}, identical",
            started.elapsed()
        );
        self.sh("rm big.bin");
    }

    fn container(&self, tool: &str, port: u16) {
        self.sh(&format!("{tool} rm -f web >/dev/null 2>&1; {tool} run -d --name web -p {port}:80 docker.io/library/nginx:alpine"));
        let host = self.answers(port, "/", "Welcome to nginx");
        println!("{tool}: nginx answered on 127.0.0.1:{host}");
        // npm inside a container needs web access of its own.
        let version = self.sh(&format!(
            "{tool} run --rm docker.io/library/node:22-alpine npm view express version"
        ));
        println!("{tool}: npm inside a container reached the registry, express {version}");
        let refused = self.sh(&format!(
            "{tool} run --rm docker.io/library/node:22-alpine sh -c 'wget -q -T 5 -O- http://192.168.1.1 2>&1; wget -q -T 5 -Y off -O- http://1.1.1.1 2>&1; true'"
        ));
        assert!(!refused.contains("<html"), "{refused}");
    }

    fn build(&self) {
        self.save("node-app/Dockerfile", "FROM node:22-alpine\nWORKDIR /app\nCOPY package.json .\nRUN npm install --no-fund --no-audit\nCOPY index.js .\nCMD [\"node\", \"index.js\"]\n");
        self.sh("cd node-app && docker build -q -t notes . && (docker rm -f notes >/dev/null 2>&1; docker run -d --restart unless-stopped --name notes -p 3001:3000 notes)");
        let host = self.answers(3001, "/", "node v22");
        println!("docker: an image built from a Dockerfile answered on 127.0.0.1:{host}");
    }

    fn kubernetes(&self) {
        self.save(
            "web.yaml",
            "apiVersion: apps/v1
kind: Deployment
metadata: {name: web}
spec:
  replicas: 2
  selector: {matchLabels: {app: web}}
  template:
    metadata: {labels: {app: web}}
    spec:
      containers: [{name: web, image: 'nginx:alpine', ports: [{containerPort: 80}]}]
---
apiVersion: v1
kind: Service
metadata: {name: web}
spec: {type: NodePort, selector: {app: web}, ports: [{port: 80, nodePort: 30080}]}
",
        );
        self.sh("k3s kubectl apply -f web.yaml && k3s kubectl rollout status deployment/web --timeout=80s");
        println!(
            "{}",
            self.sh("k3s kubectl get nodes,pods -o wide | cut -c1-110")
        );
        let host = self.answers(30080, "/", "Welcome to nginx");
        println!("Kubernetes: 2 nginx pods answered on 127.0.0.1:{host}");
        self.sh("k3s kubectl delete pod -l app=web --wait=false && sleep 2 && k3s kubectl rollout status deployment/web --timeout=80s");
        self.answers(30080, "/", "Welcome to nginx");
        println!("Kubernetes: deleted pods were replaced and answer again");
    }

    /// Everything that was set up must answer after a restart, with its saved data.
    fn restarted(&self) {
        for port in self.engine.ports(&self.id).unwrap() {
            match (port.protocol, port.guest_port) {
                (Protocol::Udp, _) => self.game_answers(port.host_port),
                (_, 3000) => drop(self.answers(3000, "/", "written-by-node")),
                (_, 8000) => drop(self.answers(8000, "/", "written-by-python")),
                (_, 3001) => drop(self.answers(3001, "/", "node v22")),
                (_, 30080) => drop(self.answers(30080, "/", "Welcome to nginx")),
                _ => continue,
            }
            println!(
                "after the restart: {} port {} answers",
                port.protocol.name(),
                port.guest_port
            );
        }
    }
}

fn main() {
    let mut steps = std::env::args().skip(1);
    let engine = Engine::open_at(steps.next().expect("data folder")).unwrap();
    let mut test = Test {
        id: engine
            .servers()
            .first()
            .map(|one| one.id.clone())
            .unwrap_or_default(),
        engine,
    };
    for step in steps {
        let started = Instant::now();
        match step.as_str() {
            "create" | "create-26" => {
                let version = if step == "create" { "24.04" } else { "26.04" };
                let new = NewServer {
                    name: "workloads".into(),
                    image: format!("ubuntu-{version}"),
                    vcpus: 4,
                    memory_mib: 2048,
                    disk_gib: 15,
                    internet: true,
                };
                test.id = test.engine.create(new).unwrap();
                test.wait(State::Stopped);
            }
            "start" => {
                test.engine.start(&test.id).unwrap();
                test.wait(State::Running);
            }
            "stop" => {
                test.engine.stop(&test.id).unwrap();
                test.wait(State::Stopped);
            }
            "kill" => test.engine.kill(&test.id).unwrap(),
            "delete" => test.engine.delete(&test.id).unwrap(),
            "backup" => test.backup(),
            "size" => test.size(),
            "frozen" => test.frozen(),
            "schedule" => test.schedule(),
            "pair" => test.pair(),
            "clock" => test.clock(),
            "docker" => test.install("docker"),
            "podman" => test.install("podman"),
            "k3s" => test.install("k3s"),
            "web" => test.web(),
            "node" => test.node(),
            "python" => test.python(),
            "game" => test.game(),
            "files" => test.files(),
            "in-docker" => test.container("docker", 8081),
            "in-podman" => test.container("podman", 8082),
            "build" => test.build(),
            "kubernetes" => test.kubernetes(),
            "restarted" => test.restarted(),
            // Only with the person's yes to the terms and to a public sample page.
            "accept-cloudflare" => test.engine.accept_terms("cloudflare").unwrap(),
            "live" => test.live(&std::env::temp_dir().join("green-live-test")),
            "invited" => test.invited(),
            // Keeps web access open for a look around by hand.
            "hold" => std::thread::sleep(Duration::from_secs(600)),
            "memory" => println!("{}", test.sh("free -m; df -h / | tail -1")),
            other => panic!("unknown step {other}"),
        }
        println!("[{step}: {:.1}s]", started.elapsed().as_secs_f32());
    }
}
