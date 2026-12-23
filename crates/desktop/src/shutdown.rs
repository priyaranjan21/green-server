//! Windows is about to shut down or sign out. It waits a few seconds for programs, and longer
//! only if the user agrees, so the servers are asked to stop at once and Windows is told why.
//! An installer sends the same messages to replace this program. The servers then stay on.
use crate::App;
use std::{sync::OnceLock, thread, time::Duration};
use tauri::{AppHandle, Manager, WebviewWindow};
use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        System::Shutdown::ShutdownBlockReasonCreate,
        UI::{
            Shell::{DefSubclassProc, SetWindowSubclass},
            WindowsAndMessaging::{ENDSESSION_CLOSEAPP, WM_ENDSESSION, WM_QUERYENDSESSION},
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
    if only_this_program(long) {
        match message {
            WM_QUERYENDSESSION => return 1,
            // Servers are programs of their own and keep running, as with "leave the servers on".
            WM_ENDSESSION if wide != 0 => engine::end_process(),
            _ => {}
        }
    } else if message == WM_QUERYENDSESSION && stopping() {
        // SAFETY: called on the window's own thread with its own handle.
        unsafe {
            ShutdownBlockReasonCreate(window, w!("Your servers are saving their work."));
        }
        return 0;
    }
    // SAFETY: passes on exactly what Windows sent.
    unsafe { DefSubclassProc(window, message, wide, long) }
}

/// True when an installer wants to replace this program, and Windows itself stays on.
fn only_this_program(long: LPARAM) -> bool {
    long as u32 == ENDSESSION_CLOSEAPP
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

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::{ENDSESSION_CRITICAL, ENDSESSION_LOGOFF};

    #[test]
    fn only_an_installer_leaves_the_servers_on() {
        assert!(only_this_program(ENDSESSION_CLOSEAPP as LPARAM));
        let logoff = ENDSESSION_LOGOFF as i32 as LPARAM;
        let sign_out_with_installer = (ENDSESSION_LOGOFF | ENDSESSION_CLOSEAPP) as i32 as LPARAM;
        for windows_ends in [
            0,
            logoff,
            ENDSESSION_CRITICAL as LPARAM,
            sign_out_with_installer,
        ] {
            assert!(!only_this_program(windows_ends));
        }
    }
}
