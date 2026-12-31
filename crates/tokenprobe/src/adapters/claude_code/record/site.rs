//! Where Claude Code says a response was received and what its tool calls worked on: the one place
//! the members it says these in are written.
//!
//! ```text
//! a response line ──> gitBranch ──> the branch; none when it is `HEAD`, which is no branch
//!                 ──> cwd ────────> the name after the last `worktrees` in it, with a dot before it or not
//!                             └───> the repository whose directory holds it
//! a tool call ──────> input ──────> file_path, path, notebook_path, command ──> places: names of
//!                                   worktrees, each with its repository, and repositories alone
//! ```
//!
//! The directory of a hook that is sent to `listen` gives its names by the same two rules, of the
//! worktree and of the repository ([`crate::adapters::claude_code::stand`]).
//!
//! Of a directory and of an input the names of worktrees and the names the user gave the
//! repositories alone are handed on, and no path and no command goes further than this module. A
//! session that works outside such a directory gives no name of a worktree. A
//! member of a line that is there and is no text says nothing, and is counted; one of an input that
//! is no text says nothing. A name that is no word of the core is left out, and counted.
//!
//! In an input, a worktree is named by what follows a directory named `worktrees` with a dot before
//! it, or one with no dot inside the directory the client makes worktrees in itself:
//!
//! - The name stands as a whole and is made of letters, digits, `.`, `_` and `-`; `.` and `..` are
//!   none. So a variable or a pattern of a command is no name. In a member that is a path, nothing
//!   but the end or a separator stands after it; in a command, what ends a path there does too, but
//!   for a space that a backslash makes part of the name.
//! - One that the path leaves again by `..` is none.
//! - Of a path that has two levels of them, the last that gives a name counts.
//! - Every path of a command is read, those in quoted text too. The body of a here-document is not,
//!   and a `<<` in quoted text is taken for the start of one.
//!
//! A repository is told of a path by the directories the user named: of a path in a worktree by the
//! directory of the worktree, of any other by the whole of it. A relative path is read from the
//! directory of the line, and in a command from where the command stands:
//!
//! - A `cd` that begins a command moves those after it, to the end of the `( )` it stands in. Where
//!   it goes is a path that was worked on.
//! - `-C <directory>` moves its own command alone, and is one too.
//! - After a `cd` to a place that is not written out (`~`, a variable, `-`), or behind a word that is
//!   not read (`pushd`), a relative path is of no repository that is known.
//! - Any other relative word tells of a repository only when it names a worktree, since any word of
//!   a command can be a relative path.

use std::collections::{BTreeSet, VecDeque};

use serde::Deserialize;
use tokenprobe_core::domain::call::{Site, WorkPlace};
use tokenprobe_core::domain::words::{BranchName, RepoName, WorktreeName};

use crate::adapters::claude_code::facts::count;
use crate::adapters::claude_code::json::{Member, unbuffered};
use crate::adapters::claude_code::repos::{Dir, Repos, is_separator};

/// The word the directories that hold worktrees have in their names.
const WORKTREES: &str = "worktrees";
/// The directories worktrees are kept in: the one Claude Code makes them in, and the hidden one
/// that is a habit.
const HOLD_WORKTREES: [&str; 2] = [WORKTREES, ".worktrees"];
/// What opens and closes a quoted text of a command.
const QUOTES: [char; 3] = ['"', '\'', '`'];

/// Of the input of a tool call, the members that say a place, and no other.
#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct PlaceInput {
    #[serde(deserialize_with = "unbuffered")]
    file_path: Member<String>,
    #[serde(deserialize_with = "unbuffered")]
    path: Member<String>,
    #[serde(deserialize_with = "unbuffered")]
    notebook_path: Member<String>,
    #[serde(deserialize_with = "unbuffered")]
    command: Member<String>,
}

/// A place by its names, as a path gives them.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
enum NamedPlace {
    /// A worktree, and the repository it is one of, when that is told.
    Worktree {
        name: String,
        repo: Option<RepoName>,
    },
    /// A repository, and no worktree of it.
    Repo(RepoName),
}

