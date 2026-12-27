//! Runs the program in a git repository, as a person or a CI job would. The formatter is rustfmt.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const RUSTFMT: &str = "rustfmt --edition 2021";

/// Two functions that nobody has formatted, with two spaces of indentation.
const OLD_CODE: &str = "\
fn first() {
  let a=1;
  let b=2;
}

fn second() {
  let c=3;
}
";

/// A git repository of its own for each test, deleted at the end.
struct Repository(PathBuf);

impl Repository {
    fn new(name: &str) -> Self {
        let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        let repository = Repository(path);
        repository.git(&["init", "--quiet", "--initial-branch=main"]);
        repository.git(&["config", "core.autocrlf", "false"]);
        repository
    }

    /// With the old code in a commit, in `code.rs`.
    fn with_old_code(name: &str) -> Self {
        let repository = Repository::new(name);
        repository.write("code.rs", OLD_CODE);
        repository.commit();
        repository
    }

    fn write(&self, name: &str, text: &str) {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.0.join(name)).unwrap()
    }

    fn commit(&self) {
        self.git(&["add", "--all"]);
        self.git(&["-c", "user.name=Ana", "-c", "user.email=ana@example.com", "commit", "--quiet", "--message=change"]);
    }

    fn git(&self, arguments: &[&str]) {
        let status = Command::new("git").args(arguments).current_dir(&self.0).status().unwrap();
        assert!(status.success(), "git {arguments:?}");
    }

    fn run(&self, arguments: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_mylines")).args(arguments).current_dir(&self.0).output().unwrap()
    }

    /// The code after formatting the lines that changed from the old code.
    fn formatted(&self, code: &str) -> String {
        self.write("code.rs", code);
        let output = self.run(&[RUSTFMT]);
        assert!(output.status.success(), "{}", error_of(&output));
        self.read("code.rs")
    }
}

impl Drop for Repository {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn output_of(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

fn error_of(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).unwrap()
}

#[test]
fn only_the_changed_line_gets_format_and_it_fits_in_its_block() {
    let repository = Repository::with_old_code("changed_line");
    let code = OLD_CODE.replace("let b=2;", "let b=add( 2,3 );");
    assert_eq!(repository.formatted(&code), OLD_CODE.replace("let b=2;", "let b = add(2, 3);"));
}

#[test]
fn a_new_function_gets_all_the_format() {
    let repository = Repository::with_old_code("new_function");
    let code = format!("{OLD_CODE}\nfn third() {{\n  let d=4;\n}}\n");
    assert_eq!(repository.formatted(&code), format!("{OLD_CODE}\nfn third() {{\n    let d = 4;\n}}\n"));
}

#[test]
fn a_new_file_gets_all_the_format() {
    let repository = Repository::with_old_code("new_file");
    repository.write("new.rs", "fn a() {\n  let b=1;\n}\n");
    assert_eq!(output_of(&repository.run(&[RUSTFMT])), "new.rs:2\n");
    assert_eq!(repository.read("new.rs"), "fn a() {\n    let b = 1;\n}\n");
}

#[test]
fn a_line_that_needs_other_lines_takes_them_too() {
    let repository = Repository::new("needs_others");
    repository.write("code.rs", "fn a() {\n  call(1,\n    2);\n  let b=1;\n}\n");
    repository.commit();
    let code = "fn a() {\n  call(10,\n    2);\n  let b=1;\n}\n";
    assert_eq!(repository.formatted(code), "fn a() {\n  call(10, 2);\n  let b=1;\n}\n");
}

#[test]
fn a_second_run_changes_nothing() {
    let repository = Repository::with_old_code("second_run");
    repository.formatted(&OLD_CODE.replace("let b=2;", "let b=add( 2,3 );"));
    assert_eq!(output_of(&repository.run(&[RUSTFMT])), "");
}

#[test]
fn check_changes_nothing_and_fails() {
    let repository = Repository::with_old_code("check");
    let code = OLD_CODE.replace("let b=2;", "let b=5;");
    repository.write("code.rs", &code);
    let output = repository.run(&["--check", RUSTFMT]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(output_of(&output), "code.rs:3\n");
    assert_eq!(repository.read("code.rs"), code);
}

#[test]
fn check_passes_when_only_old_lines_need_format() {
    let repository = Repository::with_old_code("check_passes");
    repository.write("code.rs", &OLD_CODE.replace("let b=2;", "let b = 5;"));
    assert_eq!(repository.run(&["--check", RUSTFMT]).status.code(), Some(0));
}

#[test]
fn since_also_formats_what_the_branch_has_in_commits() {
    let repository = Repository::with_old_code("since");
    repository.git(&["switch", "--quiet", "--create", "topic"]);
    repository.write("code.rs", &OLD_CODE.replace("let b=2;", "let b=5;"));
    repository.commit();
    assert_eq!(output_of(&repository.run(&[RUSTFMT])), "");
    assert_eq!(output_of(&repository.run(&["--since", "main", RUSTFMT])), "code.rs:3\n");
}

#[test]
fn a_file_with_another_name_keeps_its_old_lines() {
    let repository = Repository::with_old_code("renamed");
    repository.git(&["mv", "code.rs", "other name.rs"]);
    repository.write("other name.rs", &OLD_CODE.replace("let b=2;", "let b=5;"));
    assert_eq!(output_of(&repository.run(&[RUSTFMT])), "other name.rs:3\n");
}

#[test]
fn only_the_given_paths_are_read() {
    let repository = Repository::with_old_code("paths");
    repository.write("notes.txt", "this is not Rust\n");
    repository.write("src/new.rs", "fn a( ) {}\n");
    assert_eq!(output_of(&repository.run(&[RUSTFMT, "*.rs"])), "src/new.rs:1\n");
}

#[test]
fn before_the_first_commit_everything_is_new() {
    let repository = Repository::new("no_commits");
    repository.write("code.rs", "fn a( ) {}\n");
    repository.git(&["add", "--all"]);
    assert_eq!(output_of(&repository.run(&[RUSTFMT])), "code.rs:1\n");
}

#[test]
fn windows_line_endings_stay() {
    let repository = Repository::new("line_endings");
    let old_code = OLD_CODE.replace('\n', "\r\n");
    repository.write("code.rs", &old_code);
    repository.commit();
    let code = old_code.replace("let b=2;", "let b=5;");
    assert_eq!(repository.formatted(&code), old_code.replace("let b=2;", "let b = 5;"));
}

#[test]
fn code_with_an_error_stays_as_it_is_and_the_formatter_says_why() {
    let repository = Repository::with_old_code("syntax_error");
    repository.write("code.rs", "fn first( {\n");
    let output = repository.run(&[RUSTFMT]);
    assert_eq!(output.status.code(), Some(2));
    assert!(error_of(&output).starts_with("mylines: code.rs: 'rustfmt' failed: error"), "{}", error_of(&output));
    assert_eq!(repository.read("code.rs"), "fn first( {\n");
}

#[test]
fn a_command_that_writes_nothing_is_an_error() {
    let repository = Repository::with_old_code("writes_nothing");
    repository.write("code.rs", "fn a() {}\n");
    let output = repository.run(&["git check-ref-format a/b"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(error_of(&output).contains("it wrote nothing"), "{}", error_of(&output));
}

#[test]
fn an_unknown_formatter_and_a_missing_one_are_errors() {
    let repository = Repository::with_old_code("no_formatter");
    repository.write("code.rs", "fn a() {}\n");
    assert!(error_of(&repository.run(&["no-such-formatter"])).contains("cannot run 'no-such-formatter'"));
    assert!(error_of(&repository.run(&[])).contains("which formatter?"));
}
