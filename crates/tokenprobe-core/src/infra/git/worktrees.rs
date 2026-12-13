//! The worktrees of a repository, and where the journal of each one's HEAD is.

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::app::ports::hook::{RepositoryError, RepositoryStep};
use crate::domain::journal::JournalId;

use super::run::{Runner, unexpected};

/// One worktree, as it is listed.
pub(super) struct Listed {
    /// The id of its journal: the SHA-256 of the path git lists it under.
    pub(super) id: JournalId,
    /// The file of its journal of HEAD; none when it could not be told which of
    /// the repository's directories is the worktree's.
    pub(super) journal: Option<PathBuf>,
}

/// The worktrees of a repository: the main one, which lasts as long as the
/// repository does, and the others.
pub(super) struct Worktrees {
    /// The main worktree. The id of its journal is the one that lasts.
    pub(super) main: Listed,
    /// The other worktrees that are there.
    pub(super) others: Vec<Listed>,
}

impl Worktrees {
    /// The main worktree, then the others.
    pub(super) fn all(&self) -> impl Iterator<Item = &Listed> {
        std::iter::once(&self.main).chain(&self.others)
    }
}

/// Lists the worktrees of the repository `dir` is in, whose common directory is
/// `common`.
pub(super) fn list(
    runner: &Runner,
    dir: &Path,
    common: &Path,
) -> Result<Worktrees, RepositoryError> {
    let step = RepositoryStep::Worktrees;
    let ran = runner
        .run(step, dir, &["worktree", "list", "--porcelain", "-z"])?
        .success(step)?;
    let (main, others) =
        parse(ran.stdout_text(step)?).map_err(|reason| unexpected(step, reason))?;
    let admins = admin_dirs(common);
    let others = others
        .iter()
        .map(|path| Listed {
            id: id_of(path),
            journal: admin_of(path, admins.as_deref()).map(|admin| admin.join("logs").join("HEAD")),
        })
        .collect();
    Ok(Worktrees {
        main: Listed {
            id: id_of(&main),
            journal: Some(common.join("logs").join("HEAD")),
        },
        others,
    })
}

/// The paths of the worktrees in the output of `git worktree list --porcelain -z`,
/// the main worktree and then the others: records of attributes, each ended by a
/// NUL, and a record by one more. A worktree whose directory is gone and that git
/// would prune is not one that is there, so it is left out. A listing with no
/// worktree is not understood: there is always the main one.
fn parse(text: &str) -> Result<(String, Vec<String>), &'static str> {
    let mut paths = Vec::new();
    for record in text.split("\0\0").filter(|record| !record.is_empty()) {
        let mut attributes = record.split('\0');
        let path = attributes
            .next()
            .and_then(|first| first.strip_prefix("worktree "))
            .ok_or("git listed a worktree without its path")?;
        let prunable = attributes
            .any(|attribute| attribute == "prunable" || attribute.starts_with("prunable "));
        if prunable && !paths.is_empty() {
            continue;
        }
        paths.push(path.to_owned());
    }
    let mut paths = paths.into_iter();
    let main = paths.next().ok_or("git listed no worktree")?;
    Ok((main, paths.collect()))
}

/// The id of the journal of the worktree listed at `path`.
fn id_of(path: &str) -> JournalId {
    let digest: [u8; 32] = Sha256::digest(path.as_bytes()).into();
    JournalId::from_sha256(&digest)
}

/// The directories git keeps for the other worktrees, each with what its `gitdir`
/// file holds; none when they could not be read.
fn admin_dirs(common: &Path) -> Option<Vec<(PathBuf, String)>> {
    let entries = match fs::read_dir(common.join("worktrees")) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Some(Vec::new()),
        Err(_) => return None,
    };
    gitdirs_of(entries.map(|entry| {
        entry.map(|entry| {
            let admin = entry.path();
            let content = fs::read_to_string(admin.join("gitdir"));
            (admin, content)
        })
    }))
}

