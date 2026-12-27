//! The paths of the person. Git says nothing about the ones where it finds nothing, so that a name with
//! a mistake would look like a file without changes.

use crate::git::git;
use std::fs;
use std::path::{Component, Path, PathBuf};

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

/// The path of a file as git gives it, such as `src/a.py`. Editors give the whole one.
pub fn from_current_folder(path: &str) -> Result<String, String> {
    let given = Path::new(path);
    let inside = match given.is_absolute() {
        true => whole_place(given).and_then(|place| {
            let folder = fs::canonicalize(".").ok()?;
            place.strip_prefix(folder).ok().map(Path::to_path_buf)
        }),
        false => Some(given.to_path_buf()).filter(|given| !is_outside(given)),
    };
    let inside = inside.ok_or_else(|| format!("'{path}' is not inside the current folder"))?;
    let names = inside.components().filter(|component| *component != Component::CurDir);
    Ok(names.map(|name| name.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/"))
}

/// Without links on the way to it. The file itself may not exist yet.
fn whole_place(path: &Path) -> Option<PathBuf> {
    let parent = fs::canonicalize(path.parent().unwrap_or(path)).ok()?;
    Some(path.file_name().map_or(parent.clone(), |name| parent.join(name)))
}

fn is_outside(path: &Path) -> bool {
    if path.is_absolute() {
        let folder = fs::canonicalize(".").ok();
        return folder.zip(whole_place(path)).is_some_and(|(folder, place)| !place.starts_with(folder));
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
