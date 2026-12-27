//! What changed, according to git.

use crate::disk::COPY_PREFIX;
use crate::process::output_with_input;
use std::io;
use std::process::{Command, Output, Stdio};

/// A file with changes, and what it was before.
pub struct ChangedFile {
    pub path: String,
    /// Empty for a new file: all its lines are of the person.
    pub base: Vec<u8>,
}

/// The files of the current folder that changed since a commit. With `since`, also what the commits
/// of this branch changed, but not what changed in the other branch meanwhile.
pub fn changed_files(since: Option<&str>, paths: &[String]) -> Result<Vec<ChangedFile>, String> {
    let commit = match since {
        Some(reference) => common_commit(reference)?,
        None => last_commit()?,
    };
    let mut files = tracked_files(&commit, paths)?;
    files.extend(new_files(paths)?);
    Ok(files)
}

fn common_commit(reference: &str) -> Result<String, String> {
    let commit = git(&["merge-base", reference, "HEAD"], &[]).and_then(text);
    let explain = |_| format!("no common commit with '{reference}'. In CI, is the whole history there?");
    commit.map(|commit| commit.trim().to_string()).map_err(explain)
}

/// Before the first commit, everything is new since the empty tree.
pub fn last_commit() -> Result<String, String> {
    git(&["rev-parse", "--show-toplevel"], &[])?;
    if let Ok(commit) = git(&["rev-parse", "--verify", "--quiet", "HEAD"], &[]) {
        return text(commit).map(|commit| commit.trim().to_string());
    }
    let empty_tree = git(&["hash-object", "-t", "tree", "--stdin"], &[])?;
    text(empty_tree).map(|tree| tree.trim().to_string())
}

fn tracked_files(commit: &str, paths: &[String]) -> Result<Vec<ChangedFile>, String> {
    let options = ["diff", "--name-status", "-z", "--find-renames", "--relative", "--diff-filter=d", commit];
    let output = text(git(&options, paths)?)?;
    let mut fields = output.split_terminator('\0');
    let mut files = Vec::new();
    while let (Some(status), Some(old_path)) = (fields.next(), fields.next()) {
        let has_new_path = status.starts_with(['R', 'C']);
        let path = if has_new_path { fields.next().unwrap_or(old_path) } else { old_path };
        let base = if status == "A" { Vec::new() } else { content(commit, old_path)? };
        files.push(ChangedFile { path: path.to_string(), base });
    }
    Ok(files)
}

fn new_files(paths: &[String]) -> Result<Vec<ChangedFile>, String> {
    let output = text(git(&["ls-files", "--others", "--exclude-standard", "-z"], paths)?)?;
    let is_copy = |path: &&str| path.split('/').any(|name| name.starts_with(COPY_PREFIX));
    let paths = output.split_terminator('\0').filter(|path| !is_copy(path));
    Ok(paths.map(|path| ChangedFile { path: path.to_string(), base: Vec::new() }).collect())
}

/// With `--filters` the line endings are the ones that the file has in the folder.
fn content(commit: &str, path: &str) -> Result<Vec<u8>, String> {
    git(&["cat-file", "--filters", &format!("{commit}:./{path}")], &[])
}

pub fn git(options: &[&str], paths: &[String]) -> Result<Vec<u8>, String> {
    let mut command = Command::new("git");
    command.args(options).stdin(Stdio::null());
    if !paths.is_empty() {
        command.arg("--").args(paths);
    }
    result(command.output())
}

pub fn git_with_input(options: &[&str], input: &[u8]) -> Result<Vec<u8>, String> {
    let mut command = Command::new("git");
    command.args(options);
    result(output_with_input(&mut command, input))
}

fn result(output: io::Result<Output>) -> Result<Vec<u8>, String> {
    let output = output.map_err(|error| format!("cannot run git: {error}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    Ok(output.stdout)
}

pub fn text(output: Vec<u8>) -> Result<String, String> {
    String::from_utf8(output).map_err(|_| "a file name is not UTF-8".to_string())
}
