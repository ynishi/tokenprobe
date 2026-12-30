//! Where the ledger is when nobody says, and what is kept beside it.

use std::env;
use std::error::Error;
use std::path::{Path, PathBuf};

/// The directory beside a ledger that holds what the hooks keep: `<name of the ledger>.hook`.
pub fn hook_of(ledger: &Path) -> PathBuf {
    let mut name = ledger.file_name().unwrap_or_default().to_os_string();
    name.push(".hook");
    ledger.with_file_name(name)
}

/// The file named, or the one of this platform.
pub fn of(named: Option<PathBuf>) -> Result<PathBuf, Box<dyn Error>> {
    match named.filter(|path| !path.as_os_str().is_empty()) {
        Some(path) => Ok(path),
        None => {
            let data = data_of(|name| env::var_os(name).map(PathBuf::from));
            let data = data.ok_or("no directory for the data of programs is set; pass --ledger")?;
            Ok(data.join("tokenprobe").join("ledger.jsonl"))
        }
    }
}

/// The directory this platform keeps the data of programs in, by its variables. One that is no
/// absolute path is as good as not set.
fn data_of(variable: impl Fn(&str) -> Option<PathBuf>) -> Option<PathBuf> {
    let at = |name: &str| variable(name).filter(|path| path.is_absolute());
    if cfg!(windows) {
        at("APPDATA")
    } else if cfg!(target_os = "macos") {
        Some(at("HOME")?.join("Library").join("Application Support"))
    } else {
        at("XDG_DATA_HOME").or_else(|| Some(at("HOME")?.join(".local").join("share")))
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn the_data_directory_is_that_of_the_user_and_never_a_relative_one() {
        let of = |data: Option<&'static str>, home: Option<&'static str>| {
            data_of(move |name| match name {
                "XDG_DATA_HOME" => data.map(PathBuf::from),
                "HOME" => home.map(PathBuf::from),
                _ => None,
            })
        };
        assert_eq!(of(Some("/data"), Some("/me")), Some(PathBuf::from("/data")));
        assert_eq!(
            of(Some("data"), Some("/me")),
            Some(PathBuf::from("/me/.local/share"))
        );
        assert_eq!(of(None, Some("me")), None);
    }
}
