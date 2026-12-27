//! Lines of a text, and which ones differ between two texts.

use std::collections::HashMap;
use std::hash::Hash;
use std::ops::Range;

/// The lines of `old` that become the lines of `new`. One of the two can be empty.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub old: Range<usize>,
    pub new: Range<usize>,
}

/// Each line keeps its line ending, so that joining them gives the same text again.
pub fn split(text: &[u8]) -> Vec<&[u8]> {
    text.split_inclusive(|&byte| byte == b'\n').collect()
}

pub fn uses_crlf(text: &[u8]) -> bool {
    text.windows(2).any(|pair| pair == b"\r\n")
}

/// If at least half of the lines end with `\r\n`.
pub fn uses_mostly_crlf(text: &[u8]) -> bool {
    let crlf_count = split(text).iter().filter(|line| line.ends_with(b"\r\n")).count();
    crlf_count > 0 && 2 * crlf_count >= text.iter().filter(|&&byte| byte == b'\n').count()
}

/// For a text where no line ends with `\r\n` yet.
pub fn to_crlf(text: &[u8]) -> Vec<u8> {
    let with_crlf = |line: &&[u8]| match line.strip_suffix(b"\n") {
        Some(line) => [line, b"\r\n"].concat(),
        None => line.to_vec(),
    };
    split(text).iter().flat_map(with_crlf).collect()
}

pub fn to_lf(text: &[u8]) -> Vec<u8> {
    let with_lf = |line: &&[u8]| match line.strip_suffix(b"\r\n") {
        Some(line) => [line, b"\n"].concat(),
        None => line.to_vec(),
    };
    split(text).iter().flat_map(with_lf).collect()
}

/// The smallest set of changes, found with the algorithm of Myers in linear space.
pub fn compare<T: Eq + Hash>(old: &[T], new: &[T]) -> Vec<Change> {
    // In a large file, the algorithm compares lines millions of times, and numbers are faster than texts.
    let mut numbers = HashMap::new();
    let mut number_of = |line| {
        let next = numbers.len() as u32;
        *numbers.entry(line).or_insert(next)
    };
    let old: Vec<_> = old.iter().map(&mut number_of).collect();
    let new: Vec<_> = new.iter().map(&mut number_of).collect();
    let mut changes = Vec::new();
    compare_part(&old, &new, 0..old.len(), 0..new.len(), &mut changes);
    changes
}

fn compare_part<T: PartialEq>(
    old: &[T],
    new: &[T],
    old_part: Range<usize>,
    new_part: Range<usize>,
    changes: &mut Vec<Change>,
) {
    let start = common_start(&old[old_part.clone()], &new[new_part.clone()]);
    let old_part = old_part.start + start..old_part.end;
    let new_part = new_part.start + start..new_part.end;
    let end = common_end(&old[old_part.clone()], &new[new_part.clone()]);
    let old_part = old_part.start..old_part.end - end;
    let new_part = new_part.start..new_part.end - end;

    if old_part.is_empty() && new_part.is_empty() {
        return;
    }
    if old_part.is_empty() || new_part.is_empty() {
        return add(changes, Change { old: old_part, new: new_part });
    }
    let Some((old_middle, new_middle)) = middle(&old[old_part.clone()], &new[new_part.clone()]) else {
        return add(changes, Change { old: old_part, new: new_part });
    };
    let old_middle = old_part.start + old_middle;
    let new_middle = new_part.start + new_middle;
    compare_part(old, new, old_part.start..old_middle, new_part.start..new_middle, changes);
    compare_part(old, new, old_middle..old_part.end, new_middle..new_part.end, changes);
}

/// Changes that touch each other are one.
fn add(changes: &mut Vec<Change>, change: Change) {
    if let Some(last) = changes.last_mut() {
        if last.old.end == change.old.start && last.new.end == change.new.start {
            last.old.end = change.old.end;
            last.new.end = change.new.end;
            return;
        }
    }
    changes.push(change);
}

fn common_start<T: PartialEq>(old: &[T], new: &[T]) -> usize {
    old.iter().zip(new).take_while(|(old, new)| old == new).count()
}

fn common_end<T: PartialEq>(old: &[T], new: &[T]) -> usize {
    old.iter().rev().zip(new.iter().rev()).take_while(|(old, new)| old == new).count()
}

/// How far each diagonal has got. Diagonals go from `-limit` to `limit`.
struct Reach {
    furthest: Vec<i32>,
    limit: isize,
}

/// The value of a diagonal that has not started. It is less than all the others.
const NOT_STARTED: i32 = -1;

impl Reach {
    fn new(limit: isize) -> Self {
        let mut reach = Reach { furthest: vec![NOT_STARTED; (2 * limit + 1) as usize], limit };
        // The first step comes from here.
        reach.set(1, 0);
        reach
    }

    fn index(&self, diagonal: isize) -> usize {
        (diagonal + self.limit) as usize
    }

    fn get(&self, diagonal: isize) -> usize {
        self.furthest[self.index(diagonal)].max(0) as usize
    }

    fn set(&mut self, diagonal: isize, position: usize) {
        let index = self.index(diagonal);
        self.furthest[index] = position as i32;
    }

    fn has(&self, diagonal: isize) -> bool {
        diagonal.abs() < self.limit
    }

