//! Closing, hiding and coming back. Servers keep running without this program, but web access,
//! games and public links do not, so the page is asked before the window closes.
use crate::{App, lock};
use std::{
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};
use tauri::{
    AppHandle, Manager, Window, WindowEvent,
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};

pub fn show(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        // A window that is already visible reports nothing useful here.
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

/// Given at sign-in, so the app starts next to the clock instead of on the screen.
pub const HIDDEN: &str = "--hidden";

pub fn prepare(app: &AppHandle) -> tauri::Result<()> {
    tray(app)?;
    let Some(window) = app.get_webview_window("main") else {
        return Ok(());
    };
    #[cfg(windows)]
    crate::shutdown::watch(&window)?;
    if std::env::args().any(|argument| argument == HIDDEN) {
        window.hide()?;
        let app = app.clone();
        // A hidden page asks for nothing, and the engine follows schedules only once it is open.
        thread::spawn(move || app.state::<App>().engine().map(drop));
    }
    Ok(())
}

fn tray(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Open Green Server", true, None::<&str>)?;
    let close = MenuItem::with_id(app, "quit", "Close Green Server", true, None::<&str>)?;
    let mut tray = TrayIconBuilder::with_id("main")
        .tooltip("Green Server")
        .menu(&Menu::with_items(app, &[&open, &close])?)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| {
            show(app);
            if event.id() == "quit" && !ask(app) {
                quit(app);
            }
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app).map(drop)
}

/// How long the page may take before a second press closes the window without it.
const PATIENCE: Duration = Duration::from_secs(5);

/// False when there is no page to ask, or when it stopped answering, so the window can
/// always be closed.
fn ask(app: &AppHandle) -> bool {
    static ASKED: Mutex<Option<Instant>> = Mutex::new(None);
    let mut asked = lock(&ASKED);
    let page = lock(&app.state::<App>().ask).take();
    if page.is_some_and(|page| page.send(()).is_ok()) {
        *asked = Some(Instant::now());
        return true;
    }
    asked.is_some_and(|time| time.elapsed() < PATIENCE)
}

pub fn event(window: &Window, event: &WindowEvent) {
    if let WindowEvent::CloseRequested { api, .. } = event {
        api.prevent_close();
        if !ask(window.app_handle()) {
            quit(window.app_handle());
        }
    }
}

pub fn quit(app: &AppHandle) {
    // The usual way out has been seen to hang on Windows after a server was started.
    thread::spawn(|| {
        thread::sleep(Duration::from_secs(3));
        engine::end_process();
    });
    app.exit(0);
}
