//! What a virtual machine program must offer. QEMU is the first one.
use crate::{
    Error, Result,
    pending::{BackupProgress, Port},
};
use serde::Serialize;
use std::{
    path::PathBuf,
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
};

#[derive(Clone, Debug, Serialize)]
pub struct Info {
    pub name: &'static str,
    pub version: Option<String>,
    /// True when servers run on the hardware hypervisor instead of slow emulation.
    pub accelerated: bool,
}

/// Everything a backend needs to run one server. The machine must get no network
/// route at all, apart from the listed ports coming in from this computer.
#[derive(Clone, Debug)]
pub struct Machine {
    pub folder: PathBuf,
    pub vcpus: u8,
    pub memory_mib: u32,
    /// Always bound to 127.0.0.1 on this computer.
    pub ssh_port: u16,
    /// TCP only, opened on 127.0.0.1 of this computer only.
    pub ports: Vec<Port>,
}

impl Machine {
    pub fn disk(&self) -> PathBuf {
        self.folder.join("disk.qcow2")
    }
    pub fn seed(&self) -> PathBuf {
        self.folder.join("seed.iso")
    }
    pub fn console(&self) -> PathBuf {
        self.folder.join("console.log")
    }
}

/// A long task that a person can follow and end.
#[derive(Default)]
pub struct Job {
    pub cancelled: AtomicBool,
    progress: Mutex<Option<BackupProgress>>,
}

impl Job {
    pub fn show(&self, step: &'static str, percent: f32) {
        *held(&self.progress) = Some(BackupProgress { step, percent });
    }

    pub fn progress(&self) -> Option<BackupProgress> {
        *held(&self.progress)
    }

    pub fn check(&self) -> Result<()> {
        if self.cancelled.load(Ordering::Relaxed) {
            return Err(Error::new("cancelled", "It was cancelled.", ""));
        }
        Ok(())
    }
}

fn held<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub trait Backend: Send + Sync {
    fn info(&self, hypervisor: bool) -> Option<Info>;
    fn create_disk(&self, machine: &Machine, base: &std::path::Path, gib: u16) -> Result<()>;
    fn grow_disk(&self, machine: &Machine, gib: u16) -> Result<()>;
    /// The most bytes that `export` can need.
    fn export_size(&self, machine: &Machine) -> Result<u64>;
    /// Writes the whole disk of a machine that is off to one file that needs no other
    /// file, and compares the two afterwards.
    fn export(&self, machine: &Machine, target: &std::path::Path, job: &Job) -> Result<()>;
    /// Refuses a disk from a backup that would make this computer open other files.
    fn check_import(&self, machine: &Machine) -> Result<()>;
    /// Refuses a machine that is still on.
    fn power_on(&self, machine: &Machine) -> Result<()>;
    /// Whether the machine is on, also when it is too busy to answer. An error means
    /// that this is not known. The caller must then take it as on.
    fn running(&self, machine: &Machine) -> Result<bool>;
    /// Presses the virtual power button. The guest decides when it is off.
    fn power_button(&self, machine: &Machine) -> Result<()>;
    /// Returns once the machine is off.
    fn cut_power(&self, machine: &Machine) -> Result<()>;
    fn open_port(&self, machine: &Machine, port: Port) -> Result<()>;
    fn close_port(&self, machine: &Machine, port: Port) -> Result<()>;
    /// Memory of this computer that a running machine really holds, in MiB. It is less
    /// than it was given until its programs have used all of that.
    fn memory_used(&self, machine: &Machine) -> Option<u64>;
    /// The program's own messages, for explaining a failed start.
    fn messages(&self, machine: &Machine) -> String;
}
