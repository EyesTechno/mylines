//! `--staged`, where a mistake would lose the work of a person.

mod repository;

use repository::{error_of, output_of, Repository, OLD_CODE, RUSTFMT};
use std::fs;
use std::process::Command;

const STAGED: [&str; 2] = ["--staged", RUSTFMT];

impl Repository {
    fn stage(&self, name: &str, text: &str) {
        self.write(name, text);
        self.git(&["add", name]);
    }

    fn git_output(&self, arguments: &[&str]) -> String {
        output_of(&Command::new("git").args(arguments).current_dir(&self.0).output().unwrap())
    }

    fn staged(&self, name: &str) -> String {
        self.git_output(&["show", &format!(":{name}")])
    }

    /// What `git status` says, and the text of each side.
    fn state(&self, name: &str) -> (String, String, String) {
        (self.git_output(&["status", "--porcelain"]), self.staged(name), self.read(name))
    }

    /// Runs `--staged`, which has to say this and change nothing.
    fn leaves_alone(&self, name: &str, reason: &str) {
        let before = self.state(name);
        let output = self.run(&STAGED);
        assert!(error_of(&output).contains(reason), "{}", error_of(&output));
        assert_eq!(output.status.code(), Some(0));
        assert_eq!(output_of(&output), "");
        assert_eq!(self.state(name), before);
    }

    fn with_hook(self) -> Self {
        let program = env!("CARGO_BIN_EXE_mylines").replace('\\', "/");
        let hook = self.0.join(".git/hooks/pre-commit");
        fs::create_dir_all(hook.parent().unwrap()).unwrap();
        fs::write(&hook, format!("#!/bin/sh\n'{program}' --staged '{RUSTFMT}'\n")).unwrap();
        #[cfg(unix)]
        make_executable(&hook);
        self.git(&["config", "user.name", "Ana"]);
        self.git(&["config", "user.email", "ana@example.com"]);
        self
    }
}

#[cfg(unix)]
fn make_executable(path: &std::path::Path) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn with_line_3(line: &str) -> String {
    OLD_CODE.replace("let b=2;", line)
}

#[test]
fn a_staged_line_gets_format_in_both_places() {
    let repository = Repository::with_old_code("staged_line");
    repository.stage("code.rs", &with_line_3("let b=5;"));
    let output = repository.run(&STAGED);
    assert_eq!((output_of(&output).as_str(), error_of(&output).as_str()), ("code.rs:3\n", ""));
    assert_eq!(repository.staged("code.rs"), with_line_3("let b = 5;"));
    assert_eq!(repository.read("code.rs"), with_line_3("let b = 5;"));
    assert_eq!(output_of(&repository.run(&STAGED)), "");
}

#[test]
fn a_change_that_is_not_staged_gets_no_format_and_is_not_staged() {
    let repository = Repository::with_old_code("partly_staged");
    repository.stage("code.rs", &with_line_3("let b=5;"));
    let more = |code: String| format!("// note\n{}\nfn  unfinished( ) {{}}\n", code.replace("let c=3;", "let c=33;"));
    repository.write("code.rs", &more(with_line_3("let b=5;")));
    assert_eq!(output_of(&repository.run(&STAGED)), "code.rs:3\n");
    assert_eq!(repository.staged("code.rs"), with_line_3("let b = 5;"));
    assert_eq!(repository.read("code.rs"), more(with_line_3("let b = 5;")));
}

#[test]
fn a_change_that_is_not_staged_in_the_next_line_stays() {
    let repository = Repository::with_old_code("next_line");
    repository.stage("code.rs", &with_line_3("let b=5;"));
    repository.write("code.rs", &with_line_3("let b=5;").replace("let a=1;", "let a=11;"));
    repository.run(&STAGED);
    assert_eq!(repository.staged("code.rs"), with_line_3("let b = 5;"));
    assert_eq!(repository.read("code.rs"), with_line_3("let b = 5;").replace("let a=1;", "let a=11;"));
}

