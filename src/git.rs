//! What changed, according to git.

use crate::disk::COPY_PREFIX;
use crate::lines;
use crate::process::output_with_input;
use std::collections::HashMap;
use std::io;
use std::process::{Command, Output, Stdio};

/// The status that git gives to a file that was not in the last commit.
pub const NEW: &str = "A";

/// A file with changes.
pub struct ChangedFile {
    pub path: String,
    /// The name for git of the text before, or `None` for a new file.
    before: Option<String>,
    pub has_conflict: bool,
}

impl ChangedFile {
    /// The text before, with the line endings that git gives to a file in the folder. With
    /// `core.autocrlf` they are `\r\n`, but `current` can have `\n`, and for git that is not a change.
    pub fn text_before(&self, current: &[u8]) -> Result<Vec<u8>, String> {
        let Some(name) = &self.before else {
            return Ok(Vec::new());
        };
        let text = git(&["cat-file", "--filters", name], &[])?;
        if !lines::uses_crlf(&text) || lines::uses_crlf(current) {
            return Ok(text);
        }
        let in_commit = git(&["cat-file", "blob", name], &[])?;
        Ok(if lines::uses_crlf(&in_commit) { text } else { lines::to_lf(&text) })
    }
}

/// The files of the current folder that changed since a commit. With `since`, also what the commits
/// of this branch changed, but not what changed in the other branch meanwhile.
pub fn changed_files(since: Option<&str>, paths: &[String]) -> Result<Vec<ChangedFile>, String> {
    let commit = match since {
        Some(reference) => common_commit(reference)?,
        None => last_commit()?,
    };
    let mut files = tracked_files(&commit, paths)?;
    let conflicts = text(git(&["diff", "--name-only", "-z", "--relative", "--diff-filter=U"], paths)?)?;
    for path in conflicts.split_terminator('\0') {
        files.iter_mut().filter(|file| file.path == path).for_each(|file| file.has_conflict = true);
    }
    files.extend(new_files(paths)?);
    Ok(files)
}

/// Until the commit of a merge, the lines of the other branch look like changes of the person.
pub fn is_merging() -> bool {
    git(&["rev-parse", "--verify", "--quiet", "MERGE_HEAD"], &[]).is_ok()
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
        let before = (status != NEW).then(|| format!("{commit}:./{old_path}"));
        files.push(ChangedFile { path: path.to_string(), before, has_conflict: false });
    }
    if files.iter().any(|file| file.before.is_none()) {
        let mut moved = moved_files(commit, &[])?;
        for file in files.iter_mut().filter(|file| file.before.is_none()) {
            file.before = moved.remove(&file.path);
        }
    }
    Ok(files)
}

/// The files of the current folder that were in another place, with the name for git of the text before.
/// Git only sees a move if it looks at both places, and one of them may not be in the paths of the
/// person, or not even in the current folder. So this looks at the whole repository.
pub fn moved_files(commit: &str, options: &[&str]) -> Result<HashMap<String, String>, String> {
    let find_moved = ["-c", "diff.relative=false", "diff", "--name-status", "-z", "--find-renames", "--diff-filter=R"];
    let output = text(git(&[&find_moved, options, &[commit]].concat(), &[])?)?;
    let folder = current_folder()?;
    // Three fields for each file: the status, the old path and the new one.
    let fields: Vec<_> = output.split_terminator('\0').collect();
    let moved = fields.chunks_exact(3).filter_map(|file| {
        let path = file[2].strip_prefix(&folder)?;
        Some((path.to_string(), format!("{commit}:{}", file[1])))
    });
    Ok(moved.collect())
}

/// The path from the top of the repository, such as `src/`, or nothing at the top.
pub fn current_folder() -> Result<String, String> {
    let folder = text(git(&["rev-parse", "--show-prefix"], &[])?)?;
    Ok(folder.trim_end_matches('\n').to_string())
}

fn new_files(paths: &[String]) -> Result<Vec<ChangedFile>, String> {
    let output = text(git(&["ls-files", "--others", "--exclude-standard", "-z"], paths)?)?;
    let is_copy = |path: &&str| path.split('/').any(|name| name.starts_with(COPY_PREFIX));
    let paths = output.split_terminator('\0').filter(|path| !is_copy(path));
    let file = |path: &str| ChangedFile { path: path.to_string(), before: None, has_conflict: false };
    Ok(paths.map(file).collect())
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
