//! `--staged`: the lines of the next commit. Their format goes to what is staged and to the file in
//! the folder, which may have more changes. Nothing else is staged, and no other change is touched.

use crate::choice::{Judge, Outcome};
use crate::disk::{self, Replacement};
use crate::formatter::{Formatter, SameFormat};
use crate::git::{self, current_folder, git, git_with_input, last_commit, moved_files_in_index, text, TextBefore, NEW};
use crate::options::Options;
use crate::{format_text, in_parallel, merge, FileResult, Finished, Tools, STRANGE_NAME};
use std::path::Path;

const FILE_MODES: [&str; 2] = ["100644", "100755"];
const MOVED: &str = "R";
const UNRESOLVED: &str = "U";
/// With one of these attributes, the text in the commit is not the one in the folder.
const CONVERSIONS: [&str; 3] = ["filter", "ident", "working-tree-encoding"];
const NO_CONVERSION: [&str; 2] = ["unspecified", "unset"];

/// pre-commit hides the changes that are not staged, and gives them back when the hooks end. If the
/// staged text is another one by then, it cannot, and the person finds their work missing.
const PRE_COMMIT_VARIABLE: &str = "PRE_COMMIT";
const LEFTHOOK_CHANGES: &str = "info/lefthook-unstaged.patch";

/// A file whose text in the next commit is not the one of the last commit.
#[derive(PartialEq)]
struct StagedFile {
    path: String,
    mode: String,
    status: String,
    /// The names that git gives to the text before and after.
    old_blob: String,
    blob: String,
}

/// What happened with a file, and what is still to be written.
struct Plan {
    finished: Finished,
    rewrite: Option<Rewrite>,
}

struct Rewrite {
    /// The name that git gave to the staged text with format.
    blob: String,
    in_folder_before: Vec<u8>,
    in_folder: Vec<u8>,
}

/// A file that only waits for the others.
struct Ready {
    finished: Finished,
    blob: String,
    in_folder: Option<Replacement>,
}

pub fn format(tools: &Tools, options: &Options) -> Result<Vec<FileResult>, String> {
    if std::env::var_os(PRE_COMMIT_VARIABLE).is_some() {
        return Err(
            "pre-commit already looks only at what is staged. Remove --staged from its configuration".to_string()
        );
    }
    if let Some(reason) = reason_to_do_nothing(options.check) {
        eprintln!("mylines: nothing formatted, because {reason}");
        return Ok(Vec::new());
    }
    let files = staged_files(&options.paths)?;
    let conversions = conversions(&files)?;
    let files_and_conversions: Vec<_> = files.iter().zip(conversions).collect();
    let plans = in_parallel(&files_and_conversions, |(file, conversion)| match conversion {
        Some(name) => Ok(left_alone(&format!("git changes its text with '{name}'"))),
        None => plan(file, tools, options.check),
    });
    // Everything is ready before the first change, so an error until here leaves all as it was.
    save(files, plans, &options.paths)
}

/// Three kinds of commit where the format would do harm.
fn reason_to_do_nothing(check: bool) -> Option<&'static str> {
    if git(&["rev-parse", "--verify", "--quiet", "MERGE_HEAD"], &[]).is_ok() {
        return Some("this is a merge, and the lines of the other branch are not yours");
    }
    if check {
        return None;
    }
    // While its hooks are running, lefthook keeps there the changes that are not staged. If the format
    // moves some lines, it puts them back in another place.
    if is_in_git_folder(LEFTHOOK_CHANGES) {
        return Some("lefthook has hidden the changes that are not staged");
    }
    // For `git commit PATH`, git makes the commit from a temporary index. The real one would keep the
    // text without format, and the next commit would undo it.
    let index = std::env::var_os("GIT_INDEX_FILE").unwrap_or_default();
    let is_temporary =
        Path::new(&index).file_name().is_some_and(|name| name.to_string_lossy().starts_with("next-index-"));
    is_temporary.then_some("'git commit' has paths. Use 'git add' for them and 'git commit' alone")
}

