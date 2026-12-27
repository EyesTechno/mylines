//! The same edits in another version of the file: the format of what is staged, in the file of the
//! folder, which may have more changes.

use crate::lines::{self, Change};
use std::ops::Range;

#[derive(Debug, PartialEq)]
pub struct Merged {
    pub text: Vec<u8>,
    /// Without other changes, the result is just the new text.
    pub has_other_changes: bool,
}

/// Makes in `other` the edits that turn `old` into `new`. All the lines where `other` is different
/// from `old` stay byte for byte. `None` if an edit touches one of them.
pub fn repeat_edits(old: &[u8], new: &[u8], other: &[u8]) -> Option<Merged> {
    // Git can give a file `\r\n` in the folder and `\n` in the commit, and that is not a change.
    let (old_lines, other_lines) = (lines::split(old), lines::split(other));
    let edits = lines::compare(&without_endings(&old_lines), &without_endings(&lines::split(new)));
    let other_changes = lines::compare(&without_endings(&old_lines), &without_endings(&other_lines));
    if edits.iter().any(|edit| other_changes.iter().any(|change| meet(&edit.old, &change.old))) {
        return None;
    }
    let new = match (lines::uses_crlf(old), lines::uses_mostly_crlf(other)) {
        (false, true) => lines::to_crlf(new),
        (true, false) => lines::to_lf(new),
        _ => new.to_vec(),
    };
    let new_lines = lines::split(&new);
    let mut text = Vec::new();
    let mut done = 0;
    for edit in &edits {
        let start = place_in_other(edit.old.start, &other_changes);
        text.extend(other_lines[done..start].concat());
        text.extend(new_lines[edit.new.clone()].concat());
        done = start + edit.old.len();
    }
    text.extend(other_lines[done..].concat());
    Some(Merged { text, has_other_changes: !other_changes.is_empty() })
}

fn without_endings<'a>(lines: &[&'a [u8]]) -> Vec<(&'a [u8], bool)> {
    let parts = |line: &&'a [u8]| match line.strip_suffix(b"\n") {
        Some(line) => (line.strip_suffix(b"\r").unwrap_or(line), true),
        None => (*line, false),
    };
    lines.iter().map(parts).collect()
}

/// Neighbour lines do not meet, but two insertions in the same place do: nobody knows their order.
fn meet(one: &Range<usize>, other: &Range<usize>) -> bool {
    match one.is_empty() || other.is_empty() {
        true => one.start <= other.end && other.start <= one.end,
        false => one.start < other.end && other.start < one.end,
    }
}

/// Where a line of the old text, which did not change, is in the other one.
fn place_in_other(line: usize, changes: &[Change]) -> usize {
    let last_above = changes.iter().rev().find(|change| change.old.end <= line);
    last_above.map_or(line, |change| change.new.end + line - change.old.end)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn merged(old: &str, new: &str, other: &str) -> Option<String> {
        repeat_edits(old.as_bytes(), new.as_bytes(), other.as_bytes())
            .map(|merged| String::from_utf8(merged.text).unwrap())
    }

    #[test]
    fn without_other_changes_the_result_is_the_new_text() {
        let result = repeat_edits(b"a=1\nb\n", b"a = 1\nb\n", b"a=1\nb\n").unwrap();
        assert_eq!(result, Merged { text: b"a = 1\nb\n".to_vec(), has_other_changes: false });
    }

    #[test]
    fn changes_above_below_and_next_to_an_edit_stay() {
        let result = merged("a\nb=1\nc\nd\n", "a\nb = 1\nc\nd\n", "new\nnew\na\nb=1\nC\n");
        assert_eq!(result.unwrap(), "new\nnew\na\nb = 1\nC\n");
    }

    #[test]
    fn an_edit_on_a_line_with_other_changes_is_not_possible() {
        assert_eq!(merged("a=1\nb\n", "a = 1\nb\n", "a=2\nb\n"), None);
    }

    #[test]
    fn an_edit_where_the_other_text_has_a_new_line_is_not_possible() {
        assert_eq!(merged("a(b)\nc\n", "a(\nb)\nc\n", "a(b)\nnew\nc\n"), None);
        assert_eq!(merged("a\nb\n", "a\n\nb\n", "a\nnew\nb\n"), None);
    }

    #[test]
    fn the_line_endings_of_the_other_text_stay() {
        assert_eq!(merged("a=1\nb\n", "a = 1\nb\n", "a=1\r\nb\r\nc\r\n").unwrap(), "a = 1\r\nb\r\nc\r\n");
        assert_eq!(merged("a=1\r\nb\r\n", "a = 1\r\nb\r\n", "a=1\nb\n").unwrap(), "a = 1\nb\n");
        assert_eq!(merged("a=1\nb\nc\n", "a = 1\nb\nc\n", "a=1\nb\r\nc\n").unwrap(), "a = 1\nb\r\nc\n");
    }

    #[test]
    fn a_missing_line_ending_at_the_end_is_a_change_of_its_own() {
        assert_eq!(merged("a=1\nb", "a = 1\nb\n", "a=1\nb").unwrap(), "a = 1\nb\n");
        assert_eq!(merged("a=1\nb\n", "a = 1\nb\n", "a=1\nb").unwrap(), "a = 1\nb");
    }
}
