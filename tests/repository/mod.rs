//! A git repository for each test.

// Each test file uses only a part.
#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

pub const RUSTFMT: &str = "rustfmt --edition 2021";

/// Two functions that nobody has formatted, with two spaces of indentation.
pub const OLD_CODE: &str = "\
fn first() {
  let a=1;
  let b=2;
}

fn second() {
  let c=3;
}
";

/// A git repository of its own for each test, deleted at the end.
pub struct Repository(pub PathBuf);

impl Repository {
    pub fn new(name: &str) -> Self {
        let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        let repository = Repository(path);
        repository.git(&["init", "--quiet", "--initial-branch=main"]);
        repository.git(&["config", "core.autocrlf", "false"]);
        // Git needs a name for a commit and also for a merge, and a CI machine has none.
        repository.git(&["config", "user.name", "Ana"]);
        repository.git(&["config", "user.email", "ana@example.com"]);
        repository
    }

    /// With the old code in a commit, in `code.rs`.
    pub fn with_old_code(name: &str) -> Self {
        let repository = Repository::new(name);
        repository.write("code.rs", OLD_CODE);
        repository.commit();
        repository
    }

    pub fn write(&self, name: &str, text: &str) {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    pub fn read(&self, name: &str) -> String {
        fs::read_to_string(self.0.join(name)).unwrap()
    }

    pub fn commit(&self) {
        self.git(&["add", "--all"]);
        self.git(&["commit", "--quiet", "--message=change"]);
    }

    pub fn git(&self, arguments: &[&str]) {
        let status = Command::new("git").args(arguments).current_dir(&self.0).status().unwrap();
        assert!(status.success(), "git {arguments:?}");
    }

    pub fn git_output(&self, arguments: &[&str]) -> String {
        output_of(&Command::new("git").args(arguments).current_dir(&self.0).output().unwrap())
    }

    pub fn run(&self, arguments: &[&str]) -> Output {
        self.run_in("", arguments)
    }

    /// Runs the program from a folder of the repository.
    pub fn run_in(&self, folder: &str, arguments: &[&str]) -> Output {
        let folder = self.0.join(folder);
        Command::new(env!("CARGO_BIN_EXE_mylines")).args(arguments).current_dir(folder).output().unwrap()
    }

    /// The code after formatting the lines that changed from the old code.
    pub fn formatted(&self, code: &str) -> String {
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

pub fn output_of(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

pub fn error_of(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).unwrap()
}
