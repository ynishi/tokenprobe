//! Which directory is which repository, as the user says it. No path goes further than the reader:
//! the name of the repository alone is handed on.

/// An absolute directory, its parts in order: `.` and `..` are taken out by the letters alone, and
/// no file system is asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dir(Vec<String>);

/// What stands between the parts of a path.
pub fn is_separator(c: char) -> bool {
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
pub struct Repos(Vec<(Dir, String)>);

impl Repos {
    /// These, each a directory and the name of the repository in it.
    pub fn new(all: Vec<(Dir, String)>) -> Repos {
        Repos(all)
    }

    /// The name of the repository that holds `dir`: that of the deepest directory it is in.
    pub fn holding(&self, dir: &Dir) -> Option<&str> {
        let holds = |repo: &&(Dir, String)| dir.0.starts_with(&repo.0.0);
        let deepest = self
            .0
            .iter()
            .filter(holds)
            .max_by_key(|repo| repo.0.0.len())?;
        Some(&deepest.1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_deepest_directory_named_that_holds_a_path_counts() {
        let named = |dir: &str, name: &str| (Dir::absolute(dir).expect("a path"), name.to_owned());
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
            assert_eq!(repos.holding(&dir), name, "{path}");
        }
        for path in ["srv/demo", "", "~/demo", "$HOME/demo", "x:"] {
            assert_eq!(Dir::absolute(path), None, "{path}");
        }
    }
}
