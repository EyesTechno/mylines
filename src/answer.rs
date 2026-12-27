//! Whether what a command writes is the code that it got. A linter, or a formatter with the wrong
//! options, writes something else, and that must never take the place of the code.

use std::collections::HashMap;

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
    let mut counts: HashMap<Vec<u8>, usize> = HashMap::new();
    for word in words(one) {
        *counts.entry(word).or_default() += 1;
    }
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
}
