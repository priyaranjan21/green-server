# Green Server

**Turn your Windows PC into a real Linux server, without giving up your PC.**

[Documentation](https://priyaranjan21.github.io/green-server/) · [Download](https://github.com/priyaranjan21/green-server/releases/latest) · [Support this project](https://priyaranjan21.github.io/green-server/donate/)

![Green Server showing a running server as a house with one lit window for each app](docs/img/overview.webp)

Green Server runs Ubuntu inside your computer, in a virtual machine of its own. Host a website, a Node.js or Python app, a database, a game server or a small Kubernetes cluster. Put it online when you want to, and take your computer back when you're done.

It is free and open source. It has no account of its own, no ads and no tracking.

## What you can do

- **Create a server** in three steps. It works on Windows 11 Home and needs no administrator rights, except once if a Windows feature is off.
- **Run apps** with Docker or Podman: ready-made examples, or your own Node.js, Python or website folder.
- **Learn Kubernetes** on a real k3s cluster.
- **Go live** through Cloudflare or Tailscale, with a temporary link, a free permanent address or your own domain.
- **Share your computer fairly** with the Hosting, Balanced and Personal sizes, and with start and stop times.
- **Back up and restore** whole servers.
- **Work in it** with a terminal, a file manager, ports and logs.

## Before you start

- 64-bit Windows 11, with an Intel or AMD processor and virtualization turned on
- 8 GB of memory or more is comfortable
- 15 GB of free disk space, and about 1.1 GB of downloads the first time

Your servers work while your computer is awake. Web access, games and public links also need Green Server to be open, which can be in the background.

This is a young project. Keep backups, and don't use it for anything that must never fail.

What has been tested so far, on one Windows 11 Home laptop: Docker, Podman, Kubernetes, Node.js, Python, a database, a game server, backups with restore, and links through Tailscale and an own domain, which can be removed again. These parts are written but not tested yet: sleep and wake, invitations by email code, disconnecting an account, the folder picker, and start at sign-in. Nobody independent has reviewed the security.

## Install

Download the installer, `Green-Server_0.3.1_x64-setup.exe`, from this repository's [Releases](https://github.com/priyaranjan21/green-server/releases) page and open it. It installs for your Windows user only and needs no administrator rights. To update, install the newer version over the old one. Your servers stay.

The installer is not signed yet, so Windows may say that it protected your PC. To check that your download is the file we published, compare its checksum with `SHA256SUMS.txt` on the same page:

```powershell
Get-FileHash .\Green-Server*.exe
```

QEMU and Ubuntu are not in the installer. The app downloads them from MSYS2 and Ubuntu when you press **Download**, and checks them.

To remove Green Server, delete your servers and backups in the app if you no longer want them, and then uninstall it in Windows Settings. Servers, QEMU and Ubuntu images stay in `%LOCALAPPDATA%\LocalServer` until you delete that folder.

## Guides

The full documentation, with tutorials for every feature, is at [priyaranjan21.github.io/green-server](https://priyaranjan21.github.io/green-server/). Its source is in [`docs`](docs).

## Security

Servers have no direct network route to your computer or home network, and nothing is public until you choose it. [SECURITY.md](SECURITY.md) explains what is protected, what isn't, and how to report a fault privately.

## Privacy

The app has no account and no tracking, and sends nothing to its makers. [PRIVACY.md](PRIVACY.md) says what is downloaded, and what passes through Cloudflare or Tailscale when you go live.

## Build it yourself

You need stable [Rust](https://rustup.rs) and the Microsoft C++ build tools, which Rust's installer offers. Node.js is not needed.

```powershell
cargo run --locked -p desktop
```

To make the installer:

```powershell
cargo install --locked tauri-cli --version "^2"
cd crates/desktop
cargo tauri build -- --locked
```

| Folder | What it holds |
|---|---|
| `crates/engine` | The real servers: computer check, QEMU setup, Ubuntu images, virtual machines, public links, backups. `src/backend.rs` is the interface that another virtual machine program would implement |
| `crates/desktop` | The [Tauri 2](https://v2.tauri.app/) window. `src/guest.rs` runs Docker, kubectl and file commands through the engine. `ui` is plain HTML, CSS and JavaScript |
| `docs` | The documentation website and its source |

### Checks

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
```

`cargo deny` needs `cargo install --locked cargo-deny` once. The programs in `crates/engine/examples` test a real server from start to finish. `workloads.rs` lists its steps.

## Support this project

Green Server is free. If it saves you a hosting bill or teaches you something, you can [support its development](https://priyaranjan21.github.io/green-server/donate/). Starring the repository and telling a friend help too.

## Contribute

Bug reports, fixes and translations are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md).

## Licence

Green Server is published under the [GNU General Public License, version 3](LICENSE). You may use, change and share it. If you pass on a changed version, share its code under the same licence. It comes without any warranty.

Parts made by others keep their own licences, listed in `THIRD-PARTY-LICENSES.html`. Green Server is not connected to Canonical, Cloudflare, Tailscale, Docker or the QEMU project.
