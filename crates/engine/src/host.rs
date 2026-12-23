//! What this computer can really do.
use crate::backend::{Backend, Info};
use serde::Serialize;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Virtualization {
    On,
    Off,
    Unknown,
}

#[derive(Clone, Debug, Serialize)]
pub struct Problem {
    pub code: &'static str,
    pub message: &'static str,
    pub fix: &'static str,
    pub needs_admin: bool,
    pub needs_restart: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Host {
    pub os: Option<String>,
    pub edition: Option<String>,
    pub cpu_model: Option<String>,
    pub cores: Option<usize>,
    pub memory_mib: u64,
    pub available_memory_mib: u64,
    pub free_disk_mib: Option<u64>,
    pub virtualization: Virtualization,
    /// True only when Windows confirms that other programs may use its hypervisor.
    pub hypervisor_platform: bool,
    /// Absent while the virtual machine program is not installed.
    pub backend: Option<Info>,
    pub problems: Vec<Problem>,
}

const MIB: u64 = 1024 * 1024;

pub fn inspect(data: &Path, backend: &dyn Backend) -> Host {
    let mut system = sysinfo::System::new();
    system.refresh_memory();
    system.refresh_cpu_all();
    let virtualization = platform::virtualization();
    let mut problems = Vec::new();
    if virtualization == Virtualization::Off {
        problems.push(Problem {
            code: "virtualization_off",
            message: "Hardware virtualization is turned off.",
            fix: "Turn on Intel VT-x or AMD-V in the UEFI firmware settings.",
            needs_admin: false,
            needs_restart: true,
        });
    }
    let hypervisor_platform = platform::hypervisor_platform();
    let backend = backend.info(hypervisor_platform);
    if !hypervisor_platform {
        problems.push(Problem {
            code: "hypervisor_platform_off",
            message: "Windows does not let programs use its hypervisor.",
            fix: "Turn on Windows Hypervisor Platform in Windows Features.",
            needs_admin: true,
            needs_restart: true,
        });
    }
    if backend.is_none() {
        problems.push(Problem {
            code: "backend_missing",
            message: "QEMU, the program that runs virtual machines, is not set up.",
            fix: "Set up QEMU for Green Server.",
            needs_admin: false,
            needs_restart: false,
        });
    }
    Host {
        os: sysinfo::System::long_os_version(),
        edition: platform::edition(),
        cpu_model: system
            .cpus()
            .first()
            .map(|cpu| cpu.brand().trim().to_owned())
            .filter(|name| !name.is_empty()),
        cores: std::thread::available_parallelism().ok().map(usize::from),
        memory_mib: system.total_memory() / MIB,
        available_memory_mib: system.available_memory() / MIB,
        free_disk_mib: free_disk(data),
        virtualization,
        hypervisor_platform,
        backend,
        problems,
    }
}

/// All memory and what programs can still get, in MiB.
pub fn memory() -> (u64, u64) {
    let mut system = sysinfo::System::new();
    system.refresh_memory();
    (system.total_memory() / MIB, system.available_memory() / MIB)
}

pub fn free_disk(data: &Path) -> Option<u64> {
    sysinfo::Disks::new_with_refreshed_list()
        .iter()
        .filter(|disk| data.starts_with(disk.mount_point()))
        .max_by_key(|disk| disk.mount_point().as_os_str().len())
        .map(|disk| disk.available_space() / MIB)
}

#[cfg(windows)]
mod platform {
    use super::Virtualization;
    use std::{ffi::c_void, ptr};
    use windows_sys::Win32::Foundation::FreeLibrary;
    use windows_sys::Win32::System::{
        LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
        Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW},
        Threading::IsProcessorFeaturePresent,
    };

    const PF_VIRT_FIRMWARE_ENABLED: u32 = 21;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    pub fn virtualization() -> Virtualization {
        // A running hypervisor hides the firmware flag, so look for the hypervisor first.
        #[cfg(target_arch = "x86_64")]
        #[allow(unused_unsafe)]
        if unsafe { std::arch::x86_64::__cpuid(1) }.ecx & (1 << 31) != 0 {
            return Virtualization::On;
        }
        // SAFETY: takes a plain number and has no other requirements.
        if unsafe { IsProcessorFeaturePresent(PF_VIRT_FIRMWARE_ENABLED) } != 0 {
            Virtualization::On
        } else {
            Virtualization::Off
        }
    }

    /// Asks the Windows Hypervisor Platform itself instead of guessing from feature names.
    pub fn hypervisor_platform() -> bool {
        type GetCapability = unsafe extern "system" fn(i32, *mut c_void, u32, *mut u32) -> i32;
        const HYPERVISOR_PRESENT: i32 = 0;
        // SAFETY: the library comes from System32, the signature matches
        // WHvGetCapability, and the output buffer outlives the call.
        unsafe {
            let library = LoadLibraryExW(
                wide("WinHvPlatform.dll").as_ptr(),
                ptr::null_mut(),
                LOAD_LIBRARY_SEARCH_SYSTEM32,
            );
            if library.is_null() {
                return false;
            }
            let mut present = 0i32;
            let answered = GetProcAddress(library, c"WHvGetCapability".as_ptr().cast())
                .is_some_and(|address| {
                    let call: GetCapability = std::mem::transmute(address);
                    call(
                        HYPERVISOR_PRESENT,
                        (&raw mut present).cast(),
                        4,
                        ptr::null_mut(),
                    ) >= 0
                });
            FreeLibrary(library);
            answered && present != 0
        }
    }

    pub fn edition() -> Option<String> {
        let mut buffer = [0u16; 128];
        let mut bytes = size_of_val(&buffer) as u32;
        // SAFETY: the size passed is the buffer's own size in bytes.
        let status = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                wide(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion").as_ptr(),
                wide("EditionID").as_ptr(),
                RRF_RT_REG_SZ,
                ptr::null_mut(),
                buffer.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        (status == 0)
            .then(|| String::from_utf16_lossy(&buffer[..(bytes as usize / 2).saturating_sub(1)]))
    }
}

#[cfg(not(windows))]
mod platform {
    use super::Virtualization;
    pub fn virtualization() -> Virtualization {
        Virtualization::Unknown
    }
    pub fn hypervisor_platform() -> bool {
        false
    }
    pub fn edition() -> Option<String> {
        None
    }
}
