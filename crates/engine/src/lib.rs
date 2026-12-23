//! Runs real servers on this computer. Nothing here is simulated: a value that
//! cannot be measured is reported as absent, and a failed step is an error.
pub mod backend;
mod backup;
mod components;
mod download;
mod error;
mod guest;
mod helpers;
pub mod host;
pub mod images;
mod iso;
mod live;
pub mod pending;
mod process;
mod proxy;
mod qemu;
#[cfg(windows)]
mod rights;
mod schedule;
mod secret;
pub mod servers;
pub mod setup;
pub mod shell;
mod stats;
mod udp;
mod watch;

pub use error::{Error, Result};
pub use host::Host;
pub use images::Image;
pub use servers::{NewServer, Output, Server};

use backend::Backend;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

pub struct Engine {
    root: PathBuf,
    images: images::Store,
    backend: Arc<dyn Backend>,
    servers: Arc<servers::Manager>,
    watch: watch::Watch,
    setup: setup::Setup,
}

impl Engine {
    /// Uses %LOCALAPPDATA%\LocalServer, which OneDrive does not sync.
    pub fn open() -> Result<Self> {
        let base = std::env::var_os("LOCALAPPDATA").ok_or_else(|| {
            Error::new(
                "no_data_folder",
                "The local app data folder was not found.",
                "LOCALAPPDATA is not set",
            )
        })?;
        Self::open_at(Path::new(&base).join("LocalServer"))
    }

    pub fn open_at(root: impl Into<PathBuf>) -> Result<Self> {
        let root = root.into();
        let images = images::Store::open(root.join("images"))?;
        let backend: Arc<dyn Backend> = Arc::new(qemu::Qemu::new(
            root.join("qemu"),
            // Off until servers have been tried with it for longer.
            std::env::var_os("GREEN_FEWER_RIGHTS").is_some_and(|value| value == "1"),
        ));
        let servers = servers::Manager::open(
            root.join("servers"),
            root.join("tools"),
            backup::Store::new(&root),
            backend.clone(),
        )?;
        let servers = Arc::new(servers);
        let watch = watch::Watch::start(root.join("power.json"), Arc::downgrade(&servers));
        let setup = setup::Setup::new(root.join("qemu"));
        Ok(Self {
            root,
            images,
            backend,
            servers,
            watch,
            setup,
        })
    }

    pub fn host(&self) -> Host {
        host::inspect(&self.root, self.backend.as_ref())
    }

    /// Downloads QEMU into LocalServer's own folder. Returns at once.
    pub fn setup_backend(&self) -> Result<()> {
        self.setup.start()
    }

    pub fn backend_setup(&self) -> setup::Progress {
        self.setup.progress()
    }

    pub fn cancel_backend_setup(&self) {
        self.setup.cancel();
    }

    pub fn images(&self) -> Vec<Image> {
        self.images.list()
    }

    /// Returns at once. Progress and any error appear in `images`.
    pub fn download_image(&self, id: &str) -> Result<()> {
        self.images.download(id)
    }

    pub fn cancel_download(&self, id: &str) -> Result<()> {
        self.images.cancel(id)
    }

    pub fn servers(&self) -> Vec<Server> {
        self.servers.list()
    }

    /// Returns at once. The new server stays stopped until `start`.
    pub fn create(&self, request: NewServer) -> Result<String> {
        let image = self.images.path(&request.image)?;
        if !image.is_file() {
            return Err(Error::new(
                "image_missing",
                "Download this Ubuntu version first.",
                &request.image,
            ));
        }
        self.servers.create(request, image)
    }

    pub fn start(&self, id: &str) -> Result<()> {
        self.servers.start(id)
    }

    /// Asks Linux to shut down, as a power button would.
    pub fn stop(&self, id: &str) -> Result<()> {
        self.servers.stop(id)
    }

    /// Cuts the power. Unsaved data in the server is lost.
    pub fn kill(&self, id: &str) -> Result<()> {
        self.servers.kill(id)
    }

    /// Permanently removes a stopped server and its disk.
    pub fn delete(&self, id: &str) -> Result<()> {
        self.servers.delete(id)
    }

    /// Copies a stopped server to `folder`, or to this program's own data folder.
    /// Returns at once. The server is `Copying` until the copy is checked. Then the copy
    /// is in `backups`, or the server has an error.
    pub fn backup(&self, id: &str, folder: Option<&Path>) -> Result<()> {
        self.servers.backup(id, folder)
    }

    /// Present while a backup of this server is being made.
    pub fn backup_progress(&self, id: &str) -> Option<pending::BackupProgress> {
        self.servers.backup_progress(id)
    }

