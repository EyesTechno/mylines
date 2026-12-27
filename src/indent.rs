//! Indentation. If the lines around yours are not formatted, the indentation of the formatter does not
//! fit there: yours take the one of their neighbours in the same block.

pub struct Line<'a> {
    text: &'a [u8],
    /// The indentation that the formatter gives to this line, if it is known.
    wanted: Option<&'a [u8]>,
    /// For a formatted line, the indentation that the person wrote.
    written: Option<&'a [u8]>,
    is_formatted: bool,
}

impl<'a> Line<'a> {
    /// `before` is the first line of what this one replaces.
    pub fn formatted(text: &'a [u8], before: Option<&'a [u8]>) -> Self {
        Line { text, wanted: indentation(text), written: before.and_then(indentation), is_formatted: true }
    }

    /// A line that stays as it is, and what the formatter would make of it.
    pub fn original(text: &'a [u8], formatted: Option<&'a [u8]>) -> Self {
        let wanted = indentation(text).and(formatted).and_then(indentation);
        Line { text, wanted, written: None, is_formatted: false }
    }
}

/// `None` for an empty line, which does not say anything about its block.
fn indentation(line: &[u8]) -> Option<&[u8]> {
    let length = line.iter().position(|byte| !byte.is_ascii_whitespace())?;
    Some(&line[..length])
}

/// Joins the lines, after moving the formatted ones to the place that their block has here.
pub fn fit(lines: &[Line]) -> Vec<u8> {
    let mut text = Vec::new();
    let mut indentations: Vec<Vec<u8>> = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let own = indentation(line.text).unwrap_or_default();
        let fitted = match line.wanted {
            Some(wanted) if line.is_formatted => fitted_indentation(lines, &indentations, index, wanted),
            _ => own.to_vec(),
        };
        text.extend(&fitted);
        text.extend(&line.text[own.len()..]);
        indentations.push(fitted);
    }
    text
}

/// `done` has the final indentations of the lines above.
fn fitted_indentation(lines: &[Line], done: &[Vec<u8>], index: usize, wanted: &[u8]) -> Vec<u8> {
    let above = (0..index).rev().find_map(|above| {
        let indentation = lines[above].wanted?;
        (indentation.len() <= wanted.len()).then_some((above, indentation))
    });
    if let Some((neighbour, indentation)) = above {
        if indentation == wanted {
            return done[neighbour].clone();
        }
    }
    if let Some(indentation) = original_neighbour_below(&lines[index + 1..], wanted) {
        return indentation.to_vec();
    }
    let Some((parent, parent_wanted)) = above else {
        return wanted.to_vec();
    };
    // Alone in a block that is not formatted: there, what the person wrote fits better.
    if !lines[parent].is_formatted && done[parent] != parent_wanted {
        if let Some(written) = lines[index].written.filter(|written| written.len() > done[parent].len()) {
            return written.to_vec();
        }
    }
    match wanted.strip_prefix(parent_wanted) {
        Some(deeper) => [&done[parent], deeper].concat(),
        None => wanted.to_vec(),
    }
}

/// The indentation of the next line of the same block that stays as it is.
fn original_neighbour_below<'a>(lines: &[Line<'a>], wanted: &[u8]) -> Option<&'a [u8]> {
    let in_block = lines.iter().take_while(|line| line.wanted.is_none_or(|other| other.len() >= wanted.len()));
    let neighbour = in_block.filter(|line| line.wanted == Some(wanted)).find(|line| !line.is_formatted)?;
    indentation(neighbour.text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fitted(lines: &[Line]) -> String {
        String::from_utf8(fit(lines)).unwrap()
    }

    #[test]
    fn a_formatted_line_takes_the_place_of_its_block() {
        let lines = [
            Line::original(b"if a:\n", Some(b"if a:\n")),
            Line::original(b"  b()\n", Some(b"    b()\n")),
            Line::formatted(b"    c(1, 2)\n", None),
        ];
        assert_eq!(fitted(&lines), "if a:\n  b()\n  c(1, 2)\n");
    }

    #[test]
    fn the_first_line_of_a_block_looks_at_the_ones_below() {
        let lines = [
            Line::original(b"if a:\n", Some(b"if a:\n")),
            Line::formatted(b"    c(1, 2)\n", None),
            Line::original(b"\tb()\n", Some(b"    b()\n")),
        ];
        assert_eq!(fitted(&lines), "if a:\n\tc(1, 2)\n\tb()\n");
    }

    #[test]
    fn a_new_block_has_the_indentation_of_the_formatter() {
        let lines = [
            Line::original(b"  old()\n", Some(b"    old()\n")),
            Line::formatted(b"def new():\n", None),
            Line::formatted(b"    return 1\n", None),
        ];
        assert_eq!(fitted(&lines), "  old()\ndef new():\n    return 1\n");
    }

    #[test]
    fn a_line_alone_in_an_old_block_stays_where_the_person_wrote_it() {
        let lines = [
            Line::original(b"if a:\n", Some(b"if a:\n")),
            Line::original(b"  if b:\n", Some(b"    if b:\n")),
            Line::formatted(b"        c(1, 2)\n", Some(b"    c(1,2)\n")),
        ];
        assert_eq!(fitted(&lines), "if a:\n  if b:\n    c(1, 2)\n");
    }

    #[test]
    fn a_deeper_block_starts_from_the_place_of_its_parent() {
        let lines = [
            Line::original(b"  old()\n", Some(b"    old()\n")),
            Line::formatted(b"    if b:\n", None),
            Line::formatted(b"        c()\n", None),
        ];
        assert_eq!(fitted(&lines), "  old()\n  if b:\n      c()\n");
    }
}
