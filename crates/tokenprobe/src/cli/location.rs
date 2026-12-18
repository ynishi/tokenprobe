//! Where the ledger lives: the one place that decides it.
//!
//! The order of the rules is stated once, in the "Where the ledger lives"
//! part of the "Command line" section of the crate doc. [`resolve`] applies
//! it as a pure function of the `--ledger` argument, the environment values the
//! caller read and the platform, so every rule is tested without touching the
//! environment. `main` reads the environment once and passes the values in.
//!
//! # Errors
//!
//! [`LocationError::EmptyArgument`]: `--ledger` was given an empty text; give a
//! directory. [`LocationError::Unresolved`]: no variable the default needs is
//! set to a usable value; pass `--ledger <DIR>` or set `TOKENPROBE_LEDGER`.
//! [`LocationError::NotUnicode`]: the location is not valid Unicode, whichever
//! rule gave it; give a path that is, so that it can always be printed.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use serde::{Serialize, Serializer};

/// The platform whose default location applies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Platform {
    /// Windows.
    Windows,
    /// macOS.
    MacOs,
    /// Every other platform: the XDG rules.
    Other,
}

impl Platform {
    /// The platform this program was built for.
    pub(crate) const fn current() -> Self {
        if cfg!(target_os = "windows") {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::MacOs
        } else {
            Self::Other
        }
    }
}

/// The environment variables that decide the location, as read by `main`, and
/// the one thing about the process that `setup` shows.
///
/// A variable that is not set is `None`; one that is set and empty is
/// `Some` of an empty text, which [`resolve`] treats as unset.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Environment {
    /// `TOKENPROBE_LEDGER`.
    pub(crate) tokenprobe_ledger: Option<OsString>,
    /// `XDG_DATA_HOME`.
    pub(crate) xdg_data_home: Option<OsString>,
    /// `HOME`.
    pub(crate) home: Option<OsString>,
    /// `APPDATA`.
    pub(crate) appdata: Option<OsString>,
    /// `TOKENPROBE_WORK`: the work the agent's prompts are in, which the hook
    /// reads when a prompt is submitted. [`resolve`] does not read it.
    pub(crate) tokenprobe_work: Option<OsString>,
    /// `CLAUDE_CODE_SESSION_ID`: the session the agent names for the commands it
    /// runs, which `work` reads. [`resolve`] does not read it.
    pub(crate) session_id: Option<OsString>,
    /// The directory the command runs in, which `work` reads to find the
    /// worktree; `None` when it could not be told. [`resolve`] does not read it.
    pub(crate) working_dir: Option<PathBuf>,
    /// The absolute path of the running executable, canonicalized, which the
    /// hook command of `setup --print` is written with; `None` when it could
    /// not be told. [`resolve`] does not read it.
    pub(crate) executable: Option<PathBuf>,
}

/// Which of the three rules decided the location.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Source {
    /// The `--ledger` argument.
    Argument,
    /// The `TOKENPROBE_LEDGER` variable.
    Environment,
    /// The default of the platform.
    Default,
}

impl Source {
    /// The name of the source: the one definition, used by the text output and
    /// by the JSON output alike.
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Argument => "argument",
            Self::Environment => "environment",
            Self::Default => "default",
        }
    }
}

impl Serialize for Source {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

/// Where the ledger is, and which rule said so. The path is valid Unicode.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Location {
    pub(crate) path: PathBuf,
    pub(crate) from: Source,
}

/// Why the location cannot be worked out.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum LocationError {
    /// `--ledger` was given an empty text.
    #[error("--ledger needs a directory, and was given an empty text")]
    EmptyArgument,
    /// No variable the default location needs is set to a usable value.
    #[error(
        "the ledger's location cannot be worked out because {needed}; \
         pass --ledger <DIR> or set TOKENPROBE_LEDGER"
    )]
    Unresolved {
        /// What is missing, in words.
        needed: &'static str,
    },
    /// The location is not valid Unicode.
    #[error(
        "the ledger's location {} is not valid Unicode; give a path that is valid Unicode",
        .path.display()
    )]
    NotUnicode {
        /// The path, as far as it can be shown.
        path: PathBuf,
    },
}

/// A variable's value when it is set and not empty.
fn non_empty(value: Option<&OsString>) -> Option<&Path> {
    value.filter(|text| !text.is_empty()).map(Path::new)
}

/// A variable's value when it is set, not empty and an absolute path.
fn absolute(value: Option<&OsString>) -> Option<&Path> {
    non_empty(value).filter(|path| path.is_absolute())
}

