//! `update`: goes over to a later version, by itself or when it is asked to (ADR-174, ADR-192).
//!
//! The program holds the installer (`scripts/install.sh`) and runs it with `sh`. What is fetched,
//! what a signature and a digest have to be, whether a version is later, and how it is put in place
//! are decided there alone. Here is decided whether it runs.
//!
//! ```text
//! listen, mcp ─> a thread of its own ─> every hour ─┐
//! tokenprobe update ────────────────────────────────┤
//!   how was this program installed? <───────────────┘
//!     ├─ it is below `versions` ─> by the installer
//!     ├─ else, what was it built from? ─ a package ─> by cargo   the workflow of a release ─> by hand
//!     ├─ a checkout ─> nothing is looked for
//!     └─ else ─> is it due? ─ turned off | a day has not gone by (*) | another process has the turn ─> no
//!                 └─ yes ─> the time is written down
//!                      ├─ by the installer ─> installer ─> the link leads to another version?
//!                      └─ by cargo, by hand ─> installer --look ─> a later one is named
//!   what came of it ─> written down, with the version it holds for
//!     ─> this version? ─ yes ─> `listen` says it, whoever had the turn
//!                      └─ no ─> it is not said
//! (*) `listen` does not wait for it when what is written down does not hold for its version, and a
//!     look names a later version alone
//! ```
//!
//! | file, beside `versions`; for a program that is not in there, in `.local/share/tokenprobe` of the home | holds |
//! |---|---|
//! | `versions/` | the versions the installer put there |
//! | `updates-looked` | when a new version was last looked for, in seconds of Unix time; it is locked meanwhile |
//! | `updates-came` | the version that what came of the last look holds for, and from the second line on what there is to say of it, if there is anything |
//! | `updates-off` | nothing: while it is there, no process looks by itself |
//!
//! What always holds:
//!
//! - The one who asks with `tokenprobe update` is not held by `updates-off` or by the day: these are
//!   for what tokenprobe does by itself.
//! - The time is written down before the installer runs, so a failure is tried again after a day and
//!   not before, whichever process of the same version comes next.
//! - The installer has the lock as well, so the turn is taken until it ends, also when the process
//!   that began it ends before.
//! - No command waits for it but `tokenprobe update`, and none fails by it.
//! - The place of these files comes from where the program is and not from the environment, which can
//!   differ between a shell and a service. So what one turns off is off for the other.
//! - `listen` says what came of it on standard error, each text once, also of a look of `mcp`: no one
//!   reads what that says.
//! - What came of a look holds for the version that looked, or for the one it put in place. A program
//!   can be replaced after it, and a `mcp` of before an update goes on until its session ends. So
//!   `listen` says nothing that holds for another version.
//! - Of a program that is not updated by itself, `listen` then looks without waiting for the day to go
//!   by, else a later version would not be named for as long as that `mcp` has the look of the day. It
//!   does so at most once a day, so that two versions do not have each other look again and again.
//! - Where a look puts the latest in place, the day is waited for: whoever went back to a version has
//!   the time to turn the looking off.
//! - A download that comes to a stop and a new program that does not end are given up, so the turn is
//!   free again.
//! - The one who can put a program on `PATH` decides which `sh` and which `curl` runs, as for every
//!   command of the user.
//!
//! When it cannot be updated, the reason is the one the installer gives, and what was in use stays in
//! use. A version it refused is kept from then on; `sh install.sh <version>` tries that one again.
//!
//! There is no installer for Windows, so nothing is looked for there.

#[cfg(unix)]
pub use self::on_unix::{begin, run};
#[cfg(windows)]
pub use self::on_windows::{begin, run};

/// What `update` is asked to do.
#[derive(Clone, Copy)]
pub enum Action {
    /// Look now, and go over to a later version.
    Update,
    /// Look for none by itself any more.
    Off,
    /// Look by itself again.
    On,
}