#[test]
fn a_formatter_that_rewrites_files_works_with_staged_lines() {
    let repository = Repository::with_old_code("staged_in_place");
    repository.stage("code.rs", &with_line_3("let b=5;"));
    repository.write("code.rs", &(with_line_3("let b=5;") + "fn  third( ) {}\n"));
    repository.run(&["--staged", "--in-place", RUSTFMT]);
    assert_eq!(repository.staged("code.rs"), with_line_3("let b = 5;"));
    assert_eq!(repository.read("code.rs"), with_line_3("let b = 5;") + "fn  third( ) {}\n");
    assert_eq!(repository.git_output(&["status", "--porcelain"]), "MM code.rs\n");
}

#[test]
fn files_and_changes_that_are_not_staged_are_not_seen() {
    let repository = Repository::with_old_code("not_staged");
    repository.write("new.rs", "fn a( ) {}\n");
    repository.write("announced.rs", "fn a( ) {}\n");
    repository.git(&["add", "--intent-to-add", "announced.rs"]);
    repository.write("code.rs", &with_line_3("let b=5;"));
    let before = repository.state("code.rs");
    assert_eq!(output_of(&repository.run(&STAGED)), "");
    assert_eq!(repository.state("code.rs"), before);
    assert_eq!(repository.read("new.rs") + &repository.read("announced.rs"), "fn a( ) {}\nfn a( ) {}\n");
}

#[test]
fn a_staged_line_that_has_changed_again_leaves_the_file_alone() {
    let repository = Repository::with_old_code("changed_again");
    repository.stage("code.rs", &with_line_3("let b=5;"));
    repository.write("code.rs", &with_line_3("let b=6;"));
    repository.leaves_alone("code.rs", "code.rs not formatted, because the lines that need format have more changes");
}

#[test]
fn code_that_is_half_written_leaves_the_file_alone() {
    let repository = Repository::with_old_code("half_written");
    repository.stage("code.rs", &with_line_3("let b=5;"));
    repository.write("code.rs", &(with_line_3("let b=5;") + "fn third( {\n"));
    repository.leaves_alone("code.rs", "does not understand it with the changes that are not staged");
}

#[test]
fn a_new_file_with_a_change_that_is_not_staged() {
    let repository = Repository::with_old_code("staged_new_file");
    repository.stage("src/new file [é].rs", "fn a() {\n  let b=1;\n}\n");
    repository.write("src/new file [é].rs", "fn a() {\n  let b=1;\n}\n\nfn  c( ) {}\n");
    assert_eq!(output_of(&repository.run(&STAGED)), "src/new file [é].rs:2\n");
    assert_eq!(repository.staged("src/new file [é].rs"), "fn a() {\n    let b = 1;\n}\n");
    assert_eq!(repository.read("src/new file [é].rs"), "fn a() {\n    let b = 1;\n}\n\nfn  c( ) {}\n");
}

#[test]
fn before_the_first_commit_everything_staged_is_new() {
    let repository = Repository::new("staged_no_commits");
    repository.stage("code.rs", "fn a( ) {}\n");
    repository.run(&STAGED);
    assert_eq!(repository.staged("code.rs"), "fn a() {}\n");
}

#[test]
fn a_deleted_file_stays_deleted() {
    let repository = Repository::with_old_code("staged_deleted");
    repository.git(&["rm", "--quiet", "code.rs"]);
    let output = repository.run(&STAGED);
    assert_eq!((output_of(&output) + &error_of(&output)).as_str(), "");
    assert_eq!(repository.git_output(&["status", "--porcelain"]), "D  code.rs\n");
}

#[test]
fn a_file_that_is_missing_in_the_folder_is_left_alone() {
    let repository = Repository::with_old_code("missing");
    repository.stage("code.rs", &with_line_3("let b=5;"));
    fs::remove_file(repository.0.join("code.rs")).unwrap();
    let before = repository.staged("code.rs");
    assert!(error_of(&repository.run(&STAGED)).contains("in the folder it is missing"));
    assert_eq!(repository.staged("code.rs"), before);
    assert!(!repository.0.join("code.rs").exists());
}

#[test]
fn a_renamed_file_keeps_its_old_lines() {
    let repository = Repository::with_old_code("staged_renamed");
    repository.git(&["mv", "code.rs", "other.rs"]);
    repository.stage("other.rs", &with_line_3("let b=5;"));
    assert_eq!(output_of(&repository.run(&STAGED)), "other.rs:3\n");
    assert_eq!(repository.staged("other.rs"), with_line_3("let b = 5;"));
    assert!(repository.git_output(&["status", "--porcelain"]).starts_with("R  code.rs -> other.rs"));
}

