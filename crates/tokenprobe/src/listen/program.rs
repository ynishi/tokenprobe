//! The program at the path this one was started by, and how `listen` goes over to another that is put
//! there (ADR-169, ADR-183).
//!
//! ```text
//! started    the name it was given ─┬─ names a directory ─> that path, from where it was started
//!                                   ├─ found over PATH, and it is this program ─> the path found
//!                                   └─ else ─> where the system says this program is
//!
//! every look ─> what is at the path ─┬─ as at the start, or refused and not due ─> nothing to do
//!                                    ├─ not there, or not as at the last look ─> look again
//!                                    └─ another, twice the same ─> <path> <the same arguments> --check
//!                 ┌──────────────────────────────────────────────────┘
//!                 ├─ it fails ─> why is said if it is new, and that one is refused for a while
//!                 └─ it ends well, and is still there ─> the requests are answered ─> still there?
//!                      ─> put in the place of this one ─ failed ─> why is said, and no more looks
//! ```
//!
//! - A link is not followed when the path is told, and is at each look. So `setup` writes the path
//!   that goes on to name the program after an update, and a link that names another is a change.
//! - What is told apart is the file (its device, its number there, its size and the time it was
//!   written), and not a version: a build between two releases has no later one.
//! - A path that cannot be looked at stops nothing. Why is said once.
//! - A check can fail for a reason that passes, such as a machine that is too busy for it to end in
//!   time, and it cannot be told from one that does not. So a program that was refused is checked
//!   again, after twice as long each time and at last once in the longest of these waits.
//! - What is taken for this program at the start is what is at the path then. One that is put there
//!   between the start and that first look is not gone over to; the next one is.
//! - On Windows a process cannot put another in its place, so nothing is looked at there.

use std::env;
use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};

#[cfg(unix)]
pub(super) use self::on_unix::{Followed, Identity};
#[cfg(windows)]
pub(super) use self::on_windows::{Followed, Identity};

/// The path this program was started by.
pub fn started() -> Result<PathBuf, String> {
    let arg0 = env::args_os().next();
    let path = env::var_os("PATH");
    path_of(
        arg0.as_deref(),
        env::current_dir(),
        path.as_deref(),
        env::current_exe(),
    )
}

/// The path a program was started by, from what the system tells of it.
fn path_of(
    arg0: Option<&OsStr>,
    cwd: io::Result<PathBuf>,
    path: Option<&OsStr>,
    current_exe: io::Result<PathBuf>,
) -> Result<PathBuf, String> {
    let whole = |named: &Path| -> Result<PathBuf, String> {
        if named.is_absolute() {
            return Ok(named.to_path_buf());
        }
        match &cwd {
            Ok(cwd) => Ok(cwd.join(named)),
            Err(why) => Err(format!(
                "the directory it was started in cannot be told: {why}"
            )),
        }
    };
    let named = arg0.map(Path::new);
    if let Some(named) = named
        && named.components().count() > 1
    {
        // This takes out what stands for the directory itself, and follows no link.
        return std::path::absolute(whole(named)?)
            .map_err(|why| format!("{} is no path: {why}", named.display()));
    }
    let current =
        current_exe.map_err(|why| format!("where this program is cannot be told: {why}"))?;
    let found = named.zip(path).and_then(|(named, path)| {
        let mut places = env::split_paths(path).filter_map(|below| whole(&below.join(named)).ok());
        places.find(|place| place.is_file())
    });
    Ok(match found {
        Some(found) if is_same(&found, &current) => found,
        // A name alone says nothing of where the program is: the one who starts it chooses it.
        Some(_) | None => current,
    })
}

/// Whether two paths are there and lead to one file.
fn is_same(one: &Path, other: &Path) -> bool {
    match (one.canonicalize(), other.canonicalize()) {
        (Ok(one), Ok(other)) => one == other,
        _ => false,
    }
}

#[cfg(unix)]
mod on_unix {
    use std::collections::{BTreeMap, BTreeSet};
    use std::env;
    use std::ffi::OsString;
    use std::fs;
    use std::io::{self, ErrorKind};
    use std::net::TcpListener;
    use std::os::unix::fs::MetadataExt;
    use std::os::unix::process::CommandExt;
    use std::path::{Path, PathBuf};
    use std::process::{self, Stdio};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use signal_hook::consts::SIGPIPE;
    use tokio::io::{AsyncRead, AsyncReadExt};

    use crate::listen::{Again, handed, say};

    /// How much of the end of what a program says is kept, in bytes.
    const TAIL: usize = 4 * 1024;

