//! `--stdin-filepath`: an editor gives the code before it is saved, and puts the result in its place.

mod repository;

use repository::{error_of, output_of, Repository, OLD_CODE, RUSTFMT};
use std::fs;
use std::io::Write;
use std::process::{Command, Output, Stdio};

impl Repository {
    fn edit(&self, path: &str, code: &str) -> Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_mylines"));
        command.args(["--stdin-filepath", path, RUSTFMT]).current_dir(&self.0);
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut editor = command.spawn().unwrap();
        // The program can end with an error before it reads the code.
        let _ = editor.stdin.take().unwrap().write_all(code.as_bytes());
        editor.wait_with_output().unwrap()
    }
}

#[test]
fn only_the_lines_that_changed_get_format_and_the_file_stays_as_it_was() {
    let repository = Repository::with_old_code("editor");
    let output = repository.edit("code.rs", &OLD_CODE.replace("let b=2;", "let b=5;"));
    assert_eq!(output_of(&output), OLD_CODE.replace("let b=2;", "let b = 5;"));
    assert_eq!(repository.read("code.rs"), OLD_CODE);
}

#[test]
fn an_editor_can_give_the_whole_path() {
    let repository = Repository::with_old_code("editor_whole_path");
    let path = repository.0.join("code.rs");
    let output = repository.edit(path.to_str().unwrap(), &OLD_CODE.replace("let b=2;", "let b=5;"));
    assert_eq!(output_of(&output), OLD_CODE.replace("let b=2;", "let b = 5;"));
}

#[test]
fn a_file_that_is_not_saved_yet_is_new() {
    let repository = Repository::with_old_code("editor_new");
    assert_eq!(output_of(&repository.edit("new.rs", "fn a( ) {}\n")), "fn a() {}\n");
}

/// The editor puts the output in place of the code, so it has to get all of it.
#[test]
fn code_without_changes_and_an_ignored_file_come_back_as_they_were() {
    let repository = Repository::with_old_code("editor_same");
    repository.write(".gitignore", "made.rs\n");
    repository.write("made.rs", "fn a( ) {}\n");
    assert_eq!(output_of(&repository.edit("code.rs", OLD_CODE)), OLD_CODE);
    assert_eq!(output_of(&repository.edit("made.rs", "fn b( ) {}\n")), "fn b( ) {}\n");
}

#[test]
fn in_a_merge_the_code_comes_back_as_it_was() {
    let repository = Repository::with_old_code("editor_merge");
    repository.git(&["switch", "--quiet", "--create=other"]);
    repository.write("other.rs", "fn a( ) {}\n");
    repository.commit();
    repository.git(&["switch", "--quiet", "main"]);
    repository.git(&["merge", "--quiet", "--no-ff", "--no-commit", "other"]);
    let code = OLD_CODE.replace("let b=2;", "let b=5;");
    assert_eq!(output_of(&repository.edit("code.rs", &code)), code);
}

#[test]
fn code_with_an_error_gives_a_failure_and_no_text() {
    let repository = Repository::with_old_code("editor_error");
    let output = repository.edit("code.rs", "fn first( {\n");
    assert_eq!((output.status.code(), output_of(&output).as_str()), (Some(2), ""));
}

#[test]
fn a_file_outside_of_the_folder_is_an_error() {
    let repository = Repository::with_old_code("editor_outside");
    fs::create_dir(repository.0.join("src")).unwrap();
    let output = repository.edit("src/../../code.rs", "fn a( ) {}\n");
    assert!(error_of(&output).contains("not inside the current folder"));
    assert_eq!((output.status.code(), output_of(&output).as_str()), (Some(2), ""));
}
