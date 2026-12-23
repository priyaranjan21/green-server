//! Official Ubuntu Server cloud images, checked against Ubuntu's published SHA-256.
use crate::{
    Error, Result,
    download::{self, agent, disk, network},
};
use serde::Serialize;
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
};

struct Release {
    id: &'static str,
    version: &'static str,
    base: &'static str,
    file: &'static str,
    /// In December 2026. Ubuntu renews its images, so this is not exact.
    mib: u32,
}

const RELEASES: [Release; 2] = [
    Release {
        id: "ubuntu-26.04",
        version: "26.04 LTS",
        base: "https://cloud-images.ubuntu.com/releases/resolute/release",
        file: "ubuntu-26.04-server-cloudimg-amd64.img",
        mib: 807,
    },
    Release {
        id: "ubuntu-24.04",
        version: "24.04 LTS",
        base: "https://cloud-images.ubuntu.com/releases/noble/release",
        file: "ubuntu-24.04-server-cloudimg-amd64.img",
        mib: 580,
    },
];

#[derive(Clone, Debug, Serialize)]
pub struct Image {
    pub id: &'static str,
    pub name: &'static str,
    pub version: &'static str,
    pub arch: &'static str,
    /// About how much there is to download, for showing it beforehand.
    pub download_mib: u32,
    /// Known once a download has started or finished.
    pub download_bytes: Option<u64>,
    pub received_bytes: Option<u64>,
    pub downloading: bool,
    pub downloaded: bool,
    pub error: Option<Error>,
}

#[derive(Default)]
struct Job {
    active: bool,
    total: Option<u64>,
    received: u64,
    error: Option<Error>,
    cancel: Arc<AtomicBool>,
}

type Jobs = Arc<Mutex<HashMap<&'static str, Job>>>;

pub struct Store {
    folder: PathBuf,
    jobs: Jobs,
}

fn lock(jobs: &Jobs) -> MutexGuard<'_, HashMap<&'static str, Job>> {
    jobs.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn find(id: &str) -> Result<&'static Release> {
    RELEASES
        .iter()
        .find(|release| release.id == id)
        .ok_or_else(|| Error::new("unknown_image", "This image is not in the catalog.", id))
}

impl Store {
    pub fn open(folder: PathBuf) -> Result<Self> {
        fs::create_dir_all(&folder).map_err(disk)?;
        Ok(Self {
            folder,
            jobs: Jobs::default(),
        })
    }

    /// Exists only after the checksum matched, because the final name is given last.
    pub fn path(&self, id: &str) -> Result<PathBuf> {
        Ok(self.folder.join(find(id)?.file))
    }

    pub fn list(&self) -> Vec<Image> {
        let jobs = lock(&self.jobs);
        RELEASES
            .iter()
            .map(|release| {
                let job = jobs.get(release.id);
                let saved = fs::metadata(self.folder.join(release.file)).ok();
                let downloading = job.is_some_and(|job| job.active);
                Image {
                    id: release.id,
                    name: "Ubuntu Server",
                    version: release.version,
                    arch: "x86_64",
                    download_mib: release.mib,
                    download_bytes: saved
                        .as_ref()
                        .map(|file| file.len())
                        .or(job.and_then(|job| job.total)),
                    received_bytes: job.filter(|job| job.active).map(|job| job.received),
                    downloading,
                    downloaded: saved.is_some(),
                    error: job.and_then(|job| job.error.clone()),
                }
            })
            .collect()
    }

    pub fn download(&self, id: &str) -> Result<()> {
        let release = find(id)?;
        let target = self.folder.join(release.file);
        if target.exists() {
            return Ok(());
        }
        let cancel = Arc::new(AtomicBool::new(false));
        {
            let mut jobs = lock(&self.jobs);
            if jobs.get(release.id).is_some_and(|job| job.active) {
                return Ok(());
            }
            jobs.insert(
                release.id,
                Job {
                    active: true,
                    cancel: cancel.clone(),
                    ..Job::default()
                },
            );
        }
        let jobs = self.jobs.clone();
        std::thread::spawn(move || {
            let part = target.with_extension("part");
            let result = fetch(release, &part, &cancel, |total, received| {
                if let Some(job) = lock(&jobs).get_mut(release.id) {
                    job.total = total;
                    job.received = received;
                }
            })
            .and_then(|()| fs::rename(&part, &target).map_err(disk));
            if result.is_err() {
                let _ = fs::remove_file(&part);
            }
            if let Some(job) = lock(&jobs).get_mut(release.id) {
                job.active = false;
                job.error = result.err().filter(|error| error.code != "cancelled");
            }
        });
        Ok(())
    }

    pub fn cancel(&self, id: &str) -> Result<()> {
        let release = find(id)?;
        if let Some(job) = lock(&self.jobs).get(release.id) {
            job.cancel.store(true, Ordering::Relaxed);
        }
        Ok(())
    }
}

fn published_digest(agent: &ureq::Agent, release: &Release) -> Result<String> {
    let sums = agent
        .get(format!("{}/SHA256SUMS", release.base))
        .call()
        .map_err(network)?
        .body_mut()
        .read_to_string()
        .map_err(network)?;
    parse_digest(&sums, release.file).ok_or_else(|| {
        Error::new(
            "checksum_missing",
            "Ubuntu did not publish a checksum for this image.",
            release.file,
        )
    })
}

fn parse_digest(sums: &str, file: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let (digest, name) = line.split_once(' ')?;
        let name = name.trim_start_matches([' ', '*']);
        (name == file && digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| digest.to_ascii_lowercase())
    })
}

fn fetch(
    release: &Release,
    part: &Path,
    cancel: &AtomicBool,
    progress: impl Fn(Option<u64>, u64),
) -> Result<()> {
    let agent = agent();
    let expected = published_digest(&agent, release)?;
    let url = format!("{}/{}", release.base, release.file);
    download::fetch(&agent, &url, &expected, part, cancel, progress)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    #[test]
    fn digest_is_matched_by_exact_file_name() {
        let sums = format!("{} *a.img.zsync\n{ABC} *a.img\n", "0".repeat(64));
        assert_eq!(parse_digest(&sums, "a.img").as_deref(), Some(ABC));
        assert_eq!(parse_digest(&sums, "b.img"), None);
        assert_eq!(parse_digest("short *a.img", "a.img"), None);
    }

    /// Contacts Ubuntu, but reads only the checksum lists.
    #[test]
    #[ignore = "needs internet access"]
    fn ubuntu_publishes_a_checksum_for_every_catalog_entry() {
        for release in &RELEASES {
            published_digest(&agent(), release).unwrap();
        }
    }
}