    /// What tells the file at a path from another.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
    pub(in crate::listen) struct Identity {
        dev: u64,
        ino: u64,
        size: u64,
        /// In seconds, and the nanoseconds beside them.
        mtime: (i64, i64),
    }

    /// What is at a path, over its links; none when nothing is.
    fn identity(path: &Path) -> io::Result<Option<Identity>> {
        match fs::metadata(path) {
            Ok(held) => Ok(Some(Identity {
                dev: held.dev(),
                ino: held.ino(),
                size: held.size(),
                mtime: (held.mtime(), held.mtime_nsec()),
            })),
            Err(why) if why.kind() == ErrorKind::NotFound => Ok(None),
            Err(why) => Err(why),
        }
    }

    /// What a look tells.
    #[derive(Debug, PartialEq, Eq)]
    enum Seen {
        /// Nothing to go over to: the program of the start, or one that was refused and is not to be
        /// checked again yet.
        Same,
        /// Something is being put there.
        Changing,
        /// Another program, twice the same.
        Replaced(Identity),
    }

    /// A program that failed its check.
    struct Refused {
        /// Why, the last time.
        why: String,
        /// How long it is left alone after that time.
        wait: Duration,
        /// When it is to be checked again; none when no clock reaches so far.
        due: Option<Instant>,
    }

    /// Tells from one look after the other whether another program was put there.
    struct Watch {
        started: Identity,
        refused: BTreeMap<Identity, Refused>,
        /// What the last look found.
        last: Option<Identity>,
    }

    impl Watch {
        fn of(started: Identity) -> Watch {
            Watch {
                started,
                refused: BTreeMap::new(),
                last: Some(started),
            }
        }

        fn look(&mut self, found: Option<Identity>, now: Instant) -> Seen {
            let last = std::mem::replace(&mut self.last, found);
            match found {
                None => Seen::Changing,
                Some(found) if found == self.started || self.is_left_alone(found, now) => {
                    Seen::Same
                }
                Some(found) if last == Some(found) => Seen::Replaced(found),
                Some(_) => Seen::Changing,
            }
        }

        fn is_left_alone(&self, found: Identity, now: Instant) -> bool {
            let refused = self.refused.get(&found);
            refused.is_some_and(|refused| refused.due.is_none_or(|due| now < due))
        }

        /// Has this one not told of for a while, which is twice as long each time. Whether it was
        /// refused for another reason the last time, or never.
        fn refuse(&mut self, refused: Identity, why: &str, again: Again, now: Instant) -> bool {
            let before = self.refused.get(&refused);
            let is_new = before.is_none_or(|before| before.why != why);
            let wait = before.map_or(again.first, |before| {
                before.wait.saturating_mul(2).min(again.longest)
            });
            let held = Refused {
                why: why.to_string(),
                wait,
                due: now.checked_add(wait),
            };
            self.refused.insert(refused, held);
            is_new
        }
    }

    /// The program this one was started as, followed at its path.
    pub(in crate::listen) struct Followed {
        path: PathBuf,
        /// What it was started with, after its name.
        args: Vec<OsString>,
        watch: Watch,
        /// Why the path could not be looked at, as far as it was said.
        said: BTreeSet<String>,
    }

    impl Followed {
        /// The program as it is at the start; none when that cannot be told, which is said.
        pub(in crate::listen) fn from_start() -> Option<Followed> {
            let args = env::args_os().skip(1).collect();
            match super::started().and_then(|path| Followed::at(path, args)) {
                Ok(followed) => Some(followed),
                Err(why) => {
                    say(&format!(
                        "after an update, start `listen` again: it cannot go over to the new \
                         program by itself: {why}"
                    ));
                    None
                }
            }
        }

        /// The program at a path as it is now, with what it is started with after its name.
        pub(in crate::listen) fn at(
            path: PathBuf,
            args: Vec<OsString>,
        ) -> Result<Followed, String> {
            let found = identity(&path).map_err(|why| unseen(&path, &why))?;
            let identity = found.ok_or_else(|| format!("nothing is at {}", path.display()))?;
            Ok(Followed {
                path,
                args,
                watch: Watch::of(identity),
                said: BTreeSet::new(),
            })
        }

