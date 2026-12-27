//! The command of the formatter.

use crate::answer::{self, Answer::*, NameLimits};
use crate::choice::Judge;
use crate::disk::{Copy, TemporaryFolder};
use crate::lines;
use crate::process::output_with_input;
use crate::program;
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use std::thread;

/// In the command, this is the path of the file.
const PATH_MARK: &str = "{}";
const MOST_ERROR_LINES: usize = 3;
/// With this many bytes, the formatter can take seconds. Then it runs twice at the same time, also if the
/// second result may not be needed.
const LARGE_TEXT: usize = 200_000;

pub struct Formatter {
    program: String,
    arguments: Vec<String>,
    /// It does not read the code from its input: it rewrites a file.
    is_in_place: bool,
    /// It has already read a code from its input and written it with format.
    is_proven: AtomicBool,
}

impl Formatter {
    pub fn new(command: &str, is_in_place: bool) -> Result<Self, String> {
        let mut words = words(command)?.into_iter();
        let program = words.next().ok_or("the command of the formatter is empty")?;
        let mut arguments: Vec<_> = words.collect();
        if is_in_place && !arguments.iter().any(|argument| argument.contains(PATH_MARK)) {
            arguments.push(PATH_MARK.to_string());
        }
        Ok(Formatter { program, arguments, is_in_place, is_proven: AtomicBool::new(false) })
    }

    /// As `format`, for the first time with a file, when the command may not be a formatter at all.
    pub fn format_code(&self, path: &str, code: &[u8]) -> Result<Vec<u8>, String> {
        if !self.is_in_place && !self.is_proven.load(Ordering::Relaxed) {
            self.check_that_it_needs_its_input(path, code)?;
        }
        let formatted = self.format(path, code)?;
        if !self.is_code(path, code, &formatted) {
            let message = first_lines(&formatted);
            return Err(format!("'{}' has to write the code with format, but it wrote: {message}", self.program));
        }
        self.is_proven.store(true, Ordering::Relaxed);
        Ok(formatted)
    }

    /// `black -q {}` would rewrite the whole file of the person, and with `prettier {}`, which reads it
    /// from the disk, no result can be checked. So the command first gets a copy, and an empty input.
    fn check_that_it_needs_its_input(&self, path: &str, code: &[u8]) -> Result<(), String> {
        let folder = TemporaryFolder::new()?;
        let name = Path::new(path).file_name().unwrap_or_default().to_string_lossy();
        folder.write(&name, code)?;
        let copy = folder.path.join(&*name);
        let output = self.run(&copy.to_string_lossy(), &[]);
        if fs::read(&copy).ok().as_deref() != Some(code) {
            return Err(format!("'{}' rewrites files, so it needs --in-place", self.program));
        }
        let is_code = |output: Vec<u8>| answer::has_words(&output) && answer::compare(code, &output) != SomethingElse;
        if output.is_ok_and(is_code) {
            return Err(format!(
                "'{}' has to read the code from its input, but it reads a file. It may have an option for that, \
                 such as --stdin-filepath {PATH_MARK}",
                self.program
            ));
        }
        Ok(())
    }

    /// A formatter can read what it writes, and then it has little to change. A linter or a list of
    /// changes may repeat most of the code, but not as code.
    fn is_code(&self, path: &str, code: &[u8], formatted: &[u8]) -> bool {
        match answer::compare(code, formatted) {
            Code => true,
            SomethingElse => false,
            Doubtful => self.format(path, formatted).is_ok_and(|again| answer::compare(formatted, &again) == Code),
        }
    }

    pub fn format(&self, path: &str, text: &[u8]) -> Result<Vec<u8>, String> {
        let formatted = if self.is_in_place { self.rewrite_copy(path, text)? } else { self.run(path, text)? };
        if formatted.is_empty() && !text.is_empty() {
            let expected = match self.is_in_place {
                true => "write the result in the file, but it left it empty",
                false => {
                    "read the code and write the result, but it wrote nothing. If it rewrites files, use --in-place"
                }
            };
            return Err(format!("'{}' has to {expected}", self.program));
        }
        Ok(with_line_endings_of(text, formatted))
    }

    /// The copy is in the folder of the file, where the formatter finds the same configuration.
    fn rewrite_copy(&self, path: &str, text: &[u8]) -> Result<Vec<u8>, String> {
        let copy = Copy::next_to(path);
        copy.write(text)?;
        let copy_path = copy.path.to_string_lossy();
        self.run(&copy_path, &[]).map_err(|message| message.replace(&*copy_path, path))?;
        fs::read(&copy.path).map_err(|error| format!("cannot read what '{}' wrote: {error}", self.program))
    }

    /// What the formatter writes to its output.
    fn run(&self, path: &str, input: &[u8]) -> Result<Vec<u8>, String> {
        let mut command = Command::new(program::find(&self.program));
        command.args(self.arguments.iter().map(|argument| argument.replace(PATH_MARK, path)));
        let output = output_with_input(&mut command, input)
            .map_err(|error| format!("cannot run '{}': {error}", self.program))?;
        if !output.status.success() {
            let message = if output.stderr.is_empty() { &output.stdout } else { &output.stderr };
            return Err(format!("'{}' failed: {}", self.program, first_lines(message)));
        }
        Ok(output.stdout)
    }
}

