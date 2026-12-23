@@ a-to-z | Reference | All features, A to Z
Every feature, where to find it in the app, and the page that explains it.

{{AZ}}

@@ limits | Reference | Limits and defaults

| What | Limit |
|---|---|
| Server name | 1 to 40 small letters, numbers and dashes. No dash at the start or end. |
| Memory for a server | From 1 GB, up to your PC’s memory minus 2 GB |
| Disk for a server | From 10 GB in the form, up to 2,048 GB. It can only grow. |
| Memory left for Windows at a start | 1 GB, or 2 GB when another server is on |
| Time to start | Up to 10 minutes, then an error |
| Time to stop | Up to 2 minutes, then an error. The server stays on. |
| Copying a project in | 1,000 files and 100 MB |
| Built-in editor | Text files up to 1 MB |
| App and pod logs | The last 500 lines |
| Engine log | The last 1,000 lines |
| People invited to one link | 100 |
| Tailscale links | One app for each server |
| Schedule | 50 times for each server |
| Free space for a backup | Its size plus 5 GB |
| Low battery level | 5% to 50%. 10% at first. |
| Web access | Off at first. Ports 80 and 443 only. |
| Keep awake | Off at first |

@@ data-location | Reference | Where your data is
Everything is in one folder on your PC. OneDrive doesn’t copy it.

```text
%LOCALAPPDATA%\LocalServer
```

Paste that into the address bar of File Explorer to open it. The folder keeps the app’s first name, LocalServer.

| Inside | Holds |
|---|---|
| `images` | Downloaded Ubuntu systems |
| `qemu` | The program that runs the servers |
| `servers` | One folder per server: its disk, settings, log and login key |
| `backups` | Backups, unless you chose another folder |
| `tools` | Programs for public links, and the encrypted Cloudflare key |

!!! danger "Don’t change files here"
    Moving or editing these files can break your servers. Use the app instead. Don’t delete anything in `images` while you have servers, because their disks build on it.

## What is in a backup

Each backup is a folder named `green-server-<name>-<id>`. It holds `disk.qcow2`, the complete disk, and `backup.json`, with the settings and a fingerprint that shows whether the copy is intact. It needs nothing else, so you can move the whole folder to another drive.

## Remove Green Server completely

