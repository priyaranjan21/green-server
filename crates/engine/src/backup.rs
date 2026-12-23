//! Copies of stopped servers. A backup is one folder with the whole disk in one file,
//! so it needs neither the server nor its Ubuntu image, and it can be on another drive.
use crate::{
    Error, Result,
    backend::{Backend, Job, Machine},
    download, host,
    pending::{Backup, Port},
    servers::NewServer,
};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io,
    path::{Path, PathBuf},
    sync::{Mutex, atomic::AtomicBool},
};

/// Always left free on a drive, so that Windows and running servers can go on.
const SPARE_MIB: u64 = 5 * 1024;
const NAME: &str = "green-server-";
const DISK: &str = "disk.qcow2";
const NOTE: &str = "backup.json";

/// What a server is, without its keys and accounts.
#[derive(Clone, Serialize, Deserialize)]
pub struct Contents {
    pub settings: NewServer,
    /// The name inside the server. Kubernetes data belongs to this name.
    pub hostname: String,
    pub ports: Vec<Port>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Note {
    id: String,
    server: String,
    created: String,
    sha256: String,
    #[serde(flatten)]
    contents: Contents,
}

pub struct Store {
    /// Used when the person names no folder.
    default: PathBuf,
    /// Remembers the other folders that hold backups.
    list: PathBuf,
    changing: Mutex<()>,
}

fn failed(error: impl ToString) -> Error {
    Error::new("backup", "The backup could not be made.", error)
}

/// Refuses a copy that would fill the drive.
pub fn check_space(folder: &Path, needed: u64) -> Result<()> {
    let free = host::free_disk(folder)
        .ok_or_else(|| Error::new("space", "This drive's free space is unknown.", ""))?;
    let needed = needed.div_ceil(1024 * 1024);
    if free >= needed + SPARE_MIB {
        return Ok(());
    }
    let gib = |mib: u64| mib as f64 / 1024.0;
    Err(Error::new(
        "space",
        format!(
            "This drive needs {:.1} GB of free space and has {:.1} GB.",
            gib(needed + SPARE_MIB),
            gib(free)
        ),
        folder.display(),
    ))
}

impl Store {
    pub fn new(root: &Path) -> Self {
        let store = Self {
            default: root.join("backups"),
            list: root.join("backup-folders.json"),
            changing: Mutex::default(),
        };
        // Halves that a crash left behind. They were never listed as backups.
        for folder in store.folders() {
            for item in fs::read_dir(folder).into_iter().flatten().flatten() {
                let name = item.file_name().to_string_lossy().into_owned();
                if name.starts_with(NAME) && name.ends_with(".part") {
                    let _ = remove(&item.path());
                }
            }
        }
        store
    }

    fn folders(&self) -> Vec<PathBuf> {
        let mut folders: Vec<PathBuf> = fs::read(&self.list)
            .ok()
            .and_then(|text| serde_json::from_slice(&text).ok())
            .unwrap_or_default();
        folders.insert(0, self.default.clone());
        folders
    }

    /// Checks the folder and remembers it.
    pub fn folder(&self, chosen: Option<&Path>) -> Result<PathBuf> {
        let wrong = |error: io::Error| {
            Error::new("folder", "This folder cannot be used for backups.", error)
        };
        let Some(chosen) = chosen else {
            fs::create_dir_all(&self.default).map_err(wrong)?;
            return Ok(self.default.clone());
        };
        if !chosen.is_absolute() || !chosen.is_dir() {
            return Err(wrong(io::ErrorKind::NotFound.into()));
        }
        let _one_at_a_time = self.changing.lock();
        let mut folders = self.folders();
        if !folders.iter().any(|folder| folder == chosen) {
            folders.push(chosen.to_owned());
            let text = serde_json::to_vec(&folders[1..]).map_err(|error| wrong(error.into()))?;
            crate::write_whole(&self.list, &text).map_err(wrong)?;
        }
        Ok(chosen.to_owned())
    }

