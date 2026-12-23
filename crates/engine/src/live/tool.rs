//! Tunnel programs: kept on this computer, but only ever run inside servers.
use super::{failed, held};
use crate::{Result, backend::Machine, download, guest};
use std::{
    fs,
    path::PathBuf,
    sync::{Mutex, atomic::AtomicBool},
};

pub struct Tool {
    pub folder: PathBuf,
    pub file: &'static str,
    pub url: &'static str,
    /// Published by the program's makers for this exact file.
    pub sha256: &'static str,
    pub loading: Mutex<()>,
}

impl Tool {
    fn bytes(&self, closed: &AtomicBool) -> Result<Vec<u8>> {
        let _one_at_a_time = held(&self.loading);
        let file = self.folder.join(self.file);
        if !download::matches(&file, self.sha256) {
            fs::create_dir_all(&self.folder).map_err(download::disk)?;
            let part = self.folder.join(format!("{}.part", self.file));
            let agent = download::agent();
            let result = download::fetch(&agent, self.url, self.sha256, &part, closed, |_, _| {});
            if let Err(error) = result {
                let _ = fs::remove_file(&part);
                return Err(error);
            }
            fs::rename(&part, &file).map_err(download::disk)?;
        }
        fs::read(&file).map_err(download::disk)
    }

    /// Makes sure that the server has the file, and returns its path there.
    pub fn place(&self, machine: &Machine, id: &str, closed: &AtomicBool) -> Result<String> {
        let path = format!("/usr/local/lib/green-server/{}", self.file);
        let line = format!("{}  {path}", self.sha256);
        let check = ["sh", "-c", "echo \"$0\" | sha256sum -c --status", &line];
        if guest::run(machine, id, &check, b"")?.code == Some(0) {
            return Ok(path);
        }
        let bytes = self.bytes(closed)?;
        let script = "set -e; mkdir -p \"${1%/*}\"; cat > \"$1.part\"; \
            echo \"$0  $1.part\" | sha256sum -c --status; \
            chmod 755 \"$1.part\"; mv \"$1.part\" \"$1\"";
        let argv = ["sudo", "sh", "-c", script, self.sha256, &path];
        let output = guest::run(machine, id, &argv, &bytes)?;
        if output.code == Some(0) {
            Ok(path)
        } else {
            Err(failed(String::from_utf8_lossy(&output.stderr)))
        }
    }
}