impl PlaceInput {
    /// The places these members name, each once. The tool call was asked for in `cwd`. A name of a
    /// worktree that is no word is left out, and counted in `unused`.
    pub(super) fn places(
        &self,
        repos: &Repos,
        cwd: &Member<String>,
        unused: &mut u64,
    ) -> BTreeSet<WorkPlace> {
        let named = self.named(repos, cwd).into_iter();
        let place = |named| match named {
            NamedPlace::Repo(repo) => Some(WorkPlace::Repo(repo)),
            NamedPlace::Worktree { name, repo } => {
                let worktree = WorktreeName::new(&name).ok();
                if worktree.is_none() {
                    count(unused);
                }
                WorkPlace::of(repo, worktree)
            }
        };
        named.filter_map(place).collect()
    }

    fn named(&self, repos: &Repos, cwd: &Member<String>) -> BTreeSet<NamedPlace> {
        let cwd = cwd.value().and_then(|cwd| Dir::absolute(cwd));
        let mut places = BTreeSet::new();
        for member in [&self.file_path, &self.path, &self.notebook_path] {
            if let Member::Is(path) = member {
                let whole = Stretch {
                    path,
                    from: 0,
                    to: path.len(),
                    stands_in: cwd.clone(),
                    is_a_path: true,
                };
                places_in(path, Text::Path, &[whole], repos, &mut places);
            }
        }
        if let Member::Is(command) = &self.command {
            let read = outside_here_documents(command);
            places_in(
                &read,
                Text::Command,
                &paths_of(&read, cwd),
                repos,
                &mut places,
            );
        }
        places
    }
}

/// A stretch of a text that can be a path, and the directory a relative one is read from.
struct Stretch<'a> {
    path: &'a str,
    /// Where it begins in the text.
    from: usize,
    /// Where it ends.
    to: usize,
    /// None when that is not known.
    stands_in: Option<Dir>,
    /// Whether it is a path for sure, and no other word: a relative one tells of a repository then.
    is_a_path: bool,
}

impl Stretch<'_> {
    /// The directory `path` of this stretch leads to; none when a relative one begins with what is
    /// not written out, or stands where it is not known.
    fn dir_of(&self, path: &str) -> Option<Dir> {
        Dir::absolute(path).or_else(|| {
            let is_written_out = !path.starts_with(['~', '$', '-']);
            is_written_out.then(|| Some(self.stands_in.as_ref()?.join(path)))?
        })
    }

    /// Whether this place of the text is in it.
    fn holds(&self, at: usize) -> bool {
        (self.from..self.to).contains(&at)
    }
}

/// How a command moves, as far as it is read.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Moves {
    /// The next word is where a `cd` goes.
    Cd,
    /// The next word is the directory of a `-C`.
    Within,
    No,
}

/// The stretches of a command that can be paths, each with where it stands.
fn paths_of(command: &str, cwd: Option<Dir>) -> Vec<Stretch<'_>> {
    // Where the commands stand, and where they stood before each `(` that is open.
    let mut stands_in = cwd;
    let mut around: Vec<Option<Dir>> = Vec::new();
    // Where this one command stands, when a `-C` says it.
    let mut within: Option<Option<Dir>> = None;
    let mut moves = Moves::No;
    let mut is_first = true;
    let mut from = 0;
    let mut found = Vec::new();
    let is_drive = |at: usize, from: usize| {
        let after = command.get(at + 1..).unwrap_or_default();
        command.get(from..at).is_some_and(|word| {
            word.len() == 1 && word.starts_with(|c: char| c.is_ascii_alphabetic())
        }) && after.starts_with(is_separator)
    };
    let ends = command
        .char_indices()
        .filter(|(_, c)| Text::Command.ends_a_path(*c));
    let ends = ends.map(|(at, c)| (at, at + c.len_utf8(), Some(c)));
    for (to, next, c) in ends.chain([(command.len(), command.len(), None)]) {
        if c == Some(':') && is_drive(to, from) {
            continue;
        }
        let word = command.get(from..to).unwrap_or_default();
        from = next;
        // The value of an option or of a variable.
        let value = word.rsplit_once('=').map(|(_, value)| value);
        let path = value.unwrap_or(word);
        // A space that is part of a name: the last part is not whole.
        let path = match (path.strip_suffix('\\'), c) {
            (Some(cut), Some(c)) if c.is_whitespace() => {
                cut.rfind(is_separator).map_or("", |at| &cut[..=at])
            }
            _ => path,
        };
        if !word.is_empty() {
            let mut stretch = Stretch {
                path,
                from: to - word.len(),
                to,
                stands_in: within.clone().unwrap_or_else(|| stands_in.clone()),
                is_a_path: false,
            };
            let is_option = word.starts_with('-') && word != "-";
            moves = match moves {
                Moves::Cd if is_option => Moves::Cd,
                Moves::Cd => {
                    stands_in = stretch.dir_of(path);
                    stretch.is_a_path = true;
                    Moves::No
                }
                Moves::Within => {
                    within = Some(stretch.dir_of(path));
                    stretch.is_a_path = true;
                    Moves::No
                }
                Moves::No if is_first && word == "cd" => Moves::Cd,
                Moves::No if is_first && matches!(word, "pushd" | "popd") => {
                    stands_in = None;
                    Moves::No
                }
                Moves::No if word == "-C" => Moves::Within,
                Moves::No => Moves::No,
            };
            // `NAME=value` before a command is none of its words.
            is_first = is_first && value.is_some() && !is_option;
            found.push(stretch);
        }
        if c.is_none_or(|c| matches!(c, ';' | '&' | '|' | '(' | ')' | '\n')) {
            // A `cd` that names nothing goes home.
            if moves == Moves::Cd {
                stands_in = None;
            }
            (moves, within, is_first) = (Moves::No, None, true);
        }
        match c {
            Some('(') => around.push(stands_in.clone()),
            Some(')') => stands_in = around.pop().unwrap_or(None),
            _ => {}
        }
    }
    found
}

