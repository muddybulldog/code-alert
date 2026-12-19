//! Where Code Alert keeps its own files. Everything hangs off one "home"
//! folder so tests can point the whole thing at a temporary directory.

use std::path::{Path, PathBuf};

/// Folder name inside the home folder.
pub const SUPPORT_DIR: &str = ".code-alert";
/// File name of the launcher that every hook entry calls.
pub const BRIDGE_NAME: &str = "code-alert-bridge";
/// Text that marks a hook entry as ours. Used to find, repair and remove them.
pub const HOOK_MARKER: &str = ".code-alert/bin/code-alert-bridge";
/// Environment variable that overrides the socket path. Only a test build reads it.
pub const SOCKET_ENV: &str = "CODE_ALERT_SOCKET";

/// The person's home folder, or nothing when the program was not told one. There is no fallback:
/// a folder everyone on the Mac can write to is no place for the socket that answers approvals.
pub fn real_home() -> Option<PathBuf> {
    home_from(std::env::var_os("HOME"))
}

fn home_from(value: Option<std::ffi::OsString>) -> Option<PathBuf> {
    value.map(PathBuf::from).filter(|p| p.is_absolute())
}

pub fn support_dir(home: &Path) -> PathBuf {
    home.join(SUPPORT_DIR)
}

pub fn sounds_dir(home: &Path) -> PathBuf {
    support_dir(home).join("sounds")
}

pub fn bin_dir(home: &Path) -> PathBuf {
    support_dir(home).join("bin")
}

pub fn launcher_path(home: &Path) -> PathBuf {
    bin_dir(home).join(BRIDGE_NAME)
}

pub fn run_dir(home: &Path) -> PathBuf {
    support_dir(home).join("run")
}

pub fn socket_path(home: &Path) -> PathBuf {
    socket_from(home, std::env::var_os(SOCKET_ENV), cfg!(debug_assertions))
}

/// The override is for tests. In the app people run, something able to set a variable for an
/// agent's hooks must not be able to send its approvals to a socket of its own choosing.
fn socket_from(home: &Path, over: Option<std::ffi::OsString>, test_build: bool) -> PathBuf {
    match over {
        Some(p) if test_build => PathBuf::from(p),
        _ => run_dir(home).join("code-alert.sock"),
    }
}

pub fn backups_dir(home: &Path) -> PathBuf {
    support_dir(home).join("backups")
}

pub fn settings_path(home: &Path) -> PathBuf {
    support_dir(home).join("settings.json")
}

/// Shows a path with the home folder shortened to `~`.
pub fn tilde(home: &Path, p: &Path) -> String {
    match p.strip_prefix(home) {
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => p.display().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_test_build_lets_the_socket_be_moved() {
        let home = Path::new("/Users/sam");
        let own = PathBuf::from("/Users/sam/.code-alert/run/code-alert.sock");
        assert_eq!(socket_from(home, Some("/tmp/x.sock".into()), false), own);
        assert_eq!(socket_from(home, None, true), own);
        assert_eq!(socket_from(home, Some("/tmp/x.sock".into()), true), PathBuf::from("/tmp/x.sock"));
    }

    #[test]
    fn without_a_home_folder_there_is_nowhere_to_keep_files() {
        assert_eq!(home_from(None), None);
        assert_eq!(home_from(Some("".into())), None);
        assert_eq!(home_from(Some("relative/place".into())), None);
        assert_eq!(home_from(Some("/Users/sam".into())), Some(PathBuf::from("/Users/sam")));
    }
}
