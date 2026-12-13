//! Outcome evidence from GitHub: the state of the pull request a commit belongs
//! to, found as ADR-28 decides. Off unless the user turns it on (REQ-18, REQ-35;
//! ADR-28, ADR-81).
//!
//! ```text
//! pull_request(commit, state)
//!   once:        GET repos/OWNER/NAME                      -> default_branch
//!   per commit:  GET repos/OWNER/NAME/commits/HASH/pulls   -> the pull requests
//!                   exactly one merged into the default branch  -> merged
//!                   two or more merged into it                  -> unknown (REQ-12)
//!                   none merged, one or more open               -> open
//!                   none merged or open, exactly one closed
//!                     without merging, into the default branch  -> closed
//!                   none                                        -> unknown
//!                   any other answer                            -> unknown
//!                state named == state found -> Holds(record), else DoesNotHold
//!   no answer, or an answer that is not the API's form          -> unknown, with the reason
//! ```
//!
//! # What is sent
//!
//! Only when `--github OWNER/NAME` is given. Through the user's own `gh` (its
//! login, its host), two kinds of request, both reads (`GET`): the repository
//! `OWNER/NAME` once, and, for each commit a definition asks a pull request
//! row of, its full hash. Nothing else of the ledger leaves the machine. Without
//! `--github` no process is started and no connection is attempted; a
//! `pull_request` row gives `unknown` because the adapter is off.
//!
//! The pull request and its state are a record: the API's answer is the record
//! of where a commit went (ADR-28). The pull request number in a commit's subject
//! is not read: it is an estimate (REQ-21), and the API answers without it.
//!
//! Each commit is asked once; its answer is kept for the rows after.

use std::cell::{OnceCell, RefCell};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Command;

use serde::Deserialize;

use crate::app::ports::outcome::PullRequestEvidence;
use crate::domain::commit::CommitHash;
use crate::domain::link::evidence::Strength;
use crate::domain::outcome::{Answer, PullRequestState};

/// Why a text is not `OWNER/NAME`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a repository on GitHub is named OWNER/NAME, each of letters, digits, `-`, `_` and `.`")]
pub struct RepositoryNameError;

/// A repository on GitHub, `OWNER/NAME`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitHubRepository(String);

impl GitHubRepository {
    /// The name as written.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<&str> for GitHubRepository {
    type Error = RepositoryNameError;

    fn try_from(text: &str) -> Result<Self, Self::Error> {
        let mut parts = text.split('/');
        let (Some(owner), Some(name), None) = (parts.next(), parts.next(), parts.next()) else {
            return Err(RepositoryNameError);
        };
        let good = |part: &str| {
            !part.is_empty()
                && part != "."
                && part != ".."
                && part
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        };
        if good(owner) && good(name) {
            Ok(Self(text.to_owned()))
        } else {
            Err(RepositoryNameError)
        }
    }
}

/// How a request reaches GitHub: the text of the answer to a `GET` of `path`,
/// or why there is none.
pub trait GitHubTransport {
    /// The answer to `GET path`, `path` relative to the API's root.
    ///
    /// # Errors
    ///
    /// Why no answer came: the words are told to the user as they are.
    fn get(&self, path: &str) -> Result<String, String>;
}

/// The transport through the user's own `gh`: `gh api --method GET <path>`.
#[derive(Debug, Clone)]
pub struct GhCli {
    program: PathBuf,
}

impl GhCli {
    /// The transport that runs `gh` found on the `PATH`.
    pub fn new() -> Self {
        Self::with_program("gh")
    }

    /// The transport that runs `program`.
    pub fn with_program(program: impl Into<PathBuf>) -> Self {
        Self {
            program: program.into(),
        }
    }
}

impl Default for GhCli {
    fn default() -> Self {
        Self::new()
    }
}

impl GitHubTransport for GhCli {
    fn get(&self, path: &str) -> Result<String, String> {
        let output = Command::new(&self.program)
            .args(["api", "--method", "GET", path])
            .env("LC_ALL", "C")
            .output()
            .map_err(|error| format!("gh could not be started: {error}"))?;
        if output.status.success() {
            String::from_utf8(output.stdout).map_err(|_| "gh printed text that is not UTF-8".to_owned())
        } else {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let first = stderr.lines().next().unwrap_or("").trim().to_owned();
            Err(match output.status.code() {
                Some(code) if first.is_empty() => format!("gh api ended with {code}"),
                Some(code) => format!("gh api ended with {code}: {first}"),
                None => "gh api was ended by a signal".to_owned(),
            })
        }
    }
}

