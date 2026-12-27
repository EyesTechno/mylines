//! Which changes of the formatter stay: the ones on the lines of the person, and the few others that
//! they need for the code to be the same.

use crate::edits;
use crate::indent::{self, Line};
use crate::lines::{self, Change};
use std::ops::Range;

/// If a line of the person needs more lines of other people than this, it stays without format.
const MOST_EXTRA_LINES: usize = 20;
/// Each round only adds format, so it ends alone. Large changes have needed five.
const MOST_ROUNDS: usize = 10;

/// Says if a text is the same code as the original one.
pub trait Judge {
    fn is_same_code(&mut self, text: &[u8]) -> bool;
}

#[derive(Debug, PartialEq)]
pub struct Outcome {
    pub text: Vec<u8>,
    /// The lines of the original text that changed, counted from 0.
    pub changed: Vec<Range<usize>>,
    /// The lines of the person that should have changed, but could not alone.
    pub left: Vec<Range<usize>>,
}

/// Formats only the lines of `current` that `touched_lines` says.
pub fn format_touched(
    touched_lines: impl Fn(&[u8]) -> Result<Vec<bool>, String>,
    current: &[u8],
    formatted: &[u8],
    judge: &mut impl Judge,
) -> Result<Outcome, String> {
    if current == formatted {
        return Ok(Outcome { text: current.to_vec(), changed: Vec::new(), left: Vec::new() });
    }
    let (mut text, left) = format_once(touched_lines(current)?, current, formatted, judge);
    // Between equal lines, a diff has to guess which one is new. After the first changes the guess can
    // be another one, and without this a second run of the program would find more to do.
    let mut previous = current.to_vec();
    for _ in 1..MOST_ROUNDS {
        if text == previous {
            break;
        }
        let (next, _) = format_once(touched_lines(&text)?, &text, formatted, judge);
        previous = std::mem::replace(&mut text, next);
    }
    let changes = lines::compare(&lines::split(current), &lines::split(&text));
    Ok(Outcome { text, changed: changes.into_iter().map(|change| change.old).collect(), left })
}

fn format_once(
    is_touched: Vec<bool>,
    current: &[u8],
    formatted: &[u8],
    judge: &mut impl Judge,
) -> (Vec<u8>, Vec<Range<usize>>) {
    let (current, formatted) = (lines::split(current), lines::split(formatted));
    let changes = edits::between(&current, &formatted);
    let wanted: Vec<_> = changes.iter().map(|change| touches(change, &current, &is_touched)).collect();
    let mut chooser = Chooser { current: &current, formatted: &formatted, changes: &changes, is_touched, judge };
    let chosen = chooser.choose(&wanted);
    let left = (0..changes.len()).filter(|&index| wanted[index] && !chosen[index]);
    (chooser.text_with(&chosen), left.map(|index| changes[index].old.clone()).collect())
}

fn touches(change: &Change, current: &[&[u8]], is_touched: &[bool]) -> bool {
    if !change.old.is_empty() {
        return is_touched[change.old.clone()].contains(&true);
    }
    // A line that only appears, such as an empty one, belongs to the lines on both sides. An empty
    // neighbour does not count, because a diff may say that any of several empty lines is the new one.
    let neighbours = change.old.start.saturating_sub(1)..(change.old.end + 1).min(current.len());
    neighbours.into_iter().any(|line| is_touched[line] && !current[line].trim_ascii().is_empty())
}

struct Chooser<'a, J: Judge> {
    current: &'a [&'a [u8]],
    formatted: &'a [&'a [u8]],
    changes: &'a [Change],
    is_touched: Vec<bool>,
    judge: &'a mut J,
}