/// Adds the places the paths of `text` tell of: of each the worktree it is in with the repository
/// that holds this, else the repository that holds the path.
fn places_in(
    text: &str,
    kind: Text,
    paths: &[Stretch<'_>],
    repos: &Repos,
    places: &mut BTreeSet<NamedPlace>,
) {
    let names = names_in(text, kind);
    for found in &names {
        let holds = paths.iter().find(|path| path.holds(found.at));
        let repo = holds.and_then(|path| {
            // The path begins after the name of an option or of a variable.
            let word = text.get(path.from..path.to)?;
            let begins = path.from + word.find(path.path)?;
            let worktree = path.dir_of(text.get(begins..found.end)?)?;
            repos.holding(&worktree)
        });
        places.insert(NamedPlace::Worktree {
            name: found.name.to_owned(),
            repo: repo.cloned(),
        });
    }
    for path in paths {
        if names.iter().any(|found| path.holds(found.at)) {
            continue;
        }
        let dir = if path.is_a_path {
            path.dir_of(path.path)
        } else {
            Dir::absolute(path.path)
        };
        if let Some(repo) = dir.as_ref().and_then(|dir| repos.holding(dir)) {
            places.insert(NamedPlace::Repo(repo.clone()));
        }
    }
}

/// What a text is, which says where a path in it begins and ends.
#[derive(Clone, Copy)]
enum Text {
    /// One path, the whole of it.
    Path,
    /// A command of a shell, which can hold several.
    Command,
}

impl Text {
    /// Whether a path ends before this character.
    fn ends_a_path(self, c: char) -> bool {
        match self {
            Text::Path => false,
            Text::Command => {
                c.is_whitespace()
                    || QUOTES.contains(&c)
                    || matches!(c, ';' | '&' | '|' | '(' | ')' | '<' | '>' | ':' | ',')
            }
        }
    }

    /// Whether the directory that holds worktrees can stand after `before`.
    fn begins_after(self, before: &str) -> bool {
        before.chars().next_back().is_none_or(|c| {
            is_separator(c)
                || match self {
                    Text::Path => false,
                    Text::Command => {
                        c.is_whitespace()
                            || QUOTES.contains(&c)
                            || matches!(c, '=' | '(' | '<' | '>')
                    }
                }
        })
    }

    /// Whether the name of a worktree is whole when `rest` stands after it.
    fn is_whole_before(self, rest: &str) -> bool {
        let mut after = rest.chars();
        match (after.next(), after.next()) {
            (None, _) => true,
            // A space that is part of the name.
            (Some('\\'), Some(c)) if matches!(self, Text::Command) => !c.is_whitespace(),
            // A `(` right after a name begins no other word of a command, so the name is not whole.
            (Some(c), _) => is_separator(c) || (c != '(' && self.ends_a_path(c)),
        }
    }

    /// Whether the path that goes on with `rest` goes up again out of the directory before it.
    fn leaves(self, rest: &str) -> bool {
        let path = rest.split(|c| self.ends_a_path(c)).next().unwrap_or(rest);
        let mut below: usize = 0;
        for part in path.split(is_separator) {
            match (part, below.checked_sub(1)) {
                ("" | ".", _) => {}
                ("..", None) => return true,
                ("..", Some(above)) => below = above,
                _ => below += 1,
            }
        }
        false
    }
}

/// The name of a worktree, where the directory that holds it is named, and where the name ends.
struct FoundName<'a> {
    name: &'a str,
    at: usize,
    end: usize,
}