/// What the pull requests of a commit come to, as ADR-28 decides.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Found {
    /// The pull request is in this state.
    State(PullRequestState),
    /// No one state: the reason.
    Unknown(String),
}

/// The reader of pull requests from one repository on GitHub.
pub struct GitHubEvidence<T> {
    transport: T,
    repository: GitHubRepository,
    default_branch: OnceCell<Result<String, String>>,
    found: RefCell<BTreeMap<CommitHash, Found>>,
}

impl<T: GitHubTransport> GitHubEvidence<T> {
    /// The reader of `repository`, through `transport`.
    pub fn new(transport: T, repository: GitHubRepository) -> Self {
        Self {
            transport,
            repository,
            default_branch: OnceCell::new(),
            found: RefCell::new(BTreeMap::new()),
        }
    }

    fn default_branch(&self) -> Result<String, String> {
        self.default_branch
            .get_or_init(|| {
                let text = self
                    .transport
                    .get(&format!("repos/{}", self.repository.as_str()))?;
                let RepoDto { default_branch } = serde_json::from_str(&text).map_err(|error| {
                    format!("the answer about the repository is not the API's form: {error}")
                })?;
                Ok(default_branch)
            })
            .clone()
    }

    fn find(&self, commit: &CommitHash) -> Found {
        if let Some(found) = self.found.borrow().get(commit) {
            return found.clone();
        }
        let found = match self.ask(commit) {
            Ok(found) => found,
            Err(reason) => Found::Unknown(reason),
        };
        self.found
            .borrow_mut()
            .insert(commit.clone(), found.clone());
        found
    }

    fn ask(&self, commit: &CommitHash) -> Result<Found, String> {
        let default = self.default_branch()?;
        let text = self.transport.get(&format!(
            "repos/{}/commits/{}/pulls?per_page=100",
            self.repository.as_str(),
            commit.as_str()
        ))?;
        let pulls: Vec<PullDto> = serde_json::from_str(&text).map_err(|error| {
            format!("the answer about the commit's pull requests is not the API's form: {error}")
        })?;
        Ok(resolve(&pulls, &default))
    }
}

/// The state of the one pull request `pulls` come to, or why there is none.
fn resolve(pulls: &[PullDto], default: &str) -> Found {
    if pulls.is_empty() {
        return Found::Unknown("the API names no pull request for the commit".to_owned());
    }
    let into_default = |pull: &&PullDto| pull.base.reference == default;
    let merged = pulls
        .iter()
        .filter(into_default)
        .filter(|pull| pull.merged_at.is_some())
        .count();
    if merged == 1 {
        return Found::State(PullRequestState::Merged);
    }
    if merged > 1 {
        return Found::Unknown(format!(
            "{merged} pull requests of the commit were merged into the default branch, and nothing says which"
        ));
    }
    if pulls.iter().any(|pull| pull.state == "open") {
        return Found::State(PullRequestState::Open);
    }
    let closed: Vec<_> = pulls
        .iter()
        .filter(|pull| pull.state == "closed" && pull.merged_at.is_none())
        .collect();
    if closed.len() == pulls.len() && closed.len() == 1 && closed.iter().all(into_default) {
        return Found::State(PullRequestState::Closed);
    }
    Found::Unknown(
        "the commit's pull requests are not one merged, open or closed pull request of the default branch"
            .to_owned(),
    )
}

impl<T: GitHubTransport> PullRequestEvidence for GitHubEvidence<T> {
    fn pull_request(&self, commit: &CommitHash, state: PullRequestState) -> Answer {
        match self.find(commit) {
            Found::State(found) if found == state => Answer::Holds(Strength::Record),
            Found::State(_) => Answer::DoesNotHold,
            Found::Unknown(reason) => Answer::Unreadable(reason),
        }
    }
}

#[derive(Deserialize)]
struct RepoDto {
    default_branch: String,
}

#[derive(Deserialize)]
struct PullDto {
    state: String,
    merged_at: Option<String>,
    base: BaseDto,
}

#[derive(Deserialize)]
struct BaseDto {
    #[serde(rename = "ref")]
    reference: String,
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;
    use crate::domain::commit::fixtures::commit;

    /// Answers recorded by hand, keyed by the end of the path.
    struct Recorded {
        repo: Result<String, String>,
        pulls: Result<String, String>,
        asked: Cell<u32>,
    }

