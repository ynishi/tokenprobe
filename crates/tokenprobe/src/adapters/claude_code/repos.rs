//! Which directory is which repository, as the user says it: the file for `import --repos` or the
//! settings of the user, the checking of it and the asking of it.
//!
//! ```text
//! [{"repo": "acme/demo", "path": "/work/demo"}, ..]    any other member is passed over
//! the same from the settings ─┐
//! the file ───────────────────┴─> of ─> Repos
//! a directory ─> the deepest one named that holds it ─> the name of its repository
//! ```
//!
//! The paths are compared with those of the records and are kept nowhere: the name of the repository
//! alone is handed on.

use std::path::Path;

use serde::Deserialize;
use tokenprobe_core::domain::tag::Tag;
use tokenprobe_core::domain::words::RepoName;

/// An absolute directory, its parts in order: `.` and `..` are taken out by the letters alone, and
/// no file system is asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dir(Vec<String>);

/// What stands between the parts of a path.
pub(crate) fn is_separator(c: char) -> bool {
    matches!(c, '/' | '\\')
}

impl Dir {
    /// The directory of an absolute path; `None` for any other text.
    pub fn absolute(path: &str) -> Option<Dir> {
        let has_drive = |path: &str| {
            let mut letters = path.chars();
            letters.next().is_some_and(|c| c.is_ascii_alphabetic())
                && letters.next() == Some(':')
                && letters.next().is_some_and(is_separator)
        };
        (path.starts_with(is_separator) || has_drive(path)).then(|| Dir(Vec::new()).join(path))
    }

    /// The directory a relative path leads to from this one.
    #[must_use]
    pub fn join(&self, path: &str) -> Dir {
        let mut parts = self.0.clone();
        for part in path.split(is_separator) {
            match part {
                "" | "." => {}
                ".." => {
                    parts.pop();
                }
                part => parts.push(part.to_owned()),
            }
        }
        Dir(parts)
    }
}

/// The repositories the user named, by their directories. With none, no name is told.
#[derive(Debug, Clone, Default)]
pub struct Repos(Vec<(Dir, RepoName)>);

impl Repos {
    /// These, each a directory and the name of the repository in it.
    pub fn new(all: Vec<(Dir, RepoName)>) -> Repos {
        Repos(all)
    }

    /// The name of the repository that holds `dir`: that of the deepest directory it is in.
    pub fn holding(&self, dir: &Dir) -> Option<&RepoName> {
        let holding = self.0.iter().filter(|(held, _)| dir.0.starts_with(&held.0));
        holding
            .max_by_key(|(held, _)| held.0.len())
            .map(|(_, name)| name)
    }
}

/// One directory and the name of the repository in it, as the user writes them: not checked yet.
#[derive(Debug, Deserialize)]
pub struct Named {
    repo: String,
    path: String,
}

impl Named {
    /// This name for this path.
    pub fn new(repo: String, path: String) -> Named {
        Named { repo, path }
    }
}

/// Why the file is not used.
#[derive(Debug, thiserror::Error)]
pub enum BadRepos {
    /// It cannot be opened.
    #[error("the file of the repositories cannot be read: {0}")]
    Io(#[from] std::io::Error),
    /// It is not of the form. What it holds is not quoted: it can be a path.
    #[error(
        "the file of the repositories is not a list of `repo` and `path`, at line {line}, column {column}"
    )]
    Form {
        /// The line.
        line: usize,
        /// The column.
        column: usize,
    },
    /// A name would stand on no row, or is a path, which no row holds. It is not quoted.
    #[error(
        "the name of repository {0} of the file cannot be one: it is a path or cannot stand in a tag"
    )]
    Name(usize),
    /// A directory has to be the same wherever the command is run.
    #[error("the path of {0} is not absolute")]
    Relative(RepoName),
    /// One directory is one repository.
    #[error("{0} and {1} have the same path")]
    Twice(RepoName, RepoName),
}

