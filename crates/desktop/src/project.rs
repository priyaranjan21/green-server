//! Reads a folder the user picked, once, for review. The window never supplies a host path.
use crate::review::{MAX_BYTES, Rejection, Review, Selection, safe_component};
use engine::Error;
use std::{
    fs::{self, File},
    io::{self, Read},
    path::Path,
};

fn denied(error: io::Error) -> Error {
    Error::new("denied", "Green Server couldn't read that folder.", error)
}

fn empty() -> Error {
    Error::new(
        "empty",
        "There's nothing in that folder that can be copied.",
        "",
    )
}

fn too_big() -> Error {
    Error::new(
        "too_big",
        "The limit is 1,000 files and 100 MB in one copy.",
        "",
    )
}

const MAX_VISITED: usize = 20_000;
const MAX_DEPTH: usize = 32;

pub struct Scan {
    pub name: String,
    pub review: Review,
    pub skipped: Vec<String>,
}

struct Walk<'a> {
    root: &'a Path,
    selection: Selection,
    skipped: Vec<String>,
    visited: usize,
    bytes: usize,
}

pub fn scan(folder: &Path) -> Result<Scan, Error> {
    let root = folder.canonicalize().map_err(denied)?;
    let name = root
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| safe_component(name))
        .unwrap_or("project")
        .to_owned();
    let mut walk = Walk {
        root: &root,
        selection: Selection::default(),
        skipped: Vec::new(),
        visited: 0,
        bytes: 0,
    };
    walk.directory(&root, "", 0)?;
    let review = walk.selection.freeze().map_err(|_| empty())?;
    Ok(Scan {
        name,
        review,
        skipped: walk.skipped,
    })
}

impl Walk<'_> {
    fn directory(&mut self, path: &Path, prefix: &str, depth: usize) -> Result<(), Error> {
        for entry in fs::read_dir(path).map_err(denied)? {
            let entry = entry.map_err(denied)?;
            self.visited += 1;
            if self.visited > MAX_VISITED || depth > MAX_DEPTH {
                return Err(too_big());
            }
            let file_name = entry.file_name();
            let relative = format!("{prefix}{}", file_name.to_string_lossy());
            let kind = entry.file_type().map_err(denied)?;
            let safe = file_name.to_str().is_some_and(safe_component);
            // Links and junctions could lead outside the folder the user approved.
            if !safe || kind.is_symlink() {
                self.skipped.push(relative);
            } else if kind.is_dir() {
                self.directory(&entry.path(), &format!("{relative}/"), depth + 1)?;
            } else {
                self.file(&entry.path(), relative)?;
            }
        }
        Ok(())
    }

    fn file(&mut self, path: &Path, relative: String) -> Result<(), Error> {
        let inside = path
            .canonicalize()
            .is_ok_and(|real| real.starts_with(self.root));
        let Some(bytes) = inside.then(|| read_once(path, MAX_BYTES - self.bytes)) else {
            self.skipped.push(relative);
            return Ok(());
        };
        let bytes = match bytes {
            Ok(Some(bytes)) => bytes,
            Ok(None) => return Err(too_big()),
            Err(_) => {
                self.skipped.push(relative);
                return Ok(());
            }
        };
        match self.selection.add(&relative, &bytes) {
            Ok(()) => self.bytes += bytes.len(),
            Err(Rejection::Limit) => return Err(too_big()),
            Err(_) => self.skipped.push(relative),
        }
        Ok(())
    }
}

/// None means the file is larger than the space left in the review.
fn read_once(path: &Path, limit: usize) -> io::Result<Option<Vec<u8>>> {
    let file = File::open(path)?;
    if !file.metadata()?.is_file() || links(&file)? != 1 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    Ok((bytes.len() <= limit).then_some(bytes))
}

#[cfg(windows)]
fn links(file: &File) -> io::Result<u64> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
    };
    let mut information = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the handle stays open for the call and the struct is a valid output buffer.
    let ok = unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut information) };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(information.nNumberOfLinks.into())
}

#[cfg(unix)]
fn links(file: &File) -> io::Result<u64> {
    use std::os::unix::fs::MetadataExt;
    Ok(file.metadata()?.nlink())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_leaves_out_secrets_dependencies_and_links() {
        let base = std::env::temp_dir().join(format!("localserver-scan-{}", std::process::id()));
        let root = base.join("MyProject");
        fs::create_dir_all(root.join("src")).unwrap();
        fs::create_dir_all(root.join("node_modules/x")).unwrap();
        fs::write(base.join("private.txt"), "private").unwrap();
        for file in [
            "server.js",
            "src/app.js",
            ".env",
            "node_modules/x/index.js",
            "a b.txt",
        ] {
            fs::write(root.join(file), "x").unwrap();
        }
        fs::hard_link(base.join("private.txt"), root.join("hard.txt")).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&base, root.join("up")).unwrap();
        let scan = scan(&root).unwrap();
        fs::remove_dir_all(&base).unwrap();
        assert_eq!(scan.name, "MyProject");
        let names: Vec<_> = scan.review.manifest().map(|(name, _)| name).collect();
        assert_eq!(names, ["server.js", "src/app.js"]);
        for name in [".env", "node_modules", "a b.txt", "hard.txt"] {
            assert!(scan.skipped.iter().any(|item| item == name), "{name}");
        }
        #[cfg(unix)]
        assert!(scan.skipped.iter().any(|item| item == "up"));
    }
}