#[test]
fn an_executable_file_stays_executable() {
    let repository = Repository::with_old_code("executable");
    repository.stage("code.rs", &with_line_3("let b=5;"));
    repository.git(&["update-index", "--chmod=+x", "code.rs"]);
    repository.run(&STAGED);
    assert!(repository.git_output(&["ls-files", "--stage"]).starts_with("100755 "));
    assert_eq!(repository.staged("code.rs"), with_line_3("let b = 5;"));
}

#[cfg(unix)]
#[test]
fn the_permissions_of_the_file_stay() {
    use std::os::unix::fs::PermissionsExt;
    let repository = Repository::with_old_code("permissions");
    let path = repository.0.join("code.rs");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o750)).unwrap();
    repository.stage("code.rs", &with_line_3("let b=5;"));
    repository.run(&STAGED);
    assert_eq!(repository.read("code.rs"), with_line_3("let b = 5;"));
    assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o750);
}

#[cfg(unix)]
#[test]
fn links_are_not_followed() {
    use std::os::unix::fs::symlink;
    let repository = Repository::new("links");
    let outside = Repository::new("links_outside");
    outside.write("code.rs", "fn a( ) {}\n");
    symlink(outside.0.join("code.rs"), repository.0.join("link.rs")).unwrap();
    repository.stage("src/code.rs", "fn a( ) {}\n");
    repository.git(&["add", "link.rs"]);
    fs::remove_dir_all(repository.0.join("src")).unwrap();
    symlink(&outside.0, repository.0.join("src")).unwrap();
    repository
        .leaves_alone("src/code.rs", "src/code.rs not formatted, because in the folder it is missing, or it is a link");
    assert_eq!(outside.read("code.rs"), "fn a( ) {}\n");
}

#[test]
fn a_submodule_is_not_seen() {
    let repository = Repository::with_old_code("submodule");
    let commit = repository.git_output(&["rev-parse", "HEAD"]);
    let entry = format!("160000,{},module.rs", commit.trim());
    repository.git(&["update-index", "--add", "--cacheinfo", &entry]);
    let output = repository.run(&STAGED);
    assert_eq!((output_of(&output) + &error_of(&output)).as_str(), "");
}

/// Two branches that changed the same line, and the first of them in the folder.
fn with_two_branches(name: &str) -> Repository {
    let repository = Repository::with_old_code(name);
    for (branch, line) in [("one", "let b=11;"), ("two", "let b=22;")] {
        repository.git(&["switch", "--quiet", "--create", branch, "main"]);
        repository.write("code.rs", &with_line_3(line));
        repository.write(&format!("{branch}.rs"), "fn a( ) {}\n");
        repository.commit();
    }
    repository.git(&["switch", "--quiet", "one"]);
    repository.git(&["config", "user.name", "Ana"]);
    repository.git(&["config", "user.email", "ana@example.com"]);
    repository
}

#[test]
fn a_file_with_a_conflict_is_left_alone() {
    let repository = with_two_branches("conflict");
    let picked = Command::new("git").args(["cherry-pick", "two"]).current_dir(&repository.0).output().unwrap();
    assert!(!picked.status.success());
    let text = repository.read("code.rs");
    let entries = repository.git_output(&["ls-files", "--stage", "code.rs"]);
    for options in [&[][..], &["--staged"], &["--since", "main"]] {
        let output = repository.run(&[options, &[RUSTFMT, "code.rs"]].concat());
        assert_eq!(error_of(&output), "mylines: code.rs not formatted, because it has a conflict\n");
        assert_eq!(output.status.code(), Some(0));
    }
    assert_eq!(repository.read("code.rs"), text);
    assert_eq!(repository.git_output(&["ls-files", "--stage", "code.rs"]), entries);
}