    /// Ends the backup of this server and removes the unfinished copy. The server is
    /// `Copying` until that is done, and then stopped.
    pub fn cancel_backup(&self, id: &str) {
        self.servers.cancel_backup(id);
    }

    /// Newest first. Copies on a drive that is not connected are missing.
    pub fn backups(&self) -> Vec<pending::Backup> {
        self.servers.backups()
    }

    /// Makes a new server from a backup and returns its id, as `create` does. It never
    /// changes an existing server.
    pub fn restore(&self, backup: &str, new_name: &str) -> Result<String> {
        self.servers.restore(backup, new_name)
    }

    pub fn delete_backup(&self, backup: &str) -> Result<()> {
        self.servers.delete_backup(backup)
    }

    pub fn power(&self) -> pending::Power {
        self.watch.show()
    }

    /// Keeping awake works on mains power while a server is on. It does not stop a
    /// closed lid or the Sleep button. `None` lets the battery run empty.
    pub fn set_power(&self, keep_awake: bool, stop_at_percent: Option<u8>) -> Result<()> {
        self.watch.set(keep_awake, stop_at_percent)
    }

    /// Closes public links and asks every server to shut down. Returns at once, with
    /// the number of servers that are still on. For when Windows shuts down.
    pub fn stop_all(&self) -> usize {
        self.servers.stop_all("Everything is being shut down.")
    }

    /// Sizes for this server that fit the memory that is free now. May be empty.
    pub fn sizes(&self, id: &str) -> Result<Vec<pending::ModeSize>> {
        self.servers.sizes(id)
    }

    /// Like `resize`, also for a running server, which restarts. Returns at once. If
    /// the server does not start again, it gets its old size back and has an error.
    pub fn change_size(&self, id: &str, vcpus: u8, memory_mib: u32) -> Result<()> {
        self.servers.change_size(id, vcpus, memory_mib)
    }

    pub fn schedule(&self, id: &str) -> Result<Vec<pending::Slot>> {
        self.servers.schedule(id)
    }

    /// An empty list removes the schedule. It works only while this program is open.
    pub fn set_schedule(&self, id: &str, slots: Vec<pending::Slot>) -> Result<()> {
        self.servers.set_schedule(id, slots, stats::local_minutes())
    }

    /// Changes a stopped server. The disk can only grow.
    pub fn resize(&self, id: &str, vcpus: u8, memory_mib: u32, disk_gib: u16) -> Result<()> {
        self.servers.resize(id, vcpus, memory_mib, disk_gib)
    }

    /// Changes a stopped server. See `NewServer::internet` for what "on" allows.
    pub fn set_internet(&self, id: &str, internet: bool) -> Result<()> {
        self.servers.set_internet(id, internet)
    }

    /// Measured inside the running server. Takes about half a second.
    pub fn stats(&self, id: &str) -> Result<pending::Stats> {
        stats::read(&self.exec(id, &["sh", "-c", stats::SCRIPT], b"")?)
    }

    pub fn components(&self, id: &str) -> Result<Vec<pending::Component>> {
        self.servers.components(id)
    }

    /// Installs docker, podman or k3s. Returns at once, progress is in `components`.
    pub fn install_component(&self, id: &str, name: &str) -> Result<()> {
        self.servers.install_component(id, name)
    }

    /// Lines after number `after`, oldest first. The last thousand are kept.
    pub fn log(&self, id: &str, after: u64) -> Result<Vec<pending::LogLine>> {
        self.servers.log(id, after)
    }

    pub fn shell_open(
        &self,
        id: &str,
        cols: u16,
        rows: u16,
        output: shell::ShellOutput,
    ) -> Result<shell::Shell> {
        self.servers.shell(id, cols, rows, output)
    }

    pub fn ports(&self, id: &str) -> Result<Vec<pending::Port>> {
        self.servers.ports(id)
    }

    /// Opens a server's TCP port on 127.0.0.1 of this computer, also after a restart.
    pub fn publish(&self, id: &str, guest_port: u16, host_port: u16) -> Result<()> {
        self.publish_as(id, guest_port, host_port, pending::Protocol::Tcp)
    }

    pub fn publish_as(
        &self,
        id: &str,
        guest_port: u16,
        host_port: u16,
        protocol: pending::Protocol,
    ) -> Result<()> {
        let port = pending::Port {
            guest_port,
            host_port,
            protocol,
        };
        self.servers.publish(id, port)
    }

    pub fn unpublish(&self, id: &str, host_port: u16) -> Result<()> {
        self.unpublish_as(id, host_port, pending::Protocol::Tcp)
    }

