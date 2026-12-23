//! Recognises one process for as long as it exists. Windows gives a process number to
//! another program later, so the start time belongs to it.
use serde::{Deserialize, Serialize};
use std::io;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mark {
    pid: u32,
    started: u64,
}

impl Mark {
    /// The process with this number, or none if there is none now.
    pub fn of(pid: u32) -> io::Result<Option<Self>> {
        Ok(started(pid)?.map(|started| Self { pid, started }))
    }

    pub fn exists(&self) -> io::Result<bool> {
        Ok(started(self.pid)? == Some(self.started))
    }

    /// Ends this process, never a later one with the same number.
    pub fn end(&self) -> io::Result<()> {
        end(self)
    }
}

#[cfg(windows)]
mod system {
    use super::{Mark, io};
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::{
        Foundation::{ERROR_INVALID_PARAMETER, FILETIME, WAIT_OBJECT_0, WAIT_TIMEOUT},
        System::Threading::{
            GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
            PROCESS_TERMINATE, TerminateProcess, WaitForSingleObject,
        },
    };

    fn open(pid: u32, rights: u32) -> io::Result<Option<OwnedHandle>> {
        // SAFETY: the call takes no pointers, and a returned handle is owned here.
        unsafe {
            let handle = OpenProcess(rights, 0, pid);
            if !handle.is_null() {
                return Ok(Some(OwnedHandle::from_raw_handle(handle)));
            }
        }
        let error = io::Error::last_os_error();
        // This is how Windows says that no process has this number.
        if error.raw_os_error() == Some(ERROR_INVALID_PARAMETER as i32) {
            return Ok(None);
        }
        Err(error)
    }

    /// When the process behind the handle started, or none if it has ended.
    fn time(process: &OwnedHandle) -> io::Result<Option<u64>> {
        let zero = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let (mut started, mut other) = (zero, [zero; 3]);
        // SAFETY: the handle is open, and every pointer leads to its own FILETIME.
        unsafe {
            match WaitForSingleObject(process.as_raw_handle(), 0) {
                WAIT_TIMEOUT => {}
                WAIT_OBJECT_0 => return Ok(None),
                _ => return Err(io::Error::last_os_error()),
            }
            let [ended, kernel, user] = &mut other;
            if GetProcessTimes(process.as_raw_handle(), &mut started, ended, kernel, user) == 0 {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(Some(
            u64::from(started.dwHighDateTime) << 32 | u64::from(started.dwLowDateTime),
        ))
    }

    const LOOK: u32 = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE;

    pub fn started(pid: u32) -> io::Result<Option<u64>> {
        match open(pid, LOOK)? {
            Some(process) => time(&process),
            None => Ok(None),
        }
    }

    pub fn end(mark: &Mark) -> io::Result<()> {
        let Some(process) = open(mark.pid, LOOK | PROCESS_TERMINATE)? else {
            return Ok(());
        };
        if time(&process)? != Some(mark.started) {
            return Ok(());
        }
        // SAFETY: the handle is open and may end this process, which was just checked.
        // While the handle is open, the number cannot go to another process.
        if unsafe { TerminateProcess(process.as_raw_handle(), 1) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

#[cfg(not(windows))]
mod system {
    use super::{Mark, io};
    use sysinfo::{Pid, ProcessesToUpdate, System};

    fn look(pid: u32) -> System {
        let mut system = System::new();
        system.refresh_processes(ProcessesToUpdate::Some(&[Pid::from_u32(pid)]), true);
        system
    }

    pub fn started(pid: u32) -> io::Result<Option<u64>> {
        let system = look(pid);
        let process = system.process(Pid::from_u32(pid));
        Ok(process.map(sysinfo::Process::start_time))
    }

    pub fn end(mark: &Mark) -> io::Result<()> {
        let system = look(mark.pid);
        if let Some(process) = system.process(Pid::from_u32(mark.pid))
            && process.start_time() == mark.started
        {
            process.kill();
        }
        Ok(())
    }
}

use system::{end, started};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_process_is_known_until_it_ends() {
        let mut child = crate::qemu::quiet("ping.exe")
            .args(["-n", "60", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let mark = Mark::of(child.id()).unwrap().unwrap();
        assert!(mark.exists().unwrap());
        // The same number with another start time is another program.
        let other = Mark {
            started: mark.started + 1,
            ..mark
        };
        assert!(!other.exists().unwrap());
        other.end().unwrap();
        assert!(mark.exists().unwrap());
        mark.end().unwrap();
        child.wait().unwrap();
        // `child` still holds the ended process, so its number is not free yet.
        assert!(!mark.exists().unwrap());
        assert_eq!(Mark::of(mark.pid).unwrap(), None);
    }
}
