//! In-memory review model only. File handles and delivery belong to platform adapters.
use std::collections::BTreeMap;

pub const MAX_FILES: usize = 1000;
pub const MAX_BYTES: usize = 100 * 1024 * 1024;

#[derive(Debug, PartialEq)]
pub enum Rejection {
    UnsafeName,
    Duplicate,
    Limit,
    Empty,
}

#[derive(Default)]
pub struct Selection {
    files: BTreeMap<String, Vec<u8>>,
    bytes: usize,
}

pub struct Review(Selection);

impl Selection {
    pub fn add(&mut self, name: &str, contents: &[u8]) -> Result<(), Rejection> {
        if name.len() > 240 || !name.split('/').all(safe_component) {
            return Err(Rejection::UnsafeName);
        }
        if self.files.len() >= MAX_FILES || contents.len() > MAX_BYTES - self.bytes {
            return Err(Rejection::Limit);
        }
        let normalized = name.to_ascii_lowercase();
        for existing in self.files.keys() {
            let other = existing.to_ascii_lowercase();
            if other == normalized
                || other.starts_with(&format!("{normalized}/"))
                || normalized.starts_with(&format!("{other}/"))
            {
                return Err(Rejection::Duplicate);
            }
        }
        self.files.insert(name.into(), contents.to_vec());
        self.bytes += contents.len();
        Ok(())
    }

    pub fn freeze(self) -> Result<Review, Rejection> {
        if self.files.is_empty() {
            return Err(Rejection::Empty);
        }
        Ok(Review(self))
    }
}

impl Review {
    pub fn manifest(&self) -> impl Iterator<Item = (&str, usize)> {
        self.0
            .files
            .iter()
            .map(|(name, data)| (name.as_str(), data.len()))
    }

    pub fn contents(&self, name: &str) -> Option<&[u8]> {
        self.0.files.get(name).map(Vec::as_slice)
    }

    pub fn total_bytes(&self) -> usize {
        self.0.bytes
    }
}

pub fn safe_component(component: &str) -> bool {
    if component.is_empty()
        || component.starts_with('.')
        || component.ends_with('.')
        || !component
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_-.".contains(&byte))
    {
        return false;
    }
    let name = component.to_ascii_lowercase();
    let stem = name.split('.').next().unwrap_or_default();
    if matches!(
        stem,
        "con"
            | "nul"
            | "prn"
            | "aux"
            | "target"
            | "build"
            | "dist"
            | "node_modules"
            | "__pycache__"
            | "venv"
            | "id_rsa"
            | "id_ed25519"
            | "id_ecdsa"
            | "id_dsa"
            | "vendor"
            | "coverage"
            | "credentials"
            | "secrets"
    ) {
        return false;
    }
    if (stem.starts_with("com") || stem.starts_with("lpt"))
        && stem.len() == 4
        && stem.as_bytes()[3].is_ascii_digit()
    {
        return false;
    }
    !matches!(
        name.rsplit('.').next(),
        Some("key" | "pem" | "env" | "p12" | "pfx" | "ppk" | "kdbx")
    )
}

#[test]
fn review_is_an_independent_snapshot() {
    let mut selection = Selection::default();
    let mut source = b"first".to_vec();
    selection.add("src/main.rs", &source).unwrap();
    source.clear();
    assert_eq!(
        selection.add("SRC/Main.rs", &source),
        Err(Rejection::Duplicate)
    );
    let review = selection.freeze().unwrap();
    assert_eq!(review.contents("src/main.rs"), Some(b"first".as_slice()));
    assert_eq!(review.total_bytes(), 5);
}

#[test]
fn unsafe_paths_fail_before_copy() {
    for name in [
        "../file",
        "C:/work",
        "//share/file",
        "file:stream",
        "a/CON.txt",
        "a/.env",
        "a/.git/config",
        "key.PEM",
        "node_modules/file",
        "x\\y",
        "lpt1",
    ] {
        assert_eq!(
            Selection::default().add(name, b""),
            Err(Rejection::UnsafeName),
            "{name}"
        );
    }
}
