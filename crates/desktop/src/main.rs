#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! The desktop window. It runs without administrator rights and holds no rules of its own:
//! `engine` runs the servers, and `guest` looks inside them.
mod guest;
mod place;
mod project;
mod review;
#[cfg(windows)]
mod shutdown;
mod window;

use engine::{
    Engine, Error, Result,
    pending::{self, Protocol},
};
use review::Review;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};
use tauri::{Manager, State, ipc::Channel};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};

#[derive(Default)]
struct App {
    engine: Mutex<Option<Arc<Engine>>>,
    shells: Mutex<HashMap<u32, pending::Shell>>,
    review: Mutex<Option<Review>>,
    /// Asks the page what to do before the window closes.
    ask: Mutex<Option<Channel<()>>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl App {
    /// Opens the engine on first use. A failure is reported, and the next call tries again.
    fn engine(&self) -> Result<Arc<Engine>> {
        let mut engine = lock(&self.engine);
        if engine.is_none() {
            *engine = Some(Arc::new(Engine::open()?));
        }
        engine
            .clone()
            .ok_or_else(|| Error::new("no_engine", "The engine is not open.", ""))
    }
}

// Commands marked async run off the window's own thread, so slow work never freezes it.

#[tauri::command(async)]
fn host(app: State<App>) -> Result<engine::Host> {
    Ok(app.engine()?.host())
}

/// Fetches the program that runs virtual machines. Returns at once.
#[tauri::command(async)]
fn setup_backend(app: State<App>) -> Result<()> {
    app.engine()?.setup_backend()
}

#[tauri::command(async)]
fn backend_setup(app: State<App>) -> Result<engine::setup::Progress> {
    Ok(app.engine()?.backend_setup())
}

#[tauri::command(async)]
fn cancel_backend_setup(app: State<App>) -> Result<()> {
    app.engine()?.cancel_backend_setup();
    Ok(())
}

#[tauri::command(async)]
fn images(app: State<App>) -> Result<Vec<engine::Image>> {
    Ok(app.engine()?.images())
}

#[tauri::command(async)]
fn download_image(app: State<App>, id: String) -> Result<()> {
    app.engine()?.download_image(&id)
}

#[tauri::command(async)]
fn cancel_download(app: State<App>, id: String) -> Result<()> {
    app.engine()?.cancel_download(&id)
}

#[tauri::command(async)]
fn servers(app: State<App>) -> Result<Vec<engine::Server>> {
    Ok(app.engine()?.servers())
}

#[tauri::command(async)]
fn create_server(app: State<App>, spec: engine::NewServer) -> Result<String> {
    app.engine()?.create(spec)
}

#[derive(Deserialize)]
struct Size {
    vcpus: u8,
    memory_mib: u32,
    disk_gib: u16,
}

#[tauri::command(async)]
fn resize_server(app: State<App>, id: String, size: Size) -> Result<()> {
    app.engine()?
        .resize(&id, size.vcpus, size.memory_mib, size.disk_gib)
}

/// Only works while the server is stopped.
#[tauri::command(async)]
fn set_internet(app: State<App>, id: String, internet: bool) -> Result<()> {
    app.engine()?.set_internet(&id, internet)
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum ServerAction {
    Start,
    Stop,
    Kill,
    Delete,
}

#[tauri::command(async)]
fn server_action(app: State<App>, id: String, action: ServerAction) -> Result<()> {
    let engine = app.engine()?;
    match action {
        ServerAction::Start => engine.start(&id),
        ServerAction::Stop => engine.stop(&id),
        ServerAction::Kill => engine.kill(&id),
        ServerAction::Delete => engine.delete(&id),
    }
}

#[tauri::command(async)]
fn stats(app: State<App>, id: String) -> Result<pending::Stats> {
    app.engine()?.stats(&id)
}

#[tauri::command(async)]
fn server_log(app: State<App>, id: String, after: u64) -> Result<Vec<pending::LogLine>> {
    app.engine()?.log(&id, after)
}

/// What the server printed on its own screen, from power on to now.
#[tauri::command(async)]
fn console(app: State<App>, id: String) -> Result<String> {
    app.engine()?.console(&id)
}

#[tauri::command(async)]
fn components(app: State<App>, id: String) -> Result<Vec<pending::Component>> {
    app.engine()?.components(&id)
}

#[tauri::command(async)]
fn install_component(app: State<App>, id: String, name: String) -> Result<()> {
    app.engine()?.install_component(&id, &name)
}

#[tauri::command(async)]
fn ports(app: State<App>, id: String) -> Result<Vec<pending::Port>> {
    app.engine()?.ports(&id)
}

#[tauri::command(async)]
fn publish(
    app: State<App>,
    id: String,
    guest_port: u16,
    host_port: u16,
    protocol: Protocol,
) -> Result<()> {
    app.engine()?
        .publish_as(&id, guest_port, host_port, protocol)
}

#[tauri::command(async)]
fn unpublish(app: State<App>, id: String, host_port: u16, protocol: Protocol) -> Result<()> {
    app.engine()?.unpublish_as(&id, host_port, protocol)
}

/// The first port from `from` on that no program on this computer uses.
#[tauri::command(async)]
fn free_port(from: u16) -> Result<u16> {
    (from..=from.saturating_add(200))
        .find(|port| std::net::TcpListener::bind(("127.0.0.1", *port)).is_ok())
        .ok_or_else(|| Error::new("port", "No free port was found.", from))
}

/// Opens a published port in the user's own browser. The window supplies a number, never an address.
#[tauri::command(async)]
fn open_port(host_port: u16) -> Result<()> {
    browse(format!("http://127.0.0.1:{host_port}/"))
}

/// Windows opens the address itself. Handing it to explorer.exe opened the Documents folder
/// for every address with a question mark in it.
#[cfg(windows)]
fn browse(address: String) -> Result<()> {
    use windows_sys::{
        Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
        w,
    };
    let wide: Vec<u16> = address.encode_utf16().chain([0]).collect();
    // SAFETY: both strings end with a zero and live until the call returns.
    let answer = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            w!("open"),
            wide.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    // Windows answers with a number, and only those above 32 mean success.
    match answer as usize {
        33.. => Ok(()),
        code => Err(no_browser(format!("{address}\nWindows error {code}"))),
    }
}

#[cfg(not(windows))]
fn browse(address: String) -> Result<()> {
    std::process::Command::new("xdg-open")
        .arg(address)
        .spawn()
        .map(drop)
        .map_err(no_browser)
}

fn no_browser(detail: impl ToString) -> Error {
    Error::new("no_browser", "Your browser could not be opened.", detail)
}

/* On the internet */

#[tauri::command(async)]
fn live(app: State<App>, id: String) -> Result<Vec<pending::Live>> {
    app.engine()?.live(&id)
}

/// The companies that can carry a public link.
#[tauri::command(async)]
fn providers(app: State<App>) -> Result<Vec<pending::Provider>> {
    Ok(app.engine()?.providers())
}

#[tauri::command(async)]
fn terms_accepted(app: State<App>, provider: String) -> Result<bool> {
    app.engine()?.terms_accepted(&provider)
}

/// Called only after the user ticks the box that says so.
#[tauri::command(async)]
fn accept_terms(app: State<App>, provider: String) -> Result<()> {
    app.engine()?.accept_terms(&provider)
}

/// Gives one TCP port a public address. Returns at once, and `live` reports the address.
/// With no addresses in `allowed_mail`, anyone who has the link can open it.
#[tauri::command(async)]
fn go_live(
    app: State<App>,
    id: String,
    guest_port: u16,
    provider: String,
    allowed_mail: Vec<String>,
) -> Result<()> {
    app.engine()?
        .go_live(&id, guest_port, &provider, &allowed_mail)
}

/// The same, at an address of the user's own domain.
#[tauri::command(async)]
fn go_live_at(
    app: State<App>,
    id: String,
    guest_port: u16,
    provider: String,
    address: String,
) -> Result<()> {
    app.engine()?
        .go_live_at(&id, guest_port, &provider, &address)
}

/// Whether the user has connected their account with a provider.
#[tauri::command(async)]
fn account(app: State<App>, provider: String) -> Result<pending::Account> {
    app.engine()?.account(&provider)
}

/// Opens the provider's own sign-in page. No password ever passes through this app.
#[tauri::command(async)]
fn connect(app: State<App>, provider: String) -> Result<()> {
    let page = app.engine()?.connect(&provider)?;
    if !page.starts_with("https://") {
        return Err(Error::new(
            "connect",
            "That sign-in page is not safe.",
            page,
        ));
    }
    browse(page)
}

#[tauri::command(async)]
fn disconnect(app: State<App>, provider: String) -> Result<()> {
    app.engine()?.disconnect(&provider)
}

/// The addresses that Green Server itself made at a provider.
#[tauri::command(async)]
fn addresses(app: State<App>, provider: String) -> Result<Vec<String>> {
    app.engine()?.addresses(&provider)
}

/// Removes one of those for good. An address the user made themselves is never touched.
#[tauri::command(async)]
fn remove_address(app: State<App>, provider: String, address: String) -> Result<()> {
    app.engine()?.remove_address(&provider, &address)
}

#[tauri::command(async)]
fn go_offline(app: State<App>, id: String, guest_port: u16) -> Result<()> {
    app.engine()?.go_offline(&id, guest_port)
}

/// Opens a public address in the user's own browser, or the sign-in page it is waiting for.
/// It is read from the engine, not the window.
#[tauri::command(async)]
fn open_live(app: State<App>, id: String, guest_port: u16) -> Result<()> {
    let address = app
        .engine()?
        .live(&id)?
        .into_iter()
        .find(|one| one.guest_port == guest_port)
        .and_then(|one| one.url.or(one.visit))
        .filter(|url| url.starts_with("https://"));
    browse(address.ok_or_else(|| Error::new("offline", "This app is not on the internet.", ""))?)
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Page {
    Terms,
    Privacy,
    Devices,
}

/// Opens one of a provider's own pages. The window names the page and never supplies an address.
#[tauri::command(async)]
fn open_page(app: State<App>, provider: String, page: Page) -> Result<()> {
    let address = app
        .engine()?
        .providers()
        .into_iter()
        .find(|one| one.id == provider)
        .and_then(|one| match page {
            Page::Terms => Some(one.terms.to_string()),
            Page::Privacy => Some(one.privacy.to_string()),
            Page::Devices => one.devices.map(|address| address.to_string()),
        })
        .filter(|address| address.starts_with("https://"));
    browse(address.ok_or_else(|| Error::new("provider", "That page is not known.", provider))?)
}

/// Green Server's own pages. While an address is empty, the window shows no button for it.
/// The donation page only sends visitors on, so the service behind it can change without a release.
const DONATE: &str = "https://priyaranjan21.github.io/green-server/donate/";
const GUIDE: &str = "https://priyaranjan21.github.io/green-server/";
const CODE: &str = "https://github.com/priyaranjan21/green-server";
/// The same file that GitHub shows, built in so that it can be read without internet.
const PRIVACY: &str = include_str!("../../../PRIVACY.md");

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Support {
    Donate,
    Guide,
    Code,
}

impl Support {
    fn address(self) -> Option<&'static str> {
        let address = match self {
            Self::Donate => DONATE,
            Self::Guide => GUIDE,
            Self::Code => CODE,
        };
        address.starts_with("https://").then_some(address)
    }
}

#[derive(Serialize)]
struct SupportPages {
    donate: bool,
    guide: bool,
    code: bool,
    version: &'static str,
    privacy: &'static str,
}

#[tauri::command]
fn support_pages() -> SupportPages {
    SupportPages {
        donate: Support::Donate.address().is_some(),
        guide: Support::Guide.address().is_some(),
        code: Support::Code.address().is_some(),
        version: env!("CARGO_PKG_VERSION"),
        privacy: PRIVACY,
    }
}

#[tauri::command(async)]
fn open_support(page: Support) -> Result<()> {
    let address = page.address();
    browse(
        address
            .ok_or_else(|| Error::new("support", "That page is not known.", ""))?
            .to_owned(),
    )
}

#[tauri::command(async)]
fn sign_out(app: State<App>, id: String, provider: String) -> Result<()> {
    app.engine()?.sign_out(&id, &provider)
}

/// Only for a user who removes the server from their account on the provider's own page.
#[tauri::command(async)]
fn forget_account(app: State<App>, id: String, provider: String) -> Result<()> {
    app.engine()?.forget_account(&id, &provider)
}

/* Backups */

#[tauri::command(async)]
fn backups(app: State<App>) -> Result<Vec<pending::Backup>> {
    Ok(app.engine()?.backups())
}

/// Copies a stopped server to the folder the user chose. Returns at once.
#[tauri::command(async)]
fn back_up(app: State<App>, handle: tauri::AppHandle, id: String) -> Result<()> {
    app.engine()?
        .backup(&id, place::chosen(&handle)?.as_deref())
}

#[tauri::command(async)]
fn delete_backup(app: State<App>, backup: String) -> Result<()> {
    app.engine()?.delete_backup(&backup)
}

/// Always makes a new server, so a restore can never overwrite one.
#[tauri::command(async)]
fn restore_backup(app: State<App>, backup: String, name: String) -> Result<String> {
    app.engine()?.restore(&backup, &name)
}

#[tauri::command(async)]
fn backup_place(handle: tauri::AppHandle) -> Result<place::Place> {
    place::current(&handle)
}

/// The folder dialog belongs to Windows, so only the user can choose where backups go.
#[tauri::command]
async fn choose_backup_place(window: tauri::WebviewWindow) -> Result<place::Place> {
    let dialog = rfd::AsyncFileDialog::new()
        .set_title("Choose a folder for backups")
        .set_parent(&window);
    if let Some(folder) = dialog.pick_folder().await {
        place::choose(window.app_handle(), Some(folder.path()))?;
    }
    place::current(window.app_handle())
}

#[tauri::command(async)]
fn usual_backup_place(handle: tauri::AppHandle) -> Result<place::Place> {
    place::choose(&handle, None)?;
    place::current(&handle)
}

#[tauri::command(async)]
fn backup_progress(app: State<App>, id: String) -> Result<Option<pending::BackupProgress>> {
    Ok(app.engine()?.backup_progress(&id))
}

/// Removes the unfinished copy. The server stays stopped.
#[tauri::command(async)]
fn cancel_backup(app: State<App>, id: String) -> Result<()> {
    app.engine()?.cancel_backup(&id);
    Ok(())
}

/* Power, sizes and schedules */

#[tauri::command(async)]
fn power(app: State<App>) -> Result<pending::Power> {
    Ok(app.engine()?.power())
}

#[tauri::command(async)]
fn set_power(app: State<App>, keep_awake: bool, stop_at_percent: Option<u8>) -> Result<()> {
    app.engine()?.set_power(keep_awake, stop_at_percent)
}

/// The sizes that leave enough memory for this computer. Empty when none fits.
#[tauri::command(async)]
fn sizes(app: State<App>, id: String) -> Result<Vec<pending::ModeSize>> {
    app.engine()?.sizes(&id)
}

/// Restarts a running server with the new size.
#[tauri::command(async)]
fn change_size(app: State<App>, id: String, vcpus: u8, memory_mib: u32) -> Result<()> {
    app.engine()?.change_size(&id, vcpus, memory_mib)
}

#[tauri::command(async)]
fn schedule(app: State<App>, id: String) -> Result<Vec<pending::Slot>> {
    app.engine()?.schedule(&id)
}

#[tauri::command(async)]
fn set_schedule(app: State<App>, id: String, slots: Vec<pending::Slot>) -> Result<()> {
    app.engine()?.set_schedule(&id, slots)
}

fn autostart(error: impl ToString) -> Error {
    Error::new("sign_in", "Windows did not save this choice.", error)
}

/// Whether the app opens in the background when the user signs in to Windows.
#[tauri::command(async)]
fn opens_at_sign_in(handle: tauri::AppHandle) -> Result<bool> {
    handle.autolaunch().is_enabled().map_err(autostart)
}

#[tauri::command(async)]
fn set_opens_at_sign_in(handle: tauri::AppHandle, on: bool) -> Result<()> {
    let launch = handle.autolaunch();
    if on {
        launch.enable()
    } else {
        launch.disable()
    }
    .map_err(autostart)
}

/* Closing */

#[tauri::command]
fn on_close(app: State<App>, ask: Channel<()>) {
    *lock(&app.ask) = Some(ask);
}

/// The answer to that question. Hidden, the app goes on working next to the clock.
#[tauri::command]
fn leave(window: tauri::WebviewWindow, hide: bool) -> Result<()> {
    if !hide {
        window::quit(window.app_handle());
        return Ok(());
    }
    let failed = |error| Error::new("hide", "The window could not be hidden.", error);
    window.hide().map_err(failed)
}

/* Terminal */

/// The window picks the number, so output can never arrive before it knows the shell.
/// An empty message means the shell has ended.
#[tauri::command(async)]
fn shell_open(
    app: State<App>,
    id: String,
    shell: u32,
    cols: u16,
    rows: u16,
    output: Channel<Vec<u8>>,
) -> Result<()> {
    let send = move |bytes: Option<&[u8]>| {
        // A closed window has nobody left to tell.
        let _ = output.send(bytes.unwrap_or_default().to_vec());
    };
    let opened = app.engine()?.shell_open(&id, cols, rows, Box::new(send))?;
    lock(&app.shells).insert(shell, opened);
    Ok(())
}

fn with_shell(
    app: &App,
    shell: u32,
    work: impl FnOnce(&mut pending::Shell) -> Result<()>,
) -> Result<()> {
    let mut shells = lock(&app.shells);
    let gone = || Error::new("shell", "The terminal has closed.", "");
    work(shells.get_mut(&shell).ok_or_else(gone)?)
}

// Not marked async: these run in the order the keys were pressed.
#[tauri::command]
fn shell_write(app: State<App>, shell: u32, text: String) -> Result<()> {
    with_shell(&app, shell, |open| open.write(text.as_bytes()))
}

#[tauri::command]
fn shell_resize(app: State<App>, shell: u32, cols: u16, rows: u16) -> Result<()> {
    with_shell(&app, shell, |open| open.resize(cols, rows))
}

#[tauri::command(async)]
fn shell_close(app: State<App>, shell: u32) {
    let open = lock(&app.shells).remove(&shell);
    if let Some(open) = open {
        open.close();
    }
}

/* Containers and Kubernetes */

macro_rules! on {
    ($app:expr, $id:expr) => {
        guest::Server {
            engine: &*$app.engine()?,
            id: &$id,
        }
    };
}

#[tauri::command(async)]
fn containers(
    app: State<App>,
    id: String,
    runtime: guest::Runtime,
) -> Result<Vec<guest::Container>> {
    guest::containers(on!(app, id), runtime)
}

#[tauri::command(async)]
fn container_images(
    app: State<App>,
    id: String,
    runtime: guest::Runtime,
) -> Result<Vec<guest::ContainerImage>> {
    guest::container_images(on!(app, id), runtime)
}

#[tauri::command(async)]
fn container_action(
    app: State<App>,
    id: String,
    runtime: guest::Runtime,
    name: String,
    action: guest::ContainerAction,
) -> Result<()> {
    guest::container_action(on!(app, id), runtime, &name, action)
}

#[tauri::command(async)]
fn container_logs(
    app: State<App>,
    id: String,
    runtime: guest::Runtime,
    name: String,
) -> Result<String> {
    guest::container_logs(on!(app, id), runtime, &name)
}

#[tauri::command(async)]
fn run_container(
    app: State<App>,
    id: String,
    runtime: guest::Runtime,
    new: guest::NewContainer,
) -> Result<()> {
    guest::run_container(on!(app, id), runtime, &new)
}

#[tauri::command(async)]
fn cluster(app: State<App>, id: String) -> Result<guest::Cluster> {
    guest::cluster(on!(app, id))
}

#[tauri::command(async)]
fn kube_action(
    app: State<App>,
    id: String,
    kind: String,
    namespace: String,
    name: String,
    action: guest::KubeAction,
) -> Result<()> {
    guest::kube_action(on!(app, id), &kind, &namespace, &name, &action)
}

#[tauri::command(async)]
fn pod_logs(app: State<App>, id: String, namespace: String, name: String) -> Result<String> {
    guest::pod_logs(on!(app, id), &namespace, &name)
}

#[tauri::command(async)]
fn kube_apply(app: State<App>, id: String, manifest: String) -> Result<String> {
    guest::kube_apply(on!(app, id), &manifest)
}

/* Files */

#[tauri::command(async)]
fn list_files(app: State<App>, id: String, path: Option<String>) -> Result<guest::Listing> {
    guest::list_files(on!(app, id), path.as_deref())
}

#[tauri::command(async)]
fn read_file(app: State<App>, id: String, path: String) -> Result<String> {
    guest::read_file(on!(app, id), &path)
}

#[tauri::command(async)]
fn save_file(
    app: State<App>,
    id: String,
    path: String,
    before: String,
    after: String,
) -> Result<()> {
    guest::save_file(on!(app, id), &path, &before, &after)
}

#[tauri::command(async)]
fn create_entry(
    app: State<App>,
    id: String,
    parent: String,
    name: String,
    folder: bool,
) -> Result<()> {
    guest::create_entry(on!(app, id), &parent, &name, folder)
}

#[tauri::command(async)]
fn remove_entry(app: State<App>, id: String, path: String) -> Result<()> {
    guest::remove_entry(on!(app, id), &path)
}

#[derive(Serialize)]
struct Manifest {
    name: String,
    files: Vec<(String, usize)>,
    skipped: Vec<String>,
    total_bytes: usize,
}

/// The folder dialog belongs to Windows, so only the user can choose what is read.
#[tauri::command]
async fn choose_project(
    app: State<'_, App>,
    window: tauri::WebviewWindow,
) -> Result<Option<Manifest>> {
    let dialog = rfd::AsyncFileDialog::new()
        .set_title("Choose a project folder to copy")
        .set_parent(&window);
    let Some(folder) = dialog.pick_folder().await else {
        return Ok(None);
    };
    let scan = project::scan(folder.path())?;
    let manifest = Manifest {
        name: scan.name,
        files: scan
            .review
            .manifest()
            .map(|(name, size)| (name.to_owned(), size))
            .collect(),
        skipped: scan.skipped,
        total_bytes: scan.review.total_bytes(),
    };
    *lock(&app.review) = Some(scan.review);
    Ok(Some(manifest))
}

/// Copies exactly the bytes the user reviewed. Each review can be used once.
#[tauri::command(async)]
fn import_project(app: State<App>, id: String, parent: String, name: String) -> Result<String> {
    let mut review = lock(&app.review);
    let missing = || Error::new("no_review", "Choose the folder again.", "");
    let folder = guest::import(
        on!(app, id),
        &parent,
        &name,
        review.as_ref().ok_or_else(missing)?,
    )?;
    *review = None;
    Ok(folder)
}

fn main() {
    tauri::Builder::default()
        // First, so a second copy ends before it opens the engine.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            window::show(app);
        }))
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec![window::HIDDEN]),
        ))
        .manage(App::default())
        .setup(|app| Ok(window::prepare(app.handle())?))
        .on_window_event(window::event)
        .invoke_handler(tauri::generate_handler![
            host,
            setup_backend,
            backend_setup,
            cancel_backend_setup,
            images,
            download_image,
            cancel_download,
            servers,
            create_server,
            resize_server,
            set_internet,
            server_action,
            stats,
            server_log,
            console,
            components,
            install_component,
            ports,
            publish,
            unpublish,
            open_port,
            live,
            providers,
            terms_accepted,
            accept_terms,
            go_live,
            go_live_at,
            account,
            connect,
            disconnect,
            go_offline,
            open_live,
            open_page,
            sign_out,
            forget_account,
            shell_open,
            shell_write,
            shell_resize,
            shell_close,
            containers,
            container_images,
            container_action,
            container_logs,
            run_container,
            cluster,
            kube_action,
            pod_logs,
            kube_apply,
            list_files,
            read_file,
            save_file,
            create_entry,
            remove_entry,
            choose_project,
            backups,
            back_up,
            delete_backup,
            restore_backup,
            backup_place,
            choose_backup_place,
            usual_backup_place,
            import_project,
            backup_progress,
            cancel_backup,
            power,
            set_power,
            sizes,
            change_size,
            schedule,
            set_schedule,
            opens_at_sign_in,
            set_opens_at_sign_in,
            support_pages,
            open_support,
            addresses,
            remove_address,
            free_port,
            on_close,
            leave
        ])
        .build(tauri::generate_context!())
        .expect("Green Server window")
        .run(|_, event| {
            if let tauri::RunEvent::Exit = event {
                engine::end_process();
            }
        });
}