/// The repositories of the file.
pub fn read(file: &Path) -> Result<Repos, BadRepos> {
    of_text(&std::fs::read_to_string(file)?)
}

fn of_text(text: &str) -> Result<Repos, BadRepos> {
    of(serde_json::from_str(text).map_err(|why| BadRepos::Form {
        line: why.line(),
        column: why.column(),
    })?)
}

/// The repositories of these, wherever the user wrote them: each name and path is checked.
pub fn of(named: Vec<Named>) -> Result<Repos, BadRepos> {
    let mut all: Vec<(Dir, RepoName)> = Vec::new();
    for (number, Named { repo, path }) in (1..).zip(named) {
        let stands_in_a_tag = Tag::new(&format!("repo:{repo}")).is_ok();
        let name = match RepoName::new(&repo) {
            Ok(name) if stands_in_a_tag && Dir::absolute(&repo).is_none() => name,
            Ok(_) | Err(_) => return Err(BadRepos::Name(number)),
        };
        let Some(dir) = Dir::absolute(&path) else {
            return Err(BadRepos::Relative(name));
        };
        if let Some((_, other)) = all.iter().find(|one| one.0 == dir) {
            return Err(BadRepos::Twice(other.clone(), name));
        }
        all.push((dir, name));
    }
    Ok(Repos::new(all))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_deepest_directory_named_that_holds_a_path_counts() {
        let named = |dir: &str, name: &str| {
            (
                Dir::absolute(dir).expect("a path"),
                RepoName::new(name).expect("a name"),
            )
        };
        let repos = Repos::new(vec![
            named("/srv/demo", "acme/demo"),
            named("/srv/demo/deps/lib/", "acme/lib"),
            named("C:\\work\\api", "acme/api"),
        ]);
        for (path, name) in [
            ("/srv/demo", Some("acme/demo")),
            ("/srv/demo/src/a.rs", Some("acme/demo")),
            ("/srv/demo/deps/lib/a.rs", Some("acme/lib")),
            ("/srv/demo/deps/lib/../a.rs", Some("acme/demo")),
            ("/srv/./other/..//demo/a.rs", Some("acme/demo")),
            ("/srv/demolition/a.rs", None),
            ("/srv", None),
            ("C:\\work\\api\\src", Some("acme/api")),
            ("C:/work/api", Some("acme/api")),
        ] {
            let dir = Dir::absolute(path).expect("an absolute path");
            assert_eq!(repos.holding(&dir).map(RepoName::as_str), name, "{path}");
        }
        for path in ["srv/demo", "", "~me/demo", "$HOME/demo", "x:"] {
            assert_eq!(Dir::absolute(path), None, "{path}");
        }
    }

    #[test]
    fn a_file_that_would_name_a_repository_wrongly_is_refused() {
        let one = |repo: &str, path: &str| format!(r#"{{"repo":"{repo}","path":"{path}","x":1}}"#);
        let of = |all: &[String]| of_text(&format!("[{}]", all.join(",")));
        assert!(of(&[one("acme/demo", "/a"), one("acme/api", "/a/b")]).is_ok());
        for (all, why) in [
            (vec![one("", "/a")], "the name of repository 1 "),
            (vec![one("a, b", "/a")], "the name of repository 1 "),
            (
                vec![one("acme/api", "/b"), one("/a", "acme/demo")],
                "the name of repository 2 ",
            ),
            (vec![one("acme/demo", "a")], "is not absolute"),
            (
                vec![one("acme/demo", "/a"), one("acme/api", "/a/")],
                "the same path",
            ),
        ] {
            let refused = of(&all).expect_err(why).to_string();
            assert!(refused.contains(why), "{refused}");
        }
        for text in ["{}", r#"["/srv/secret"]"#] {
            let refused = of_text(text).expect_err("another form").to_string();
            assert!(
                refused.contains("at line 1") && !refused.contains("secret"),
                "{refused}"
            );
        }
    }
}
