//! Finding a program as a terminal does.

use std::env;
use std::path::{Path, PathBuf};

/// In the order in which Windows looks for them. npm installs `npx.cmd` and `prettier.cmd`.
const WINDOWS_EXTENSIONS: [&str; 3] = ["exe", "cmd", "bat"];

/// Without a terminal, Windows only adds `.exe` to the name of a program.
pub fn find(name: &str) -> PathBuf {
    let found = if cfg!(windows) { find_with_extension(name, &folders(name)) } else { None };
    found.unwrap_or_else(|| PathBuf::from(name))
}

/// The ones of `PATH`, but only the current one for a name such as `node_modules/.bin/prettier`.
fn folders(name: &str) -> Vec<PathBuf> {
    if name.contains(['/', '\\']) {
        return vec![PathBuf::new()];
    }
    env::split_paths(&env::var_os("PATH").unwrap_or_default()).collect()
}

fn find_with_extension(name: &str, folders: &[PathBuf]) -> Option<PathBuf> {
    let is_known = |extension: &str| WINDOWS_EXTENSIONS.iter().any(|known| extension.eq_ignore_ascii_case(known));
    if Path::new(name).extension().is_some_and(|extension| is_known(&extension.to_string_lossy())) {
        return None;
    }
    let candidates = |folder: &PathBuf| WINDOWS_EXTENSIONS.map(|extension| folder.join(format!("{name}.{extension}")));
    folders.iter().flat_map(candidates).find(|candidate| candidate.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn a_program_is_found_with_its_extension_in_the_first_folder_that_has_it() {
        let root = env::temp_dir().join(format!("mylines-program-{}", std::process::id()));
        let folders = ["empty", "npm", "other"].map(|name| root.join(name));
        for folder in &folders {
            fs::create_dir_all(folder).unwrap();
        }
        fs::write(folders[1].join("npx"), "").unwrap();
        fs::write(folders[1].join("npx.cmd"), "").unwrap();
        fs::write(folders[2].join("npx.exe"), "").unwrap();
        let found = ["npx", "npx.cmd", "missing"].map(|name| find_with_extension(name, &folders));
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(found, [Some(folders[1].join("npx.cmd")), None, None]);
    }
}
