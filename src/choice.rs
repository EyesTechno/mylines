//! Which changes of the formatter stay: the ones on the lines of the person, and the few others that
//! they need for the code to be the same.

use crate::edits;
use crate::indent::{self, Line};
use crate::lines::{self, Change};
use std::collections::HashMap;
use std::ops::Range;

/// If a line of the person needs more lines of other people than this, it stays without format.
pub const MOST_EXTRA_LINES: usize = 20;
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

impl Outcome {
    pub fn unchanged(text: &[u8]) -> Self {
        Outcome { text: text.to_vec(), changed: Vec::new(), left: Vec::new() }
    }

    /// The result of both, if `next` started from the text of this one, and this one from `original`.
    pub fn followed_by(self, next: Outcome, original: &[u8]) -> Self {
        if self.text == original {
            return next;
        }
        Outcome { changed: changed_lines(original, &next.text), text: next.text, left: self.left }
    }
}

fn changed_lines(original: &[u8], text: &[u8]) -> Vec<Range<usize>> {
    let changes = lines::compare(&lines::split(original), &lines::split(text));
    changes.into_iter().map(|change| change.old).collect()
}

/// Formats only the lines of `current` that `touched_lines` says.
pub fn format_touched(
    touched_lines: impl Fn(&[u8]) -> Result<Vec<bool>, String>,
    current: &[u8],
    formatted: &[u8],
    judge: &mut impl Judge,
) -> Result<Outcome, String> {
    if current == formatted {
        return Ok(Outcome::unchanged(current));
    }
    let mut answers = Answers { judge, known: HashMap::from([(current.to_vec(), true)]) };
    let (mut text, left) = format_once(touched_lines(current)?, current, formatted, &mut answers);
    // Between equal lines, a diff has to guess which one is new. After the first changes the guess can
    // be another one, and without this a second run of the program would find more to do.
    let mut previous = current.to_vec();
    for _ in 1..MOST_ROUNDS {
        if text == previous {
            break;
        }
        let (next, _) = format_once(touched_lines(&text)?, &text, formatted, &mut answers);
        previous = std::mem::replace(&mut text, next);
    }
    Ok(Outcome { changed: changed_lines(current, &text), text, left })
}

/// The judge runs the formatter, which can take seconds, so it gets each text only once.
struct Answers<'a, J: Judge> {
    judge: &'a mut J,
    known: HashMap<Vec<u8>, bool>,
}

impl<J: Judge> Answers<'_, J> {
    fn is_same_code(&mut self, text: Vec<u8>) -> bool {
        *self.known.entry(text).or_insert_with_key(|text| self.judge.is_same_code(text))
    }
}

fn format_once(
    is_touched: Vec<bool>,
    current: &[u8],
    formatted: &[u8],
    answers: &mut Answers<impl Judge>,
) -> (Vec<u8>, Vec<Range<usize>>) {
    let (current, formatted) = (lines::split(current), lines::split(formatted));
    let changes = edits::between(&current, &formatted);
    let wanted: Vec<_> = changes.iter().map(|change| touches(change, &current, &is_touched)).collect();
    let mut chooser = Chooser { current: &current, formatted: &formatted, changes: &changes, is_touched, answers };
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

struct Chooser<'a, 'b, J: Judge> {
    current: &'a [&'a [u8]],
    formatted: &'a [&'a [u8]],
    changes: &'a [Change],
    is_touched: Vec<bool>,
    answers: &'a mut Answers<'b, J>,
}

impl<J: Judge> Chooser<'_, '_, J> {
    fn choose(&mut self, wanted: &[bool]) -> Vec<bool> {
        if self.is_valid(wanted) {
            return wanted.to_vec();
        }
        let groups = self.valid_groups(&runs(wanted));
        let together = self.only(&groups);
        if self.is_valid(&together) {
            return together;
        }
        self.add_one_by_one(groups)
    }

