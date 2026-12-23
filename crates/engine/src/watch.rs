//! What happens by itself while this program is open: keeping the computer awake,
//! stopping servers before the battery is empty, correcting clocks after sleep, and
//! schedules. Nothing here changes a setting of Windows.
use crate::{Error, Result, pending::Power, servers::Manager, stats};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, Weak, mpsc},
    time::{Duration, Instant},
};

const PAUSE: Duration = Duration::from_secs(10);
/// Isolated servers have no time server, so their clocks can drift.
const CLOCK_CHECK: Duration = Duration::from_secs(3600);

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Settings {
    keep_awake: bool,
    stop_at_percent: Option<u8>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            keep_awake: false,
            stop_at_percent: Some(10),
        }
    }
}

/// What Windows says about its power supply. Absent when it does not know.
#[derive(Clone, Copy, Debug, Default)]
struct Supply {
    mains: Option<bool>,
    percent: Option<u8>,
}

fn stay_awake(settings: Settings, supply: Supply, hosting: bool) -> bool {
    settings.keep_awake && hosting && supply.mains == Some(true)
}

fn nearly_empty(settings: Settings, supply: Supply) -> bool {
    supply.mains == Some(false)
        && settings
            .stop_at_percent
            .zip(supply.percent)
            .is_some_and(|(limit, percent)| percent <= limit)
}

struct State {
    settings: Settings,
    awake: bool,
}

pub struct Watch {
    file: PathBuf,
    state: Arc<Mutex<State>>,
    /// Dropping it ends the watching thread at once.
    wake: mpsc::Sender<()>,
}