/// The names of the worktrees the paths of `text` are in. Of the levels of one path the last that
/// gives a name counts.
fn names_in(text: &str, kind: Text) -> Vec<FoundName<'_>> {
    let mut names = Vec::new();
    // The last name found: a deeper level of the same path takes its place.
    let mut last: Option<FoundName<'_>> = None;
    for (at, _) in text.match_indices(WORKTREES) {
        let (before, from) = text.split_at(at);
        let Some((name, rest)) = name_at(before, from, kind) else {
            continue;
        };
        let end = text.len() - rest.len();
        // Nothing lies between two levels when the earlier name is itself such a directory.
        if let Some(earlier) = last.replace(FoundName { name, at, end })
            && text
                .get(earlier.end..at)
                .is_some_and(|between| between.contains(|c| kind.ends_a_path(c)))
        {
            names.push(earlier);
        }
    }
    names.extend(last);
    names
}

/// The name of the worktree where the word `worktrees` stands between `before` and `from`, and
/// what follows the name.
fn name_at<'a>(before: &str, from: &'a str, kind: Text) -> Option<(&'a str, &'a str)> {
    let outer = before
        .strip_suffix(".claude/")
        .or_else(|| before.strip_suffix(".claude\\"))
        .or_else(|| before.strip_suffix('.'))?;
    if !kind.begins_after(outer) {
        return None;
    }
    let after = from.strip_prefix(WORKTREES)?.strip_prefix(is_separator)?;
    let in_a_name = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-');
    let end = after.find(|c| !in_a_name(c)).unwrap_or(after.len());
    let (name, rest) = after.split_at(end);
    let is_name = !matches!(name, "" | "." | "..");
    (is_name && kind.is_whole_before(rest) && !kind.leaves(rest)).then_some((name, rest))
}

/// The end of a here-document: the line that is its word.
struct HereEnd {
    word: String,
    /// Whether tabs before the word are taken off the line.
    tabs: bool,
}

/// The lines of a command that are no body of a here-document. A body that is not ended takes all
/// that follows.
fn outside_here_documents(command: &str) -> String {
    let mut kept = String::new();
    let mut open: VecDeque<HereEnd> = VecDeque::new();
    for line in command.lines() {
        match open.front() {
            Some(end) => {
                let said = if end.tabs {
                    line.trim_start_matches('\t')
                } else {
                    line
                };
                if said == end.word {
                    open.pop_front();
                }
            }
            None => {
                kept.push_str(line);
                kept.push('\n');
                open.extend(here_ends(line));
            }
        }
    }
    kept
}

/// The here-documents a line opens, in order. A shift of an arithmetic is taken as one: less is
/// read then, never more.
fn here_ends(line: &str) -> Vec<HereEnd> {
    let mut ends = Vec::new();
    let mut rest = line;
    while let Some((_, after)) = rest.split_once("<<") {
        if after.starts_with('<') {
            // A here-string: its text stands on the line.
            rest = after.trim_start_matches('<');
            continue;
        }
        let (tabs, word) = match after.strip_prefix('-') {
            Some(word) => (true, word),
            None => (false, after),
        };
        if let Some(word) = word_of(word.trim_start_matches([' ', '\t'])) {
            ends.push(HereEnd { word, tabs });
        }
        rest = after;
    }
    ends
}

/// The word `text` begins with, as a shell reads it: quotes and backslashes taken off. An empty
/// one is a word when it is written in quotes, and none when nothing is there.
fn word_of(text: &str) -> Option<String> {
    let mut word = String::new();
    let mut quoted = false;
    let mut quote = None;
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match quote {
            Some(open) if c == open => {
                quote = None;
                quoted = true;
            }
            Some(_) => word.push(c),
            None if c == '\'' || c == '"' => quote = Some(c),
            None if c == '\\' => word.extend(chars.next()),
            None if c.is_whitespace() || ";&|()<>`".contains(c) => break,
            None => word.push(c),
        }
    }
    (quoted || !word.is_empty()).then_some(word)
}