        /// Waits for another program that passes its check, and is at the path after it. It looks
        /// each time `look` went by, and gives a check no longer than `check`. One that failed it is
        /// checked again after the waits of `again`.
        pub(in crate::listen) async fn replacement(
            &mut self,
            look: Duration,
            check: Duration,
            again: Again,
        ) -> Identity {
            loop {
                tokio::time::sleep(look).await;
                let Some(found) = self.looked().await else {
                    continue;
                };
                let Seen::Replaced(by) = self.watch.look(found, Instant::now()) else {
                    continue;
                };
                if let Err(why) = checked(&self.path, &self.args, check).await {
                    self.refuse(by, &why, again);
                    continue;
                }
                // Else another was put there meanwhile, and is looked at in its turn.
                if self.looked().await == Some(Some(by)) {
                    return by;
                }
            }
        }

        /// Puts the program that passed the check in the place of this one, with the socket. It comes
        /// back, to be followed on, when another is there by now. When it fails nothing is followed
        /// any more: a second failure could leave this process to be ended by a closed pipe.
        pub(in crate::listen) fn put_in_place(
            mut self,
            by: Identity,
            listener: &TcpListener,
        ) -> Option<Followed> {
            let found = identity(&self.path);
            if self.or_said(found) != Some(Some(by)) {
                return Some(self);
            }
            let why = replace(&self.path, &self.args, listener);
            say(&format!(
                "another program is at {}, and it could not be put in the place of this one, which \
                 goes on; start `listen` again to go over to it: {why}",
                self.path.display()
            ));
            None
        }

        /// What is at the path now; none when that cannot be told.
        async fn looked(&mut self) -> Option<Option<Identity>> {
            let path = self.path.clone();
            let found = tokio::task::spawn_blocking(move || identity(&path)).await;
            self.or_said(found.unwrap_or_else(|gone| Err(io::Error::other(gone))))
        }

        /// Says why the path cannot be looked at, once.
        fn or_said(&mut self, found: io::Result<Option<Identity>>) -> Option<Option<Identity>> {
            match found {
                Ok(found) => Some(found),
                Err(why) => {
                    let text = unseen(&self.path, &why);
                    if !self.said.contains(&text) {
                        say(&text);
                        self.said.insert(text);
                    }
                    None
                }
            }
        }

        fn refuse(&mut self, refused: Identity, why: &str, again: Again) {
            if self.watch.refuse(refused, why, again, Instant::now()) {
                say(&format!(
                    "another program is at {}, and it cannot take the place of this one, which \
                     goes on and tries it again later: {why}",
                    self.path.display()
                ));
            }
        }
    }

    fn unseen(path: &Path, why: &io::Error) -> String {
        format!("{} cannot be looked at: {why}", path.display())
    }

    /// Starts the program at a path with these arguments and `--check`, and waits for its end. Why it
    /// is of no use, when it does not end well within `wait`; it is ended then, as it is when this is
    /// waited for no longer.
    async fn checked(path: &Path, args: &[OsString], wait: Duration) -> Result<(), String> {
        let mut command = tokio::process::Command::new(path);
        command
            .arg0(path)
            .args(args)
            .arg("--check")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        for variable in handed::VARIABLES {
            command.env_remove(variable);
        }
        let mut child = command
            .spawn()
            .map_err(|why| format!("it cannot be started: {why}"))?;
        let said = child.stderr.take();
        let ended = async {
            let said = match said {
                Some(said) => end_of(said).await?,
                None => Vec::new(),
            };
            Ok::<_, io::Error>((child.wait().await?, said))
        };
        let ended = tokio::time::timeout(wait, ended).await;
        match ended {
            Ok(Ok((status, _))) if status.success() => Ok(()),
            Ok(Ok((status, said))) => {
                let said = String::from_utf8_lossy(&said);
                Err(reason(&said).map_or_else(|| status.to_string(), str::to_string))
            }
            Ok(Err(why)) => Err(format!("how its check ended cannot be told: {why}")),
            Err(_) => {
                let late = format!("its check did not end within {wait:?}");
                match child.kill().await {
                    Ok(()) => Err(late),
                    Err(why) => Err(format!("{late}, and it cannot be ended: {why}")),
                }
            }
        }
    }

    /// The last bytes of what comes, once no more does.
    async fn end_of(mut from: impl AsyncRead + Unpin) -> io::Result<Vec<u8>> {
        let mut end = Vec::new();
        let mut part = [0; 512];
        loop {
            match from.read(&mut part).await? {
                0 => return Ok(end),
                read => end.extend_from_slice(&part[..read]),
            }
            end.drain(..end.len().saturating_sub(TAIL));
        }
    }

    /// The line that says why a program failed: a hint can follow the error.
    fn reason(said: &str) -> Option<&str> {
        let lines = || said.lines().map(str::trim).filter(|line| !line.is_empty());
        let is_error = |line: &&str| line.starts_with("error:") || line.starts_with("tokenprobe:");
        lines().rfind(is_error).or_else(|| lines().next_back())
    }