fn held(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Watch {
    pub fn start(file: PathBuf, servers: Weak<Manager>) -> Self {
        let settings = fs::read(&file)
            .ok()
            .and_then(|text| serde_json::from_slice(&text).ok())
            .unwrap_or_default();
        let state = Arc::new(Mutex::new(State {
            settings,
            awake: false,
        }));
        let (wake, pause) = mpsc::channel();
        let shared = state.clone();
        std::thread::spawn(move || watch(&shared, &servers, &pause));
        Self { file, state, wake }
    }

    pub fn show(&self) -> Power {
        let supply = system::supply();
        let state = held(&self.state);
        Power {
            on_mains: supply.mains,
            battery_percent: supply.percent,
            keep_awake: state.settings.keep_awake,
            awake_now: state.awake,
            stop_at_percent: state.settings.stop_at_percent,
        }
    }

    pub fn set(&self, keep_awake: bool, stop_at_percent: Option<u8>) -> Result<()> {
        if stop_at_percent.is_some_and(|percent| !(5..=50).contains(&percent)) {
            return Err(Error::new(
                "battery",
                "Choose a battery level from 5 to 50 percent.",
                "",
            ));
        }
        let settings = Settings {
            keep_awake,
            stop_at_percent,
        };
        let mut state = held(&self.state);
        serde_json::to_vec(&settings)
            .map_err(std::io::Error::from)
            .and_then(|text| crate::write_whole(&self.file, &text))
            .map_err(|error| Error::new("disk", "The setting could not be saved.", error))?;
        state.settings = settings;
        drop(state);
        let _ = self.wake.send(());
        Ok(())
    }
}

fn watch(state: &Mutex<State>, servers: &Weak<Manager>, pause: &mpsc::Receiver<()>) {
    let mut slept = system::time_asleep();
    let mut checked = Instant::now();
    let mut emptied = false;
    loop {
        match pause.recv_timeout(PAUSE) {
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Ok(()) | Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        let Some(servers) = servers.upgrade() else {
            break;
        };
        // This also reconnects what a sleep has cut.
        let hosting = servers.list().iter().any(|server| server.state.is_on());
        let asleep = system::time_asleep();
        if asleep > slept + Duration::from_secs(2) || checked.elapsed() > CLOCK_CHECK {
            slept = asleep;
            checked = Instant::now();
            servers.correct_clocks();
        }
        servers.follow_schedules(stats::local_minutes());

        let supply = system::supply();
        let settings = held(state).settings;
        let awake = stay_awake(settings, supply, hosting);
        system::keep_awake(awake);
        held(state).awake = awake;
        // Once per discharge, so that a person can still start a server afterwards.
        if !nearly_empty(settings, supply) {
            emptied &= supply.mains != Some(true);
        } else if !emptied {
            servers.stop_all("The battery is almost empty.");
            emptied = !hosting;
        }
    }
    system::keep_awake(false);
}

#[cfg(windows)]
mod system {
    use super::Supply;
    use std::time::Duration;
    use windows_sys::Win32::System::{
        Power::{
            ES_CONTINUOUS, ES_SYSTEM_REQUIRED, GetSystemPowerStatus, SYSTEM_POWER_STATUS,
            SetThreadExecutionState,
        },
        SystemInformation::GetTickCount64,
        WindowsProgramming::QueryUnbiasedInterruptTime,
    };

    pub fn supply() -> Supply {
        // SAFETY: an all-zero status is valid, and the call only fills it in.
        let (status, known) = unsafe {
            let mut status: SYSTEM_POWER_STATUS = std::mem::zeroed();
            let known = GetSystemPowerStatus(&mut status) != 0;
            (status, known)
        };
        if !known {
            return Supply::default();
        }
        Supply {
            mains: match status.ACLineStatus {
                0 => Some(false),
                1 => Some(true),
                _ => None,
            },
            percent: Some(status.BatteryLifePercent).filter(|percent| *percent <= 100),
        }
    }

    /// Lasts until this thread asks for something else or ends. The screen may still
    /// turn off, and closing the lid or choosing Sleep still works.
    pub fn keep_awake(on: bool) {
        let wanted = if on { ES_SYSTEM_REQUIRED } else { 0 };
        // SAFETY: the call takes only flags.
        unsafe { SetThreadExecutionState(ES_CONTINUOUS | wanted) };
    }

    /// How long this computer has slept since Windows started.
    pub fn time_asleep() -> Duration {
        let mut awake = 0;
        // SAFETY: the call writes one number. It counts in units of 100 ns.
        let all = unsafe {
            QueryUnbiasedInterruptTime(&mut awake);
            GetTickCount64()
        };
        Duration::from_millis(all.saturating_sub(awake / 10_000))
    }
}

#[cfg(not(windows))]
mod system {
    pub fn supply() -> super::Supply {
        super::Supply::default()
    }
    pub fn keep_awake(_: bool) {}
    pub fn time_asleep() -> std::time::Duration {
        std::time::Duration::ZERO
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn supply(mains: bool, percent: u8) -> Supply {
        Supply {
            mains: Some(mains),
            percent: Some(percent),
        }
    }

    #[test]
    fn a_computer_stays_awake_only_when_it_was_asked_hosts_and_has_mains_power() {
        let asked = Settings {
            keep_awake: true,
            ..Settings::default()
        };
        assert!(stay_awake(asked, supply(true, 50), true));
        assert!(!stay_awake(asked, supply(true, 50), false));
        assert!(!stay_awake(asked, supply(false, 50), true));
        assert!(!stay_awake(asked, Supply::default(), true));
        assert!(!stay_awake(Settings::default(), supply(true, 50), true));
    }

    #[test]
    fn servers_stop_only_on_a_low_battery() {
        let settings = Settings::default();
        assert!(nearly_empty(settings, supply(false, 10)));
        assert!(!nearly_empty(settings, supply(false, 11)));
        assert!(!nearly_empty(settings, supply(true, 3)));
        assert!(!nearly_empty(settings, Supply::default()));
        let never = Settings {
            stop_at_percent: None,
            ..settings
        };
        assert!(!nearly_empty(never, supply(false, 1)));
    }
}