/// Where the branch and the directory of a line say it was received. What of them is there and
/// cannot be used is left out, and counted in `unused`.
pub(super) fn site_of(
    git_branch: &Member<String>,
    cwd: &Member<String>,
    repos: &Repos,
    unused: &mut u64,
) -> Site {
    for member in [git_branch, cwd] {
        if *member == Member::Wrong {
            count(unused);
        }
    }
    let branch = branch_of(git_branch).map(BranchName::new);
    let worktree = worktree_of(cwd).map(WorktreeName::new);
    if matches!(branch, Some(Err(_))) {
        count(unused);
    }
    if matches!(worktree, Some(Err(_))) {
        count(unused);
    }
    Site {
        branch: branch.and_then(Result::ok),
        worktree: worktree.and_then(Result::ok),
        repo: cwd.value().and_then(|cwd| repo_of(cwd, repos)).cloned(),
    }
}

/// The branch a line names.
fn branch_of(git_branch: &Member<String>) -> Option<&str> {
    let branch = git_branch.value()?;
    (!branch.is_empty() && branch != "HEAD").then_some(branch)
}

/// The repository a directory is in: that of the worktree, when it is in one.
pub(in crate::adapters::claude_code) fn repo_of<'a>(
    cwd: &str,
    repos: &'a Repos,
) -> Option<&'a RepoName> {
    let dir = match worktree_in(cwd) {
        Some((_, end)) => cwd.get(..end)?,
        None => cwd,
    };
    repos.holding(&Dir::absolute(dir)?)
}

/// The name of the worktree the directory of a line is in.
fn worktree_of(cwd: &Member<String>) -> Option<&str> {
    worktree_in(cwd.value()?).map(|(name, _)| name)
}

