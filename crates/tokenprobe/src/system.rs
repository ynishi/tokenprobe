//! What the commands take from this machine: the time, ids, the places of the ledger and of the
//! settings, and how long and how often they try when others write to the ledger too.

use std::env;
use std::error::Error;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::store::Store;
use tokenprobe_core::app::stopped::Stopped;
use tokenprobe_core::domain::words::Moment;
use tokenprobe_core::ports::{Clock, Ids};

use crate::adapters::claude_code::repos::Repos;
use crate::settings::Settings;

/// Which tokenprobe this is. `build.rs` says how it is told: a build that is no release names the
/// commit it was built from, where that is known.
pub const VERSION: &str = env!("TOKENPROBE_VERSION");
/// Where what this was built from came from, as `build.rs` names it.
#[cfg(unix)]
pub const ORIGIN: &str = env!("TOKENPROBE_ORIGIN");
/// How often a command is tried again when others write what it rests on at the same time: agents
/// that label one subject, or two that change the charts.
const TRIES: usize = 20;
/// The longest a command waits for another process to let go of a file of the ledger; the hook and the
/// import have a wait of their own.
pub const LOCK_WAIT: Duration = Duration::from_secs(5);
/// The longest an import waits for it. Nobody waits for an import as an agent does for a label, and
/// one that a timer runs is not run again before the next time, so a busy disk seldom stops it.
const IMPORT_WAIT: Duration = Duration::from_secs(120);

/// Does a command, and does it again from what the others wrote when they wrote meanwhile.
pub fn tried<T>(mut run: impl FnMut() -> Result<T, Stopped>) -> Result<T, Stopped> {
    for _ in 1..TRIES {
        match run() {
            Err(Stopped::Moved(_)) => {}
            done => return done,
        }
    }
    run()
}

/// The time a command was started at, read once before it runs, so that a clock that cannot be
/// read stops the command and never a write half way.
pub struct SystemClock(Moment);

impl SystemClock {
    /// Reads the clock, or says why the command stops: it stands before 1970 or past what a moment
    /// holds.
    pub fn started() -> Result<SystemClock, &'static str> {
        let since = SystemTime::now().duration_since(UNIX_EPOCH);
        let nanos = since.ok().and_then(|at| i64::try_from(at.as_nanos()).ok());
        let at = nanos.ok_or("the clock of this machine cannot be read")?;
        Ok(SystemClock(Moment::at(at)))
    }
}

impl Clock for SystemClock {
    fn now(&self) -> Moment {
        self.0
    }
}

/// UUIDs of version 7.
pub struct NewIds;

impl Ids for NewIds {
    fn next(&mut self) -> u128 {
        uuid::Uuid::now_v7().as_u128()
    }
}

/// The store of the ledger at a path, for every command but the hook, which waits less, and the
/// import, which waits longer.
pub fn store(ledger: &Path) -> Store {
    Store::of(ledger, LOCK_WAIT)
}

/// The store as the import takes the records in.
pub fn store_of_import(ledger: &Path) -> Store {
    Store::of(ledger, IMPORT_WAIT)
}

/// The path that names the ledger: the one given, or the one of this platform.
pub fn ledger_of(named: Option<PathBuf>) -> Result<PathBuf, Box<dyn Error>> {
    match named.filter(|path| !path.as_os_str().is_empty()) {
        Some(path) => Ok(path),
        None => {
            let data = data_of(|name| env::var_os(name).map(PathBuf::from));
            let data = data.ok_or("no directory for the data of programs is set; pass --ledger")?;
            Ok(data.join("tokenprobe").join("ledger.jsonl"))
        }
    }
}

/// Why the settings cannot be found.
const NO_PLACE: &str = "no directory for the settings of programs is set; set HOME";

/// The settings of the user, from their place on this platform. Where no place can be told it is an
/// error and not none: there could be some, which limit what is handed over.
pub fn settings() -> Result<Settings, Box<dyn Error>> {
    Ok(Settings::read(&settings_file().ok_or(NO_PLACE)?)?)
}

/// The repositories the settings name, or why they cannot be told, in words that hold nothing of
/// what the file holds.
pub fn repos() -> Result<Repos, String> {
    let file = settings_file().ok_or(NO_PLACE)?;
    let settings = Settings::read(&file).map_err(|why| why.unquoted())?;
    settings.repos().map_err(|why| {
        let file = file.display();
        format!("the repositories of the settings {file} cannot be used: {why}")
    })
}

/// Where the settings of the user are; none when no directory for them is set.
fn settings_file() -> Option<PathBuf> {
    let place = settings_of(|name| env::var_os(name).map(PathBuf::from))?;
    Some(place.join("tokenprobe").join("settings.toml"))
}

/// The directory this platform keeps the data of programs in, by its variables.
fn data_of(variable: impl Fn(&str) -> Option<PathBuf>) -> Option<PathBuf> {
    directory_of(variable, "XDG_DATA_HOME", ".local/share")
}

/// The directory this platform keeps the settings of programs in, by its variables.
fn settings_of(variable: impl Fn(&str) -> Option<PathBuf>) -> Option<PathBuf> {
    directory_of(variable, "XDG_CONFIG_HOME", ".config")
}

/// A directory for what programs keep: where the platform has one for all of it, that one, else the
/// one `named` says, or the one `below` the home directory. A variable that is no absolute path is as
/// good as not set.
fn directory_of(
    variable: impl Fn(&str) -> Option<PathBuf>,
    named: &str,
    below: &str,
) -> Option<PathBuf> {
    let at = |name: &str| variable(name).filter(|path| path.is_absolute());
    if cfg!(windows) {
        at("APPDATA")
    } else if cfg!(target_os = "macos") {
        Some(at("HOME")?.join("Library").join("Application Support"))
    } else {
        at(named).or_else(|| Some(at("HOME")?.join(below)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokenprobe_core::ports::Aggregate;

    #[test]
    fn a_command_is_done_again_only_when_another_process_wrote_meanwhile() {
        let mut runs = 0;
        let done = tried(|| {
            runs += 1;
            if runs < 3 {
                Err(Stopped::Moved(Aggregate::Label))
            } else {
                Ok(runs)
            }
        });
        assert!(matches!(done, Ok(3)));

        let mut runs = 0;
        let moved: Result<(), Stopped> = tried(|| {
            runs += 1;
            Err(Stopped::Moved(Aggregate::Label))
        });
        assert!(matches!(moved, Err(Stopped::Moved(_))));
        assert_eq!(runs, TRIES);

        let mut runs = 0;
        let refused: Result<(), Stopped> = tried(|| {
            runs += 1;
            Err(Stopped::NoChart(
                tokenprobe_core::domain::words::ChartId::of(1),
            ))
        });
        assert!(refused.is_err());
        assert_eq!(runs, 1);
    }

    #[cfg(target_os = "linux")]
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

    #[cfg(target_os = "linux")]
    #[test]
    fn the_settings_are_where_the_user_keeps_those_of_programs() {
        let of = |config: Option<&'static str>, home: Option<&'static str>| {
            settings_of(move |name| match name {
                "XDG_CONFIG_HOME" => config.map(PathBuf::from),
                "HOME" => home.map(PathBuf::from),
                _ => None,
            })
        };
        assert_eq!(of(Some("/set"), Some("/me")), Some(PathBuf::from("/set")));
        assert_eq!(
            of(Some("set"), Some("/me")),
            Some(PathBuf::from("/me/.config"))
        );
        assert_eq!(of(None, None), None);
    }
}
