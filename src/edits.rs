//! The work of the formatter, cut into the smallest pieces that make sense alone.

use crate::lines::{self, Change};

/// What a formatter adds, removes or changes without changing the meaning, besides white space.
const LOOSE_BYTES: &[u8] = b"'\"`,;()\\";

/// The changes from `current` to `formatted`, from top to bottom.
pub fn between(current: &[&[u8]], formatted: &[&[u8]]) -> Vec<Change> {
    let mut pieces = Vec::new();
    let mut same_until = (0, 0);
    for change in same_content(current, formatted) {
        pieces.extend(one_by_one(same_until, change.old.start));
        same_until = (change.old.end, change.new.end);
        cut(change, current, formatted, &mut pieces);
    }
    pieces.extend(one_by_one(same_until, current.len()));
    pieces.retain(|piece| current[piece.old.clone()] != formatted[piece.new.clone()]);
    pieces
}

/// The changes without looking at the white space. With it, when the formatter moves a whole block to
/// the right, a line can look the same as another one that was at that distance before.
fn same_content(current: &[&[u8]], formatted: &[&[u8]]) -> Vec<Change> {
    let contents = |lines: &[&[u8]]| lines.iter().map(|line| content(line)).collect::<Vec<_>>();
    lines::compare(&contents(current), &contents(formatted))
}

fn content(line: &[u8]) -> Vec<u8> {
    match is_only_loose(line) {
        true => line.trim_ascii().to_vec(),
        false => firm_bytes(line).collect(),
    }
}

/// The lines after `start` that are pairs with the same content, until `old_end`.
fn one_by_one(start: (usize, usize), old_end: usize) -> impl Iterator<Item = Change> {
    (start.0..old_end).zip(start.1..).map(|(old, new)| Change { old: old..old + 1, new: new..new + 1 })
}

/// A diff puts neighbour lines in one change. Here they are separated again wherever the text until
/// that point is the same on both sides, so that `a=1` and `b=2` below it are two pieces.
fn cut(change: Change, current: &[&[u8]], formatted: &[&[u8]], pieces: &mut Vec<Change>) {
    let mut start = (change.old.start, change.new.start);
    let end = (change.old.end, change.new.end);
    while let Some(next) = next_cut(start, end, current, formatted) {
        pieces.push(Change { old: start.0..next.0, new: start.1..next.1 });
        start = next;
    }
    if start != end {
        pieces.push(Change { old: start.0..end.0, new: start.1..end.1 });
    }
}

fn next_cut(
    start: (usize, usize),
    end: (usize, usize),
    current: &[&[u8]],
    formatted: &[&[u8]],
) -> Option<(usize, usize)> {
    let (mut old, mut new) = start;
    let (mut old_text, mut new_text) = (Vec::new(), Vec::new());
    let mut equal = 0;
    loop {
        if old_text.len() <= new_text.len() && old < end.0 {
            old_text.extend(firm_bytes(current[old]));
            old += 1;
        } else if new < end.1 {
            new_text.extend(firm_bytes(formatted[new]));
            new += 1;
        } else {
            return None;
        }
        let shared = old_text.len().min(new_text.len());
        if old_text[equal..shared] != new_text[equal..shared] {
            return None;
        }
        equal = shared;
        if old_text.len() == new_text.len() && shared > 0 {
            break;
        }
    }
    // A line such as `);` belongs to what it closes.
    old += current[old..end.0].iter().take_while(|line| is_only_loose(line)).count();
    new += formatted[new..end.1].iter().take_while(|line| is_only_loose(line)).count();
    Some((old, new))
}

fn firm_bytes<'a>(line: &'a [u8]) -> impl Iterator<Item = u8> + 'a {
    line.iter().copied().filter(|byte| !byte.is_ascii_whitespace() && !LOOSE_BYTES.contains(byte))
}

fn is_only_loose(line: &[u8]) -> bool {
    !line.trim_ascii().is_empty() && firm_bytes(line).next().is_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pieces(current: &str, formatted: &str) -> Vec<Change> {
        between(&lines::split(current.as_bytes()), &lines::split(formatted.as_bytes()))
    }

    #[test]
    fn neighbour_lines_are_separate_pieces() {
        let expected = [Change { old: 0..1, new: 0..1 }, Change { old: 1..2, new: 1..2 }];
        assert_eq!(pieces("a=1\nb=2\n", "a = 1\nb = 2\n"), expected);
    }

    #[test]
    fn a_line_that_becomes_several_is_one_piece_with_its_closing_line() {
        let expected = [Change { old: 0..1, new: 0..3 }, Change { old: 1..2, new: 3..4 }];
        assert_eq!(pieces("f(a,b)\nc=1\n", "f(\n    a, b\n)\nc = 1\n"), expected);
    }

    #[test]
    fn a_line_that_moves_is_missing_in_one_place_and_new_in_the_other() {
        let expected = [Change { old: 0..1, new: 0..0 }, Change { old: 2..2, new: 1..2 }];
        assert_eq!(pieces("import b\nimport a\n", "import a\nimport b\n"), expected);
    }
}
