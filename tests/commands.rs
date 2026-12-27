//! Runs the program in a git repository, as a person or a CI job would. The formatter is rustfmt.

mod repository;

use repository::{error_of, output_of, Repository, OLD_CODE, RUSTFMT};
use std::fs;
use std::process::Command;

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

/// rustfmt puts `B` below, and it removes one of the two if there are two. So it says that both texts are the
/// same code, but Rust does not accept a name that is imported twice.
#[test]
fn an_import_that_moves_is_not_in_two_places() {
    let repository = Repository::new("moved_import");
    repository.write("code.rs", "use a::{\n    B,\n    c::{d, e},\n    f, *,\n};\n");
    repository.commit();
    let code = "use a::{\n    B,\n    c::{d, e},\n    *,\n};\n";
    assert_eq!(repository.formatted(code), "use a::{\n    c::{d, e},\n    B, *,\n};\n");
}

#[test]
fn a_line_that_would_change_many_others_stays_and_the_message_says_why() {
    // It adds spaces around `=`, and deletes a text where only some of them have spaces.
    const ALL_OR_NOTHING: &str = concat!(
        r#"git -c 'alias.tidy=!sed -e ":all" -e "N" -e "\$!ball" -e "/ = .*[a-z]=/d" -e "/[a-z]=.* = /d" "#,
        r#"-e "s/\([a-z]\)=/\1 = /g"' tidy"#
    );
    let old_code = "a=1\n".repeat(22);
    let repository = Repository::new("many_others");
    repository.write("code.txt", &old_code);
    repository.commit();
    let code = old_code.replacen("a=1", "b=1", 1);
    repository.write("code.txt", &code);
    let output = repository.run(&[ALL_OR_NOTHING]);
    let message = "mylines: code.txt:1 not formatted, because more than 20 lines that are not yours would change \
                   with it. To accept that, run the formatter on the whole file\n";
    assert_eq!(error_of(&output), message);
    assert_eq!(repository.read("code.txt"), code);
}

/// With this size, the formatter runs twice at the same time.
#[test]
fn a_large_file_gets_format_only_in_the_changed_line() {
    let old_code: String = (0..5000).map(|number| format!("fn f{number}() {{\n  let a=1;\n  let b=2;\n}}\n")).collect();
    let repository = Repository::new("large_file");
    repository.write("code.rs", &old_code);
    repository.commit();
    let with_line = |line: &str| old_code.replacen("fn f9() {\n  let a=1;", &format!("fn f9() {{\n  {line}"), 1);
    assert_eq!(repository.formatted(&with_line("let a=add( 2,3 );")), with_line("let a = add(2, 3);"));
}

#[test]
fn a_second_run_changes_nothing() {
    let repository = Repository::with_old_code("second_run");
    repository.formatted(&OLD_CODE.replace("let b=2;", "let b=add( 2,3 );"));
    assert_eq!(output_of(&repository.run(&[RUSTFMT])), "");
}