    /// Copies the disk of a machine that is off. A backup gets its final name last, so
    /// one that is listed was complete and equal to the server's disk.
    pub fn make(
        &self,
        backend: &dyn Backend,
        machine: &Machine,
        server: &str,
        contents: Contents,
        folder: &Path,
        job: &Job,
    ) -> Result<()> {
        check_space(folder, backend.export_size(machine)?)?;
        let id = uuid::Uuid::new_v4().simple().to_string()[..8].to_owned();
        let name = format!("{NAME}{}-{id}", contents.settings.name);
        let part = folder.join(format!("{name}.part"));
        fs::create_dir(&part).map_err(failed)?;
        let result = (|| {
            let disk = part.join(DISK);
            backend.export(machine, &disk, job)?;
            File::options()
                .write(true)
                .open(&disk)
                .and_then(|file| file.sync_all())
                .map_err(failed)?;
            let note = Note {
                id,
                server: server.to_owned(),
                created: crate::stats::local_time(),
                sha256: download::digest(&disk, &job.cancelled)?,
                contents,
            };
            let text = serde_json::to_vec_pretty(&note).map_err(failed)?;
            fs::write(part.join(NOTE), text).map_err(failed)?;
            job.check()?;
            fs::rename(&part, folder.join(&name)).map_err(failed)
        })();
        if result.is_err() {
            let _ = remove(&part);
        }
        result
    }

    fn all(&self) -> Vec<(PathBuf, Note)> {
        let mut found: Vec<(PathBuf, Note)> = Vec::new();
        for folder in self.folders() {
            for item in fs::read_dir(folder).into_iter().flatten().flatten() {
                let name = item.file_name().to_string_lossy().into_owned();
                if name.starts_with(NAME)
                    && !name.ends_with(".part")
                    && let Ok(text) = fs::read(item.path().join(NOTE))
                    && let Ok(note) = serde_json::from_slice::<Note>(&text)
                {
                    found.push((item.path(), note));
                }
            }
        }
        found.sort_by(|one, other| other.1.created.cmp(&one.1.created));
        found
    }

    pub fn list(&self) -> Vec<Backup> {
        self.all()
            .into_iter()
            .map(|(folder, note)| Backup {
                id: note.id,
                server: note.server,
                created: note.created,
                bytes: fs::metadata(folder.join(DISK)).map_or(0, |file| file.len()),
                settings: note.contents.settings,
                folder,
            })
            .collect()
    }

    fn find(&self, id: &str) -> Result<(PathBuf, Note)> {
        self.all()
            .into_iter()
            .find(|(_, note)| note.id == id)
            .ok_or_else(|| {
                Error::new(
                    "unknown_backup",
                    "This backup was not found. If it is on another drive, connect that drive.",
                    id,
                )
            })
    }

    pub fn contents(&self, id: &str) -> Result<(Contents, u64)> {
        let (folder, note) = self.find(id)?;
        let size = fs::metadata(folder.join(DISK)).map_err(failed)?.len();
        Ok((note.contents, size))
    }

    /// Puts the backup's disk in place of the machine's, if it is still intact.
    pub fn unpack(&self, id: &str, backend: &dyn Backend, machine: &Machine) -> Result<()> {
        let (folder, note) = self.find(id)?;
        download::copy(&folder.join(DISK), &machine.disk(), &AtomicBool::new(false)).and_then(
            |actual| {
                if actual == note.sha256 {
                    return Ok(());
                }
                Err(Error::new(
                    "backup_damaged",
                    "This backup was changed or damaged, so it was not restored.",
                    format!("expected {}, got {actual}", note.sha256),
                ))
            },
        )?;
        backend.check_import(machine)
    }

    pub fn delete(&self, id: &str) -> Result<()> {
        remove(&self.find(id)?.0)
            .map_err(|error| Error::new("backup", "The backup could not be deleted.", error))
    }
}

/// Removes only what this module wrote. Other files stay, with their folder.
fn remove(folder: &Path) -> io::Result<()> {
    for name in [NOTE, DISK] {
        match fs::remove_file(folder.join(name)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
    }
    match fs::remove_dir(folder) {
        Err(error) if error.kind() == io::ErrorKind::DirectoryNotEmpty => Ok(()),
        other => other,
    }
}
