//! Where new backups go. The choice is kept in a small file, so a restart never moves
//! backups back to the usual folder without the user knowing.
use engine::{Error, Result};
use serde::Serialize;
use std::{
    fs, io,
    path::{Path, PathBuf},
};
use tauri::{AppHandle, Manager};

#[derive(Serialize)]
pub struct Place {
    folder: String,
    /// The user picked it, so it can be undone.
    chosen: bool,
    /// The drive that holds the servers, such as `C:`.
    drive: Option<String>,
    same_drive: bool,
}

fn failed(error: impl ToString) -> Error {
    Error::new("folder", "The backup folder could not be saved.", error)
}

fn file(app: &AppHandle) -> Result<PathBuf> {
    let folder = app.path().app_config_dir().map_err(failed)?;
    Ok(folder.join("backup-folder.txt"))
}

/// None means the engine's usual folder.
pub fn chosen(app: &AppHandle) -> Result<Option<PathBuf>> {
    match fs::read_to_string(file(app)?) {
        Ok(folder) => Ok(Some(folder.into())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(failed(error)),
    }
}

pub fn choose(app: &AppHandle, folder: Option<&Path>) -> Result<()> {
    let file = file(app)?;
    let Some(folder) = folder else {
        return match fs::remove_file(file) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(failed(error)),
            _ => Ok(()),
        };
    };
    let text = folder
        .to_str()
        .ok_or_else(|| failed("This folder has a name that can't be used."))?;
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent).map_err(failed)?;
    }
    fs::write(file, text).map_err(failed)
}

pub fn current(app: &AppHandle) -> Result<Place> {
    // The engine keeps servers here, and backups too unless told otherwise.
    let home = app.path().local_data_dir().map_err(failed)?;
    let chosen = chosen(app)?;
    let folder = chosen
        .clone()
        .unwrap_or_else(|| home.join("LocalServer").join("backups"));
    let servers = drive(&home.to_string_lossy());
    Ok(Place {
        same_drive: servers.is_some() && servers == drive(&folder.to_string_lossy()),
        folder: folder.to_string_lossy().into_owned(),
        chosen: chosen.is_some(),
        drive: servers,
    })
}

/// The drive letter. Two letters can still be one physical disk, so a different letter is
/// never reported as safe.
fn drive(path: &str) -> Option<String> {
    let path = path.strip_prefix(r"\\?\").unwrap_or(path);
    let mut start = path.chars();
    let letter = start.next().filter(char::is_ascii_alphabetic)?;
    (start.next() == Some(':')).then(|| format!("{}:", letter.to_ascii_uppercase()))
}

#[cfg(test)]
mod tests {
    use super::drive;

    #[test]
    fn drive_letters() {
        assert_eq!(drive(r"c:\Users\me").as_deref(), Some("C:"));
        assert_eq!(drive(r"\\?\E:\backups").as_deref(), Some("E:"));
        assert_eq!(drive(r"\\nas\share"), None);
        assert_eq!(drive("/home/me"), None);
    }
}
