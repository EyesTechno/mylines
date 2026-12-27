//! What changed, according to git.

use crate::disk::{TemporaryFolder, COPY_PREFIX};
use crate::lines;
use crate::process::output_with_input;
use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::Path;
use std::process::{Command, Output, Stdio};

/// The status that git gives to a file that was not in the last commit.
pub const NEW: &str = "A";
/// Git only sees a move if it looks at both places, and one of them may not be in the paths of the
/// person, or not even in the current folder. So this looks at the whole repository.
const FIND_MOVED: [&str; 7] =
    ["-c", "diff.relative=false", "diff", "--name-status", "-z", "--find-renames", "--diff-filter=R"];
/// What git knows about the next commit, in its folder.
const INDEX: &str = "index";
const INDEX_VARIABLE: &str = "GIT_INDEX_FILE";

/// A file with changes.
pub struct ChangedFile {
    pub path: String,
    /// The name for git of the text before, or `None` for a new file.
    before: Option<String>,
    pub has_conflict: bool,
}

/// The text that a file had before the changes of the person.
#[derive(Default)]
pub struct TextBefore {
    pub text: Vec<u8>,
    /// The file may have `\r\n` or `\n` in any line, and for git that is not a change. Then the text
    /// has `\n`.
    pub has_any_line_ending: bool,
}

impl ChangedFile {
    pub fn text_before(&self, current: &[u8]) -> Result<TextBefore, String> {
        let Some(name) = &self.before else {
            return Ok(TextBefore::default());
        };
        let text = git(&["cat-file", "--filters", name], &[])?;
        let is_given_crlf = lines::uses_crlf(&text);
        if !is_given_crlf && !lines::uses_crlf(current) {
            return Ok(TextBefore { text, has_any_line_ending: false });
        }
        let has_crlf_in_commit = lines::uses_crlf(&git(&["cat-file", "blob", name], &[])?);
        let has_any_line_ending = !has_crlf_in_commit && (is_given_crlf || removes_crlf(&self.path)?);
        let text = if has_any_line_ending { lines::to_lf(&text) } else { text };
        Ok(TextBefore { text, has_any_line_ending })
    }
}

/// If git changes `\r\n` to `\n` in this file, because of `core.autocrlf` or of `.gitattributes`.
fn removes_crlf(path: &str) -> Result<bool, String> {
    let as_this_file = format!("--path={path}");
    let converted = git_with_input(&["hash-object", "--stdin", &as_this_file], b"a\r\n")?;
    Ok(converted == git_with_input(&["hash-object", "--stdin"], b"a\n")?)
}

/// The files of the current folder that changed since a commit. With `since`, also what the commits
/// of this branch changed, but not what changed in the other branch meanwhile.
pub fn changed_files(since: Option<&str>, paths: &[String]) -> Result<Vec<ChangedFile>, String> {
    let commit = first_commit(since)?;
    let mut files = tracked_files(&commit, paths)?;
    for path in with_conflicts(paths)?.split_terminator('\0') {
        files.iter_mut().filter(|file| file.path == path).for_each(|file| file.has_conflict = true);
    }
    files.extend(new_files(paths)?);
    if files.iter().any(|file| file.before.is_none()) {
        let mut moved = moved_files_in_folder(&commit, &files)?;
        for file in files.iter_mut().filter(|file| file.before.is_none()) {
            file.before = moved.remove(&file.path);
        }
    }
    Ok(files)
}

fn with_conflicts(paths: &[String]) -> Result<String, String> {
    git(&["diff", "--name-only", "-z", "--relative", "--diff-filter=U"], paths).map(names)
}

/// Until the commit of a merge, the lines of the other branch look like changes of the person.
pub fn is_merging() -> bool {
    git(&["rev-parse", "--verify", "--quiet", "MERGE_HEAD"], &[]).is_ok()
}