1. In the app, sign out of [connected accounts](#sign-out) and remove [addresses](#remove-an-address) you no longer need.
2. Delete your servers.
3. Untick **Open Green Server in the background when I sign in to Windows**.
4. Close Green Server and [uninstall it](#uninstall).
5. Delete the `LocalServer` folder, and the folders called `app.localserver.desktop` in `%APPDATA%` and `%LOCALAPPDATA%`.

Backups in a folder you chose yourself stay until you delete them.

@@ security | Reference | Security
What protects your PC, and what is up to you.

## What Green Server does

- **Separate computers.** Each server is a virtual machine with its own Linux and disk. It doesn’t see your Windows files.
- **Closed at first.** A server can’t reach the internet, your PC or your home network until you allow [web access](#web-access). Even then, it only reaches public websites.
- **Local ports.** Open ports answer on `127.0.0.1` only.
- **No administrator rights** are used to run servers.
- **Checked downloads.** QEMU, Ubuntu and the tunnel programs are compared with known fingerprints.
- **No passwords.** You sign in to Tailscale and Cloudflare on their own pages.
- **No tracking.** The app has no account of its own and sends nothing about you to its makers. The [privacy policy](#about-app) in the app has the details.
- **Nothing public by itself.** Every public link starts with your click and ends with the server.

## What you should do

- Keep public apps in a server of their own.
- Update the server now and then: `sudo apt update && sudo apt upgrade -y`.
- Use strong passwords in your apps. Don’t reuse them.
- Keep backups in a place only you can open. They are not encrypted.
- Only run images from publishers you trust.

@@ troubleshooting | Reference | Troubleshooting
Find the message you see. If it isn’t here, open **Logs** and look at **Engine**.

## Setting up

| Message | What to do |
|---|---|
| Windows protected your PC | Check the installer first, then see [what to press](#windows-protected-your-pc). |
| Hardware virtualization is turned off | Turn on VT-x or AMD-V. See [Install](#turn-on-virtualization). |
| Windows does not let programs use its hypervisor | Turn on Windows Hypervisor Platform. See [Install](#turn-on-virtualization). |
| QEMU was downloaded but does not run on this computer | Your security program may block it. Check its history, then try again. |
| Download this Ubuntu version first | Press **Download** for the system you chose. |

## Starting and stopping

| Message | What to do |
|---|---|
| This server needs … GB of memory | Close some programs, stop another server, or give this one less memory in **Settings**. |
| The server switched off while it was starting | Look at **Logs**, then **Server screen**. Try again. |
| The server is on, but it did not accept a login in time | Your PC may be very busy. Press **Force off** and start it again. |
| The server did not shut down in time | Wait and press **Stop** again. Use **Force off** as a last resort. |
| The new size did not work | The server has its old size back. Choose a smaller one. |
| A disk can grow but not shrink | Choose the old disk size or more. |

## Apps

| Message or problem | What to do |
|---|---|
| Needs web access | Stop the server, turn on [web access](#web-access) and start it. |
| Another tool is still being installed | Wait for it. Tools are installed one at a time. |
| Docker says the name is already in use | Remove the old app, or choose another name. |
| Docker says the port is already allocated | Another app in the server uses it. Change the first number under **Ports**. |
| The container runs, but its port could not be opened | A program on your PC uses the number. Open another one in [Ports](#ports). |
| The browser shows an old page, such as “Welcome to nginx!” | Check that the address ends in your app’s port, such as `:8080`. Then press **Ctrl+F5** to load the newest page. |
| Open shows an error page | Press **Logs**. The app may still be starting, or it listens on `localhost` instead of `0.0.0.0`. |
| This project doesn’t say how it starts | Add a `start` script to `package.json`, or name the main file `server.js` or `index.js`. |
| Kubernetes is starting | Wait. The first start can take several minutes. |

## Files

| Message | What to do |
|---|---|
| The limit is 1,000 files and 100 MB in one copy | Choose a smaller folder, or use [scp](#ssh). |
| There’s nothing in that folder that can be copied | Everything in it is on the [never copied](#what-is-never-copied) list. |
| The file changed since you opened it | Close it, open it again and repeat your edit. |

## Public links

| Message | What to do |
|---|---|
| Cloudflare connected the link, but its new address does not work | This happens sometimes with temporary links. Stop sharing and try again a few minutes later. |
| The public link did not connect in time | Check your internet connection and try again. |
| “While you were logged into tailnet…” | Two different Tailscale accounts were used. Try again with the same one on every page. |
| **Open this page to continue** opens a folder instead of the browser | This happened in versions before December 23, 2026. Install the newer version, or use **Copy its address** where you see it. |
| This server already has a Tailscale link | Stop sharing the other app first. |
| Cloudflare did not accept this address | It may already be in use. Choose another word in front. |
| Sign this server out first | Open **Settings**, then **Connected accounts**. See [Sign out](#sign-out). |

## Backups

| Message | What to do |
|---|---|
| This drive needs … GB of free space | Free some space, or choose another folder. |
| This backup was not found | Connect the drive it’s on. |
| This backup was changed or damaged | Use another backup. |

## The window

**The engine isn’t answering.** Press **Try again**. If that doesn’t help, close Green Server from its icon next to the clock and open it again. Your servers stay on.

@@ faq | Reference | Questions and answers

### Does my computer have to stay on?
Yes. Your server lives in your PC. When the PC is off or asleep, so are your apps.

### Will it slow my computer down?
A running server uses the memory and processor you gave it. Press **Personal**, or stop the server, to get everything back.

### Does it cost anything?
Green Server is free and open source. QEMU, Ubuntu, Docker, Podman and k3s are free to use here too. You can [support the project](#about-app) if you like. The temporary and permanent links are free for personal use. A domain of your own usually costs money each year.

### Can friends on my Wi-Fi open my app?
Not directly. Ports open on your PC only. Use a [temporary link](#temporary-link).

### Can I use WSL or Docker Desktop at the same time?
Green Server doesn’t need them and hasn’t been tested next to them. They share your memory and may use the same port numbers.

### Can I move a server to another PC?
There is no button for it. Restoring on another PC hasn’t been tested.

### Why is it called LocalServer in some places?
That was the first name. The data folder kept it.

@@ developers | For developers | How it is built
Green Server is a Rust workspace with two crates and no web build step.

```text
Window (HTML, CSS, JavaScript in WebView2)
   │  Tauri commands
crates/desktop     window, tray, Docker, kubectl, files, project copying
   │  Rust calls
crates/engine      servers, QEMU, images, ports, links, backups, schedules
   │  QEMU control socket and SSH
Ubuntu virtual machine      QEMU 11.2, Windows Hypervisor Platform
```

| Part | Where |
|---|---|
| Virtual machines behind an interface | `crates/engine/src/backend.rs`, `qemu.rs` |
| Server life cycle, sizes, ports | `crates/engine/src/servers.rs` |
| Web access filter | `crates/engine/src/proxy.rs` |
| Public links | `crates/engine/src/live/` |
| Backups | `crates/engine/src/backup.rs` |
| Schedules, power and clock | `crates/engine/src/schedule.rs`, `watch.rs` |
| Window commands | `crates/desktop/src/main.rs` |
| Docker, kubectl and files | `crates/desktop/src/guest.rs` |
| Interface | `crates/desktop/ui/` |

## Build it yourself

1. Install stable [Rust](https://rustup.rs). Its installer offers the Microsoft C++ build tools too. Accept them.
2. Open PowerShell in the folder that holds the source code.
3. Run this command. The first time takes several minutes. Node.js isn’t needed.

```powershell
cargo run --locked -p desktop
```

To make the installer:

```powershell
cargo install --locked tauri-cli --version "^2"
cd crates/desktop
cargo tauri build -- --locked
```

## Check your changes

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --workspace
```

## Test on a real server

Use a throwaway folder. `download` fetches Ubuntu, and `setup` fetches QEMU.

```powershell
cargo run -p engine --example setup -- C:\gs-test
cargo run -p engine --example download -- C:\gs-test ubuntu-24.04
cargo run -p engine --example milestone -- C:\gs-test
cargo run -p engine --example workloads -- C:\gs-test create start node python game docker build k3s kubernetes stop start restarted
```

The `workloads` example also has the steps `backup`, `size`, `pair`, `schedule` and `clock`. `schedule` needs the server off. The other four need it on.

## Add a command to the window

1. Write the function in `crates/desktop/src/main.rs` and add it to the handler list.
2. Name it in `build.rs`.
3. Allow it in `capabilities/main.json`.

All three must agree, because the window may only call commands that are listed. It never sends a Windows path or a program to run. It sends names and choices, and Rust decides.

## Environment variable

| Name | Effect |
|---|---|
| `GREEN_FEWER_RIGHTS=1` | Starts QEMU with low integrity and almost no privileges. It protects your files from changes, not from being read. Off by default. |

@@ engine-api | For developers | Engine API
The public methods of `engine::Engine`. Long jobs return at once and report their progress through the method in the last column.

```rust
use engine::{Engine, NewServer};

let engine = Engine::open()?;
let id = engine.create(NewServer {
    name: "my-server".into(),
    image: "ubuntu-26.04".into(),
    vcpus: 2,
    memory_mib: 2048,
    disk_gib: 20,
    internet: true,
})?;
// Wait until `servers()` shows it as stopped, then:
engine.start(&id)?;
```

QEMU and the image must be downloaded first.

## Computer and downloads

| Method | Does | Follow with |
|---|---|---|
| `open()`, `open_at(root)` | Opens the data folder | |
| `host()` | Describes this PC and what is missing | |
| `setup_backend()`, `cancel_backend_setup()` | Downloads QEMU | `backend_setup()` |
| `images()` | Lists the Ubuntu versions | |
| `download_image(id)`, `cancel_download(id)` | Downloads one | `images()` |

## Servers

| Method | Does | Follow with |
|---|---|---|
| `servers()` | Lists servers and their state | |
| `create(NewServer)` | Makes a stopped server, returns its id | `servers()` |
| `start(id)`, `stop(id)` | Power on, or a clean shutdown | `servers()` |
| `kill(id)` | Cuts the power | |
| `delete(id)` | Erases a stopped server | |
| `resize(id, vcpus, memory_mib, disk_gib)` | Changes a stopped server | |
| `sizes(id)` | Suggests Hosting and Balanced sizes | |
| `change_size(id, vcpus, memory_mib)` | Same, with a restart if it’s on | `servers()` |
| `set_internet(id, on)` | Web access, on a stopped server | |
| `stop_all()` | Asks every server to stop | `servers()` |

## Inside a server

| Method | Does | Follow with |
|---|---|---|
| `exec(id, argv, stdin)` | Runs one program and waits | |
| `shell_open(id, cols, rows, output)` | Opens an interactive shell | |
| `stats(id)` | Processor, memory, disk, network | |
| `components(id)` | Docker, Podman and k3s versions | |
| `install_component(id, name)` | Installs `docker`, `podman` or `k3s` | `components(id)` |
| `log(id, after)`, `console(id)` | Engine log, server screen | |

## Ports and public links

| Method | Does | Follow with |
|---|---|---|
| `ports(id)` | Lists open ports | |
| `publish(id, guest, host)`, `unpublish(id, host)` | Opens or closes a TCP port | |
| `publish_as(…)`, `unpublish_as(…)` | Same, for TCP or UDP | |
| `providers()` | Companies that carry links | |
| `terms_accepted(p)`, `accept_terms(p)` | Reads or records the person’s consent | |
| `go_live(id, port, p, mails)` | Makes a link. No mails means everyone. | `live(id)` |
| `go_live_at(id, port, p, address)` | Same, on the person’s own domain | `live(id)` |
| `addresses(p)` | Lists the addresses made on the person’s domain | |
| `remove_address(p, address)` | Removes one that isn’t live | |
| `go_offline(id, port)` | Closes a link | |
| `connect(p)`, `disconnect(p)` | An account shared by all servers | `account(p)` |
| `sign_out(id, p)`, `forget_account(id, p)` | Removes a server from an account | |

## Backups, schedules and power

| Method | Does | Follow with |
|---|---|---|
| `backup(id, folder)`, `cancel_backup(id)` | Copies a stopped server | `backup_progress(id)` |
| `backups()`, `delete_backup(b)` | Lists or deletes | |
| `restore(b, name)` | Makes a new server from a backup | `servers()` |
| `schedule(id)`, `set_schedule(id, slots)` | Weekly start and stop times | |
| `power()`, `set_power(awake, percent)` | Keep awake, low battery level | |

## Errors

Every method that can fail returns `engine::Error` with three fields: `code`, a fixed word for programs, `message`, a sentence for people, and `detail`, the original text of the cause.