fn is_in_git_folder(name: &str) -> bool {
    let path = git(&["rev-parse", "--git-path", name], &[]).and_then(text);
    path.is_ok_and(|path| Path::new(path.trim_end_matches('\n')).exists())
}

fn staged_files(paths: &[String]) -> Result<Vec<StagedFile>, String> {
    let commit = last_commit()?;
    let options = ["diff", "--cached", "--raw", "-z", "--no-abbrev", "--find-renames", "--relative", "--diff-filter=d"];
    let output = git::names(git(&[&options[..], &[&commit]].concat(), paths)?);
    let mut fields = output.split_terminator('\0');
    let mut files = Vec::new();
    while let (Some(details), Some(old_path)) = (fields.next(), fields.next()) {
        // For example `:100644 100755 <old blob> <blob> M`.
        let details: Vec<_> = details.split(' ').collect();
        let &[_, mode, old_blob, blob, status] = details.as_slice() else {
            return Err(format!("cannot understand what git says about '{old_path}'"));
        };
        let has_new_path = status.starts_with(['R', 'C']);
        let path = if has_new_path { fields.next().unwrap_or(old_path) } else { old_path };
        if status == UNRESOLVED || FILE_MODES.contains(&mode) {
            let [path, mode, status, old_blob, blob] = [path, mode, status, old_blob, blob].map(str::to_string);
            files.push(StagedFile { path, mode, status, old_blob, blob });
        }
    }
    if files.iter().any(|file| file.status == NEW) {
        let mut moved = moved_files_in_index(&commit)?;
        for file in files.iter_mut().filter(|file| file.status == NEW) {
            if let Some(old_blob) = moved.remove(&file.path) {
                file.status = MOVED.to_string();
                file.old_blob = old_blob;
            }
        }
    }
    Ok(files)
}

/// For each file, the attribute of git that changes its text, such as the filter of Git LFS.
fn conversions(files: &[StagedFile]) -> Result<Vec<Option<String>>, String> {
    if files.is_empty() {
        return Ok(Vec::new());
    }
    let paths: String = files.iter().map(|file| format!("{}\0", file.path)).collect();
    let output =
        text(git_with_input(&[&["check-attr", "-z", "--stdin"], &CONVERSIONS[..]].concat(), paths.as_bytes())?)?;
    // Three fields for each attribute: the path, its name and its value.
    let fields: Vec<_> = output.split_terminator('\0').collect();
    let conversion = |attributes: &[&str]| {
        let active = attributes.chunks(3).find(|attribute| !NO_CONVERSION.contains(&attribute[2]))?;
        Some(format!("{}={}", active[1], active[2]))
    };
    Ok(fields.chunks(3 * CONVERSIONS.len()).map(conversion).collect())
}

fn plan(file: &StagedFile, tools: &Tools, check: bool) -> Result<Plan, String> {
    if file.status == UNRESOLVED {
        return Ok(left_alone("it has a conflict"));
    }
    if git::is_strange_name(&file.path) {
        return Ok(left_alone(STRANGE_NAME));
    }
    let text_before = if file.status == NEW { Vec::new() } else { content(&file.old_blob)? };
    let before = TextBefore { text: text_before, has_any_line_ending: false };
    let staged = content(&file.blob)?;
    let Some(outcome) = format_text(&file.path, &before, &staged, tools)? else {
        return Ok(Plan { finished: Finished::Nothing, rewrite: None });
    };
    if check || outcome.text == staged {
        return Ok(Plan { finished: Finished::Formatted(outcome), rewrite: None });
    }
    let Some(in_folder_before) = disk::read(&file.path)? else {
        return Ok(left_alone("in the folder it is missing, or it is a link"));
    };
    match with_same_edits(&file.path, &staged, &outcome, &in_folder_before, &tools.formatter) {
        Err(reason) => Ok(left_alone(reason)),
        Ok(in_folder) => {
            let blob = store(&outcome.text)?;
            let rewrite = Rewrite { blob, in_folder_before, in_folder };
            Ok(Plan { finished: Finished::Formatted(outcome), rewrite: Some(rewrite) })
        }
    }
}