#[cfg(unix)]
mod on_unix {
    use std::collections::BTreeSet;
    use std::env;
    use std::error::Error;
    use std::fs::{self, File, TryLockError};
    use std::io::{self, ErrorKind, Read, Seek, Write};
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};
    use std::thread;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use super::Action;
    use crate::listen::program;
    use crate::system::{ORIGIN, VERSION};

    /// The installer, with the keys that sign a release in it. The file is a link, so that the
    /// package of the crate holds it too.
    const INSTALLER: &str = include_str!("install.sh");
    /// How long after a look the next one is due.
    const DAY: Duration = Duration::from_secs(24 * 60 * 60);
    /// How long after it was asked whether a look is due it is asked again. It is less than a day,
    /// since a machine that sleeps does not count the time, and another process can have looked.
    const ASK: Duration = Duration::from_secs(60 * 60);

    /// The status the installer ends with when it holds no key.
    const KEYLESS: i32 = 3;

    /// How the program that runs was installed.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Installed {
        ByInstaller,
        /// By cargo, from a registry.
        ByRegistry,
        /// The program of a release, put where it is by something else than the installer.
        ByHand,
        FromSource,
    }

    /// Who has a new version looked for.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Asked {
        ByItself,
        /// By itself, to say what came of it: what holds for another version does not count.
        ToSay,
        ByUser,
    }

    /// How a process that runs on asks: whether someone reads what it says, and how long ago it had a
    /// look itself, if it had one.
    fn asked(installed: Installed, is_read: bool, since: Option<Duration>) -> Asked {
        let only_names = match installed {
            Installed::ByRegistry | Installed::ByHand => true,
            Installed::ByInstaller | Installed::FromSource => false,
        };
        if only_names && is_read && since.is_none_or(|since| since >= DAY) {
            Asked::ToSay
        } else {
            Asked::ByItself
        }
    }

    /// Where what is known of the updates is kept.
    #[derive(Debug, PartialEq, Eq)]
    struct Places {
        /// The directory `tokenprobe`, where the installer has its `versions`.
        data: PathBuf,
    }

    impl Places {
        /// Those of a program that is not below `versions`.
        fn of_home(home: &Path) -> Places {
            Places {
                data: home.join(".local/share/tokenprobe"),
            }
        }

        fn looked(&self) -> PathBuf {
            self.data.join("updates-looked")
        }

        fn came(&self) -> PathBuf {
            self.data.join("updates-came")
        }

        fn off(&self) -> PathBuf {
            self.data.join("updates-off")
        }

        /// What there is to say of the last look, which is empty when there is nothing; none when it
        /// does not hold for this version.
        fn last(&self) -> io::Result<Option<String>> {
            match fs::read_to_string(self.came()) {
                Ok(kept) => Ok(kept
                    .split_once('\n')
                    .filter(|(version, _)| *version == VERSION)
                    .map(|(_, text)| text.to_string())),
                Err(why) if why.kind() == ErrorKind::NotFound => Ok(None),
                Err(why) => Err(why),
            }
        }

        /// Writes down, before a look, that it is one of this version: one that is ended before its end
        /// is not due again at the next start. What holds for this version stays until the look ended.
        fn begin(&self) -> Result<(), Came> {
            match self.last() {
                Ok(Some(_)) => Ok(()),
                Ok(None) | Err(_) => self.keep(&Came::Same),
            }
        }

        /// Writes down what came of a look, with the version it holds for.
        fn keep(&self, came: &Came) -> Result<(), Came> {
            let text = came.text().unwrap_or_default();
            let kept = format!("{}\n{text}", came.holds_for());
            fs::write(self.came(), kept).map_err(|why| {
                Came::Failed(format!(
                    "what came of the look cannot be written to {}: {why}",
                    self.came().display()
                ))
            })
        }
    }

    /// How a program was installed, by where its file is and what it was built from, and its places.
    fn installed(program: &Path, origin: &str, home: &Path) -> (Installed, Places) {
        // <data>/tokenprobe/versions/<version>/tokenprobe
        let versions = program.ancestors().nth(2);
        if let Some(versions) = versions.filter(|above| above.ends_with("tokenprobe/versions"))
            && let Some(data) = versions.parent()
        {
            let data = data.to_path_buf();
            return (Installed::ByInstaller, Places { data });
        }
        let installed = match origin {
            "package" => Installed::ByRegistry,
            "release" => Installed::ByHand,
            _ => Installed::FromSource,
        };
        (installed, Places::of_home(home))
    }

    /// How this program was installed, and its places.
    fn this() -> Result<(Installed, Places), String> {
        let home = env::var_os("HOME").filter(|home| !home.is_empty());
        let home = PathBuf::from(home.ok_or("HOME is not set")?);
        let started = program::started()?;
        let program = started.canonicalize().map_err(|why| {
            format!(
                "how {} was installed cannot be told: {why}",
                started.display()
            )
        })?;
        Ok(installed(&program, ORIGIN, &home))
    }

    /// The right to look for a new version, which one process has at a time: the lock.
    struct Turn(File);

    /// Takes the turn to look for a new version; none when there is nothing to do now.
    fn due(places: &Places, asked: Asked) -> io::Result<Option<Turn>> {
        if asked != Asked::ByUser && places.off().try_exists()? {
            return Ok(None);
        }
        fs::create_dir_all(&places.data)?;
        let mut looked = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(places.looked())?;
        match looked.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Ok(None),
            Err(TryLockError::Error(why)) => return Err(why),
        }
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let now = now.map_err(io::Error::other)?.as_secs();
        let mut last = Vec::new();
        looked.read_to_end(&mut last)?;
        // What is no time was not written whole, and a time to come was written by a clock that was
        // wrong: after either a look is due, which writes it anew.
        let last = String::from_utf8_lossy(&last).trim().parse::<u64>().ok();
        let since = last.and_then(|last| now.checked_sub(last));
        let is_over = since.is_none_or(|since| since >= DAY.as_secs());
        let is_due = match asked {
            Asked::ByItself => is_over,
            Asked::ToSay => is_over || places.last()?.is_none(),
            Asked::ByUser => true,
        };
        if !is_due {
            return Ok(None);
        }
        looked.rewind()?;
        looked.set_len(0)?;
        write!(looked, "{now}")?;
        Ok(Some(Turn(looked)))
    }

    /// What came of a turn.
    enum Came {
        /// There is no later version.
        Same,
        /// This version is in use now.
        Changed(String),
        /// This version is later, and is for the user to install.
        Named(String, Installed),
        /// No release can be checked yet, so none was looked for.
        Keyless(String),
        /// Why it could not be told, or not be installed.
        Failed(String),
    }

    impl Came {
        /// The version for which it is so. That one was put in place is for the new one to say: it is
        /// the one that runs from then on.
        fn holds_for(&self) -> &str {
            match self {
                Came::Changed(version) => version,
                Came::Same | Came::Named(..) | Came::Keyless(_) | Came::Failed(_) => VERSION,
            }
        }

        /// What there is to say of it when no one asked.
        fn text(&self) -> Option<String> {
            match self {
                Came::Same | Came::Keyless(_) => None,
                Came::Changed(version) => Some(format!("tokenprobe {version} is installed now")),
                Came::Named(version, installed) => Some(named(version, *installed)),
                Came::Failed(why) => Some(format!("tokenprobe was not updated: {why}")),
            }
        }
    }

    /// How to install a later version.
    fn named(version: &str, installed: Installed) -> String {
        let installer = format!(
            "`curl -fsSL https://raw.githubusercontent.com/ynishi/tokenprobe/v{version}/scripts/install.sh \
             | sh`"
        );
        match installed {
            Installed::ByRegistry => format!(
                "tokenprobe {version} is there, and `cargo` installed the one that runs, which is \
                 {VERSION}. `cargo install --locked tokenprobe` installs it. To have it updated by \
                 itself from now on: `cargo uninstall tokenprobe`, then {installer}"
            ),
            Installed::ByInstaller | Installed::ByHand | Installed::FromSource => format!(
                "tokenprobe {version} is there, and the one that runs is {VERSION}. To install it, and \
                 have it updated by itself from now on: {installer}"
            ),
        }
    }

    /// Uses a turn, for a program installed so, and writes down what there is to say of it.
    fn used(turn: Turn, installed: Installed, places: &Places, ledger: &Path) -> Came {
        // It stops no update. What cannot be written here cannot be at the end either, and is said then.
        let _ = places.begin();
        let came = match installed {
            Installed::ByInstaller => updated(turn, places, ledger),
            Installed::ByRegistry | Installed::ByHand => looked(turn, installed, ledger),
            Installed::FromSource => Ok(Came::Same),
        };
        let came = came.unwrap_or_else(|came| came);
        match places.keep(&came) {
            Ok(()) => came,
            Err(unwritten) => unwritten,
        }
    }

    fn updated(turn: Turn, places: &Places, ledger: &Path) -> Result<Came, Came> {
        // The installer finds its place by this variable: it is that of this program.
        let data = places.data.parent().unwrap_or(&places.data);
        let said = installer(turn, &[], ledger, Some(data))?;
        Ok(match in_place(&said) {
            Some(version) => Came::Changed(version.to_string()),
            None => Came::Same,
        })
    }

    /// The version the installer says it put in place.
    fn in_place(said: &str) -> Option<&str> {
        said.lines().find_map(|line| {
            let (_, version) = line.split_once(" is tokenprobe ")?;
            let (version, rest) = version.split_once(' ')?;
            rest.starts_with("now").then_some(version)
        })
    }

    fn looked(turn: Turn, installed: Installed, ledger: &Path) -> Result<Came, Came> {
        let later = installer(turn, &["--look", VERSION], ledger, None)?;
        Ok(match later.trim() {
            "" => Came::Same,
            later => Came::Named(later.to_string(), installed),
        })
    }

    /// Runs the installer to its end. What it wrote, or what came of it when it failed. It checks a
    /// new program with this ledger before that one is put in place.
    fn installer(
        turn: Turn,
        args: &[&str],
        ledger: &Path,
        data: Option<&Path>,
    ) -> Result<String, Came> {
        let mut command = Command::new("sh");
        command
            .arg("-c")
            .arg(INSTALLER)
            .arg("install.sh")
            .args(args)
            .env("TOKENPROBE_LEDGER", ledger)
            // It reads nothing there: so it has the lock for as long as it runs.
            .stdin(Stdio::from(turn.0));
        if let Some(data) = data {
            command.env("XDG_DATA_HOME", data);
        }
        let out = command
            .output()
            .map_err(|why| Came::Failed(format!("`sh` cannot be started: {why}")))?;
        if out.status.success() {
            return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
        }
        let said = String::from_utf8_lossy(&out.stderr);
        let lines = || said.lines().map(str::trim).filter(|line| !line.is_empty());
        // `curl` says its part before the installer does.
        let why = lines()
            .rev()
            .find_map(|line| line.strip_prefix("install: "));
        let why = why.or_else(|| lines().next_back());
        let why = why.map_or_else(|| out.status.to_string(), str::to_string);
        Err(if out.status.code() == Some(KEYLESS) {
            Came::Keyless(why)
        } else {
            Came::Failed(why)
        })
    }

    /// Looks for a new version now and once a day, in a thread that ends with the process. What came
    /// of it is told to `say`, where someone reads it.
    pub fn begin(ledger: &Path, say: Option<fn(&str)>) {
        let ledger = ledger.to_path_buf();
        let begun = thread::Builder::new()
            .name("update".to_string())
            .spawn(move || watch(&ledger, say));
        if let (Err(why), Some(say)) = (begun, say) {
            say(&format!("no new version is looked for: {why}"));
        }
    }

    fn watch(ledger: &Path, say: Option<fn(&str)>) {
        let mut said = BTreeSet::new();
        let mut tell = |text: String| {
            if let Some(say) = say
                && !said.contains(&text)
            {
                say(&text);
                said.insert(text);
            }
        };
        let (installed, places) = match this() {
            Ok((Installed::FromSource, _)) => return,
            Ok(this) => this,
            Err(why) => {
                tell(format!("no new version is looked for: {why}"));
                return;
            }
        };
        let mut looked: Option<SystemTime> = None;
        loop {
            // A clock that was set back tells nothing, as with the time that is written down.
            let since = looked.and_then(|at| at.elapsed().ok());
            match due(&places, asked(installed, say.is_some(), since)) {
                Ok(None) => {}
                Ok(Some(turn)) => {
                    looked = Some(SystemTime::now());
                    if let Some(text) = used(turn, installed, &places, ledger).text() {
                        tell(text);
                    }
                }
                Err(why) => tell(unknown(&places, &why)),
            }
            // Another process may have looked, and have no one to say it to.
            match places.last() {
                Ok(Some(text)) if !text.is_empty() => tell(text),
                Ok(Some(_) | None) => {}
                Err(why) => tell(unknown(&places, &why)),
            }
            thread::sleep(ASK);
        }
    }

    fn unknown(places: &Places, why: &io::Error) -> String {
        format!(
            "whether to look for a new version cannot be told from {}: {why}",
            places.data.display()
        )
    }

    /// Does what the command is asked for, and says what came of it.
    pub fn run(ledger: &Path, action: Action) -> Result<(), Box<dyn Error>> {
        let said = match action {
            Action::Update => update(ledger)?,
            Action::Off => {
                let (_, places) = this()?;
                fs::create_dir_all(&places.data)?;
                File::create(places.off())?;
                "tokenprobe looks for no new version by itself from now on; `tokenprobe update` \
                 does when you run it"
                    .to_string()
            }
            Action::On => {
                match fs::remove_file(this()?.1.off()) {
                    Err(why) if why.kind() != ErrorKind::NotFound => return Err(why.into()),
                    Ok(()) | Err(_) => {}
                }
                "tokenprobe looks for a new version by itself, once a day".to_string()
            }
        };
        Ok(writeln!(io::stdout(), "{said}")?)
    }

    fn update(ledger: &Path) -> Result<String, String> {
        let (installed, places) = this()?;
        if installed == Installed::FromSource {
            return Ok(format!(
                "this tokenprobe was built from source ({VERSION}), so no new version was looked for"
            ));
        }
        let turn = due(&places, Asked::ByUser).map_err(|why| unknown(&places, &why))?;
        let Some(turn) = turn else {
            return Ok("another tokenprobe looks for a new version at this moment".to_string());
        };
        let came = used(turn, installed, &places, ledger);
        match (&came, came.text()) {
            (Came::Failed(_), Some(text)) => Err(text),
            (Came::Keyless(why), _) => Err(format!("tokenprobe was not updated: {why}")),
            (_, Some(text)) => Ok(text),
            (_, None) => Ok("there is no later version of tokenprobe".to_string()),
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn of(program: &str, origin: &str) -> (Installed, Places) {
            installed(Path::new(program), origin, Path::new("/me"))
        }

        #[test]
        fn what_is_below_versions_is_of_the_installer_wherever_that_is() {
            let (by, places) = of("/data/tokenprobe/versions/1.2.3/tokenprobe", "release");
            assert_eq!(by, Installed::ByInstaller);
            assert_eq!(places.data, Path::new("/data/tokenprobe"));
        }

        #[test]
        fn what_is_elsewhere_is_told_by_what_it_was_built_from() {
            let told = [
                ("package", Installed::ByRegistry),
                ("release", Installed::ByHand),
                ("checkout", Installed::FromSource),
            ];
            for (origin, by) in told {
                assert_eq!(
                    of("/me/.cargo/bin/tokenprobe", origin),
                    (by, Places::of_home(Path::new("/me")))
                );
            }
        }

        #[test]
        fn the_day_is_not_waited_for_by_one_that_is_read_names_alone_and_did_not_look_today() {
            let (names, puts) = (Installed::ByRegistry, Installed::ByInstaller);
            let today = Some(DAY - Duration::from_secs(1));
            let cases = [
                (names, true, None, Asked::ToSay),
                (names, true, Some(DAY), Asked::ToSay),
                (Installed::ByHand, true, None, Asked::ToSay),
                (names, true, today, Asked::ByItself),
                (names, false, None, Asked::ByItself),
                (puts, true, None, Asked::ByItself),
            ];
            for (installed, is_read, since, expected) in cases {
                assert_eq!(
                    asked(installed, is_read, since),
                    expected,
                    "{installed:?} {is_read} {since:?}"
                );
            }
        }

        /// The places of a test, where a look was had just now and this came of it.
        fn looked_just_now(test: &str, came: &str) -> Places {
            let name = format!("tokenprobe_update_{}_{test}", std::process::id());
            let data = env::temp_dir().join(name);
            let _ = fs::remove_dir_all(&data);
            fs::create_dir_all(&data).unwrap();
            let places = Places { data };
            let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
            fs::write(places.looked(), now.as_secs().to_string()).unwrap();
            fs::write(places.came(), came).unwrap();
            places
        }

        #[test]
        fn what_holds_for_another_version_makes_a_look_due_to_say_it_and_for_nothing_else() {
            let own = format!("{VERSION}\n");
            let cases = [
                ("other", "0.0.2\ntokenprobe 0.0.3 is there", true),
                ("before", "tokenprobe 0.0.3 is there", true),
                ("own", own.as_str(), false),
            ];
            for (test, came, is_due) in cases {
                let places = looked_just_now(test, came);
                assert!(due(&places, Asked::ByItself).unwrap().is_none(), "{test}");
                let turn = due(&places, Asked::ToSay).unwrap();
                assert_eq!(turn.is_some(), is_due, "{test}");
                drop(turn);
                fs::write(places.off(), "").unwrap();
                assert!(due(&places, Asked::ToSay).unwrap().is_none(), "{test}");
                fs::remove_dir_all(&places.data).unwrap();
            }
        }

        #[test]
        fn a_look_that_began_is_one_of_this_version_and_keeps_what_holds_for_it() {
            let places = looked_just_now("begun", "0.0.2\ntokenprobe 0.0.3 is there");
            assert!(places.begin().is_ok());
            assert_eq!(places.last().unwrap().as_deref(), Some(""));
            let named = Came::Named("99.0.0".to_string(), Installed::ByRegistry);
            assert!(places.keep(&named).is_ok());
            assert!(places.begin().is_ok());
            assert_eq!(places.last().unwrap(), named.text());
            fs::remove_dir_all(&places.data).unwrap();
        }

        #[test]
        fn cargo_is_named_to_those_who_used_it_alone() {
            assert!(named("1.2.4", Installed::ByRegistry).contains("cargo uninstall"));
            let by_hand = named("1.2.4", Installed::ByHand);
            assert!(!by_hand.contains("cargo"), "{by_hand}");
            assert!(by_hand.contains("/v1.2.4/scripts/install.sh"), "{by_hand}");
        }

        #[test]
        fn the_version_put_in_place_is_read_from_what_the_installer_says() {
            let said = "install: /me/bin/tokenprobe is tokenprobe 1.2.4 now; it was 1.2.3\n";
            assert_eq!(in_place(said), Some("1.2.4"));
            let said =
                "install: /me/bin/tokenprobe is tokenprobe 1.2.4 already, which is the latest\n";
            assert_eq!(in_place(said), None);
        }
    }
}

#[cfg(windows)]
mod on_windows {
    use std::error::Error;
    use std::path::Path;

    use super::Action;

    pub fn begin(_: &Path, _: Option<fn(&str)>) {}

    pub fn run(_: &Path, _: Action) -> Result<(), Box<dyn Error>> {
        Err(
            "tokenprobe does not update itself on Windows, and looks for no new version there; \
             `cargo install --locked tokenprobe` installs the latest"
                .into(),
        )
    }
}