    /// Makes each run valid, for runs that are not valid together. Normally only a few of them need other
    /// lines, and halves find those with fewer questions to the formatter than asking for each run.
    fn valid_groups(&mut self, runs: &[Range<usize>]) -> Vec<Range<usize>> {
        if let [run] = runs {
            return self.valid_parts(run.clone());
        }
        let (above, below) = runs.split_at(runs.len() / 2);
        if self.is_valid(&self.only(above)) {
            // Then the problem is in the half below, and there is no need to ask.
            return [above.to_vec(), self.valid_groups(below)].concat();
        }
        let above = self.valid_groups(above);
        let is_below_valid = self.is_valid(&self.only(below));
        let below = if is_below_valid { below.to_vec() } else { self.valid_groups(below) };
        [above, below].concat()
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
            // The lines that it needs can be all on one side, so both together may be more than the limit.
            let least_extra = self.extra_lines(valid.start..run.end).min(self.extra_lines(run.start..valid.end));
            if is_everything || least_extra > MOST_EXTRA_LINES {
                return None;
            }
            extra = (extra * 2).max(1);
            valid = run.start.saturating_sub(extra)..(run.end + extra).min(self.changes.len());
        }
        let start = self.nearest(valid.start, run.start, |start| start..valid.end);
        let end = self.nearest(valid.end, run.end, |end| start..end);
        Some(start..end).filter(|smallest| self.extra_lines(smallest.clone()) <= MOST_EXTRA_LINES)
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

    fn extra_lines(&self, range: Range<usize>) -> usize {
        let lines = self.changes[range].iter().flat_map(|change| change.old.clone());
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
        is_whole || {
            let text = self.text_with(chosen);
            self.answers.is_same_code(text)
        }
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

    const LINE_COUNT: usize = 200;
    const OWN: usize = 100;

    /// Code where a part of the format of these lines is never valid, as if one bracket were around them.
    struct AllOrNothing(Range<usize>);

    impl Judge for AllOrNothing {
        fn is_same_code(&mut self, text: &[u8]) -> bool {
            let lines = lines::split(text);
            let formatted_count = lines[self.0.clone()].iter().filter(|line| line.contains(&b' ')).count();
            formatted_count == 0 || formatted_count == self.0.len()
        }
    }

    /// Formats a file where only the line `OWN` is from the person, and the lines of `block` go together.
    fn with_block(block: Range<usize>) -> Outcome {
        let lines = |form: fn(usize) -> String| (0..LINE_COUNT).map(form).collect::<String>();
        let current = lines(|number| format!("a={number}\n"));
        let formatted = lines(|number| format!("a = {number}\n"));
        let is_own = |_: &[u8]| Ok((0..LINE_COUNT).map(|line| line == OWN).collect());
        format_touched(is_own, current.as_bytes(), formatted.as_bytes(), &mut AllOrNothing(block)).unwrap()
    }

    #[test]
    fn a_line_takes_the_other_lines_that_it_needs_on_any_side() {
        for lines_above in [0, MOST_EXTRA_LINES / 2, MOST_EXTRA_LINES] {
            let start = OWN - lines_above;
            let block = start..start + MOST_EXTRA_LINES + 1;
            let outcome = with_block(block.clone());
            assert_eq!(outcome.changed, [block]);
            assert!(outcome.left.is_empty());
        }
    }

    #[test]
    fn a_line_that_needs_too_many_others_stays_without_format() {
        let outcome = with_block(OWN..OWN + MOST_EXTRA_LINES + 2);
        assert!(outcome.changed.is_empty());
        assert_eq!(outcome.left.first().map(|left| left.start), Some(OWN));
    }

    /// Code where `close` needs the same format as `open`. It keeps all the texts that it gets.
    #[derive(Default)]
    struct OnlyTogether {
        texts: Vec<Vec<u8>>,
    }

    impl Judge for OnlyTogether {
        fn is_same_code(&mut self, text: &[u8]) -> bool {
            self.texts.push(text.to_vec());
            let text = String::from_utf8_lossy(text);
            text.contains("open = 1") == text.contains("close = 1")
        }
    }

    #[test]
    fn one_place_that_needs_another_line_does_not_make_the_others_ask() {
        const PLACES: usize = 64;
        let place = |number| if number == PLACES / 3 { "open=1\nclose=1\n---\n" } else { "own=1\n---\n" };
        let current: String = (0..PLACES).map(place).collect();
        let formatted = current.replace('=', " = ");
        let from_the_person = |text: &[u8]| {
            let is_own = |line: &&[u8]| line.starts_with(b"open") || line.starts_with(b"own");
            Ok(lines::split(text).iter().map(is_own).collect())
        };
        let mut judge = OnlyTogether::default();
        let outcome = format_touched(from_the_person, current.as_bytes(), formatted.as_bytes(), &mut judge).unwrap();
        assert_eq!(String::from_utf8(outcome.text).unwrap(), formatted);

        let question_count = judge.texts.len();
        assert!(question_count < PLACES / 4, "{question_count} questions");
        judge.texts.sort();
        judge.texts.dedup();
        assert_eq!(judge.texts.len(), question_count, "it asked twice for the same text");
    }
}
