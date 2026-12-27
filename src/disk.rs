//! The files of the folder.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::{env, fs, io, process};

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

/// A file with another name in the same folder, deleted at the end.
pub struct Copy {
    pub path: PathBuf,
}

impl Copy {
    /// The name ends as the one of the file, because `code_test.go` or `code.d.ts` can have rules of
    /// their own.
    pub fn next_to(path: &str) -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let path = Path::new(path);
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        Copy { path: path.with_file_name(format!("{COPY_PREFIX}{}-{count}-{name}", process::id())) }
    }

    pub fn write(&self, text: &[u8]) -> Result<(), String> {
        fs::write(&self.path, text).map_err(cannot_write)
    }
}

impl Drop for Copy {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// A new text for a file, ready in a copy. It takes its place in one step: whoever stops the program
/// finds the old text or the new one, never a half.
pub struct Replacement {
    target: PathBuf,
    copy: Copy,
    /// The text of the file when it was read.
    before: Vec<u8>,
}

impl Replacement {
    pub fn prepare(path: &str, before: Vec<u8>, new: &[u8]) -> Result<Self, String> {
        let copy = Copy::next_to(path);
        // This first, because it also gives the copy the permissions of the file.
        fs::copy(path, &copy.path).map_err(cannot_write)?;
        copy.write(new)?;
        Ok(Replacement { target: PathBuf::from(path), copy, before })
    }

    /// If somebody has saved the file since it was read, their text stays.
    pub fn finish(self) -> Result<(), String> {
        if fs::read(&self.target).map_err(cannot_write)? != self.before {
            return Err("it has changed while the formatter was running, so it stays as it is".to_string());
        }
        fs::rename(&self.copy.path, &self.target).map_err(cannot_write)
    }
}

/// A folder outside of the project, deleted at the end.
pub struct TemporaryFolder {
    pub path: PathBuf,
}

impl TemporaryFolder {
    pub fn new() -> Result<Self, String> {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let path = env::temp_dir().join(format!("mylines-{}-{count}", process::id()));
        private_folder().create(&path).map_err(|error| format!("cannot make '{}': {error}", path.display()))?;
        Ok(TemporaryFolder { path })
    }

    pub fn write(&self, name: &str, text: &[u8]) -> Result<(), String> {
        fs::write(self.path.join(name), text).map_err(|error| format!("cannot write in the temporary folder: {error}"))
    }
}

impl Drop for TemporaryFolder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// The code may be private, and other users can read the folder of the system.
fn private_folder() -> fs::DirBuilder {
    #[allow(unused_mut)]
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder
}

fn cannot_write(error: io::Error) -> String {
    format!("cannot write it: {error}")
}
