//! Windows is about to shut down or sign out. It waits a few seconds for programs, and longer
//! only if the user agrees, so the servers are asked to stop at once and Windows is told why.
use crate::App;
use std::{sync::OnceLock, thread, time::Duration};
use tauri::{AppHandle, Manager, WebviewWindow};
use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        System::Shutdown::ShutdownBlockReasonCreate,
        UI::{
            Shell::{DefSubclassProc, SetWindowSubclass},
            WindowsAndMessaging::WM_QUERYENDSESSION,
        },
    },
    w,
};

static APP: OnceLock<AppHandle> = OnceLock::new();

pub fn watch(window: &WebviewWindow) -> tauri::Result<()> {
    APP.get_or_init(|| window.app_handle().clone());
    let handle = window.hwnd()?.0;
    // SAFETY: `prepare` runs on the thread that owns this window, and `answer` lives forever.
    unsafe { SetWindowSubclass(handle, Some(answer), 1, 0) };
    Ok(())
}

unsafe extern "system" fn answer(
    window: HWND,
    message: u32,
    wide: WPARAM,
    long: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    if message == WM_QUERYENDSESSION && stopping() {
        // SAFETY: called on the window's own thread with its own handle.
        unsafe {
            ShutdownBlockReasonCreate(window, w!("Your servers are saving their work."));
        }
        return 0;
    }
    // SAFETY: passes on exactly what Windows sent.
    unsafe { DefSubclassProc(window, message, wide, long) }
}

/// Asks every server to stop. False when nothing has to be waited for.
fn stopping() -> bool {
    let Some(engine) = APP.get().and_then(|app| app.state::<App>().engine().ok()) else {
        return false;
    };
    if engine.stop_all() == 0 {
        return false;
    }
    thread::spawn(move || {
        while engine.stop_all() > 0 {
            thread::sleep(Duration::from_secs(1));
        }
        // Ending this program lets Windows go on.
        engine::end_process();
    });
    true
}