impl<J: Judge> Chooser<'_, J> {
    fn choose(&mut self, wanted: &[bool]) -> Vec<bool> {
        if self.is_valid(wanted) {
            return wanted.to_vec();
        }
        let groups: Vec<_> = runs(wanted).into_iter().flat_map(|run| self.valid_parts(run)).collect();
        let together = self.only(&groups);
        if self.is_valid(&together) {
            return together;
        }
        self.add_one_by_one(groups)
    }

    /// Each group is valid alone, but two of them may not be valid together.
    fn add_one_by_one(&mut self, groups: Vec<Range<usize>>) -> Vec<bool> {
        let mut accepted = Vec::new();
        for group in groups {
            accepted.push(group);
            if !self.is_valid(&self.only(&accepted)) {
                accepted.pop();
            }
        }
        self.only(&accepted)
    }

    /// If a run needs too many other lines, perhaps only one of its halves does.
    fn valid_parts(&mut self, run: Range<usize>) -> Vec<Range<usize>> {
        if let Some(valid) = self.smallest_valid(run.clone()) {
            return vec![valid];
        }
        if run.len() == 1 {
            return Vec::new();
        }
        let half = run.start + run.len() / 2;
        [self.valid_parts(run.start..half), self.valid_parts(half..run.end)].concat()
    }

    /// The run with as few of the changes around it as possible.
    fn smallest_valid(&mut self, run: Range<usize>) -> Option<Range<usize>> {
        let mut extra = 0;
        let mut valid = run.clone();
        while !self.is_valid(&self.only(&[valid.clone()])) {
            let is_everything = valid == (0..self.changes.len());
            if is_everything || self.extra_lines(&valid) > MOST_EXTRA_LINES {
                return None;
            }
            extra = (extra * 2).max(1);
            valid = run.start.saturating_sub(extra)..(run.end + extra).min(self.changes.len());
        }
        let start = self.nearest(valid.start, run.start, |start| start..valid.end);
        let end = self.nearest(valid.end, run.end, |end| start..end);
        Some(start..end).filter(|smallest| self.extra_lines(smallest) <= MOST_EXTRA_LINES)
    }

    /// The limit of a range that is nearest to `goal` and still valid, between `valid` and `goal`.
    fn nearest(&mut self, valid: usize, goal: usize, range: impl Fn(usize) -> Range<usize>) -> usize {
        let (mut valid, mut goal) = (valid, goal);
        if valid == goal || self.is_valid(&self.only(&[range(goal)])) {
            return goal;
        }
        while valid.abs_diff(goal) > 1 {
            let half = (valid + goal) / 2;
            match self.is_valid(&self.only(&[range(half)])) {
                true => valid = half,
                false => goal = half,
            }
        }
        valid
    }

    fn extra_lines(&self, range: &Range<usize>) -> usize {
        let lines = self.changes[range.clone()].iter().flat_map(|change| change.old.clone());
        lines.filter(|&line| !self.is_touched[line]).count()
    }

    fn only(&self, ranges: &[Range<usize>]) -> Vec<bool> {
        let mut chosen = vec![false; self.changes.len()];
        for range in ranges {
            chosen[range.clone()].fill(true);
        }
        chosen
    }

    fn is_valid(&mut self, chosen: &[bool]) -> bool {
        // Nothing and everything are the original and the formatted text, which need no check.
        let is_whole = chosen.iter().all(|&is_chosen| is_chosen == chosen[0]);
        is_whole || self.judge.is_same_code(&self.text_with(chosen))
    }

    /// The current text with only some of the changes.
    fn text_with(&self, chosen: &[bool]) -> Vec<u8> {
        let mut result = Vec::new();
        let (mut old, mut new) = (0, 0);
        for (change, &is_chosen) in self.changes.iter().zip(chosen) {
            self.add_original(&mut result, old..change.old.start, new..change.new.start);
            match is_chosen {
                true => {
                    let before = self.current[change.old.clone()].first().copied();
                    result.extend(self.formatted[change.new.clone()].iter().map(|line| Line::formatted(line, before)));
                }
                false => self.add_original(&mut result, change.old.clone(), change.new.clone()),
            }
            (old, new) = (change.old.end, change.new.end);
        }
        self.add_original(&mut result, old..self.current.len(), new..self.formatted.len());
        indent::fit(&result)
    }

    /// Lines that stay as they are, next to what the formatter would do with them.
    fn add_original<'b>(&'b self, result: &mut Vec<Line<'b>>, old: Range<usize>, new: Range<usize>) {
        for (offset, line) in self.current[old].iter().enumerate() {
            result.push(Line::original(line, self.formatted[new.clone()].get(offset).copied()));
        }
    }
}

/// The ranges of values that are true.
fn runs(values: &[bool]) -> Vec<Range<usize>> {
    let mut runs: Vec<Range<usize>> = Vec::new();
    for index in (0..values.len()).filter(|&index| values[index]) {
        match runs.last_mut() {
            Some(run) if run.end == index => run.end += 1,
            _ => runs.push(index..index + 1),
        }
    }
    runs
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Code where a part of the format is never valid, as if one bracket were around all of it.
    struct AllOrNothing;

    impl Judge for AllOrNothing {
        fn is_same_code(&mut self, _: &[u8]) -> bool {
            false
        }
    }

    /// Formats a file of this many lines, where only the first one is from the person.
    fn with_one_touched_line(line_count: usize) -> Outcome {
        let lines = |form: fn(usize) -> String| (0..line_count).map(form).collect::<String>();
        let current = lines(|number| format!("a={number}\n"));
        let formatted = lines(|number| format!("a = {number}\n"));
        let only_the_first = |_: &[u8]| Ok((0..line_count).map(|line| line == 0).collect());
        format_touched(only_the_first, current.as_bytes(), formatted.as_bytes(), &mut AllOrNothing).unwrap()
    }

    #[test]
    fn a_line_takes_the_other_lines_that_it_needs() {
        let outcome = with_one_touched_line(MOST_EXTRA_LINES + 1);
        assert_eq!(outcome.changed.iter().map(Range::len).sum::<usize>(), MOST_EXTRA_LINES + 1);
        assert!(outcome.left.is_empty());
    }

    #[test]
    fn a_line_that_needs_too_many_others_stays_without_format() {
        let outcome = with_one_touched_line(MOST_EXTRA_LINES + 2);
        assert!(outcome.changed.is_empty());
        assert!(outcome.left.contains(&(0..1)));
    }
}
