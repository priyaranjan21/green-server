//! Programs such as ssh that work for this app and must not outlive it, however the
//! app ends. Servers are not among them: they stay on.
use std::process::Child;

pub trait Helper: Sized {
    fn helping(self) -> std::io::Result<Self>;
}

impl Helper for Child {
    /// Ends the program when this app ends. If that cannot be arranged, it ends now.
    fn helping(mut self) -> std::io::Result<Self> {
        #[cfg(windows)]
        if let Err(error) = platform::adopt(std::os::windows::io::AsRawHandle::as_raw_handle(&self))
        {
            // A program that has ended already needs no owner.
            if !matches!(self.try_wait(), Ok(Some(_))) {
                let _ = self.kill();
                let _ = self.wait();
                return Err(error);
            }
        }
        Ok(self)
    }
}

#[cfg(windows)]
pub use platform::adopt;

#[cfg(windows)]
mod platform {
    use std::{io, os::windows::io::RawHandle, ptr, sync::OnceLock};
    use windows_sys::Win32::{
        Foundation::HANDLE,
        System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            SetInformationJobObject,
        },
    };

    /// The job's handle, as a number so that threads can share it. It is never closed
    /// and never inherited, so Windows closes it exactly when this app has ended.
    static JOB: OnceLock<usize> = OnceLock::new();

    fn create() -> usize {
        // SAFETY: all-zero limits are valid, and the structure's real size is passed.
        unsafe {
            let job = CreateJobObjectW(ptr::null(), ptr::null());
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of_val(&limits) as u32,
            );
            job as usize
        }
    }

    pub fn adopt(process: RawHandle) -> io::Result<()> {
        let job = *JOB.get_or_init(create) as HANDLE;
        // SAFETY: the caller's handle is a live child. A missing job is an error.
        if unsafe { AssignProcessToJobObject(job, process as HANDLE) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}
