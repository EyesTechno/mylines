//! The lines of the person: the ones that `git diff` shows as added. When a block moves, or between
//! equal lines, there are several good answers, and the person expects the one of git.

use crate::disk::TemporaryFolder;
use crate::git::{self, TextBefore};
use crate::lines;
use std::borrow::Cow;
use std::cell::OnceCell;
use std::collections::HashSet;
use std::ops::Range;
use std::path::Path;
use std::process::Command;
use std::sync::OnceLock;

const BEFORE: &str = "before";
const AFTER: &str = "after";
/// Whatever the person has in the configuration, the answer has the same form.
const DIFF: [&str; 8] = [
    "diff",
    "--no-index",
    "--no-ext-diff",
    "--no-textconv",
    "--no-color",
    "--text",
    "--unified=0",
    "--inter-hunk-context=0",
];
/// The lines arrive as they are in the folder, so nothing has to change their endings.
const NO_CONVERSION: [&str; 4] = ["-c", "core.autocrlf=false", "-c", "core.attributesFile="];
/// A commit hook gets these from git, and the comparison is outside of any repository.
const REPOSITORY_VARIABLES: [&str; 4] = ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_PREFIX"];
const FILES_DIFFER: i32 = 1;

/// What compares two texts as `git diff` does in this repository.
#[derive(Default)]
pub struct Differ {
    /// The configuration of the person, which is only read if it is needed.
    algorithm: OnceLock<String>,
}

/// The text before the changes of the person, to compare others with it.
pub struct Before<'a> {
    text: &'a [u8],
    has_any_line_ending: bool,
    differ: &'a Differ,
    folder: OnceCell<TemporaryFolder>,
}

impl<'a> Before<'a> {
    pub fn new(before: &'a TextBefore, differ: &'a Differ) -> Self {
        let TextBefore { text, has_any_line_ending } = before;
        Before { text, has_any_line_ending: *has_any_line_ending, differ, folder: OnceCell::new() }
    }

    pub fn is_same(&self, text: &[u8]) -> bool {
        self.text == &*self.as_git_sees(text)
    }

    fn as_git_sees<'b>(&self, text: &'b [u8]) -> Cow<'b, [u8]> {
        match self.has_any_line_ending {
            true => Cow::Owned(lines::to_lf(text)),
            false => Cow::Borrowed(text),
        }
    }

    /// For each line of `text`, if it is of the person.
    pub fn touched_lines(&self, text: &[u8]) -> Result<Vec<bool>, String> {
        let text = self.as_git_sees(text);
        let text_lines = lines::split(&text);
        if let Some(is_touched) = without_doubts(&lines::split(self.text), &text_lines) {
            return Ok(is_touched);
        }
        let mut is_touched = vec![false; text_lines.len()];
        for added in added_lines(&self.compare(&text)?) {
            is_touched[added].fill(true);
        }
        Ok(is_touched)
    }

    fn compare(&self, text: &[u8]) -> Result<Vec<u8>, String> {
        let folder = self.folder()?;
        folder.write(AFTER, text)?;
        self.differ.compare(&folder.path)
    }

    fn folder(&self) -> Result<&TemporaryFolder, String> {
        if let Some(folder) = self.folder.get() {
            return Ok(folder);
        }
        let folder = TemporaryFolder::new()?;
        folder.write(BEFORE, self.text)?;
        Ok(self.folder.get_or_init(|| folder))
    }
}

impl Differ {
    fn algorithm(&self) -> &str {
        self.algorithm.get_or_init(|| {
            let configured = git::git(&["config", "--get", "diff.algorithm"], &[]).and_then(git::text);
            configured.map_or("default".to_string(), |name| name.trim().to_string())
        })
    }

    fn compare(&self, folder: &Path) -> Result<Vec<u8>, String> {
        let mut command = Command::new("git");
        command.args(NO_CONVERSION).args(DIFF).arg(format!("--diff-algorithm={}", self.algorithm()));
        command.args([BEFORE, AFTER]).current_dir(folder);
        command.env("GIT_CEILING_DIRECTORIES", folder.parent().unwrap_or(folder));
        for name in REPOSITORY_VARIABLES {
            command.env_remove(name);
        }
        let output = command.output().map_err(|error| format!("cannot run git: {error}"))?;
        match output.status.code() {
            Some(0 | FILES_DIFFER) => Ok(output.stdout),
            _ => Err(String::from_utf8_lossy(&output.stderr).trim().to_string()),
        }
    }
}