fn left_alone(reason: &str) -> Plan {
    Plan { finished: Finished::LeftAlone(reason.to_string()), rewrite: None }
}

fn content(blob: &str) -> Result<Vec<u8>, String> {
    git(&["cat-file", "blob", blob], &[])
}

/// Git keeps the text, but nothing uses it until it is staged.
fn store(content: &[u8]) -> Result<String, String> {
    let blob = text(git_with_input(&["hash-object", "-w", "--stdin"], content)?)?;
    Ok(blob.trim().to_string())
}

/// The file of the folder with the format of the staged text, or why that is not surely safe.
fn with_same_edits(
    path: &str,
    staged: &[u8],
    outcome: &Outcome,
    in_folder: &[u8],
    formatter: &Formatter,
) -> Result<Vec<u8>, &'static str> {
    let merged = merge::repeat_edits(staged, &outcome.text, in_folder)
        .ok_or("the lines that need format have more changes, which are not staged")?;
    if merged.has_other_changes {
        let formatted = formatter
            .format(path, in_folder)
            .map_err(|_| "the formatter does not understand it with the changes that are not staged")?;
        let mut judge = SameFormat { formatter, path, formatted: &formatted, formatted_twice: None };
        if !judge.is_same_code(&merged.text) {
            return Err("with the changes that are not staged, the format would change the code");
        }
    }
    Ok(merged.text)
}

/// First what is staged, in one step for all the files, and then the folder. If something stops the
/// program between the two, the files of the folder are still as the person left them.
fn save(files: Vec<StagedFile>, plans: Vec<Result<Plan, String>>, paths: &[String]) -> Result<Vec<FileResult>, String> {
    let has_rewrite = |plan: &Result<Plan, String>| plan.as_ref().is_ok_and(|plan| plan.rewrite.is_some());
    let has_changes = plans.iter().any(has_rewrite);
    if has_changes && staged_files(paths)? != files {
        return Err("other changes were staged while the formatter was running, so all stays as it is".to_string());
    }
    let ready: Vec<_> = files.iter().zip(plans).map(|(file, plan)| prepare(&file.path, plan?)).collect();
    if has_changes {
        stage(&files, &ready)?;
    }
    let results = files.into_iter().zip(ready).map(|(file, ready)| {
        let finished = ready.and_then(save_in_folder);
        FileResult { path: file.path, finished }
    });
    Ok(results.collect())
}

fn prepare(path: &str, plan: Plan) -> Result<Ready, String> {
    let Some(rewrite) = plan.rewrite else {
        return Ok(Ready { finished: plan.finished, blob: String::new(), in_folder: None });
    };
    let in_folder = Replacement::prepare(path, rewrite.in_folder_before, &rewrite.in_folder)?;
    Ok(Ready { finished: plan.finished, blob: rewrite.blob, in_folder: Some(in_folder) })
}

/// Only the texts change: a file that is executable is still executable.
fn stage(files: &[StagedFile], ready: &[Result<Ready, String>]) -> Result<(), String> {
    let folder = current_folder()?;
    let mut entries = String::new();
    for (file, ready) in files.iter().zip(ready) {
        if let Ok(Ready { blob, in_folder: Some(_), .. }) = ready {
            entries += &format!("{} {blob}\t{folder}{}\0", file.mode, file.path);
        }
    }
    git_with_input(&["update-index", "-z", "--index-info"], entries.as_bytes()).map(|_| ())
}

fn save_in_folder(ready: Ready) -> Result<Finished, String> {
    if let Some(in_folder) = ready.in_folder {
        let explain = |error| format!("what is staged has format, but the file in the folder does not: {error}");
        in_folder.finish().map_err(explain)?;
    }
    Ok(ready.finished)
}
