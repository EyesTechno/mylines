//! The files of the folder.

use std::path::{Path, PathBuf};
use std::{fs, io, process};

/// Somebody may stop the program before it deletes its copies. They are never files of the person.
pub const COPY_PREFIX: &str = ".mylines-";

/// The content of a file, or `None` for a link, a folder, a submodule, something behind a linked
/// folder, or nothing.
pub fn read(path: &str) -> Result<Option<Vec<u8>>, String> {
    if !is_plain_file(path) {
        return Ok(None);
    }
    fs::read(path).map(Some).map_err(|error| error.to_string())
}

fn is_plain_file(path: &str) -> bool {
    let is_link = |path: &Path| fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_symlink());
    fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_file())
        && !Path::new(path).ancestors().skip(1).any(is_link)
}

/// A new text for a file, ready next to it. It takes its place in one step: whoever stops the program
/// finds the old text or the new one, never a half.
pub struct Replacement {
    target: PathBuf,
    copy: PathBuf,
    /// The text of the file when it was read.
    before: Vec<u8>,
}

impl Replacement {
    pub fn prepare(path: &str, before: Vec<u8>, new: &[u8]) -> Result<Self, String> {
        let target = PathBuf::from(path);
        let name = target.file_name().unwrap_or_default().to_string_lossy();
        let copy = target.with_file_name(format!("{COPY_PREFIX}{}-{name}", process::id()));
        let replacement = Replacement { target, copy, before };
        // A copy of the file, and not a new one, because it also has the permissions.
        fs::copy(&replacement.target, &replacement.copy).map_err(cannot_write)?;
        fs::write(&replacement.copy, new).map_err(cannot_write)?;
        Ok(replacement)
    }

    /// If somebody has saved the file since it was read, their text stays.
    pub fn finish(self) -> Result<(), String> {
        if fs::read(&self.target).map_err(cannot_write)? != self.before {
            return Err("it has changed while the formatter was running, so it stays as it is".to_string());
        }
        fs::rename(&self.copy, &self.target).map_err(cannot_write)
    }
}

impl Drop for Replacement {
    /// After `finish` there is nothing to delete.
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.copy);
    }
}

fn cannot_write(error: io::Error) -> String {
    format!("cannot write it: {error}")
}
