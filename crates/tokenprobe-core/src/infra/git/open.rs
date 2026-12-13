//! Finding out whether a directory is in a repository, and what the repository
//! says about itself: its object format, whether it is bare, how it stores its
//! references, and whether it keeps journals of its references.

use std::path::{Path, PathBuf};

use crate::app::ports::hook::{RepositoryError, RepositoryStep};

use super::run::{Runner, unexpected};

/// How the repository stores its references. Only files are read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RefFormat {
    /// Loose and packed files, with a journal under `logs/`.
    Files,
    /// Any other form: reftable, or a form this module does not know.
    Other,
}

/// What `core.logAllRefUpdates` says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Setting {
    /// Not set anywhere: git's default depends on whether the repository is bare.
    Unset,
    /// A value of the true side, `always` included.
    On,
    /// A value of the false side, the empty one included.
    Off,
    /// A value that is none of them.
    Unknown,
}

/// What opening found of a repository that is read.
pub(super) struct Facts {
    /// The common directory of the repository, as an absolute path.
    pub(super) common: PathBuf,
    /// Whether the repository is bare.
    pub(super) bare: bool,
    /// How it stores its references.
    pub(super) format: RefFormat,
    /// What it says about keeping journals.
    pub(super) setting: Setting,
}

/// What opening found.
pub(super) enum Found {
    /// The directory is in no repository.
    NotARepository,
    /// The repository does not name its objects by 40 hexadecimal characters.
    OtherObjectNames,
    /// A repository that is read.
    Repository(Facts),
}

/// What git says when it searched for a repository and found none, and nothing
/// else: the first line of that message begins so. A broken repository (a `.git`
/// file that points to a directory that is gone, a directory of another owner) is
/// another failure.
const SEARCHED: &str = "fatal: not a git repository (or any ";

/// Whether `stderr` is what git says when it looked for a repository and found
/// none.
pub(super) fn searched_and_not_found(stderr: &str) -> bool {
    stderr
        .lines()
        .next()
        .is_some_and(|first| first.starts_with(SEARCHED))
}

/// Asks git about the repository `dir` is in.
pub(super) fn open(runner: &Runner, dir: &Path) -> Result<Found, RepositoryError> {
    let step = RepositoryStep::Open;
    let ran = runner.run(
        step,
        dir,
        &[
            "rev-parse",
            "--path-format=absolute",
            "--git-common-dir",
            "--show-object-format",
            "--is-bare-repository",
        ],
    )?;
    if ran.code == 128 && searched_and_not_found(&ran.stderr) {
        return Ok(Found::NotARepository);
    }
    let ran = ran.success(step)?;
    let text = ran.stdout_text(step)?;
    let lines: Vec<&str> = text.lines().collect();
    let [common, object_format, bare] = lines.as_slice() else {
        return Err(unexpected(
            step,
            "git did not print the three lines rev-parse was asked for",
        ));
    };
    match *object_format {
        "sha1" => {}
        "sha256" => return Ok(Found::OtherObjectNames),
        _ => {
            return Err(unexpected(
                step,
                "git named an object format it was not asked about",
            ));
        }
    }
    let bare = match *bare {
        "true" => true,
        "false" => false,
        _ => {
            return Err(unexpected(
                step,
                "git did not say true or false of whether the repository is bare",
            ));
        }
    };
    // The format of the references is the repository's own setting, so a value of
    // the user's or of the command line is not read as it.
    let format = match read_setting(runner, dir, true, "extensions.refstorage")?.as_deref() {
        None | Some("files") => RefFormat::Files,
        Some(_) => RefFormat::Other,
    };
    let setting =
        log_setting(read_setting(runner, dir, false, "core.logallrefupdates")?.as_deref());
    Ok(Found::Repository(Facts {
        common: PathBuf::from(*common),
        bare,
        format,
        setting,
    }))
}

/// The value of the setting `key` (in lowercase), as git reads it: of the
/// repository's own file when `local`, else of every file in git's order. `None`
/// when it is set nowhere; any other failure of git is an error.
fn read_setting(
    runner: &Runner,
    dir: &Path,
    local: bool,
    key: &str,
) -> Result<Option<String>, RepositoryError> {
    let step = RepositoryStep::Open;
    let pattern = format!("^{}$", key.replace('.', "\\."));
    let mut args = vec!["config"];
    if local {
        args.push("--local");
    }
    args.extend(["--null", "--get-regexp", pattern.as_str()]);
    let ran = runner.run(step, dir, &args)?;
    if ran.code == 1 {
        return Ok(None);
    }
    let ran = ran.success(step)?;
    last_value(&ran.stdout, key)
        .map(Some)
        .map_err(|reason| unexpected(step, reason))
}

