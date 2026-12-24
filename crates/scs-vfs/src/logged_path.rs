//! The game's own spelling of a path, as this system can open it.
//!
//! On Windows the two are the same. On Linux the game runs under Proton and
//! logs Windows paths such as `Z:/home/...` or `C:/users/steamuser/...`. Each
//! drive letter is a link in the `dosdevices` folder of the game's prefix, and
//! the log is itself in that prefix, so its place says which prefix it is.

use std::path::{Path, PathBuf};

/// The file the game logged as `text` in the log at `log`. The log is untrusted:
/// callers still check what they find there.
#[cfg(windows)]
pub(crate) fn logged_path(text: &str, _log: &Path) -> PathBuf {
    PathBuf::from(text)
}

/// The file the game logged as `text` in the log at `log`. The log is untrusted:
/// callers still check what they find there.
#[cfg(not(windows))]
pub(crate) fn logged_path(text: &str, log: &Path) -> PathBuf {
    let Some((drive, rest)) = drive_and_rest(text) else {
        return PathBuf::from(text);
    };
    let rest = rest.replace('\\', "/");
    let rest = rest.trim_start_matches('/');
    match prefix_of(log) {
        Some(prefix) => prefix
            .join("dosdevices")
            .join(format!("{drive}:"))
            .join(rest),
        // Every prefix has the root of the file system as Z:.
        None if drive == 'z' => Path::new("/").join(rest),
        None => PathBuf::from(text),
    }
}

/// `C:/rest` as `c` and `/rest`.
#[cfg(not(windows))]
fn drive_and_rest(text: &str) -> Option<(char, &str)> {
    let (drive, rest) = text.split_once(':')?;
    let mut letters = drive.chars();
    let letter = letters.next().filter(char::is_ascii_alphabetic)?;
    (letters.next().is_none() && rest.starts_with(['/', '\\']))
        .then_some((letter.to_ascii_lowercase(), rest))
}

/// The Wine prefix that `path` is in: the folder that holds its `drive_c`.
#[cfg(not(windows))]
fn prefix_of(path: &Path) -> Option<&Path> {
    path.ancestors()
        .find(|dir| dir.file_name().is_some_and(|name| name == "drive_c"))?
        .parent()
}

#[cfg(all(test, not(windows)))]
mod tests {
    use super::*;

    const LOG: &str = "/steam/compatdata/227300/pfx/drive_c/users/steamuser/Documents/Euro Truck Simulator 2/game.log.txt";

    #[test]
    fn a_drive_letter_is_looked_up_in_the_logs_own_prefix() {
        for (logged, local) in [
            (
                "Z:/home/x/base.scs",
                "/steam/compatdata/227300/pfx/dosdevices/z:/home/x/base.scs",
            ),
            (
                r"C:\users\steamuser\Documents\a.scs",
                "/steam/compatdata/227300/pfx/dosdevices/c:/users/steamuser/Documents/a.scs",
            ),
        ] {
            assert_eq!(logged_path(logged, Path::new(LOG)), Path::new(local));
        }
    }

    #[test]
    fn without_a_prefix_only_the_root_drive_is_known() {
        let log = Path::new("/copied/game.log.txt");
        assert_eq!(logged_path("Z:/a/b.scs", log), Path::new("/a/b.scs"));
        assert_eq!(logged_path("C:/a/b.scs", log), Path::new("C:/a/b.scs"));
        assert_eq!(logged_path("/a/b.scs", log), Path::new("/a/b.scs"));
        assert_eq!(logged_path("zz:/a", log), Path::new("zz:/a"));
    }
}
