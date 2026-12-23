//! Puts QEMU into LocalServer's own folder. Nothing is installed in Windows, so
//! no administrator rights are needed, and deleting the folder removes it.
use crate::{
    Error, Result,
    download::{self, disk},
    qemu::quiet,
};
use serde::Serialize;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
};

const SOURCE: &str = "https://repo.msys2.org/mingw/ucrt64";
const PACKAGES: &str = include_str!("qemu-packages.txt");
const PARALLEL: usize = 4;

#[derive(Clone, Debug, Default, Serialize)]
pub struct Progress {
    pub active: bool,
    pub total_bytes: u64,
    pub received_bytes: u64,
    pub error: Option<Error>,
}

struct Package {
    sha256: &'static str,
    size: u64,
    name: &'static str,
    files: Vec<&'static str>,
}

fn packages() -> Vec<Package> {
    PACKAGES
        .lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| {
            let mut fields = line.split(' ');
            Some(Package {
                sha256: fields.next()?,
                size: fields.next()?.parse().ok()?,
                name: fields.next()?,
                files: fields.next()?.split(',').collect(),
            })
        })
        .collect()
}

pub struct Setup {
    target: PathBuf,
    state: Arc<Mutex<Progress>>,
    cancel: Arc<AtomicBool>,
}

fn lock(state: &Mutex<Progress>) -> MutexGuard<'_, Progress> {
    state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Setup {
    pub fn new(target: PathBuf) -> Self {
        Self {
            target,
            state: Arc::default(),
            cancel: Arc::default(),
        }
    }

    pub fn progress(&self) -> Progress {
        lock(&self.state).clone()
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn start(&self) -> Result<()> {
        if self.target.exists() {
            return Ok(());
        }
        let packages = packages();
        {
            let mut state = lock(&self.state);
            if state.active {
                return Ok(());
            }
            *state = Progress {
                active: true,
                total_bytes: packages.iter().map(|package| package.size).sum(),
                ..Progress::default()
            };
        }
        self.cancel.store(false, Ordering::Relaxed);
        let (target, state, cancel) =
            (self.target.clone(), self.state.clone(), self.cancel.clone());
        std::thread::spawn(move || {
            let part = target.with_extension("part");
            let result = install(&packages, &part, &target, &cancel, |bytes| {
                lock(&state).received_bytes += bytes;
            });
            let _ = fs::remove_dir_all(&part);
            let mut state = lock(&state);
            state.active = false;
            state.error = result.err().filter(|error| error.code != "cancelled");
        });
        Ok(())
    }
}

fn install(
    packages: &[Package],
    part: &Path,
    target: &Path,
    cancel: &AtomicBool,
    received: impl Fn(u64) + Sync,
) -> Result<()> {
    let _ = fs::remove_dir_all(part);
    fs::create_dir_all(part).map_err(disk)?;
    let agent = download::agent();
    let next = AtomicUsize::new(0);
    let failure = Mutex::new(None);
    std::thread::scope(|scope| {
        for _ in 0..PARALLEL {
            scope.spawn(|| {
                while let Some(package) = packages.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let archive = part.join(package.name);
                    let seen = AtomicU64::new(0);
                    let result = download::fetch(
                        &agent,
                        &format!("{SOURCE}/{}", package.name),
                        package.sha256,
                        &archive,
                        cancel,
                        |_, now| received(now - seen.swap(now, Ordering::Relaxed)),
                    )
                    .and_then(|()| unpack(&archive, package, part))
                    .and_then(|()| fs::remove_file(&archive).map_err(disk));
                    if let Err(error) = result {
                        // The other downloads stop too. Only the first cause is kept.
                        failure
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .get_or_insert(error);
                        next.store(packages.len(), Ordering::Relaxed);
                        cancel.store(true, Ordering::Relaxed);
                    }
                }
            });
        }
    });
    if let Some(error) = failure.into_inner().unwrap_or_else(|p| p.into_inner()) {
        return Err(error);
    }
    let ready = part.join("ucrt64");
    let test = quiet(ready.join("bin").join("qemu-system-x86_64.exe"))
        .arg("--version")
        .stdin(Stdio::null())
        .output()
        .map_err(disk)?;
    if !test.status.success() {
        return Err(Error::new(
            "backend",
            "QEMU was downloaded but does not run on this computer.",
            format!(
                "{}: {}",
                test.status,
                String::from_utf8_lossy(&test.stderr).trim()
            ),
        ));
    }
    fs::rename(ready, target).map_err(disk)
}

/// Windows includes a tar that reads these archives. Only listed files are taken.
fn unpack(archive: &Path, package: &Package, folder: &Path) -> Result<()> {
    let failed = |detail: String| Error::new("unpack", "QEMU could not be unpacked.", detail);
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let output = quiet(Path::new(&windows).join(r"System32\tar.exe"))
        .arg("-xf")
        .arg(archive)
        .arg("-C")
        .arg(folder)
        .args(package.files.iter().map(|file| format!("ucrt64/{file}")))
        .stdin(Stdio::null())
        .output()
        .map_err(|error| failed(error.to_string()))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(failed(format!(
            "{}: {}",
            package.name,
            String::from_utf8_lossy(&output.stderr).trim()
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_listed_package_is_pinned() {
        let packages = packages();
        let lines = PACKAGES
            .lines()
            .filter(|line| !line.starts_with('#'))
            .count();
        assert_eq!(packages.len(), lines);
        for package in &packages {
            assert_eq!(package.sha256.len(), 64);
            assert!(package.name.ends_with(".pkg.tar.zst") && !package.name.contains(['/', '\\']));
            assert!(
                package
                    .files
                    .iter()
                    .all(|file| !file.contains("..") && !file.starts_with('/'))
            );
        }
        assert!(
            packages
                .iter()
                .any(|p| p.files.contains(&"bin/qemu-system-x86_64.exe"))
        );
    }
}
