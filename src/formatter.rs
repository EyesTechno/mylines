//! The command of the formatter: it reads the code and writes it with format.

use crate::choice::Judge;
use std::io::Write;
use std::process::{Command, Stdio};
use std::thread;

/// In the command, this is the path of the file.
const PATH_MARK: &str = "{}";
const MOST_ERROR_LINES: usize = 3;

pub struct Formatter {
    program: String,
    arguments: Vec<String>,
}

impl Formatter {
    pub fn new(command: &str) -> Result<Self, String> {
        let mut words = words(command)?.into_iter();
        let program = words.next().ok_or("the command of the formatter is empty")?;
        Ok(Formatter { program, arguments: words.collect() })
    }

    pub fn format(&self, path: &str, text: &[u8]) -> Result<Vec<u8>, String> {
        let mut child = Command::new(&self.program)
            .args(self.arguments.iter().map(|argument| argument.replace(PATH_MARK, path)))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| format!("cannot run '{}': {error}", self.program))?;
        let mut input = child.stdin.take().expect("the input is a pipe");
        let output = thread::scope(|scope| {
            // From another thread, because the formatter may write before it has read everything. It
            // may also end without reading: then its own message says why.
            scope.spawn(move || input.write_all(text));
            child.wait_with_output()
        });
        let output = output.map_err(|error| error.to_string())?;
        if !output.status.success() {
            return Err(format!("'{}' failed: {}", self.program, first_lines(&output.stderr)));
        }
        if output.stdout.is_empty() && !text.is_empty() {
            return Err(format!("'{}' has to read the code and write the result, but it wrote nothing", self.program));
        }
        Ok(with_line_endings_of(text, output.stdout))
    }
}

fn first_lines(message: &[u8]) -> String {
    let message = String::from_utf8_lossy(message);
    let lines: Vec<_> = message.lines().filter(|line| !line.trim().is_empty()).take(MOST_ERROR_LINES).collect();
    lines.join("\n  ")
}

/// Some formatters write `\n` always. In a file with `\r\n`, that would change every line.
fn with_line_endings_of(original: &[u8], formatted: Vec<u8>) -> Vec<u8> {
    let uses_crlf = |text: &[u8]| text.windows(2).any(|pair| pair == b"\r\n");
    if !uses_crlf(original) || uses_crlf(&formatted) {
        return formatted;
    }
    formatted.split_inclusive(|&byte| byte == b'\n').fold(Vec::new(), |mut text, line| {
        match line.strip_suffix(b"\n") {
            Some(line) => text.extend([line, b"\r\n"].concat()),
            None => text.extend(line),
        }
        text
    })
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

/// Two texts are the same code if the formatter turns them into the same text.
pub struct SameFormat<'a> {
    pub formatter: &'a Formatter,
    pub path: &'a str,
    pub formatted: &'a [u8],
    /// What the formatter makes of its own result. It is only asked for when it is needed.
    pub formatted_twice: Option<Vec<u8>>,
}

impl SameFormat<'_> {
    fn formatted_twice(&mut self) -> &[u8] {
        let (formatter, path, formatted) = (self.formatter, self.path, self.formatted);
        self.formatted_twice.get_or_insert_with(|| formatter.format(path, formatted).unwrap_or_default())
    }
}

impl Judge for SameFormat<'_> {
    fn is_same_code(&mut self, text: &[u8]) -> bool {
        // Broken code makes the formatter fail.
        let Ok(result) = self.formatter.format(self.path, text) else {
            return false;
        };
        result == self.formatted || result == self.formatted_twice()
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
}