    pub fn unpublish_as(
        &self,
        id: &str,
        host_port: u16,
        protocol: pending::Protocol,
    ) -> Result<()> {
        self.servers.unpublish(id, host_port, protocol)
    }

    /// Companies that can carry public links.
    pub fn providers(&self) -> Vec<pending::Provider> {
        self.servers.providers()
    }

    /// Records that the person accepted a provider's terms. Call it only when they
    /// chose that themselves, after seeing `Provider::terms` and `Provider::privacy`.
    pub fn accept_terms(&self, provider: &str) -> Result<()> {
        self.servers.accept_terms(provider)
    }

    pub fn terms_accepted(&self, provider: &str) -> Result<bool> {
        self.servers.terms_accepted(provider)
    }

    /// Starts to put one TCP port of a running server on the public internet, at a
    /// new address. With `allowed_mail`, only those people can open it, after a code
    /// sent to their email. An empty list lets everyone in. Nothing goes public by
    /// itself: the link ends with the server, with this program and with `go_offline`.
    pub fn go_live(
        &self,
        id: &str,
        guest_port: u16,
        provider: &str,
        allowed_mail: &[String],
    ) -> Result<()> {
        self.servers
            .go_live(id, guest_port, provider, allowed_mail, None)
    }

    /// Like `go_live`, at an address that the person chose in their own domain. For
    /// providers with `own_address`, after `connect`.
    pub fn go_live_at(
        &self,
        id: &str,
        guest_port: u16,
        provider: &str,
        address: &str,
    ) -> Result<()> {
        self.servers
            .go_live(id, guest_port, provider, &[], Some(address))
    }

    /// Starts to connect an account that all servers share, and returns the page that
    /// the person has to open. `account` tells when it is done.
    pub fn connect(&self, provider: &str) -> Result<String> {
        self.servers.connect(provider)
    }

    pub fn account(&self, provider: &str) -> Result<pending::Account> {
        self.servers.account(provider)
    }

    /// The person's own addresses that Green Server made with this provider. They stay
    /// after a link is closed, and visitors then see an error of the provider.
    pub fn addresses(&self, provider: &str) -> Result<Vec<String>> {
        self.servers.addresses(provider)
    }

    /// Removes one of `addresses`: its DNS record and its tunnel. A record that Green
    /// Server did not make, or that leads elsewhere by now, stays. Close the link first.
    pub fn remove_address(&self, provider: &str, address: &str) -> Result<()> {
        self.servers.remove_address(provider, address)
    }

    /// Removes this program's tunnels from the account and forgets the sign-in. DNS
    /// records stay, because they belong to the person.
    pub fn disconnect(&self, provider: &str) -> Result<()> {
        self.servers.disconnect_account(provider)
    }

    pub fn go_offline(&self, id: &str, guest_port: u16) -> Result<()> {
        self.servers.go_offline(id, guest_port)
    }

    /// Removes a running server from the person's account with a provider. It can take
    /// a minute. If it fails, the error names the page where they can do it themselves.
    pub fn sign_out(&self, id: &str, provider: &str) -> Result<()> {
        self.servers.sign_out(id, provider)
    }

    /// Lets a server be deleted without signing out. Call it only when the person
    /// chose to remove the server on `Provider::devices` themselves.
    pub fn forget_account(&self, id: &str, provider: &str) -> Result<()> {
        self.servers.forget_account(id, provider)
    }

    pub fn live(&self, id: &str) -> Result<Vec<pending::Live>> {
        self.servers.live(id)
    }

    /// Runs one program inside the server and waits for it.
    pub fn exec(&self, id: &str, argv: &[&str], stdin: &[u8]) -> Result<Output> {
        self.servers.exec(id, argv, stdin)
    }

    pub fn console(&self, id: &str) -> Result<String> {
        self.servers.console(id)
    }
}

/// Replaces a file in one step, so that it is never half written.
fn write_whole(target: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut part = target.as_os_str().to_owned();
    part.push(".part");
    std::fs::write(&part, bytes)?;
    std::fs::rename(part, target)
}

/// Ends this program at once, whatever its threads and libraries are doing. Servers
/// stay on. Saved files are complete at any moment, so nothing has to be finished.
pub fn end_process() -> ! {
    #[cfg(windows)]
    // SAFETY: the call ends this process and touches no memory.
    unsafe {
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
        TerminateProcess(GetCurrentProcess(), 0);
    }
    std::process::exit(0)
}

/// The desktop shares one engine between its threads.
const _: () = {
    const fn shared<T: Send + Sync>() {}
    shared::<Engine>();
};