/// Most changes have only one good answer, and then git is not needed: if the lines that `before` has
/// too are there in the same order, no diff can add more or fewer than the other ones.
fn without_doubts(before: &[&[u8]], after: &[&[u8]]) -> Option<Vec<bool>> {
    let known: HashSet<_> = before.iter().collect();
    let is_new: Vec<_> = after.iter().map(|line| !known.contains(line)).collect();
    let mut rest = before.iter();
    let old_lines = after.iter().zip(&is_new).filter(|(_, &is_new)| !is_new);
    let is_in_order = old_lines.into_iter().all(|(line, _)| rest.any(|other| other == line));
    is_in_order.then_some(is_new)
}

fn added_lines(diff: &[u8]) -> impl Iterator<Item = Range<usize>> + '_ {
    lines::split(diff).into_iter().filter_map(|line| added_part(std::str::from_utf8(line).ok()?))
}

/// The lines, counted from 0, of a header such as `@@ -12,2 +14,3 @@ fn name() {`.
fn added_part(line: &str) -> Option<Range<usize>> {
    let (_, added) = line.strip_prefix("@@ -")?.split_once(" +")?;
    let (added, _) = added.split_once(" @@")?;
    let (first, count) = added.split_once(',').unwrap_or((added, "1"));
    let (first, count): (usize, usize) = (first.parse().ok()?, count.parse().ok()?);
    (count > 0).then(|| first - 1..first - 1 + count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_header_says_which_lines_are_new() {
        assert_eq!(added_part("@@ -12,2 +14,3 @@ fn name() {\n"), Some(13..16));
        assert_eq!(added_part("@@ -12 +14 @@\n"), Some(13..14));
        assert_eq!(added_part("@@ -12,2 +13,0 @@\n"), None);
        assert_eq!(added_part("+@@ -1 +1 @@\n"), None);
    }

    /// `x` is a line of the person, and `.` an old one.
    fn touched(before: &str, after: &str, algorithm: &str) -> String {
        let differ = Differ { algorithm: OnceLock::from(algorithm.to_string()) };
        let before = TextBefore { text: before.into(), has_any_line_ending: false };
        let is_touched = Before::new(&before, &differ).touched_lines(after.as_bytes()).unwrap();
        is_touched.into_iter().map(|is_touched| if is_touched { 'x' } else { '.' }).collect()
    }

    #[test]
    fn a_new_text_is_all_of_the_person() {
        assert_eq!(touched("", "a\nb", "default"), "xx");
    }

    #[test]
    fn new_lines_between_old_ones_leave_no_doubts() {
        let split = |text: &'static str| lines::split(text.as_bytes());
        assert_eq!(without_doubts(&split("a\nb\nc\n"), &split("a\nnew\nc\n")), Some(vec![false, true, false]));
        assert_eq!(without_doubts(&split("a\nb\n"), &split("b\na\n")), None);
        assert_eq!(without_doubts(&split("a\n\nb\n"), &split("a\n\n\nb\n")), None);
    }

    /// Any of the two empty lines, or of the two `}`, could be the new one. Git looks at the block.
    #[test]
    fn a_new_function_starts_where_git_says() {
        let before = "fn a() {\n    x\n}\n\nfn c() {\n    z\n}\n";
        let after = "fn a() {\n    x\n}\n\nfn b() {\n    y\n}\n\nfn c() {\n    z\n}\n";
        assert_eq!(touched(before, after, "default"), "....xxxx...");
    }

    #[test]
    fn the_algorithm_of_the_person_decides_which_block_moved() {
        let before = "a\n}\n}\n}\nb\n";
        let after = "b\n}\n}\n}\na\n";
        assert_eq!(touched(before, after, "myers"), "x...x");
        assert_eq!(touched(before, after, "patience"), ".xxxx");
    }
}
