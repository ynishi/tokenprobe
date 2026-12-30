//! The marks: for each session, the prompt that was last given an account, in a file named by the
//! session in the directory beside the ledger. A mark not written for [`KEPT`] is removed when
//! another is written.

use std::fs::{self, DirBuilder};
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::place::hook_of;

/// How long a mark is kept that is not written again.
const KEPT: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// The marks beside a ledger.
pub struct Marks {
    directory: PathBuf,
}

impl Marks {
    pub fn of(ledger: &Path) -> Marks {
        Marks {
            directory: hook_of(ledger),
        }
    }

    /// Marks that this prompt of a session has an account. Nothing is kept of a session whose id
    /// cannot name a file.
    pub fn put(&self, session: &str, prompt: &str) -> io::Result<()> {
        if !names_a_file(session) {
            return Ok(());
        }
        let mut make = DirBuilder::new();
        make.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            make.mode(0o700);
        }
        make.create(&self.directory)?;
        fs::write(self.directory.join(session), prompt)?;
        self.forget()
    }

    /// Whether this prompt of a session is marked; none when no mark can be kept of the session.
    pub fn holds(&self, session: &str, prompt: &str) -> io::Result<Option<bool>> {
        if !names_a_file(session) {
            return Ok(None);
        }
        match fs::read(self.directory.join(session)) {
            Ok(held) => Ok(Some(held == prompt.as_bytes())),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Some(false)),
            Err(error) => Err(error),
        }
    }

    fn forget(&self) -> io::Result<()> {
        for entry in fs::read_dir(&self.directory)? {
            let entry = entry?;
            // Only what a session names is a mark.
            if !entry.file_name().to_str().is_some_and(names_a_file) {
                continue;
            }
            let age = entry.metadata().and_then(|found| found.modified());
            let removed = match age {
                Ok(at) if at.elapsed().is_ok_and(|age| age > KEPT) => fs::remove_file(entry.path()),
                Ok(_) => Ok(()),
                Err(error) => Err(error),
            };
            match removed {
                // Another hook removed it.
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                done => done?,
            }
        }
        Ok(())
    }
}

fn names_a_file(session: &str) -> bool {
    !session.is_empty()
        && session
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}