    /// Where a path with one more difference arrives, before it follows the equal lines.
    fn step(&self, diagonal: isize) -> (usize, usize) {
        let index = self.index(diagonal);
        let old = self.furthest[index + 1].max(self.furthest[index - 1] + 1);
        (old as usize, (old as isize - diagonal) as usize)
    }
}

/// A point of a shortest path, where the search from the start meets the search from the end.
/// `None` when it does not divide the problem into two smaller ones.
fn middle<T: PartialEq>(old: &[T], new: &[T]) -> Option<(usize, usize)> {
    let (old_length, new_length) = (old.len(), new.len());
    let delta = old_length as isize - new_length as isize;
    let is_odd = delta % 2 != 0;
    let most_differences = (old_length + new_length).div_ceil(2) as isize;
    let mut forward = Reach::new(most_differences + 2);
    let mut backward = Reach::new(most_differences + 2);
    let divides = |point: &(usize, usize)| *point != (0, 0) && *point != (old_length, new_length);

    for differences in 0..=most_differences {
        for diagonal in (-differences..=differences).step_by(2) {
            let (old_start, new_start) = forward.step(diagonal);
            let is_inside = old_start < old_length && new_start < new_length;
            let equal = if is_inside { common_start(&old[old_start..], &new[new_start..]) } else { 0 };
            forward.set(diagonal, old_start + equal);
            let opposite = delta - diagonal;
            let meets = backward.has(opposite) && old_start + equal + backward.get(opposite) >= old_length;
            if is_odd && opposite.abs() < differences && meets {
                return Some((old_start, new_start)).filter(divides);
            }
        }
        for diagonal in (-differences..=differences).step_by(2) {
            let (old_done, new_done) = backward.step(diagonal);
            let is_inside = old_done < old_length && new_done < new_length;
            let equal = match is_inside {
                true => common_end(&old[..old_length - old_done], &new[..new_length - new_done]),
                false => 0,
            };
            backward.set(diagonal, old_done + equal);
            let opposite = delta - diagonal;
            let meets = forward.has(opposite) && old_done + equal + forward.get(opposite) >= old_length;
            if !is_odd && opposite.abs() <= differences && meets {
                return Some((old_length - old_done - equal, new_length - new_done - equal)).filter(divides);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn changes(old: &str, new: &str) -> Vec<Change> {
        compare(&split(old.as_bytes()), &split(new.as_bytes()))
    }

    #[test]
    fn equal_texts_have_no_changes() {
        assert_eq!(changes("a\nb\n", "a\nb\n"), []);
    }

    #[test]
    fn an_added_line_has_an_empty_old_part() {
        assert_eq!(changes("a\nc\n", "a\nb\nc\n"), [Change { old: 1..1, new: 1..2 }]);
    }

    #[test]
    fn the_line_ending_of_the_last_line_counts() {
        assert_eq!(changes("a\nb", "a\nb\n"), [Change { old: 1..2, new: 1..2 }]);
    }

    #[test]
    fn line_endings_change_in_both_directions() {
        assert_eq!(to_crlf(b"a\n\nb"), b"a\r\n\r\nb");
        assert_eq!(to_lf(b"a\r\n\r\nb"), b"a\n\nb");
    }

    #[test]
    fn two_changes_apart_stay_apart() {
        let expected = [Change { old: 0..1, new: 0..1 }, Change { old: 2..3, new: 2..2 }];
        assert_eq!(changes("a\nb\nc\nd\n", "x\nb\nd\n"), expected);
    }

    /// The length of the longest common subsequence, with the simple method.
    fn most_equal_lines(old: &[&[u8]], new: &[&[u8]]) -> usize {
        let mut row = vec![0; new.len() + 1];
        for old_line in old {
            let mut diagonal = 0;
            for (index, new_line) in new.iter().enumerate() {
                let above = row[index + 1];
                row[index + 1] = if old_line == new_line { diagonal + 1 } else { above.max(row[index]) };
                diagonal = above;
            }
        }
        row[new.len()]
    }

    #[test]
    fn many_small_texts_give_the_smallest_changes_that_turn_one_into_the_other() {
        let mut seed: u32 = 7;
        let mut random_text = || {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            let length = (seed >> 16) % 9;
            (0..length).map(|index| ["a\n", "b\n", "c\n"][(seed >> (index * 2 + 5)) as usize % 3]).collect::<String>()
        };
        for _ in 0..20_000 {
            let (old_text, new_text) = (random_text(), random_text());
            let (old, new) = (split(old_text.as_bytes()), split(new_text.as_bytes()));
            let found = compare(&old, &new);
            let mut rebuilt: Vec<&[u8]> = Vec::new();
            let mut position = 0;
            for change in &found {
                rebuilt.extend(&old[position..change.old.start]);
                rebuilt.extend(&new[change.new.clone()]);
                position = change.old.end;
            }
            rebuilt.extend(&old[position..]);
            assert_eq!(rebuilt, new, "{old_text:?} {new_text:?}");
            let removed: usize = found.iter().map(|change| change.old.len()).sum();
            assert_eq!(old.len() - removed, most_equal_lines(&old, &new), "{old_text:?} {new_text:?}");
        }
    }
}