#[test]
fn in_a_merge_nothing_gets_format() {
    let repository = with_two_branches("merge");
    let merged = Command::new("git").args(["merge", "two"]).current_dir(&repository.0).output().unwrap();
    assert!(!merged.status.success());
    repository.stage("code.rs", &with_line_3("let b=33;"));
    repository.leaves_alone("two.rs", "nothing formatted, because this is a merge");
    let output = repository.run(&[RUSTFMT]);
    assert!(error_of(&output).contains("nothing formatted, because this is a merge"), "{}", error_of(&output));
    assert_eq!(repository.read("two.rs"), "fn a( ) {}\n");
}

#[test]
fn a_file_with_a_filter_is_left_alone() {
    let repository = Repository::new("filter");
    repository.write(".gitattributes", "*.rs filter=lfs\n");
    repository.stage("code.rs", "fn a( ) {}\n");
    repository.leaves_alone("code.rs", "git changes its text with 'filter=lfs'");
}

#[test]
fn windows_line_endings_only_in_the_folder_stay() {
    let repository = Repository::with_old_code("autocrlf");
    repository.git(&["config", "core.autocrlf", "true"]);
    repository.git(&["config", "core.safecrlf", "false"]);
    let in_folder = |code: String| code.replace('\n', "\r\n");
    repository.stage("code.rs", &in_folder(with_line_3("let b=5;")));
    repository.write("code.rs", &in_folder(with_line_3("let b=5;") + "// note\n"));
    assert_eq!(repository.staged("code.rs"), with_line_3("let b=5;"));
    repository.run(&STAGED);
    assert_eq!(repository.staged("code.rs"), with_line_3("let b = 5;"));
    assert_eq!(repository.read("code.rs"), in_folder(with_line_3("let b = 5;") + "// note\n"));
}

#[test]
fn while_another_git_command_is_working_nothing_changes() {
    let repository = Repository::with_old_code("locked");
    repository.stage("code.rs", &with_line_3("let b=5;"));
    let before = repository.state("code.rs");
    repository.write(".git/index.lock", "");
    let output = repository.run(&STAGED);
    fs::remove_file(repository.0.join(".git/index.lock")).unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(error_of(&output).contains("index.lock"), "{}", error_of(&output));
    assert_eq!(repository.state("code.rs"), before);
}

/// Formatters that do something else first, as if the person did it while they were running.
#[cfg(unix)]
fn while_running(action: &str) -> String {
    format!("sh -c '{action}; {RUSTFMT}'")
}

#[cfg(unix)]
#[test]
fn a_change_that_is_staged_meanwhile_stays_staged() {
    let repository = Repository::with_old_code("staged_meanwhile");
    repository.stage("code.rs", &with_line_3("let b=5;"));
    repository.write("other.rs", "fn a( ) {}\n");
    let output = repository.run(&["--staged", &while_running("git add other.rs")]);
    assert_eq!(output.status.code(), Some(2));
    assert!(error_of(&output).contains("all stays as it is"), "{}", error_of(&output));
    assert_eq!(repository.staged("other.rs"), "fn a( ) {}\n");
    assert_eq!(repository.staged("code.rs"), with_line_3("let b=5;"));
    assert_eq!(repository.read("code.rs"), with_line_3("let b=5;"));
}

#[cfg(unix)]
#[test]
fn a_file_that_is_saved_meanwhile_keeps_what_was_saved() {
    let repository = Repository::with_old_code("saved_meanwhile");
    let in_folder = with_line_3("let b=5;") + "// note\n";
    repository.stage("code.rs", &with_line_3("let b=5;"));
    repository.write("code.rs", &in_folder);
    let output = repository.run(&["--staged", &while_running("echo // saved >> code.rs")]);
    assert_eq!(output.status.code(), Some(2));
    assert!(error_of(&output).contains("it has changed while the formatter was running"), "{}", error_of(&output));
    let saved = repository.read("code.rs");
    assert!(saved.starts_with(&in_folder) && saved.ends_with("// saved\n"), "{saved}");
}

#[test]
fn check_looks_at_what_is_staged_and_changes_nothing() {
    let repository = Repository::with_old_code("staged_check");
    repository.stage("code.rs", &with_line_3("let b=5;"));
    repository.write("code.rs", &with_line_3("let b = 5;"));
    let before = repository.state("code.rs");
    let output = repository.run(&["--check", "--staged", RUSTFMT]);
    assert_eq!((output.status.code(), output_of(&output).as_str()), (Some(1), "code.rs:3\n"));
    assert_eq!(repository.state("code.rs"), before);
}