/// Without `git mv` or `git add`, git shows a file that moved as a deleted one and another that it does
/// not know. So it gets the new names in a copy of its index, and the real one does not change.
fn moved_files_in_folder(commit: &str, files: &[ChangedFile]) -> Result<HashMap<String, String>, String> {
    let find_missing = ["-c", "diff.relative=false", "diff", "--name-only", "--no-renames", "--diff-filter=D", commit];
    if git(&find_missing, &[])?.is_empty() {
        return Ok(HashMap::new());
    }
    let new_names = files.iter().filter(|file| file.before.is_none()).map(|file| file.path.as_str());
    let index = index_with(new_names.collect())?;
    let mut command = Command::new("git");
    command.args(FIND_MOVED).arg(commit).env(INDEX_VARIABLE, index.path.join(INDEX));
    moved_files(commit, result(command.output())?)
}

fn index_with(new_names: Vec<&str>) -> Result<TemporaryFolder, String> {
    let folder = TemporaryFolder::new()?;
    let index = text(git(&["rev-parse", "--git-path", INDEX], &[])?)?;
    let copy = folder.path.join(INDEX);
    fs::copy(index.trim_end_matches('\n'), &copy).map_err(|error| format!("cannot copy the index of git: {error}"))?;
    let add_names = ["--literal-pathspecs", "add", "--intent-to-add", "--pathspec-from-file=-", "--pathspec-file-nul"];
    let mut command = Command::new("git");
    command.args(add_names).env(INDEX_VARIABLE, &copy);
    // If git cannot read one of the files, it only sees fewer moves.
    let _ = output_with_input(&mut command, new_names.join("\0").as_bytes());
    Ok(folder)
}

/// A file that may have changes that are not saved. `None` if git ignores it.
pub fn file_in_editor(since: Option<&str>, path: &str) -> Result<Option<ChangedFile>, String> {
    let name = format!("{}:./{path}", first_commit(since)?);
    let only_this = [format!(":(literal){path}")];
    let is_in_commit = git(&["cat-file", "-e", &name], &[]).is_ok();
    if is_in_commit || !Path::new(path).exists() {
        let has_conflict = !with_conflicts(&only_this)?.is_empty();
        return Ok(Some(ChangedFile { path: path.to_string(), before: is_in_commit.then_some(name), has_conflict }));
    }
    Ok(changed_files(since, &only_this)?.pop())
}

/// The changes of the person start after this one.
fn first_commit(since: Option<&str>) -> Result<String, String> {
    match since {
        Some(reference) => common_commit(reference),
        None => last_commit(),
    }
}

fn common_commit(reference: &str) -> Result<String, String> {
    git(&["rev-parse", "--show-toplevel"], &[])?;
    let as_commit = format!("{reference}^{{commit}}");
    git(&["rev-parse", "--verify", "--quiet", &as_commit], &[])
        .map_err(|_| format!("git has no branch or commit '{reference}' here. In CI, was it downloaded?"))?;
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
    let output = names(git(&options, paths)?);
    let mut fields = output.split_terminator('\0');
    let mut files = Vec::new();
    while let (Some(status), Some(old_path)) = (fields.next(), fields.next()) {
        let has_new_path = status.starts_with(['R', 'C']);
        let path = if has_new_path { fields.next().unwrap_or(old_path) } else { old_path };
        let before = (status != NEW).then(|| format!("{commit}:./{old_path}"));
        files.push(ChangedFile { path: path.to_string(), before, has_conflict: false });
    }
    Ok(files)
}

pub fn moved_files_in_index(commit: &str) -> Result<HashMap<String, String>, String> {
    moved_files(commit, git(&[&FIND_MOVED[..], &["--cached", commit]].concat(), &[])?)
}

/// The files of the current folder that were in another place, with the name for git of the text before.
fn moved_files(commit: &str, output: Vec<u8>) -> Result<HashMap<String, String>, String> {
    let output = names(output);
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
    let output = names(git(&["ls-files", "--others", "--exclude-standard", "-z"], paths)?);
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
    String::from_utf8(output).map_err(|_| "what git says is not UTF-8".to_string())
}

/// A list of files. One strange name must not stop the others, so it gets a mark in place of what is
/// not UTF-8.
pub fn names(output: Vec<u8>) -> String {
    String::from_utf8_lossy(&output).into_owned()
}

pub fn is_strange_name(path: &str) -> bool {
    path.contains(char::REPLACEMENT_CHARACTER)
}