    impl GitHubTransport for Recorded {
        fn get(&self, path: &str) -> Result<String, String> {
            self.asked.set(self.asked.get() + 1);
            if path.contains("/pulls") {
                self.pulls.clone()
            } else {
                self.repo.clone()
            }
        }
    }

    fn reader(pulls: &str) -> GitHubEvidence<Recorded> {
        GitHubEvidence::new(
            Recorded {
                repo: Ok(r#"{"default_branch":"main","name":"x"}"#.to_owned()),
                pulls: Ok(pulls.to_owned()),
                asked: Cell::new(0),
            },
            GitHubRepository::try_from("owner/name").expect("valid"),
        )
    }

    fn pull(state: &str, merged: bool, base: &str) -> String {
        let merged_at = if merged {
            "\"2026-12-01T00:00:00Z\""
        } else {
            "null"
        };
        format!(r#"{{"number":1,"state":"{state}","merged_at":{merged_at},"base":{{"ref":"{base}"}}}}"#)
    }

    fn answers(reader: &GitHubEvidence<Recorded>) -> Vec<Answer> {
        [
            PullRequestState::Merged,
            PullRequestState::Closed,
            PullRequestState::Open,
        ]
        .into_iter()
        .map(|state| reader.pull_request(&commit(3), state))
        .collect()
    }

    const HOLDS: Answer = Answer::Holds(Strength::Record);
    const NOT: Answer = Answer::DoesNotHold;

    #[test]
    fn one_merged_one_open_and_one_closed_pull_request_each_give_their_state() {
        let merged = reader(&format!("[{}]", pull("closed", true, "main")));
        assert_eq!(answers(&merged), vec![HOLDS, NOT, NOT]);
        let open = reader(&format!("[{}]", pull("open", false, "main")));
        assert_eq!(answers(&open), vec![NOT, NOT, HOLDS]);
        let closed = reader(&format!("[{}]", pull("closed", false, "main")));
        assert_eq!(answers(&closed), vec![NOT, HOLDS, NOT]);
        // A merged one decides past an open one and one merged elsewhere.
        let several = reader(&format!(
            "[{},{},{}]",
            pull("open", false, "main"),
            pull("closed", true, "main"),
            pull("closed", true, "release")
        ));
        assert_eq!(answers(&several), vec![HOLDS, NOT, NOT]);
    }

    #[test]
    fn answers_that_are_not_one_pull_request_are_unknown_never_a_loss() {
        for pulls in [
            "[]".to_owned(),
            format!("[{},{}]", pull("closed", true, "main"), pull("closed", true, "main")),
            format!("[{},{}]", pull("closed", false, "main"), pull("closed", false, "main")),
            format!("[{}]", pull("closed", true, "release")),
            format!("[{}]", pull("closed", false, "release")),
        ] {
            let reader = reader(&pulls);
            for answer in answers(&reader) {
                assert!(matches!(answer, Answer::Unreadable(_)), "{pulls}: {answer:?}");
            }
        }
    }

    #[test]
    fn a_service_that_cannot_be_reached_or_answers_otherwise_gives_its_reason() {
        let unreachable = GitHubEvidence::new(
            Recorded {
                repo: Err("gh api ended with 1: could not connect".to_owned()),
                pulls: Err("unused".to_owned()),
                asked: Cell::new(0),
            },
            GitHubRepository::try_from("owner/name").expect("valid"),
        );
        assert_eq!(
            unreachable.pull_request(&commit(3), PullRequestState::Merged),
            Answer::Unreadable("gh api ended with 1: could not connect".to_owned())
        );
        let garbled = reader("{\"message\":\"Not Found\"}");
        assert!(matches!(
            garbled.pull_request(&commit(3), PullRequestState::Merged),
            Answer::Unreadable(reason) if reason.contains("not the API's form")
        ));
    }

    #[test]
    fn each_commit_and_the_repository_are_asked_once() {
        let reader = reader(&format!("[{}]", pull("open", false, "main")));
        let _ = answers(&reader);
        let _ = answers(&reader);
        assert_eq!(reader.transport.asked.get(), 2);
    }

    #[test]
    fn a_repository_is_named_owner_slash_name() {
        assert!(GitHubRepository::try_from("example-owner/tool.rs").is_ok());
        for bad in ["owner", "owner/name/extra", "/name", "owner/..", "own er/name"] {
            assert!(GitHubRepository::try_from(bad).is_err(), "{bad}");
        }
    }
}
