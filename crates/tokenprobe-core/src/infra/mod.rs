//! Adapters: the ports of [`crate::app`] implemented with real I/O (files,
//! processes, git, the network, the clock).
//!
//! What this layer holds:
//!
//! - [`fact_store`]: the ledger's file store, which keeps observations,
//!   differing observations, records of unreadable inputs, and the marks and
//!   commit sightings of the hooks as files in one directory
//!   ([`fact_store::files::FileLedger`]).
//! - [`claude_code`]: the adapter for Claude Code, which reads its session
//!   records ([`claude_code::TranscriptFiles`]) and the events it exports
//!   ([`claude_code::decode`]) into facts.
//! - [`git`]: the repository of a hook read with `git`
//!   ([`git::GitRepositories`]): whether a directory is in a repository, the
//!   journals of `HEAD` of each worktree, and what a short hash may name. The one
//!   place git's words are known.
//! - [`ids`]: [`ids::UuidV7Ids`], the source of the ids observations are given.
//! - [`clock`]: [`clock::SystemClock`], the reader of the time of receipt.
//! - [`ledger`]: [`ledger::Ledger`] and [`ledger::open`], the one composition of
//!   the parts above. A caller outside the crate opens a ledger with it and
//!   never wires the parts itself.
//! - [`prices`]: [`prices::read`], which reads the file a user writes as a price
//!   table (TERM-19) into a [`crate::domain::price::PriceTable`], checked.
//! - [`definition`]: [`definition::read`], which reads the file a user writes as an
//!   outcome definition into a [`crate::domain::outcome::Definition`], checked,
//!   and the templates tokenprobe ships.
//! - [`classes`]: [`classes::read`], which reads the file a user writes as rules
//!   of classification into a [`crate::domain::classify::ClassRules`], checked,
//!   and the template tokenprobe ships.
//! - [`github`]: the evidence of an outcome that GitHub holds, read through the
//!   user's own `gh`, and only when the user turns it on.
//! - [`otel_genai`]: [`otel_genai::export`], which makes the calls of a range
//!   the spans of the OpenTelemetry GenAI conventions, with the conversion of the
//!   ledger's input to theirs (REQ-5).
//! - `object`: the one type every adapter reads a structure from a JSON object
//!   through, so that it is never read by position from an array.
//! - [`rfc3339`]: the one place a date or a time is read from text, written
//!   back and checked against the calendar.
//! - `system_files`: the one place that says which names a file manager leaves
//!   in a directory (`.DS_Store`, `._*`, `Thumbs.db`), which a walk of the
//!   ledger and a walk of a directory of session records pass over.
//!
//! It also holds the vocabulary of the core's edge: the names under which the
//! core's kinds are written to the outside ([`wire_names`]), shared by every
//! output so that a kind has one name.
//!
//! The outside world's formats and errors are translated here, at the edge,
//! so that nothing past this layer sees them. An adapter that grows large
//! moves to a crate of its own.

pub mod classes;
pub mod claude_code;
pub mod clock;
pub mod definition;
pub mod fact_store;
pub mod git;
pub mod github;
pub mod ids;
pub mod ledger;
mod object;
pub mod otel_genai;
pub mod prices;
pub mod rfc3339;
mod system_files;
pub mod wire_names;
pub mod work_tools;

/// `"a"`, `"a" or "b"`, `"a", "b" or "c"`: the names in quotes, the last joined
/// to the others by `last`. The words of a refusal that lists what a file may
/// say, built from the names of the domain's own list so that no list is typed
/// a second time.
pub(crate) fn quoted_alternatives(names: &[&str], last: &str) -> String {
    let quoted: Vec<String> = names.iter().map(|name| format!("\"{name}\"")).collect();
    match quoted.split_last() {
        None => String::new(),
        Some((only, [])) => only.clone(),
        Some((final_name, others)) => format!("{} {last} {final_name}", others.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use super::quoted_alternatives;

    #[test]
    fn names_are_quoted_and_the_last_is_joined_by_the_word_given() {
        assert_eq!(quoted_alternatives(&["a"], "or"), "\"a\"");
        assert_eq!(quoted_alternatives(&["a", "b"], "or"), "\"a\" or \"b\"");
        assert_eq!(
            quoted_alternatives(&["a", "b", "c"], "or"),
            "\"a\", \"b\" or \"c\""
        );
        assert_eq!(
            quoted_alternatives(&["a", "b", "c"], "and"),
            "\"a\", \"b\" and \"c\""
        );
    }
}