    /// Puts the program at a path in the place of this one, in the same process. It comes back only
    /// when that fails.
    fn replace(path: &Path, args: &[OsString], listener: &TcpListener) -> io::Error {
        let mut command = process::Command::new(path);
        command.arg0(path).args(args);
        let why = match handed::on(listener, &mut command) {
            Ok(()) => command.exec(),
            Err(why) => why,
        };
        // The attempt has a closed pipe end this process again, which Rust turns off at the start. A
        // mark that no one reads turns it off, and only the first time it is set.
        let pipe = signal_hook::flag::register(SIGPIPE, Arc::default());
        let kept = handed::back(listener).and(pipe.map(drop));
        match kept {
            Ok(()) => why,
            Err(also) => io::Error::other(format!(
                "{why}; and this one is not as it was before: {also}"
            )),
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// Files that differ in their number alone.
        fn file(ino: u64) -> Identity {
            Identity {
                dev: 1,
                ino,
                size: 1,
                mtime: (1, 1),
            }
        }

        const AGAIN: Again = Again {
            first: Duration::from_secs(1),
            longest: Duration::from_secs(5),
        };

        #[test]
        fn another_program_is_told_of_when_two_looks_find_it() {
            let mut watch = Watch::of(file(1));
            let now = Instant::now();
            assert_eq!(watch.look(Some(file(1)), now), Seen::Same);
            assert_eq!(watch.look(Some(file(2)), now), Seen::Changing);
            assert_eq!(watch.look(Some(file(2)), now), Seen::Replaced(file(2)));
        }

        #[test]
        fn one_that_goes_on_changing_is_not_told_of() {
            let mut watch = Watch::of(file(1));
            for ino in 2..6 {
                assert_eq!(watch.look(Some(file(ino)), Instant::now()), Seen::Changing);
            }
        }

        #[test]
        fn one_that_was_gone_has_to_be_found_twice_again() {
            let mut watch = Watch::of(file(1));
            let now = Instant::now();
            assert_eq!(watch.look(Some(file(2)), now), Seen::Changing);
            assert_eq!(watch.look(None, now), Seen::Changing);
            assert_eq!(watch.look(Some(file(2)), now), Seen::Changing);
            assert_eq!(watch.look(Some(file(2)), now), Seen::Replaced(file(2)));
        }

        #[test]
        fn one_that_was_refused_is_not_told_of_and_another_after_it_is() {
            let mut watch = Watch::of(file(1));
            let now = Instant::now();
            for ino in [2, 3] {
                assert_eq!(watch.look(Some(file(ino)), now), Seen::Changing);
                assert_eq!(watch.look(Some(file(ino)), now), Seen::Replaced(file(ino)));
                assert!(watch.refuse(file(ino), "why", AGAIN, now));
                assert_eq!(watch.look(Some(file(ino)), now), Seen::Same);
            }
            assert_eq!(watch.look(Some(file(2)), now), Seen::Same);
            assert_eq!(watch.look(Some(file(2)), now), Seen::Same);
        }

        #[test]
        fn one_that_was_refused_is_told_of_again_after_twice_as_long_each_time() {
            let mut watch = Watch::of(file(1));
            let mut now = Instant::now();
            assert_eq!(watch.look(Some(file(2)), now), Seen::Changing);
            for wait in [1, 2, 4, 5, 5].map(Duration::from_secs) {
                assert_eq!(watch.look(Some(file(2)), now), Seen::Replaced(file(2)));
                watch.refuse(file(2), "why", AGAIN, now);
                let early = now + wait - Duration::from_millis(1);
                assert_eq!(watch.look(Some(file(2)), early), Seen::Same, "{wait:?}");
                now += wait;
            }
        }

        #[test]
        fn a_reason_is_new_when_the_one_before_it_was_another() {
            let mut watch = Watch::of(file(1));
            let now = Instant::now();
            let mut is_new = |ino, why| watch.refuse(file(ino), why, AGAIN, now);
            assert!(is_new(2, "one"));
            assert!(!is_new(2, "one"));
            assert!(is_new(2, "two"));
            assert!(is_new(3, "two"));
        }

        #[test]
        fn the_program_of_the_start_is_the_same_when_it_is_back() {
            let mut watch = Watch::of(file(1));
            let now = Instant::now();
            assert_eq!(watch.look(Some(file(2)), now), Seen::Changing);
            assert_eq!(watch.look(Some(file(1)), now), Seen::Same);
            assert_eq!(watch.look(Some(file(1)), now), Seen::Same);
        }

        #[test]
        fn only_what_is_not_there_is_nothing() {
            let name = format!("tokenprobe_identity_{}", process::id());
            let file = env::temp_dir().join(name);
            let _ = fs::remove_file(&file);
            assert_eq!(identity(&file).expect("a look"), None);
            fs::write(&file, "a").expect("written");
            assert!(identity(&file).expect("a look").is_some());
            // Below a file nothing can be looked at.
            assert!(identity(&file.join("below")).is_err());
            let _ = fs::remove_file(&file);
        }

        #[test]
        fn the_reason_is_the_last_error_and_else_the_last_line() {
            for (said, why) in [
                (
                    "error: one\nerror: two\n\nFor more, try --help\n",
                    Some("error: two"),
                ),
                (
                    "started\ntokenprobe: no ledger\n",
                    Some("tokenprobe: no ledger"),
                ),
                ("one\ntwo\n\n", Some("two")),
                ("\n \n", None),
                ("", None),
            ] {
                assert_eq!(reason(said), why, "{said:?}");
            }
        }

        #[test]
        fn a_check_that_does_not_end_in_time_fails() {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("a runtime");
            let args = ["-c", "exec sleep 600"].map(OsString::from);
            let wait = Duration::from_millis(200);
            let ended = runtime.block_on(checked(Path::new("/bin/sh"), &args, wait));
            assert!(ended.is_err_and(|why| why.contains("did not end")));
        }
    }
}

/// Nothing is ever followed here, so there is no value of either.
#[cfg(windows)]
mod on_windows {
    use std::net::TcpListener;
    use std::time::Duration;

