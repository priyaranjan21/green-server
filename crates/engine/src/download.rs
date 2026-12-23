//! HTTPS downloads that are only accepted when their SHA-256 matches.
use crate::{Error, Result};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

pub fn disk(error: std::io::Error) -> Error {
    Error::new("disk", "The download could not be saved.", error)
}

pub fn network(error: impl ToString) -> Error {
    Error::new(
        "network",
        "The download server could not be reached.",
        error,
    )
}

pub fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .https_only(true)
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .build()
        .into()
}

/// Reports the full size, when known, and the bytes received so far.
/// The caller must discard `target` after an error.
pub fn fetch(
    agent: &ureq::Agent,
    url: &str,
    expected: &str,
    target: &Path,
    cancel: &AtomicBool,
    progress: impl Fn(Option<u64>, u64),
) -> Result<()> {
    let response = agent.get(url).call().map_err(network)?;
    let total = response.body().content_length();
    let mut source = response.into_body().into_reader();
    let mut output = File::create(target).map_err(disk)?;
    let actual = copy_hashed(&mut source, &mut output, cancel, |received| {
        progress(total, received)
    })?;
    output.sync_all().map_err(disk)?;
    verify(expected, &actual)
}

/// Copies a file and returns the SHA-256 of what was copied.
pub fn copy(from: &Path, to: &Path, cancel: &AtomicBool) -> Result<String> {
    let mut source = File::open(from).map_err(files)?;
    let mut output = File::create(to).map_err(files)?;
    let digest = copy_hashed(&mut source, &mut output, cancel, |_| {})?;
    output.sync_all().map_err(files)?;
    Ok(digest)
}

pub fn digest(file: &Path, cancel: &AtomicBool) -> Result<String> {
    let mut source = File::open(file).map_err(files)?;
    copy_hashed(&mut source, &mut std::io::sink(), cancel, |_| {})
}

fn files(error: std::io::Error) -> Error {
    Error::new("disk", "The file could not be copied.", error)
}

/// True when this file exists and has the expected SHA-256.
pub fn matches(file: &Path, expected: &str) -> bool {
    File::open(file).is_ok_and(|mut file| {
        copy_hashed(
            &mut file,
            &mut std::io::sink(),
            &AtomicBool::new(false),
            |_| {},
        )
        .is_ok_and(|actual| actual == expected)
    })
}

fn verify(expected: &str, actual: &str) -> Result<()> {
    if expected == actual {
        return Ok(());
    }
    Err(Error::new(
        "checksum_mismatch",
        "The download does not match its published checksum, so it was deleted.",
        format!("expected {expected}, got {actual}"),
    ))
}

fn copy_hashed(
    source: &mut impl Read,
    output: &mut impl Write,
    cancel: &AtomicBool,
    progress: impl Fn(u64),
) -> Result<String> {
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 256 * 1024];
    let mut received = 0;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::new("cancelled", "The download was cancelled.", ""));
        }
        let count = source.read(&mut buffer).map_err(network)?;
        if count == 0 {
            break;
        }
        output.write_all(&buffer[..count]).map_err(disk)?;
        hash.update(&buffer[..count]);
        received += count as u64;
        progress(received);
    }
    Ok(hash
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    #[test]
    fn copied_bytes_are_hashed_and_a_mismatch_is_refused() {
        let mut saved = Vec::new();
        let digest = copy_hashed(
            &mut &b"abc"[..],
            &mut saved,
            &AtomicBool::new(false),
            |_| {},
        )
        .unwrap();
        assert_eq!((saved.as_slice(), digest.as_str()), (&b"abc"[..], ABC));
        assert!(verify(ABC, &digest).is_ok());
        assert_eq!(
            verify(&"0".repeat(64), &digest).unwrap_err().code,
            "checksum_mismatch"
        );
    }

    #[test]
    fn cancelling_stops_the_copy() {
        let result = copy_hashed(
            &mut &b"abc"[..],
            &mut Vec::new(),
            &AtomicBool::new(true),
            |_| {},
        );
        assert_eq!(result.unwrap_err().code, "cancelled");
    }
}