#[test]
fn one_file_that_fails_does_not_stop_the_others() {
    let repository = Repository::with_old_code("staged_failure");
    repository.stage("bad.rs", "fn first( {\n");
    repository.stage("code.rs", &with_line_3("let b=5;"));
    assert_eq!(repository.run(&STAGED).status.code(), Some(2));
    assert_eq!(repository.staged("bad.rs"), "fn first( {\n");
    assert_eq!(repository.staged("code.rs"), with_line_3("let b = 5;"));
}

#[test]
fn from_a_folder_inside_only_its_files() {
    let repository = Repository::with_old_code("inside");
    repository.stage("code.rs", &with_line_3("let b=5;"));
    repository.stage("a folder/new.rs", "fn a( ) {}\n");
    let output = Command::new(env!("CARGO_BIN_EXE_mylines"))
        .args(STAGED)
        .current_dir(repository.0.join("a folder"))
        .output()
        .unwrap();
    assert_eq!(output_of(&output), "new.rs:1\n");
    assert_eq!(repository.staged("a folder/new.rs"), "fn a() {}\n");
    assert_eq!(repository.staged("code.rs"), with_line_3("let b=5;"));
}

#[test]
fn when_lefthook_has_hidden_changes_nothing_gets_format() {
    let repository = Repository::with_old_code("lefthook");
    repository.stage("code.rs", &with_line_3("let b=5;"));
    repository.write(".git/info/lefthook-unstaged.patch", "");
    repository.leaves_alone("code.rs", "nothing formatted, because lefthook has hidden the changes");
}

#[test]
fn in_pre_commit_it_is_an_error_because_pre_commit_could_not_give_back_the_changes() {
    let repository = Repository::with_old_code("pre_commit");
    repository.stage("code.rs", &with_line_3("let b=5;"));
    let before = repository.state("code.rs");
    let output = Command::new(env!("CARGO_BIN_EXE_mylines"))
        .args(STAGED)
        .env("PRE_COMMIT", "1")
        .current_dir(&repository.0)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(error_of(&output).contains("Remove --staged"), "{}", error_of(&output));
    assert_eq!(repository.state("code.rs"), before);
}

#[test]
fn a_hook_puts_the_format_in_the_commit() {
    let repository = Repository::with_old_code("hook").with_hook();
    repository.stage("code.rs", &with_line_3("let b=5;"));
    repository.write("code.rs", &(with_line_3("let b=5;") + "// note\n"));
    repository.git(&["commit", "--quiet", "--message=one"]);
    assert_eq!(repository.git_output(&["show", "HEAD:code.rs"]), with_line_3("let b = 5;"));
    assert_eq!(repository.read("code.rs"), with_line_3("let b = 5;") + "// note\n");
    assert_eq!(repository.git_output(&["status", "--porcelain"]), " M code.rs\n");
}

#[test]
fn a_hook_works_with_commit_all() {
    let repository = Repository::with_old_code("hook_all").with_hook();
    repository.write("code.rs", &with_line_3("let b=5;"));
    repository.git(&["commit", "--quiet", "--all", "--message=one"]);
    assert_eq!(repository.git_output(&["show", "HEAD:code.rs"]), with_line_3("let b = 5;"));
    assert_eq!(repository.git_output(&["status", "--porcelain"]), "");
}

#[test]
fn a_hook_does_nothing_when_the_commit_has_paths() {
    let repository = Repository::with_old_code("hook_paths").with_hook();
    repository.write("code.rs", &with_line_3("let b=5;"));
    let output = Command::new("git")
        .args(["commit", "--quiet", "--message=one", "code.rs"])
        .current_dir(&repository.0)
        .output()
        .unwrap();
    assert!(error_of(&output).contains("nothing formatted, because 'git commit' has paths"), "{}", error_of(&output));
    assert_eq!(repository.git_output(&["show", "HEAD:code.rs"]), with_line_3("let b=5;"));
    assert_eq!(repository.git_output(&["status", "--porcelain"]), "");
}
