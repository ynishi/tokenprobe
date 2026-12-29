//! The file that says which directory is which repository, for `import --repos`.
//!
//! ```text
//! [{"repo": "acme/demo", "path": "/work/demo"}, ..]    any other member is passed over
//! ```
//!
//! The paths are compared with those of the records and are kept nowhere.

use std::path::Path;

use serde::Deserialize;
use tokenprobe_core::domain::tag::Tag;
use tokenprobe_core::domain::words::RepoName;

use crate::reader::repos::{Dir, Repos};

#[derive(Deserialize)]
struct RepoDto {
    repo: String,
    path: String,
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
    Relative(String),
    /// One directory is one repository.
    #[error("{0} and {1} have the same path")]
    Twice(String, String),
}

/// The repositories of the file.
pub fn read(file: &Path) -> Result<Repos, BadRepos> {
    of_text(&std::fs::read_to_string(file)?)
}

fn of_text(text: &str) -> Result<Repos, BadRepos> {
    let mut all: Vec<(Dir, String)> = Vec::new();
    let read: Vec<RepoDto> = serde_json::from_str(text).map_err(|why| BadRepos::Form {
        line: why.line(),
        column: why.column(),
    })?;
    for (number, RepoDto { repo, path }) in (1..).zip(read) {
        let is_word = RepoName::new(&repo).is_ok() && Tag::new(&format!("repo:{repo}")).is_ok();
        if !is_word || Dir::absolute(&repo).is_some() {
            return Err(BadRepos::Name(number));
        }
        let Some(dir) = Dir::absolute(&path) else {
            return Err(BadRepos::Relative(repo));
        };
        if let Some((_, other)) = all.iter().find(|one| one.0 == dir) {
            return Err(BadRepos::Twice(other.clone(), repo));
        }
        all.push((dir, repo));
    }
    Ok(Repos::new(all))
}

#[cfg(test)]
mod tests {
    use super::*;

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