/// The name of the innermost worktree a directory is in, and where the name ends.
pub(in crate::adapters::claude_code) fn worktree_in(cwd: &str) -> Option<(&str, usize)> {
    let mut last = None;
    let mut before = "";
    let mut from = 0;
    for part in cwd.split(is_separator) {
        let end = from + part.len();
        if HOLD_WORKTREES.contains(&before) && !part.is_empty() {
            last = Some((part, end));
        }
        before = part;
        from = end + 1;
    }
    last
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn is(text: &str) -> Member<String> {
        Member::Is(text.to_owned())
    }

    fn named(dir: &str, name: &str) -> (Dir, RepoName) {
        (
            Dir::absolute(dir).expect("a path"),
            RepoName::new(name).expect("a name"),
        )
    }

    #[test]
    fn the_name_of_the_worktree_is_all_that_is_read_of_a_directory() {
        for cwd in [
            "/work/demo/.worktrees/login",
            "/work/demo/.worktrees/login/crates/x",
            "/work/demo/.claude/worktrees/login/src",
            "C:\\work\\demo\\.worktrees\\login\\src",
            "/work/.worktrees/other/.worktrees/login",
        ] {
            assert_eq!(worktree_of(&is(cwd)), Some("login"), "{cwd}");
        }
        for cwd in [
            "/work/demo",
            "/work/demo/.worktrees",
            "/work/demo/.worktrees/",
            "",
        ] {
            assert_eq!(worktree_of(&is(cwd)), None, "{cwd}");
        }
    }

    #[test]
    fn what_a_line_says_in_a_form_that_cannot_be_used_is_left_out_and_counted() {
        let of = |branch: Member<String>, cwd: Member<String>| {
            let mut unused = 0;
            let site = site_of(&branch, &cwd, &Repos::default(), &mut unused);
            let branch = site.branch.map(|name| name.to_string());
            (branch, site.worktree.map(|name| name.to_string()), unused)
        };
        let login = || Some("login".to_owned());
        assert_eq!(
            of(is("feat/login"), is("/a/.worktrees/login")),
            (Some("feat/login".to_owned()), login(), 0)
        );
        assert_eq!(
            of(is("a\nb"), is("/a/.worktrees/login")),
            (None, login(), 1)
        );
        let long = format!("/a/.worktrees/{}", "a".repeat(257));
        assert_eq!(of(Member::Missing, is(&long)), (None, None, 1));
        assert_eq!(of(Member::Wrong, Member::Wrong), (None, None, 2));
        // No branch is no branch, and nothing that cannot be used.
        for branch in ["HEAD", ""] {
            assert_eq!(of(is(branch), Member::Missing), (None, None, 0));
        }
    }

    #[test]
    fn a_name_of_a_worktree_that_is_no_word_is_left_out_and_its_repository_kept() {
        let repos = Repos::new(vec![named("/srv/far", "far")]);
        let path = format!("/srv/far/.worktrees/{}/f", "a".repeat(257));
        let input: PlaceInput =
            serde_json::from_str(&json!({ "file_path": path }).to_string()).expect("an input");
        let mut unused = 0;
        let places = input.places(&repos, &Member::Missing, &mut unused);
        let repo = WorkPlace::Repo(RepoName::new("far").expect("a name"));
        assert_eq!((places, unused), (BTreeSet::from([repo]), 1));
    }

    /// The names read of an input, which is written as a record writes it.
    fn read(input: serde_json::Value) -> Vec<String> {
        let input: PlaceInput = serde_json::from_str(&input.to_string()).expect("an input");
        let places = input.named(&Repos::default(), &Member::Missing).into_iter();
        let name = |place| match place {
            NamedPlace::Worktree { name, repo: None } => name,
            other => panic!("no repository is named: {other:?}"),
        };
        places.map(name).collect()
    }

    /// The places read of an input asked for in `/srv/here`: `<repository> <worktree>`, a `-` for
    /// what is not told.
    fn places(input: serde_json::Value) -> Vec<String> {
        let repos = Repos::new(vec![
            named("/srv/here", "here"),
            named("/srv/far", "far"),
            named("/srv/x/.worktrees/own", "own"),
            named("C:\\srv\\api", "api"),
        ]);
        let input: PlaceInput = serde_json::from_str(&input.to_string()).expect("an input");
        let told = |place| match place {
            NamedPlace::Worktree { name, repo } => {
                format!(
                    "{} {name}",
                    repo.map_or_else(|| "-".to_owned(), |repo| repo.to_string())
                )
            }
            NamedPlace::Repo(repo) => format!("{repo} -"),
        };
        let mut told: Vec<String> = input
            .named(&repos, &is("/srv/here/src"))
            .into_iter()
            .map(told)
            .collect();
        told.sort_unstable();
        told
    }

    #[test]
    fn a_path_names_the_repository_that_holds_it() {
        for (path, place) in [
            ("/srv/far/a.rs", vec!["far -"]),
            ("/srv/far/.worktrees/w/a.rs", vec!["far w"]),
            ("/srv/far/.claude/worktrees/w/a.rs", vec!["far w"]),
            ("/srv/far/.worktrees/w/../../a.rs", vec!["far -"]),
            ("/srv/far/../here/a.rs", vec!["here -"]),
            ("/srv/none/a.rs", vec![]),
            ("/srv/none/.worktrees/w/a.rs", vec!["- w"]),
            ("a.rs", vec!["here -"]),
            ("../../far/a.rs", vec!["far -"]),
            ("../.worktrees/w/a.rs", vec!["here w"]),
            ("~me/a.rs", vec![]),
            ("/srv/x/.worktrees/own/a.rs", vec!["own own"]),
            ("C:\\srv\\api\\a.rs", vec!["api -"]),
        ] {
            assert_eq!(places(json!({ "file_path": path })), place, "{path}");
        }
    }

    #[test]
    fn a_relative_path_of_a_command_is_read_from_where_the_command_stands() {
        for (command, named) in [
            ("ls ../.worktrees/w", vec!["here w"]),
            ("cd /srv/far && ls .worktrees/w", vec!["far -", "far w"]),
            ("cd /srv/far\nls .worktrees/w", vec!["far -", "far w"]),
            (
                "cd '/srv/far' && cd src; ls ../.worktrees/w",
                vec!["far -", "far w"],
            ),
            (
                "ls .worktrees/v; cd /srv/far; ls .worktrees/w",
                vec!["far -", "far w", "here v"],
            ),
            (
                "cd /srv/far/.worktrees/w && ls ../../.worktrees/v",
                vec!["far v", "far w"],
            ),
            // Where a `cd` goes is worked on, a relative one too.
            ("cd ../../far && make", vec!["far -"]),
            ("cd .. && ls .worktrees/w", vec!["here -", "here w"]),
            ("cd -P /srv/far; ls .worktrees/w", vec!["far -", "far w"]),
            ("A=b cd /srv/far; ls .worktrees/w", vec!["far -", "far w"]),
            // It holds to the end of the parentheses around it.
            (
                "(cd /srv/far && make); ls ../.worktrees/w",
                vec!["far -", "here w"],
            ),
            (
                "cd /srv/far; (cd /srv/here; make); ls .worktrees/w",
                vec!["far -", "far w", "here -"],
            ),
            (
                "x=$(cd /srv/far; ls); ls ../.worktrees/w",
                vec!["far -", "here w"],
            ),
            // A `-C` moves its own command alone.
            (
                "git -C /srv/far worktree add .worktrees/w",
                vec!["far -", "far w"],
            ),
            (
                "git -C /srv/far pull; ls ../.worktrees/w",
                vec!["far -", "here w"],
            ),
            ("git -C ../../far pull", vec!["far -"]),
            // A word is no `cd` when it does not begin a command.
            (
                "grep cd /srv/far/x; ls ../.worktrees/w",
                vec!["far -", "here w"],
            ),
            ("pushd /srv/far; ls .worktrees/w", vec!["- w", "far -"]),
            // Where it goes is not written out.
            ("cd ~me/x && ls .worktrees/w", vec!["- w"]),
            ("cd $x && ls .worktrees/w", vec!["- w"]),
            ("cd - ; ls .worktrees/w", vec!["- w"]),
            ("cd; ls .worktrees/w", vec!["- w"]),
            ("ls $x/.worktrees/w", vec!["- w"]),
            // A word that is no absolute path tells nothing of a repository.
            ("cat src/a.rs far", vec![]),
            ("ls --dir=/srv/far/a:b", vec!["far -"]),
            ("x=/srv/far/.worktrees/w cmd", vec!["far w"]),
            ("cat /srv/far\\ two/a", vec![]),
            ("cat /srv/far/a\\ b", vec!["far -"]),
            ("cat <<EOF\n/srv/far/a\nEOF", vec![]),
            ("ls /srv/x/.worktrees/own/a", vec!["own own"]),
            ("cat C:/srv/api/a", vec!["api -"]),
        ] {
            assert_eq!(places(json!({ "command": command })), named, "{command}");
        }
    }

    #[test]
    fn the_directory_of_a_line_and_a_path_name_the_same_repository() {
        let repos = Repos::new(vec![
            named("/srv/far", "far"),
            named("/srv/x/.worktrees/own", "own"),
            named("/srv/far/.worktrees/w/deps", "deps"),
        ]);
        for (cwd, name) in [
            ("/srv/far/src", Some("far")),
            ("/srv/far/.worktrees/w/src", Some("far")),
            ("/srv/far/.worktrees/w/deps", Some("far")),
            ("/srv/x/.worktrees/own/src", Some("own")),
            ("/srv/none", None),
        ] {
            assert_eq!(repo_of(cwd, &repos).map(RepoName::as_str), name, "{cwd}");
            let input = json!({ "file_path": cwd }).to_string();
            let input: PlaceInput = serde_json::from_str(&input).expect("an input");
            let place = input.named(&repos, &Member::Missing).into_iter().next();
            let of_path = place.and_then(|place| match place {
                NamedPlace::Worktree { repo, .. } => repo,
                NamedPlace::Repo(repo) => Some(repo),
            });
            assert_eq!(of_path.as_ref().map(RepoName::as_str), name, "{cwd}");
        }
    }

    #[test]
    fn the_members_that_say_a_place_name_their_worktrees() {
        for (input, names) in [
            (
                json!({ "file_path": "/a b/demo/.worktrees/login/src/a.rs" }),
                vec!["login"],
            ),
            (
                json!({ "path": "/demo/.claude/worktrees/search" }),
                vec!["search"],
            ),
            (
                json!({ "notebook_path": "C:\\demo\\.worktrees\\notes\\a.ipynb" }),
                vec!["notes"],
            ),
            (
                json!({ "file_path": "/demo/.worktrees/outer/.worktrees/inner/a" }),
                vec!["inner"],
            ),
            (
                json!({ "command": "cd /demo/.worktrees/one && cat '.worktrees/two/f' >\
                    /demo/.worktrees/three/x/.worktrees/four/f; ls --dir=.worktrees/five:x \
                    (ls .worktrees/six)\nls \".claude/worktrees/seven\"" }),
                vec!["five", "four", "one", "seven", "six", "two"],
            ),
        ] {
            assert_eq!(read(input.clone()), names, "{input}");
        }
    }

    #[test]
    fn what_stands_not_as_a_whole_name_is_none() {
        for text in [
            "$wt",
            ".worktrees/$wt",
            ".worktrees/<name>",
            ".worktrees/*",
            ".worktrees/a*",
            ".worktrees/.",
            ".worktrees/..",
            ".worktrees",
            "src/worktrees/mod.rs",
            "my.worktrees/x",
            "my.claude/worktrees/x",
        ] {
            assert!(read(json!({ "file_path": text })).is_empty(), "{text}");
            let command = format!("ls {text}");
            assert!(read(json!({ "command": command })).is_empty(), "{text}");
        }
    }

    /// In a member that is a path, a space, a quote or a colon is part of a name.
    #[test]
    fn a_name_that_goes_on_after_a_space_is_none() {
        for path in [
            "/demo/.worktrees/a b/f",
            "/demo/.worktrees/a:b/f",
            "/demo/.worktrees/a'b/f",
            "/demo/x .worktrees/a/f",
        ] {
            assert!(read(json!({ "file_path": path })).is_empty(), "{path}");
        }
        let command = "cat /demo/.worktrees/a\\ b/f";
        assert!(read(json!({ "command": command })).is_empty());
        let command = "cat C:\\demo\\.worktrees\\a\\f";
        assert_eq!(read(json!({ "command": command })), ["a"]);
    }

    #[test]
    fn a_redirection_stands_on_either_side_of_a_path() {
        for command in [
            "ls >.worktrees/a/f",
            "wc <.worktrees/a/f",
            "ls 2>/demo/.worktrees/a>out",
            "cat /demo/.worktrees/a<in",
        ] {
            assert_eq!(read(json!({ "command": command })), ["a"], "{command}");
        }
    }

    #[test]
    fn a_worktree_the_path_leaves_again_is_none() {
        for (path, names) in [
            ("/demo/.worktrees/a/..", vec![]),
            ("/demo/.worktrees/a/../b/f", vec![]),
            ("/demo/.worktrees/a//./../b/f", vec![]),
            ("/demo/.worktrees/a/src/../../b", vec![]),
            ("/demo/.worktrees/a/src/../f", vec!["a"]),
            ("/demo/.worktrees/a/..b/f", vec!["a"]),
            ("/demo/.worktrees/outer/.worktrees/inner/..", vec!["outer"]),
        ] {
            assert_eq!(read(json!({ "file_path": path })), names, "{path}");
            let command = format!("ls {path}; ls ..");
            assert_eq!(read(json!({ "command": command })), names, "{path}");
        }
    }

    #[test]
    fn a_here_document_of_an_empty_word_ends_at_an_empty_line() {
        for word in ["''", "\"\"", "-''"] {
            let command = format!("cat <<{word}\n.worktrees/body\n\nls .worktrees/after");
            assert_eq!(read(json!({ "command": command })), ["after"], "{word}");
        }
        // No word is written, so none is opened.
        let command = "cat <<\nls .worktrees/after";
        assert_eq!(read(json!({ "command": command })), ["after"]);
    }

    #[test]
    fn no_other_member_and_no_member_that_is_no_text_is_read() {
        let path = "/demo/.worktrees/login/a";
        let input = json!({ "content": path, "prompt": path, "message": path, "new_string": path });
        assert!(read(input).is_empty());
        assert!(read(json!({ "path": 7, "command": [path] })).is_empty());
    }

    #[test]
    fn the_body_of_a_here_document_is_not_read_and_what_follows_it_is() {
        let command = [
            "cat <<'EOF' > .worktrees/to/f",
            "see .worktrees/body",
            "EOF",
            "ls .worktrees/after",
            "cat <<-END",
            "\t.worktrees/tabbed",
            "\tEND",
            "wc <<< .worktrees/string",
            "cat << \"A\" <<B",
            ".worktrees/first",
            "A",
            ".worktrees/second",
            "B",
            "ls .worktrees/last",
            "cat <<open",
            ".worktrees/unended",
        ]
        .join("\n");
        assert_eq!(
            read(json!({ "command": command })),
            ["after", "last", "string", "to"]
        );
    }
}