/// The directories with the content of their `gitdir` file, from what reading
/// them gave. A file that is not there names no worktree and is left out. Any
/// other failure of a read makes the whole list not to be trusted, since the
/// directory that could not be read may be the second to name a path: none.
fn gitdirs_of(
    read: impl IntoIterator<Item = io::Result<(PathBuf, io::Result<String>)>>,
) -> Option<Vec<(PathBuf, String)>> {
    let mut admins = Vec::new();
    for entry in read {
        let Ok((admin, content)) = entry else {
            return None;
        };
        match content {
            Ok(content) => admins.push((admin, content)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(_) => return None,
        }
    }
    Some(admins)
}

/// The directory git keeps for the worktree at `path`: the one whose `gitdir`
/// file names `<path>/.git`. A relative name is read from the directory it is in.
/// None when no directory or more than one says so, or when they were not read.
fn admin_of(path: &str, admins: Option<&[(PathBuf, String)]>) -> Option<PathBuf> {
    let wanted = normalized(Path::new(path));
    let mut found = admins?.iter().filter_map(|(admin, content)| {
        let named = normalized(&admin.join(content.trim_end_matches(['\n', '\r'])));
        (named.parent() == Some(wanted.as_path())).then_some(admin)
    });
    let first = found.next()?;
    if found.next().is_some() {
        return None;
    }
    Some(first.clone())
}

/// `path` with `.` and `..` resolved by its words alone.
fn normalized(path: &Path) -> PathBuf {
    let mut resolved = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                resolved.pop();
            }
            other => resolved.push(other.as_os_str()),
        }
    }
    resolved
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_worktrees_are_the_first_attribute_of_each_record_with_the_main_one_first() {
        let main = "worktree /work/r\0HEAD 1111111111111111111111111111111111111111\0branch refs/heads/main\0\0";
        let linked =
            "worktree /work/r-wt\0HEAD 2222222222222222222222222222222222222222\0detached\0\0";
        assert_eq!(
            parse(&format!("{main}{linked}")),
            Ok(("/work/r".to_owned(), vec!["/work/r-wt".to_owned()]))
        );
    }

    #[test]
    fn a_worktree_that_would_be_pruned_is_left_out_and_the_other_forms_are_kept() {
        let text = [
            "worktree /work/bare.git\0bare\0\0",
            "worktree /work/gone\0HEAD 1111111111111111111111111111111111111111\0branch refs/heads/gone\0prunable gitdir file points to non-existent location\0\0",
            "worktree /work/locked\0HEAD 1111111111111111111111111111111111111111\0detached\0locked held for a while\0\0",
            "worktree /work/plain\0HEAD 1111111111111111111111111111111111111111\0branch refs/heads/plain\0\0",
        ]
        .concat();
        assert_eq!(
            parse(&text),
            Ok((
                "/work/bare.git".to_owned(),
                vec!["/work/locked".to_owned(), "/work/plain".to_owned()]
            ))
        );
    }

    #[test]
    fn a_listing_with_no_worktree_or_one_that_does_not_begin_with_a_path_is_not_understood() {
        assert!(parse("HEAD 1111111111111111111111111111111111111111\0\0").is_err());
        assert_eq!(parse(""), Err("git listed no worktree"));
    }

    #[test]
    fn a_gitdir_that_could_not_be_read_makes_the_list_not_to_be_trusted() {
        let admin = |name: &str| PathBuf::from(format!("/work/r/.git/worktrees/{name}"));
        let kind = |kind| Err(io::Error::from(kind));
        assert_eq!(
            gitdirs_of([
                Ok((admin("a"), Ok("/work/a/.git\n".to_owned()))),
                // Not made yet: it names no worktree.
                Ok((admin("b"), kind(io::ErrorKind::NotFound))),
            ]),
            Some(vec![(admin("a"), "/work/a/.git\n".to_owned())])
        );
        // The one that could not be read may be the second to name `/work/a`.
        assert_eq!(
            gitdirs_of([
                Ok((admin("a"), Ok("/work/a/.git\n".to_owned()))),
                Ok((admin("b"), kind(io::ErrorKind::PermissionDenied))),
            ]),
            None
        );
        assert_eq!(
            gitdirs_of([Err(io::Error::from(io::ErrorKind::PermissionDenied))]),
            None
        );
    }

    #[test]
    fn the_directory_of_a_worktree_is_found_by_the_path_its_gitdir_names() {
        let admins = vec![
            (
                PathBuf::from("/work/r/.git/worktrees/a"),
                "/work/a/.git\n".to_owned(),
            ),
            (
                PathBuf::from("/work/r/.git/worktrees/b"),
                "../../../../b/.git\n".to_owned(),
            ),
        ];
        let cases = [
            ("/work/a", Some("/work/r/.git/worktrees/a")),
            ("/work/b", Some("/work/r/.git/worktrees/b")),
            ("/work/c", None),
        ];
        for (path, expected) in cases {
            assert_eq!(
                admin_of(path, Some(&admins)),
                expected.map(PathBuf::from),
                "{path}"
            );
        }
    }

    #[test]
    fn two_directories_that_name_one_path_or_none_that_could_be_read_find_none() {
        let twice = vec![
            (
                PathBuf::from("/work/r/.git/worktrees/a"),
                "/work/a/.git\n".to_owned(),
            ),
            (
                PathBuf::from("/work/r/.git/worktrees/a2"),
                "/work/a/.git\n".to_owned(),
            ),
        ];
        assert_eq!(admin_of("/work/a", Some(&twice)), None);
        assert_eq!(admin_of("/work/a", None), None);
    }

    #[test]
    fn the_id_of_a_journal_is_the_sha256_of_the_path() {
        // SHA-256 of the 7 bytes `/work/r`.
        let expected: [u8; 32] = Sha256::digest(b"/work/r").into();
        assert_eq!(id_of("/work/r"), JournalId::from_sha256(&expected));
        assert_ne!(id_of("/work/r"), id_of("/work/s"));
    }
}
