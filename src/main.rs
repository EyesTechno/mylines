use std::io::{self, Write};
use std::ops::Range;
use std::process::ExitCode;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::thread;

mod answer;
mod choice;
mod disk;
mod editor;
mod edits;
mod formatter;
mod git;
mod indent;
mod lines;
mod merge;
mod options;
mod paths;
mod process;
mod program;
mod staged;
mod touched;

use choice::{Outcome, MOST_EXTRA_LINES};
use disk::Replacement;
use formatter::{Formatter, SameFormat};
use git::{ChangedFile, TextBefore};
use options::{Action, Options, HELP};
use touched::{Before, Differ};

/// What all the files need.
pub struct Tools {
    pub formatter: Formatter,
    differ: Differ,
}

/// What happened with a file.
pub enum Finished {
    /// There was nothing to look at, such as in a link, a submodule or a picture.
    Nothing,
    Formatted(Outcome),
    /// The reason why the file stays as it is, which is not a failure.
    LeftAlone(String),
}

pub struct FileResult {
    pub path: String,
    pub finished: Result<Finished, String>,
}

const VERSION: &str = concat!("mylines ", env!("CARGO_PKG_VERSION"), "\n");
const NEEDS_FORMAT: u8 = 1;
const FAILURE: u8 = 2;
/// A formatter that still changes its result after these times may never stop.
const MOST_RESULTS: usize = 3;
/// `pre-commit run --from-ref` gives the files of some commits, which have no changes since the last one.
const PRE_COMMIT_START_VARIABLE: &str = "PRE_COMMIT_FROM_REF";
/// A reason to leave a file alone.
pub const STRANGE_NAME: &str = "its name is not UTF-8";
/// Another one, because some formatters would take the marks of git for text.
pub const CONFLICT: &str = "it has a conflict";

fn main() -> ExitCode {
    match run() {
        Ok(code) => ExitCode::from(code),
        Err(message) => {
            eprintln!("mylines: {message}");
            ExitCode::from(FAILURE)
        }
    }
}

fn run() -> Result<u8, String> {
    let arguments: Result<Vec<_>, _> = std::env::args_os().skip(1).map(|argument| argument.into_string()).collect();
    let arguments = arguments.map_err(|argument| format!("'{}' is not UTF-8", argument.to_string_lossy()))?;
    let options = match options::parse(arguments.into_iter())? {
        Action::Help => return print(HELP).map(|()| 0),
        Action::Version => return print(VERSION).map(|()| 0),
        Action::Format(options) => options,
    };
    paths::check(&options.paths)?;
    let tools =
        Tools { formatter: Formatter::new(&options.formatter, options.is_in_place)?, differ: Differ::default() };
    if let Some(path) = &options.path_in_editor {
        return editor::format(path, &tools, &options).map(|()| 0);
    }
    if git::is_merging() {
        eprintln!(
            "mylines: nothing formatted, because this is a merge, and the lines of the other branch are not yours"
        );
        return Ok(0);
    }
    let results = match options.staged {
        true => staged::format(&tools, &options)?,
        false => format_in_folder(&tools, &options)?,
    };
    report(&results, options.check)
}

fn format_in_folder(tools: &Tools, options: &Options) -> Result<Vec<FileResult>, String> {
    let since = options.since.clone().or_else(|| std::env::var(PRE_COMMIT_START_VARIABLE).ok());
    let files = git::changed_files(since.as_deref(), &options.paths)?;
    let finished = in_parallel(&files, |file| format_file(file, tools, options.check));
    let results = files.into_iter().zip(finished);
    Ok(results.map(|(file, finished)| FileResult { path: file.path, finished }).collect())
}

/// One result for each file, in the same order.
pub fn in_parallel<F: Sync, T: Send>(files: &[F], work: impl Fn(&F) -> T + Sync) -> Vec<T> {
    let next = AtomicUsize::new(0);
    let results = Mutex::new(Vec::new());
    let threads = thread::available_parallelism().map_or(1, |count| count.get()).min(files.len());
    thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| loop {
                let index = next.fetch_add(1, Ordering::Relaxed);
                let Some(file) = files.get(index) else { break };
                let result = work(file);
                results.lock().unwrap().push((index, result));
            });
        }
    });
    let mut results = results.into_inner().unwrap();
    results.sort_by_key(|(index, _)| *index);
    results.into_iter().map(|(_, result)| result).collect()
}

