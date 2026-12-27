//! `--stdin-filepath`: for an editor, which gives the code and takes the result, before the file is saved.

use crate::git;
use crate::options::Options;
use crate::{format_text, paths, print, say_what_is_left, Tools};
use std::io::{self, Read};

pub fn format(path: &str, tools: &Tools, options: &Options) -> Result<(), String> {
    let mut code = Vec::new();
    io::stdin().read_to_end(&mut code).map_err(|error| format!("cannot read the code: {error}"))?;
    let path = paths::from_current_folder(path)?;
    let outcome = match git::file_in_editor(options.since.as_deref(), &path)? {
        Some(file) => format_text(&path, &file.text_before(&code)?, &code, tools)?,
        None => None,
    };
    // The editor puts this in place of the code. So it always gets all of it, or an error and nothing.
    let Some(outcome) = outcome else {
        return print(&code);
    };
    say_what_is_left(&path, &outcome);
    print(&outcome.text)
}