/// As clang-format, which only sorts the lines with `#include` after it has removed the spaces inside.
#[test]
fn a_formatter_that_changes_its_own_result_leaves_nothing_for_a_second_run() {
    // Git brings `sed` also on Windows.
    const FORMATTER: &str = r#"git -c 'alias.tidy=!sed -e "s/^own = 1$/own = 1;/" -e "s/=1/ = 1/"' tidy"#;
    let repository = Repository::new("changes_its_own_result");
    repository.write("code.txt", "first=1\nlast=1\n");
    repository.commit();
    repository.write("code.txt", "first=1\nown=1\nlast=1\n");
    let output = repository.run(&[FORMATTER]);
    assert_eq!(output_of(&output), "code.txt:2\n", "{}", error_of(&output));
    assert_eq!(repository.read("code.txt"), "first=1\nown = 1;\nlast=1\n");
    assert_eq!(output_of(&repository.run(&[FORMATTER])), "");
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
fn since_tells_an_unknown_branch_from_one_without_a_common_commit() {
    let repository = Repository::with_old_code("since_unknown");
    let unknown = error_of(&repository.run(&["--since", "mian", RUSTFMT]));
    assert!(unknown.contains("no branch or commit 'mian'"), "{unknown}");

    repository.git(&["switch", "--quiet", "--orphan", "other"]);
    repository.write("other.rs", OLD_CODE);
    repository.commit();
    let unrelated = error_of(&repository.run(&["--since", "main", RUSTFMT]));
    assert!(unrelated.contains("no common commit with 'main'"), "{unrelated}");
}

#[test]
fn a_file_with_another_name_keeps_its_old_lines() {
    let repository = Repository::with_old_code("renamed");
    repository.git(&["mv", "code.rs", "other name.rs"]);
    repository.write("other name.rs", &OLD_CODE.replace("let b=2;", "let b=5;"));
    assert_eq!(output_of(&repository.run(&[RUSTFMT])), "other name.rs:3\n");
}

/// Both places are needed to see the move, but only the new one is in the paths or in the current folder.
#[test]
fn a_file_that_moved_to_another_folder_keeps_its_old_lines() {
    let repository = Repository::new("moved_file");
    repository.write("lib/code.rs", OLD_CODE);
    repository.commit();
    repository.write("src/new.rs", "fn a( ) {}\n");
    repository.git(&["mv", "lib/code.rs", "src/code.rs"]);
    repository.write("src/code.rs", &OLD_CODE.replace("let b=2;", "let b=5;"));
    repository.git(&["add", "--all"]);
    for staged in [&[][..], &["--staged"]] {
        let run = |paths: &[&str]| repository.run(&[&["--check", RUSTFMT], staged, paths].concat());
        assert_eq!(output_of(&run(&["src"])), "src/code.rs:3\nsrc/new.rs:1\n");
        assert_eq!(output_of(&run(&["src/code.rs"])), "src/code.rs:3\n");
        let inside = repository.run_in("src", &[&["--check", RUSTFMT], staged].concat());
        assert_eq!(output_of(&inside), "code.rs:3\nnew.rs:1\n");
    }
}

#[test]
fn a_file_that_moved_without_git_keeps_its_old_lines() {
    let repository = Repository::new("moved_by_hand");
    repository.write("lib/code.rs", OLD_CODE);
    repository.commit();
    fs::remove_file(repository.0.join("lib/code.rs")).unwrap();
    repository.write("src/[code].rs", &OLD_CODE.replace("let b=2;", "let b=5;"));
    repository.write("src/new.rs", "fn a( ) {}\n");
    assert_eq!(output_of(&repository.run(&["--check", RUSTFMT, "src"])), "src/[code].rs:3\nsrc/new.rs:1\n");
    assert_eq!(output_of(&repository.run_in("src", &["--check", RUSTFMT])), "[code].rs:3\nnew.rs:1\n");
    assert_eq!(repository.git_output(&["status", "--porcelain"]), " D lib/code.rs\n?? src/\n");
}

/// Only Linux lets a file have such a name.
#[cfg(target_os = "linux")]
#[test]
fn a_name_that_is_not_utf_8_does_not_stop_the_other_files() {
    use std::os::unix::ffi::OsStrExt;
    let repository = Repository::with_old_code("strange_name");
    let name = std::ffi::OsStr::from_bytes(b"strange\xe9.rs");
    fs::write(repository.0.join(name), "fn a( ) {}\n").unwrap();
    repository.write("code.rs", &OLD_CODE.replace("let b=2;", "let b=5;"));
    repository.git(&["add", "--all"]);
    for staged in [&["--staged"][..], &[]] {
        let output = repository.run(&[&["--check", RUSTFMT], staged].concat());
        assert_eq!(output_of(&output), "code.rs:3\n", "{}", error_of(&output));
        assert!(error_of(&output).contains("not formatted, because its name is not UTF-8"), "{}", error_of(&output));
    }
    let program = env!("CARGO_BIN_EXE_mylines");
    let output =
        std::process::Command::new(program).arg(RUSTFMT).arg(name).current_dir(&repository.0).output().unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(error_of(&output).contains("is not UTF-8"), "{}", error_of(&output));
}

#[test]
fn only_the_given_paths_are_read() {
    let repository = Repository::with_old_code("paths");
    repository.write("notes.txt", "this is not Rust\n");
    repository.write("src/new.rs", "fn a( ) {}\n");
    assert_eq!(output_of(&repository.run(&[RUSTFMT, "*.rs"])), "src/new.rs:1\n");
}

#[test]
fn pre_commit_can_give_the_commit_where_the_changes_start() {
    let repository = Repository::with_old_code("from_ref");
    repository.write("code.rs", &OLD_CODE.replace("let b=2;", "let b=5;"));
    repository.commit();
    let mut command = Command::new(env!("CARGO_BIN_EXE_mylines"));
    command.args(["--check", RUSTFMT, "code.rs"]).current_dir(&repository.0);
    let output = command.env("PRE_COMMIT_FROM_REF", "HEAD~1").output().unwrap();
    assert_eq!((output.status.code(), output_of(&output).as_str()), (Some(1), "code.rs:3\n"));
}

/// Without this, a name with a mistake looks like a file where all is well.
#[test]
fn a_path_that_cannot_have_changes_is_an_error() {
    let repository = Repository::with_old_code("wrong_paths");
    repository.write("src/new.rs", "fn a() {}\n");
    let missing = repository.run(&[RUSTFMT, "cod.rs"]);
    assert_eq!(error_of(&missing), "mylines: 'cod.rs' does not exist\n");
    assert_eq!(missing.status.code(), Some(2));
    assert!(error_of(&repository.run_in("src", &[RUSTFMT, "../code.rs"])).contains("not inside the current folder"));
}

#[test]
fn a_deleted_file_and_a_pattern_without_files_are_not_errors() {
    let repository = Repository::with_old_code("empty_paths");
    fs::remove_file(repository.0.join("code.rs")).unwrap();
    let output = repository.run(&[RUSTFMT, "code.rs", "*.txt"]);
    assert_eq!((output.status.code(), error_of(&output).as_str()), (Some(0), ""));
}

#[test]
fn the_copy_of_a_run_that_was_stopped_is_not_a_new_file() {
    let repository = Repository::with_old_code("copies");
    repository.write("src/.mylines-7-code.rs", "fn a( ) {}\n");
    assert_eq!(output_of(&repository.run(&[RUSTFMT])), "");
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
fn line_endings_that_git_does_not_see_as_a_change_are_not_one() {
    let repository = Repository::with_old_code("line_endings_of_git");
    repository.git(&["config", "core.autocrlf", "true"]);
    let code = OLD_CODE.replace("let b=2;", "let b=5;");
    assert_eq!(repository.formatted(&code), OLD_CODE.replace("let b=2;", "let b = 5;"));
}

/// Some editors save one line with another ending.
#[test]
fn a_line_with_another_ending_changes_no_other_line() {
    let repository = Repository::new("two_line_endings");
    let old_code = OLD_CODE.replace("let c=3;\n", "let c=3;\r\n");
    repository.write("code.rs", &old_code);
    repository.commit();
    let code = old_code.replace("let b=2;", "let b=5;");
    assert_eq!(repository.formatted(&code), old_code.replace("let b=2;", "let b = 5;"));
}

#[test]
fn where_git_changes_the_line_endings_they_are_never_a_change() {
    for (name, value) in [("mixed_autocrlf", "true"), ("mixed_input", "input")] {
        let repository = Repository::with_old_code(name);
        repository.git(&["config", "core.autocrlf", value]);
        let old_code = OLD_CODE.replace('\n', "\r\n").replace("let c=3;\r\n", "let c=3;\n");
        let code = old_code.replace("let b=2;", "let b=5;");
        assert_eq!(repository.formatted(&code), old_code.replace("let b=2;", "let b = 5;"), "{value}");
    }
}

/// `x( );` went up, so one of the two `y( );` is new, and only git says which one.
#[test]
fn the_lines_that_get_format_are_the_ones_that_git_diff_shows() {
    let repository = Repository::new("moved");
    repository.write("code.rs", "fn a() {\n  b( );\n  y( );\n  x( );\n  y( );\n}\n");
    repository.commit();
    let output = repository.formatted("fn a() {\n  b( );\n  x( );\n  y( );\n  y( );\n}\n");
    assert_eq!(output, "fn a() {\n  b( );\n  x( );\n  y( );\n  y();\n}\n");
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

/// Runs a command that is not a formatter for the input, which has to say this and change nothing.
fn assert_refused(repository: &Repository, command: &str, reason: &str) {
    let code = format!("{OLD_CODE}\nfn third() {{}}\nfn  fourth() {{}}\n");
    repository.write("code.rs", &code);
    let output = repository.run(&[command]);
    assert!(error_of(&output).contains(reason), "{command}: {}", error_of(&output));
    assert_eq!((output.status.code(), output_of(&output).as_str()), (Some(2), ""), "{command}");
    assert_eq!(repository.read("code.rs"), code, "{command}");
}

#[test]
fn a_message_never_takes_the_place_of_the_code() {
    let repository = Repository::with_old_code("message");
    assert_refused(&repository, "git --version", "but it wrote: git version");
    assert_refused(&repository, "git hash-object --stdin", "has to write the code with format");
    #[cfg(unix)]
    assert_refused(&repository, r#"sh -c 'x=$(cat); echo "$x"; echo "$x"'"#, "has to write the code with format");
}

#[test]
fn a_command_that_reads_or_rewrites_the_file_does_not_get_it() {
    let repository = Repository::with_old_code("reads_the_file");
    assert_refused(&repository, "rustfmt {}", "'rustfmt' rewrites files, so it needs --in-place");
    assert_refused(&repository, "rustfmt --emit stdout {}", "but it reads a file");
}

#[test]
fn an_unknown_formatter_and_a_missing_one_are_errors() {
    let repository = Repository::with_old_code("no_formatter");
    repository.write("code.rs", "fn a() {}\n");
    assert!(error_of(&repository.run(&["no-such-formatter"])).contains("cannot run 'no-such-formatter'"));
    assert!(error_of(&repository.run(&[])).contains("which formatter?"));
}

/// rustfmt also rewrites files, when it gets their names.
const IN_PLACE: [&str; 2] = ["--in-place", RUSTFMT];

fn names_in(repository: &Repository) -> Vec<String> {
    let entries = fs::read_dir(&repository.0).unwrap().map(|entry| entry.unwrap().file_name());
    let mut names: Vec<_> = entries.map(|name| name.into_string().unwrap()).collect();
    names.sort();
    names
}

#[test]
fn a_formatter_that_rewrites_files_gets_a_copy() {
    let repository = Repository::with_old_code("in_place");
    repository.write("rustfmt.toml", "tab_spaces = 8\n");
    repository.commit();
    let code = format!("{}\nfn third() {{\n  let d=4;\n}}\n", OLD_CODE.replace("let b=2;", "let b=5;"));
    repository.write("code.rs", &code);
    assert_eq!(output_of(&repository.run(&IN_PLACE)), "code.rs:3,11\n");
    let expected = code.replace("let b=5;", "let b = 5;").replace("  let d=4;", "        let d = 4;");
    assert_eq!(repository.read("code.rs"), expected);
    assert_eq!(names_in(&repository), [".git", "code.rs", "rustfmt.toml"]);
}

#[test]
fn the_path_of_the_copy_can_be_inside_the_command() {
    let repository = Repository::with_old_code("in_place_mark");
    repository.write("a folder/new.rs", "fn a( ) {}\n");
    let output = repository.run(&["--in-place", "rustfmt {} --edition 2021"]);
    assert_eq!(output_of(&output), "a folder/new.rs:1\n", "{}", error_of(&output));
}

#[test]
fn an_error_in_a_copy_names_the_file_and_leaves_nothing() {
    let repository = Repository::with_old_code("in_place_error");
    repository.write("code.rs", "fn first( {\n");
    let output = repository.run(&IN_PLACE);
    assert_eq!(output.status.code(), Some(2));
    assert!(error_of(&output).contains("code.rs:1"), "{}", error_of(&output));
    assert!(!error_of(&output).contains(".mylines-"), "{}", error_of(&output));
    assert_eq!(repository.read("code.rs"), "fn first( {\n");
    assert_eq!(names_in(&repository), [".git", "code.rs"]);
}

#[cfg(windows)]
#[test]
fn a_cmd_program_works_as_in_a_terminal() {
    let repository = Repository::with_old_code("cmd");
    repository.write("my tools/format.cmd", "@rustfmt --edition 2021 %*\r\n");
    let path = std::env::var("PATH").unwrap();
    let path = format!("{};{path}", repository.0.join("my tools").display());
    for (name, formatter) in [("in path", "format"), ("in folder", "'my tools/format'"), ("full name", "format.cmd")] {
        for in_place in [&[][..], &["--in-place"]] {
            let name = format!("{name} & 100% {}.rs", in_place.len());
            repository.write(&name, "fn a( ) {}\n");
            let output = std::process::Command::new(env!("CARGO_BIN_EXE_mylines"))
                .args(in_place)
                .args([formatter, &name])
                .env("PATH", &path)
                .current_dir(&repository.0)
                .output()
                .unwrap();
            assert_eq!(output_of(&output), format!("{name}:1\n"), "{}", error_of(&output));
            assert_eq!(repository.read(&name), "fn a() {}\n");
        }
    }
}
