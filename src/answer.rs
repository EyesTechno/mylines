//! Whether what a command writes is the code that it got. A linter, or a formatter with the wrong
//! options, writes something else, and that must never take the place of the code.

use std::collections::HashMap;
use std::ops::RangeInclusive;

/// Of all the words of the two texts, how many must be in both. A list of changes such as the one of
/// `black --diff` has almost every line twice, and the code of the person only once.
const LEAST_IN_CODE: f64 = 0.5;
/// With this many, there is no doubt. Some formatters also remove or add code, such as an import.
const SURELY_CODE: f64 = 0.9;

#[derive(Debug, PartialEq)]
pub enum Answer {
    Code,
    Doubtful,
    SomethingElse,
}

pub fn compare(code: &[u8], answer: &[u8]) -> Answer {
    match similarity(code, answer) {
        similarity if similarity >= SURELY_CODE => Answer::Code,
        similarity if similarity >= LEAST_IN_CODE => Answer::Doubtful,
        _ => Answer::SomethingElse,
    }
}

pub fn has_words(text: &[u8]) -> bool {
    words(text).next().is_some()
}

/// The part of the words that are in both texts, from 0 to 1, wherever they are.
fn similarity(one: &[u8], other: &[u8]) -> f64 {
    let mut counts = counts(words(one));
    let mut in_both = 0;
    for word in words(other) {
        if let Some(count) = counts.get_mut(&word).filter(|count| **count > 0) {
            *count -= 1;
            in_both += 1;
        }
    }
    let all = words(one).count() + words(other).count();
    match all {
        0 => 1.0,
        _ => (2 * in_both) as f64 / all as f64,
    }
}

/// Names and numbers, without the marks that a formatter may change, nor `0xFF` against `0xff`.
fn words(text: &[u8]) -> impl Iterator<Item = Vec<u8>> + '_ {
    let is_mark = |byte: &u8| byte.is_ascii() && !byte.is_ascii_alphanumeric();
    text.split(is_mark).filter(|word| !word.is_empty()).map(<[u8]>::to_ascii_lowercase)
}

fn counts(words: impl Iterator<Item = Vec<u8>>) -> HashMap<Vec<u8>, usize> {
    let mut counts = HashMap::new();
    for word in words {
        *counts.entry(word).or_default() += 1;
    }
    counts
}

/// How many times each name can be in a text with only some of the changes of a formatter: as many as in
/// the code, as in all of its format, or between the two. A name that moved and is now in both places, or
/// in none, is not the same code, and a formatter that removes repeated imports does not notice it.
pub struct NameLimits(HashMap<Vec<u8>, RangeInclusive<usize>>);

impl NameLimits {
    pub fn between(code: &[u8], formatted: &[u8]) -> Self {
        let (before, after) = (counts(names(code)), counts(names(formatted)));
        let limits = before.keys().chain(after.keys()).map(|name| {
            let [before, after] = [&before, &after].map(|counts| counts.get(name).copied().unwrap_or_default());
            (name.clone(), before.min(after)..=before.max(after))
        });
        NameLimits(limits.collect())
    }

    pub fn allow(&self, text: &[u8]) -> bool {
        let counts = counts(names(text));
        let is_inside = |(name, limits): (&Vec<u8>, &RangeInclusive<usize>)| {
            limits.contains(&counts.get(name).copied().unwrap_or_default())
        };
        self.0.iter().all(is_inside)
    }
}

/// Not numbers, because a formatter can write `.5` as `0.5` in one line and `1.0` as `1` in another.
fn names(text: &[u8]) -> impl Iterator<Item = Vec<u8>> + '_ {
    words(text).filter(|word| !word[0].is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    const CODE: &[u8] = b"total=price*0XFF\nshow('total',total)\n";

    #[test]
    fn code_with_format_is_code() {
        assert_eq!(compare(CODE, b"total = price * 0xff\nshow(\n    \"total\",\n    total,\n)\n"), Answer::Code);
        assert_eq!(compare(b"{}", b"{\n}\n"), Answer::Code);
    }

    #[test]
    fn code_that_loses_a_line_is_doubtful() {
        assert_eq!(compare(CODE, b"show('total',total)\n"), Answer::Doubtful);
    }

    #[test]
    fn a_message_is_something_else() {
        assert_eq!(compare(CODE, b"All checks passed!\n"), Answer::SomethingElse);
        assert_eq!(compare(CODE, b""), Answer::SomethingElse);
    }

    #[test]
    fn a_name_that_moved_is_only_in_one_place() {
        let limits = NameLimits::between(b"use b;\nuse a;\nx=.5+1.0", b"use a;\nuse b;\nx = 0.5 + 1");
        assert!(limits.allow(b"use b;\nuse a;\nx = 0.5+1.0"));
        assert!(!limits.allow(b"use b;\nuse a;\nuse b;\nx=.5+1.0"));
        assert!(!limits.allow(b"use a;\nx=.5+1.0"));
        // Some formatters add or remove a name, and each change can be there or not.
        let limits = NameLimits::between(b"a\na\n", b"a\nb\n");
        assert!(limits.allow(b"a\na\nb\n"));
        assert!(!limits.allow(b"b\n"));
    }
}