/// Decides where the ledger is.
pub(crate) fn resolve(
    argument: Option<&Path>,
    environment: &Environment,
    platform: Platform,
) -> Result<Location, LocationError> {
    let location = if let Some(path) = argument {
        if path.as_os_str().is_empty() {
            return Err(LocationError::EmptyArgument);
        }
        Location {
            path: path.to_path_buf(),
            from: Source::Argument,
        }
    } else if let Some(path) = non_empty(environment.tokenprobe_ledger.as_ref()) {
        Location {
            path: path.to_path_buf(),
            from: Source::Environment,
        }
    } else {
        Location {
            path: default_location(environment, platform)?,
            from: Source::Default,
        }
    };
    if location.path.to_str().is_none() {
        return Err(LocationError::NotUnicode {
            path: location.path,
        });
    }
    Ok(location)
}

/// The default location of the platform.
fn default_location(
    environment: &Environment,
    platform: Platform,
) -> Result<PathBuf, LocationError> {
    match platform {
        Platform::Windows => absolute(environment.appdata.as_ref())
            .map(|appdata| appdata.join("tokenprobe").join("ledger"))
            .ok_or(LocationError::Unresolved {
                needed: "APPDATA is not set to an absolute path",
            }),
        Platform::MacOs => absolute(environment.home.as_ref())
            .map(|home| {
                home.join("Library")
                    .join("Application Support")
                    .join("tokenprobe")
                    .join("ledger")
            })
            .ok_or(LocationError::Unresolved {
                needed: "HOME is not set to an absolute path",
            }),
        Platform::Other => {
            if let Some(data_home) = absolute(environment.xdg_data_home.as_ref()) {
                return Ok(data_home.join("tokenprobe").join("ledger"));
            }
            absolute(environment.home.as_ref())
                .map(|home| {
                    home.join(".local")
                        .join("share")
                        .join("tokenprobe")
                        .join("ledger")
                })
                .ok_or(LocationError::Unresolved {
                    needed: "neither XDG_DATA_HOME nor HOME is set to an absolute path",
                })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(value: &str) -> Option<OsString> {
        Some(OsString::from(value))
    }

    /// An absolute path on whatever platform the tests run.
    fn absolute_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(name)
    }

    fn absolute_text(name: &str) -> Option<OsString> {
        Some(absolute_path(name).into_os_string())
    }

    fn environment() -> Environment {
        Environment {
            tokenprobe_ledger: text("/env/ledger"),
            xdg_data_home: absolute_text("xdg"),
            home: absolute_text("home"),
            appdata: absolute_text("appdata"),
            ..Environment::default()
        }
    }

    fn without_override() -> Environment {
        Environment {
            tokenprobe_ledger: None,
            ..environment()
        }
    }

    const ALL: [Platform; 3] = [Platform::Windows, Platform::MacOs, Platform::Other];

    const NEEDED_OTHER: &str = "neither XDG_DATA_HOME nor HOME is set to an absolute path";

    #[test]
    fn the_argument_beats_the_environment_and_the_default_on_every_platform() {
        for platform in ALL {
            let location =
                resolve(Some(Path::new("given")), &environment(), platform).expect("resolved");
            assert_eq!(
                location,
                Location {
                    path: PathBuf::from("given"),
                    from: Source::Argument
                }
            );
        }
    }

    #[test]
    fn a_relative_argument_is_used_as_given() {
        let location = resolve(
            Some(Path::new("../here/ledger")),
            &Environment::default(),
            Platform::Other,
        )
        .expect("resolved");
        assert_eq!(location.path, PathBuf::from("../here/ledger"));
    }

    #[test]
    fn an_empty_argument_is_refused() {
        assert_eq!(
            resolve(Some(Path::new("")), &environment(), Platform::Other),
            Err(LocationError::EmptyArgument)
        );
    }

    #[test]
    fn the_environment_beats_the_default_on_every_platform() {
        for platform in ALL {
            let location = resolve(None, &environment(), platform).expect("resolved");
            assert_eq!(
                location,
                Location {
                    path: PathBuf::from("/env/ledger"),
                    from: Source::Environment
                }
            );
        }
    }

    #[test]
    fn a_relative_environment_value_is_used_as_given() {
        let environment = Environment {
            tokenprobe_ledger: text("rel/ledger"),
            ..Environment::default()
        };
        let location = resolve(None, &environment, Platform::Windows).expect("resolved");
        assert_eq!(location.path, PathBuf::from("rel/ledger"));
        assert_eq!(location.from, Source::Environment);
    }

    #[test]
    fn an_empty_environment_value_is_unset() {
        let environment = Environment {
            tokenprobe_ledger: text(""),
            ..environment()
        };
        let location = resolve(None, &environment, Platform::MacOs).expect("resolved");
        assert_eq!(location.from, Source::Default);
    }

    #[test]
    fn windows_default_is_under_appdata() {
        let location = resolve(None, &without_override(), Platform::Windows).expect("resolved");
        assert_eq!(
            location,
            Location {
                path: absolute_path("appdata").join("tokenprobe").join("ledger"),
                from: Source::Default
            }
        );
    }

    #[test]
    fn windows_without_a_usable_appdata_is_an_error() {
        for appdata in [None, text(""), text("relative\\appdata")] {
            let environment = Environment {
                appdata,
                ..without_override()
            };
            assert_eq!(
                resolve(None, &environment, Platform::Windows),
                Err(LocationError::Unresolved {
                    needed: "APPDATA is not set to an absolute path"
                })
            );
        }
    }

    #[test]
    fn macos_default_is_under_library_application_support_of_home() {
        let location = resolve(None, &without_override(), Platform::MacOs).expect("resolved");
        assert_eq!(
            location.path,
            absolute_path("home")
                .join("Library")
                .join("Application Support")
                .join("tokenprobe")
                .join("ledger")
        );
        assert_eq!(location.from, Source::Default);
    }

    #[test]
    fn macos_ignores_xdg_data_home_and_needs_an_absolute_home() {
        for home in [None, text(""), text("relative/home")] {
            let environment = Environment {
                home,
                ..without_override()
            };
            assert_eq!(
                resolve(None, &environment, Platform::MacOs),
                Err(LocationError::Unresolved {
                    needed: "HOME is not set to an absolute path"
                })
            );
        }
    }

    #[test]
    fn elsewhere_an_absolute_xdg_data_home_is_used() {
        let location = resolve(None, &without_override(), Platform::Other).expect("resolved");
        assert_eq!(
            location.path,
            absolute_path("xdg").join("tokenprobe").join("ledger")
        );
        assert_eq!(location.from, Source::Default);
    }

    #[test]
    fn elsewhere_an_empty_unset_or_relative_xdg_data_home_falls_to_home() {
        for xdg_data_home in [None, text(""), text("relative/data")] {
            let environment = Environment {
                xdg_data_home,
                ..without_override()
            };
            let location = resolve(None, &environment, Platform::Other).expect("resolved");
            assert_eq!(
                location.path,
                absolute_path("home")
                    .join(".local")
                    .join("share")
                    .join("tokenprobe")
                    .join("ledger")
            );
        }
    }

    #[test]
    fn elsewhere_a_home_that_is_not_absolute_is_unset() {
        for home in [None, text(""), text("relative/home")] {
            let environment = Environment {
                xdg_data_home: None,
                home,
                ..without_override()
            };
            assert_eq!(
                resolve(None, &environment, Platform::Other),
                Err(LocationError::Unresolved {
                    needed: NEEDED_OTHER
                })
            );
        }
    }

    #[test]
    fn elsewhere_with_nothing_usable_is_an_error_and_never_a_relative_path() {
        let environment = Environment {
            tokenprobe_ledger: text(""),
            xdg_data_home: text("relative/data"),
            home: text("relative/home"),
            appdata: absolute_text("ignored"),
            ..Environment::default()
        };
        for environment in [environment, Environment::default()] {
            assert_eq!(
                resolve(None, &environment, Platform::Other),
                Err(LocationError::Unresolved {
                    needed: NEEDED_OTHER
                })
            );
        }
    }

    #[test]
    fn the_unresolved_message_tells_the_user_to_pass_ledger() {
        let message = LocationError::Unresolved {
            needed: "HOME is not set to an absolute path",
        }
        .to_string();
        assert!(message.contains("--ledger"), "{message}");
        assert!(message.contains("HOME"), "{message}");
    }

    #[test]
    fn every_source_has_one_name_that_the_json_uses_too() {
        for (source, name) in [
            (Source::Argument, "argument"),
            (Source::Environment, "environment"),
            (Source::Default, "default"),
        ] {
            assert_eq!(source.as_str(), name);
            assert_eq!(
                serde_json::to_string(&source).expect("serializes"),
                format!("\"{name}\"")
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_location_that_is_not_unicode_is_refused_whichever_rule_gave_it() {
        use std::os::unix::ffi::OsStringExt;

        let bad = OsString::from_vec(vec![b'/', b'l', 0xff, b'd']);
        let bad_path = PathBuf::from(bad.clone());

        let by_argument = resolve(Some(&bad_path), &Environment::default(), Platform::Other);
        assert_eq!(
            by_argument,
            Err(LocationError::NotUnicode {
                path: bad_path.clone()
            })
        );

        let by_environment = Environment {
            tokenprobe_ledger: Some(bad.clone()),
            ..Environment::default()
        };
        assert_eq!(
            resolve(None, &by_environment, Platform::Other),
            Err(LocationError::NotUnicode {
                path: bad_path.clone()
            })
        );

        let mut home = PathBuf::from("/home");
        home.push(PathBuf::from(OsString::from_vec(vec![0xfe])));
        let by_default = Environment {
            home: Some(home.clone().into_os_string()),
            ..Environment::default()
        };
        assert!(matches!(
            resolve(None, &by_default, Platform::Other),
            Err(LocationError::NotUnicode { .. })
        ));

        let message = LocationError::NotUnicode { path: bad_path }.to_string();
        assert!(message.contains("valid Unicode"), "{message}");
    }
}
