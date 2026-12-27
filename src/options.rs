//! The command line.

pub const HELP: &str = "\
Run any code formatter, but only on the lines that you changed.

  mylines \"black -q -\" \"*.py\"
  mylines \"npx prettier --stdin-filepath {}\" src/
  mylines --check --since origin/main \"gofmt\" \"*.go\"
  mylines --in-place \"npx eslint --fix\" \"*.js\"

Usage: mylines [OPTIONS] FORMATTER [PATH...]

FORMATTER is a command that reads the code and writes it with format. {} is the path of the file.
PATH is a file, a folder or a pattern of git. Without it, all the changed files of this folder.

      --in-place     the formatter rewrites a file. It gets a copy, with {} or at the end of the command
      --since REF    also the lines that this branch changed since it left REF, such as origin/main
      --staged       only the staged lines, for a commit hook. The format is staged too, and nothing else is
      --check        change nothing, and exit with 1 if a line of yours needs format
      --stdin-filepath PATH
                     for an editor: read the code of this file, which may not be saved, and write the result
  -h, --help
  -V, --version
";

const SINCE_WITH_VALUE: &str = "--since=";

#[derive(Debug)]
pub enum Action {
    Help,
    Version,
    Format(Options),
}

#[derive(Debug, Default)]
pub struct Options {
    pub formatter: String,
    pub paths: Vec<String>,
    pub since: Option<String>,
    pub is_in_place: bool,
    pub staged: bool,
    pub check: bool,
    pub path_in_editor: Option<String>,
}

pub fn parse(arguments: impl Iterator<Item = String>) -> Result<Action, String> {
    let mut options = Options::default();
    let mut words = Vec::new();
    let mut arguments = arguments;
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--" => words.extend(arguments.by_ref()),
            "-h" | "--help" => return Ok(Action::Help),
            "-V" | "--version" => return Ok(Action::Version),
            "--in-place" => options.is_in_place = true,
            "--staged" => options.staged = true,
            "--check" => options.check = true,
            "--since" => options.since = Some(arguments.next().ok_or("--since needs a branch or a commit")?),
            "--stdin-filepath" => {
                options.path_in_editor = Some(arguments.next().ok_or("--stdin-filepath needs the path of the file")?);
            }
            option if option.starts_with(SINCE_WITH_VALUE) => {
                options.since = Some(option[SINCE_WITH_VALUE.len()..].to_string());
            }
            option if option.starts_with('-') => return Err(unknown_option(option, words.first())),
            _ => words.push(argument),
        }
    }
    if options.staged && options.since.is_some() {
        return Err("--staged and --since do not go together".to_string());
    }
    let mut words = words.into_iter();
    options.formatter = words.next().ok_or("which formatter? For example: mylines \"black -q -\" \"*.py\"")?;
    options.paths = words.collect();
    if options.path_in_editor.is_some() && (options.staged || options.check || !options.paths.is_empty()) {
        return Err("--stdin-filepath is for one file, without --staged, --check or other paths".to_string());
    }
    Ok(Action::Format(options))
}

fn unknown_option(option: &str, formatter: Option<&String>) -> String {
    match formatter {
        Some(formatter) => format!(
            "unknown option '{option}'. If it is for the formatter, the whole command goes in quotes: \
             mylines \"{formatter} {option}\""
        ),
        None => format!("unknown option '{option}'. See mylines --help"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(arguments: &[&str]) -> Result<Options, String> {
        match parse(arguments.iter().map(|argument| argument.to_string()))? {
            Action::Format(options) => Ok(options),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn since_can_have_its_value_after_an_equals_sign() {
        assert_eq!(parsed(&["--since=main", "gofmt"]).unwrap().since.unwrap(), "main");
    }

    #[test]
    fn after_two_dashes_everything_is_a_path() {
        assert_eq!(parsed(&["gofmt", "--", "-a.go", "--check"]).unwrap().paths, ["-a.go", "--check"]);
    }

    #[test]
    fn an_option_of_the_formatter_without_quotes_gets_an_explanation() {
        assert!(parsed(&["black", "-q", "-", "a.py"]).unwrap_err().contains("in quotes: mylines \"black -q\""));
        assert!(parsed(&["--dry-run", "black"]).unwrap_err().contains("See mylines --help"));
    }
}
