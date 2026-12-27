//! The paths of the person. Git says nothing about the ones where it finds nothing, so that a name with
//! a mistake would look like a file without changes.

use crate::git::git;
use std::fs;
use std::path::{Component, Path};

/// With one of these, git takes a path for a pattern.
const PATTERN_MARKS: [char; 3] = ['*', '?', '['];
const MAGIC_START: char = ':';

pub fn check(paths: &[String]) -> Result<(), String> {
    for path in paths {
        let exists = fs::symlink_metadata(path).is_ok();
        let is_pattern = !exists && (path.contains(PATTERN_MARKS) || path.starts_with(MAGIC_START));
        if is_outside(Path::new(path)) {
            return Err(format!("'{path}' is not inside the current folder. Run mylines from the top of the project"));
        }
        if !exists && !is_pattern && !is_known_to_git(path) {
            return Err(format!("'{path}' does not exist"));
        }
    }
    Ok(())
}

fn is_outside(path: &Path) -> bool {
    if path.is_absolute() {
        let folder = fs::canonicalize(".");
        let place = fs::canonicalize(path.parent().unwrap_or(path)).map(|parent| match path.file_name() {
            Some(name) => parent.join(name),
            None => parent,
        });
        return matches!((folder, place), (Ok(folder), Ok(place)) if !place.starts_with(&folder));
    }
    let mut depth = 0;
    path.components().any(|component| {
        match component {
            Component::ParentDir => depth -= 1,
            Component::Normal(_) => depth += 1,
            _ => {}
        }
        depth < 0
    })
}

/// A file that the person has deleted still has a place in git.
fn is_known_to_git(path: &str) -> bool {
    let is_staged = git(&["ls-files"], &[format!(":(literal){path}")]).is_ok_and(|names| !names.is_empty());
    is_staged || git(&["cat-file", "-e", &format!("HEAD:./{path}")], &[]).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_that_leaves_the_folder_is_outside() {
        for path in ["..", "../a.py", "src/../../a.py"] {
            assert!(is_outside(Path::new(path)), "{path}");
        }
        for path in [".", "a.py", "./src", "src/../a.py", "..a.py"] {
            assert!(!is_outside(Path::new(path)), "{path}");
        }
    }

    #[test]
    fn a_whole_path_is_compared_with_the_current_folder() {
        let folder = std::env::current_dir().unwrap();
        assert!(!is_outside(&folder.join("src")));
        assert!(!is_outside(&folder));
        assert!(is_outside(folder.parent().unwrap()));
    }
}