/// The last value of `key` in what `git config --null --get-regexp` printed: each
/// setting ends in a NUL, with its name, a newline and its value; a setting
/// written without `=` has no newline and is true. Git lists the settings in the
/// order it reads them, so the last one is the one it uses.
fn last_value(output: &[u8], key: &str) -> Result<String, String> {
    let text = std::str::from_utf8(output)
        .map_err(|_| "git printed a setting that is not UTF-8".to_owned())?;
    let body = text
        .strip_suffix('\0')
        .ok_or_else(|| "git printed settings that do not end in a NUL".to_owned())?;
    let mut last = None;
    for setting in body.split('\0') {
        let (name, value) = setting.split_once('\n').unwrap_or((setting, "true"));
        if !name.eq_ignore_ascii_case(key) {
            return Err("git printed a setting that was not asked for".to_owned());
        }
        last = Some(value.to_owned());
    }
    last.ok_or_else(|| "git printed no setting".to_owned())
}

/// What the value of `core.logAllRefUpdates` says: of the true side, of the
/// false side, none, or neither. The one place the words are read.
pub(super) fn log_setting(value: Option<&str>) -> Setting {
    let Some(value) = value else {
        return Setting::Unset;
    };
    match value.to_ascii_lowercase().as_str() {
        "true" | "yes" | "on" | "1" | "always" => Setting::On,
        "false" | "no" | "off" | "0" | "" => Setting::Off,
        _ => Setting::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_search_that_found_nothing_is_told_as_not_in_a_repository() {
        let cases = [
            (
                "fatal: not a git repository (or any of the parent directories): .git\n",
                true,
            ),
            (
                "fatal: not a git repository (or any parent up to mount point /srv)\nStopping at filesystem boundary (GIT_DISCOVERY_ACROSS_FILESYSTEM not set).\n",
                true,
            ),
            (
                "fatal: cannot change to '/srv/gone': No such file or directory\n",
                false,
            ),
            (
                "fatal: not a git repository: /srv/gone/.git/worktrees/x\n",
                false,
            ),
            (
                "fatal: detected dubious ownership in repository at '/srv/r'\n",
                false,
            ),
            ("", false),
        ];
        for (stderr, expected) in cases {
            assert_eq!(searched_and_not_found(stderr), expected, "{stderr:?}");
        }
    }

    #[test]
    fn a_setting_is_read_as_git_reads_it() {
        let key = "core.logallrefupdates";
        let cases: [(&[u8], Result<&str, ()>); 7] = [
            (b"core.logallrefupdates\nfalse\0", Ok("false")),
            (b"core.logallrefupdates\0", Ok("true")),
            (b"core.logallrefupdates\n\0", Ok("")),
            (
                b"core.logallrefupdates\ntrue\0core.logallrefupdates\nfalse\0",
                Ok("false"),
            ),
            (b"", Err(())),
            (b"core.logallrefupdates\nfalse", Err(())),
            (b"core.bare\nfalse\0", Err(())),
        ];
        for (output, expected) in cases {
            let got = last_value(output, key);
            match expected {
                Ok(value) => assert_eq!(got.as_deref(), Ok(value), "{output:?}"),
                Err(()) => assert!(got.is_err(), "{output:?}"),
            }
        }
    }

    #[test]
    fn the_values_of_the_setting_are_the_words_git_takes() {
        let cases = [
            (None, Setting::Unset),
            (Some("true"), Setting::On),
            (Some("yes"), Setting::On),
            (Some("on"), Setting::On),
            (Some("1"), Setting::On),
            (Some("always"), Setting::On),
            (Some("TRUE"), Setting::On),
            (Some("Always"), Setting::On),
            (Some("false"), Setting::Off),
            (Some("no"), Setting::Off),
            (Some("off"), Setting::Off),
            (Some("0"), Setting::Off),
            (Some(""), Setting::Off),
            (Some("False"), Setting::Off),
            (Some("sometimes"), Setting::Unknown),
        ];
        for (value, expected) in cases {
            assert_eq!(log_setting(value), expected, "{value:?}");
        }
    }
}