fn first_lines(message: &[u8]) -> String {
    let message = String::from_utf8_lossy(message);
    let lines: Vec<_> = message.lines().filter(|line| !line.trim().is_empty()).take(MOST_ERROR_LINES).collect();
    lines.join("\n  ")
}

/// Some formatters write `\n` always, and others repeat the ending of the first line. In a file with
/// both, the lines get the most common one.
fn with_line_endings_of(original: &[u8], formatted: Vec<u8>) -> Vec<u8> {
    let has_both = lines::uses_crlf(original) && !lines::uses_mostly_crlf(original);
    match (lines::uses_mostly_crlf(original), lines::uses_crlf(&formatted)) {
        (true, false) => lines::to_crlf(&formatted),
        (false, true) if has_both => lines::to_lf(&formatted),
        _ => formatted,
    }
}

/// Separates a command into words. Quotes keep spaces; there are no variables and no other marks.
fn words(command: &str) -> Result<Vec<String>, String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quote = None;
    for character in command.chars() {
        match quote {
            Some(open) if character == open => quote = None,
            Some(_) => word.get_or_insert_default().push(character),
            None if character == '\'' || character == '"' => {
                quote = Some(character);
                word.get_or_insert_default();
            }
            None if character.is_whitespace() => words.extend(word.take()),
            None => word.get_or_insert_default().push(character),
        }
    }
    if quote.is_some() {
        return Err(format!("a quote is not closed in the command: {command}"));
    }
    words.extend(word);
    Ok(words)
}

/// Two texts are the same code if the formatter turns them into the same text, and no name is there more
/// or fewer times.
pub struct SameFormat<'a> {
    formatter: &'a Formatter,
    path: &'a str,
    formatted: &'a [u8],
    names: NameLimits,
    /// What the formatter makes of its own result. It is only asked for when it is needed.
    formatted_twice: OnceLock<Vec<u8>>,
    /// The texts that become the second result, and not the first one.
    like_second: HashSet<Vec<u8>>,
}

impl<'a> SameFormat<'a> {
    pub fn new(formatter: &'a Formatter, path: &'a str, code: &[u8], formatted: &'a [u8]) -> Self {
        let names = NameLimits::between(code, formatted);
        SameFormat { formatter, path, formatted, names, formatted_twice: OnceLock::new(), like_second: HashSet::new() }
    }

    /// What the formatter makes now of a text that was the same code, if that is not the first result.
    pub fn second_result_for(self, text: &[u8]) -> Option<Vec<u8>> {
        self.formatted_twice.into_inner().filter(|_| self.like_second.contains(text))
    }

    fn formatted_twice(&self) -> &[u8] {
        let format = || self.formatter.format(self.path, self.formatted).unwrap_or_default();
        self.formatted_twice.get_or_init(format)
    }
}

impl Judge for SameFormat<'_> {
    fn is_same_code(&mut self, text: &[u8]) -> bool {
        if !self.names.allow(text) {
            return false;
        }
        let result = thread::scope(|scope| {
            if text.len() >= LARGE_TEXT {
                scope.spawn(|| self.formatted_twice());
            }
            self.formatter.format(self.path, text)
        });
        // Broken code makes the formatter fail.
        let Ok(result) = result else { return false };
        if result == self.formatted {
            return true;
        }
        let is_like_second = result == self.formatted_twice();
        if is_like_second {
            self.like_second.insert(text.to_vec());
        }
        is_like_second
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_keep_the_spaces_of_a_word() {
        let expected = ["clang-format", "--style={IndentWidth: 4}", "-"];
        assert_eq!(words("clang-format '--style={IndentWidth: 4}'  -").unwrap(), expected);
        assert_eq!(words("a --style=\"b c\" ''").unwrap(), ["a", "--style=b c", ""]);
    }

    #[test]
    fn a_quote_without_end_is_an_error() {
        assert!(words("black 'a").is_err());
    }

    #[test]
    fn the_line_endings_of_the_file_stay() {
        assert_eq!(with_line_endings_of(b"a\r\nb", b"a\nb\n".to_vec()), b"a\r\nb\r\n");
        assert_eq!(with_line_endings_of(b"a\nb", b"a\nb\n".to_vec()), b"a\nb\n");
    }

    #[test]
    fn with_two_line_endings_the_most_common_one_wins() {
        assert_eq!(with_line_endings_of(b"a\nb\r\nc\n", b"a\nb\nc\n".to_vec()), b"a\nb\nc\n");
        assert_eq!(with_line_endings_of(b"a\r\nb\nc\n", b"a\r\nb\r\nc\r\n".to_vec()), b"a\nb\nc\n");
        assert_eq!(with_line_endings_of(b"a\nb\r\nc\r\n", b"a\nb\nc\n".to_vec()), b"a\r\nb\r\nc\r\n");
    }
}