fn format_file(file: &ChangedFile, tools: &Tools, check: bool) -> Result<Finished, String> {
    if file.has_conflict {
        return Ok(Finished::LeftAlone(CONFLICT.to_string()));
    }
    if git::is_strange_name(&file.path) {
        return Ok(Finished::LeftAlone(STRANGE_NAME.to_string()));
    }
    let Some(current) = disk::read(&file.path)? else {
        return Ok(Finished::Nothing);
    };
    let Some(outcome) = format_text(&file.path, &file.text_before(&current)?, &current, tools)? else {
        return Ok(Finished::Nothing);
    };
    if !check && outcome.text != current {
        Replacement::prepare(&file.path, current, &outcome.text)?.finish()?;
    }
    Ok(Finished::Formatted(outcome))
}

/// `None` if the text is the same as before, or if it is not a text.
pub fn format_text(path: &str, before: &TextBefore, current: &[u8], tools: &Tools) -> Result<Option<Outcome>, String> {
    let before = Before::new(before, &tools.differ);
    if before.is_same(current) || current.contains(&0) {
        return Ok(None);
    }
    let formatter = &tools.formatter;
    let mut formatted = formatter.format_code(path, current)?;
    let mut outcome = Outcome::unchanged(current);
    // Some formatters change their own result, and then a second run of the program would find more to do.
    for _ in 0..MOST_RESULTS {
        let mut judge = SameFormat::new(formatter, path, &outcome.text, &formatted);
        let next = choice::format_touched(|text| before.touched_lines(text), &outcome.text, &formatted, &mut judge)?;
        let second_result = judge.second_result_for(&next.text);
        outcome = outcome.followed_by(next, current);
        match second_result {
            Some(result) => formatted = result,
            None => break,
        }
    }
    Ok(Some(outcome))
}

/// One file that fails does not stop the others.
fn report(results: &[FileResult], check: bool) -> Result<u8, String> {
    let mut code = 0;
    for FileResult { path, finished } in results {
        match finished {
            Err(message) => {
                eprintln!("mylines: {path}: {message}");
                code = FAILURE;
            }
            Ok(Finished::Nothing) => {}
            Ok(Finished::LeftAlone(reason)) => eprintln!("mylines: {path} not formatted, because {reason}"),
            Ok(Finished::Formatted(outcome)) => {
                if !outcome.changed.is_empty() {
                    print(format!("{path}:{}\n", line_numbers(&outcome.changed)))?;
                    code = if check { code.max(NEEDS_FORMAT) } else { code };
                }
                say_what_is_left(path, outcome);
            }
        }
    }
    Ok(code)
}

pub fn say_what_is_left(path: &str, outcome: &Outcome) {
    if !outcome.left.is_empty() {
        let left = line_numbers(&outcome.left);
        eprintln!(
            "mylines: {path}:{left} not formatted, because more than {MOST_EXTRA_LINES} lines that are not yours \
             would change with it. To accept that, run the formatter on the whole file"
        );
    }
}

/// `3,8-10` for people, who count from 1.
fn line_numbers(ranges: &[Range<usize>]) -> String {
    let mut joined: Vec<Range<usize>> = Vec::new();
    for range in ranges {
        match joined.last_mut() {
            Some(last) if last.end >= range.start => last.end = last.end.max(range.end),
            _ => joined.push(range.clone()),
        }
    }
    let name = |range: &Range<usize>| match range.len() {
        0 | 1 => format!("{}", range.start + 1),
        _ => format!("{}-{}", range.start + 1, range.end),
    };
    joined.iter().map(name).collect::<Vec<_>>().join(",")
}

/// `mylines ... | head -1` closes the pipe early, and that is not a failure.
pub fn print(text: impl AsRef<[u8]>) -> Result<(), String> {
    let mut output = io::stdout();
    match output.write_all(text.as_ref()).and_then(|()| output.flush()) {
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => std::process::exit(0),
        written => written.map_err(|error| error.to_string()),
    }
}