    use crate::listen::Again;

    pub(in crate::listen) enum Identity {}

    pub(in crate::listen) enum Followed {}

    impl Followed {
        pub(in crate::listen) fn from_start() -> Option<Followed> {
            None
        }

        pub(in crate::listen) async fn replacement(
            &mut self,
            _: Duration,
            _: Duration,
            _: Again,
        ) -> Identity {
            match *self {}
        }

        pub(in crate::listen) fn put_in_place(
            self,
            _: Identity,
            _: &TcpListener,
        ) -> Option<Followed> {
            match self {}
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::fs;
    use std::os::unix::fs::symlink;

    use super::*;

    /// A directory with a program in `real`, a link to it in `linked`, and another in `other`.
    fn place(test: &str) -> PathBuf {
        let name = format!("tokenprobe_program_{test}_{}", std::process::id());
        let root = env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&root);
        for below in ["real", "linked", "other"] {
            fs::create_dir_all(root.join(below)).expect("a directory");
        }
        fs::write(root.join("real/run"), "one").expect("written");
        symlink(root.join("real/run"), root.join("linked/run")).expect("a link");
        fs::write(root.join("other/run"), "two").expect("written");
        root
    }

    fn unknown() -> io::Result<PathBuf> {
        Err(io::ErrorKind::NotFound.into())
    }

    fn of(
        arg0: &str,
        cwd: io::Result<PathBuf>,
        path: Option<&Path>,
        current_exe: io::Result<PathBuf>,
    ) -> Result<PathBuf, String> {
        path_of(
            Some(OsStr::new(arg0)),
            cwd,
            path.map(Path::as_os_str),
            current_exe,
        )
    }

    #[test]
    fn a_path_that_names_a_directory_is_the_one_and_its_link_is_not_followed() {
        let root = place("named");
        let link = root.join("linked/run");
        let named = link.to_str().expect("text");
        assert_eq!(of(named, unknown(), None, unknown()), Ok(link.clone()));
        for named in ["linked/run", "./linked/run"] {
            assert_eq!(
                of(named, Ok(root.clone()), None, unknown()),
                Ok(link.clone())
            );
        }
        assert!(of("linked/run", unknown(), None, Ok(link)).is_err());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_name_is_looked_for_over_path_and_taken_when_it_is_this_program() {
        let root = place("searched");
        let current = || Ok(root.join("real/run"));
        let found = |below: &str| of("run", unknown(), Some(&root.join(below)), current());
        assert_eq!(found("linked"), Ok(root.join("linked/run")));
        // Another of the name, and none of it.
        assert_eq!(found("other"), Ok(root.join("real/run")));
        assert_eq!(found("nowhere"), Ok(root.join("real/run")));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn it_says_why_when_nothing_tells_the_path() {
        assert!(path_of(None, unknown(), None, unknown()).is_err());
        assert!(of("run", unknown(), None, unknown()).is_err());
    }
}
