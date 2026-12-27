use std::io::{self, Write};
use std::ops::Range;
use std::process::ExitCode;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::{fs, thread};

mod choice;
mod edits;
mod formatter;
mod git;
mod indent;
mod lines;
mod options;

use choice::Outcome;
use formatter::{Formatter, SameFormat};
use git::ChangedFile;
use options::{Action, Options, HELP};

const VERSION: &str = concat!("mylines ", env!("CARGO_PKG_VERSION"), "\n");
const NEEDS_FORMAT: u8 = 1;
const FAILURE: u8 = 2;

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
    let options = match options::parse(std::env::args().skip(1))? {
        Action::Help => return print(HELP).map(|()| 0),
        Action::Version => return print(VERSION).map(|()| 0),
        Action::Format(options) => options,
    };
    let formatter = Formatter::new(&options.formatter)?;
    let files = git::changed_files(options.since.as_deref(), &options.paths)?;
    let results = in_parallel(&files, |file| format_file(file, &formatter, options.check));
    report(&files, results, &options)
}

/// One result for each file, in the same order.
fn in_parallel<T: Send>(files: &[ChangedFile], work: impl Fn(&ChangedFile) -> T + Sync) -> Vec<T> {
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

/// `None` if there is nothing to look at, such as a link, a submodule or a picture.
fn format_file(file: &ChangedFile, formatter: &Formatter, check: bool) -> Result<Option<Outcome>, String> {
    if !fs::symlink_metadata(&file.path).is_ok_and(|metadata| metadata.is_file()) {
        return Ok(None);
    }
    let current = fs::read(&file.path).map_err(|error| error.to_string())?;
    if current == file.base || current.contains(&0) {
        return Ok(None);
    }
    let formatted = formatter.format(&file.path, &current)?;
    let mut judge = SameFormat { formatter, path: &file.path, formatted: &formatted, formatted_twice: None };
    let outcome = choice::format_touched(&file.base, &current, &formatted, &mut judge);
    if !check && outcome.text != current {
        fs::write(&file.path, &outcome.text).map_err(|error| error.to_string())?;
    }
    Ok(Some(outcome))
}

/// One file that fails does not stop the others.
fn report(
    files: &[ChangedFile],
    results: Vec<Result<Option<Outcome>, String>>,
    options: &Options,
) -> Result<u8, String> {
    let mut code = 0;
    for (file, result) in files.iter().zip(results) {
        match result {
            Err(message) => {
                eprintln!("mylines: {}: {message}", file.path);
                code = FAILURE;
            }
            Ok(None) => {}
            Ok(Some(outcome)) => {
                if !outcome.changed.is_empty() {
                    print(&format!("{}:{}\n", file.path, line_numbers(&outcome.changed)))?;
                    code = if options.check { code.max(NEEDS_FORMAT) } else { code };
                }
                if !outcome.left.is_empty() {
                    let left = line_numbers(&outcome.left);
                    eprintln!("mylines: {}:{left} not formatted, because too many other lines would change", file.path);
                }
            }
        }
    }
    Ok(code)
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
fn print(text: &str) -> Result<(), String> {
    let mut output = io::stdout();
    match output.write_all(text.as_bytes()).and_then(|()| output.flush()) {
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => std::process::exit(0),
        written => written.map_err(|error| error.to_string()),
    }
}
