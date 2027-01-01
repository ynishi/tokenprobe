//! Which fields are handed over: the one place that decides it, for the rows and for the spans.
//!
//! ```text
//! allow, deny ─> Handed::of ─┬─> NoField: a name or a pattern that is of no field; nothing is written
//!                            └─> Handed ─> form (rows), spans: each value asks it by its owners
//! ```
//!
//! What always holds:
//!
//! - A field that is not allowed is left out as one that is denied is: nothing tells the two apart.
//! - An empty list to allow hands over no field; no such list hands over every one.

use std::collections::BTreeSet;

/// Declares the fields, in the order they are told in.
macro_rules! fields {
    ($($field:ident, $name:literal, $what:literal;)*) => {
        /// A field of the rows: a member of the row of a call or of a tool call. `row` is none, as it
        /// says which of the two it is and is always written.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
        pub enum Field { $($field,)* }

        impl Field {
            pub const ALL: &[Field] = &[$(Field::$field),*];

            /// Its name on the rows.
            pub fn name(self) -> &'static str {
                match self { $(Field::$field => $name,)* }
            }

            /// What it is, and where else its value goes.
            pub fn what(self) -> &'static str {
                match self { $(Field::$field => $what,)* }
            }
        }
    };
}

fields! {
    Call, "call", "the id of a call; also in `asked_by` and what gave a label";
    ToolCall, "tool_call", "the id of a tool call; also in `run`, `skill` and what gave a label";
    Client, "client", "the program that made the call, or asked for the tool call; which agent it is can be told by what `not_offered` holds too";
    Session, "session", "the id of the session; also in `received` and what gave a label";
    Prompt, "prompt", "the ids of prompts; also in `serves`, `work` and what gave a label";
    At, "at", "when the call was made; `spans` cannot do without it";
    Model, "model", "the model; also in what a rule asked";
    Purpose, "purpose", "what the call was for, as the provider names it; also in what a rule asked";
    Serves, "serves", "the prompt the call was made for, and what led to it; also in `work` and what gave a label";
    Run, "run", "the session itself or the subagent; the ids and names of subagents, also in `serves`, what gave a label and what a rule asked";
    AskedBy, "asked_by", "the call that asked for a tool call; also in what gave a label";
    Tool, "tool", "the name of the tool";
    Skill, "skill", "the skill the call was made in";
    Branch, "branch", "the name of the branch; also in `work` and the tag made of it";
    Worktree, "worktree", "the name of the worktree; also in `work` and the tag made of it";
    Repo, "repo", "the name of the repository; also in `work` and the tag made of it";
    Work, "work", "the piece of work that was served, and the tags made of it";
    Made, "made", "the commits a tool call made";
    Tokens, "tokens", "the tokens of the call";
    Costs, "costs", "what the call cost on each line";
    ReportedCost, "reported_cost", "what the provider reported; also a line of `costs`";
    Account, "account", "the account and what gave it, also whether that put one right (`corrects`), and the tags it has by itself";
    Tags, "tags", "the tags and what gave them";
    Groups, "groups", "the names of the groups";
    Received, "received", "which way the call was told of, and what differed";
}

impl Field {
    pub fn named(name: &str) -> Option<Field> {
        Field::ALL.iter().copied().find(|one| one.name() == name)
    }
}

/// A name in a list that is of no field. Whoever wrote it meant one, so nothing is handed over.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` is no field that can be chosen; `tokenprobe fields` lists them")]
pub struct NoField(pub String);

/// The fields that are handed over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Handed(BTreeSet<Field>);

impl Handed {
    /// Every field.
    pub fn all() -> Handed {
        Handed(Field::ALL.iter().copied().collect())
    }

    /// What `allow` names, or every field without it, less what `deny` names. A name can hold `*`
    /// for any text.
    pub fn of(allow: Option<&[String]>, deny: &[String]) -> Result<Handed, NoField> {
        let mut handed = match allow {
            Some(names) => Handed(named(names)?),
            None => Handed::all(),
        };
        for field in named(deny)? {
            handed.0.remove(&field);
        }
        Ok(handed)
    }

    pub fn hands(&self, field: Field) -> bool {
        self.0.contains(&field)
    }

    /// Whether all of these are handed over; so it is of none.
    pub fn hands_all(&self, fields: &[Field]) -> bool {
        fields.iter().all(|field| self.hands(*field))
    }

    /// The names of the fields that are not.
    pub fn left_out(&self) -> Vec<&'static str> {
        let left = Field::ALL.iter().filter(|field| !self.hands(**field));
        left.map(|field| field.name()).collect()
    }
}

/// The fields these names and patterns are of. Each is of one at least.
fn named(names: &[String]) -> Result<BTreeSet<Field>, NoField> {
    let mut fields = BTreeSet::new();
    for name in names {
        let of_it = |field: &&Field| is_like(field.name(), name);
        let found: Vec<Field> = Field::ALL.iter().filter(of_it).copied().collect();
        if found.is_empty() {
            return Err(NoField(name.clone()));
        }
        fields.extend(found);
    }
    Ok(fields)
}

/// Whether a name is of a pattern.
fn is_like(name: &str, pattern: &str) -> bool {
    match pattern.split_once('*') {
        None => name == pattern,
        Some((before, after)) => name.strip_prefix(before).is_some_and(|rest| {
            (0..=rest.len()).any(|at| rest.get(at..).is_some_and(|rest| is_like(rest, after)))
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    fn of(allow: Option<&[&str]>, deny: &[&str]) -> Result<Vec<&'static str>, NoField> {
        let handed = Handed::of(allow.map(names).as_deref(), &names(deny))?;
        let fields = Field::ALL.iter().filter(|field| handed.hands(**field));
        Ok(fields.map(|field| field.name()).collect())
    }

    #[test]
    fn what_is_allowed_less_what_is_denied_is_handed_over() {
        let all: Vec<_> = Field::ALL.iter().map(|field| field.name()).collect();
        assert_eq!(of(None, &[]), Ok(all.clone()));
        let but_two = all.iter().copied();
        let but_two = but_two.filter(|name| !["branch", "worktree"].contains(name));
        assert_eq!(of(None, &["branch", "worktree"]), Ok(but_two.collect()));
        assert_eq!(of(Some(&["model", "call"]), &[]), Ok(vec!["call", "model"]));
        assert_eq!(of(Some(&["model", "call"]), &["model"]), Ok(vec!["call"]));
    }

    #[test]
    fn an_empty_list_to_allow_hands_over_no_field() {
        assert_eq!(of(Some(&[]), &[]), Ok(Vec::new()));
        let handed = Handed::of(Some(&[]), &[]).expect("no name is wrong");
        assert_eq!(handed.left_out().len(), Field::ALL.len());
        assert!(Handed::all().left_out().is_empty());
    }

    #[test]
    fn a_pattern_is_of_every_field_like_it() {
        assert_eq!(of(Some(&["cost*"]), &[]), Ok(vec!["costs"]));
        assert_eq!(
            of(Some(&["*cost*"]), &[]),
            Ok(vec!["costs", "reported_cost"])
        );
        assert_eq!(of(Some(&["t*l"]), &[]), Ok(vec!["tool_call", "tool"]));
        assert_eq!(of(None, &["*"]), Ok(Vec::new()));
    }

    #[test]
    fn a_name_that_is_of_no_field_is_refused_in_either_list() {
        for wrong in ["branches", "Branch", "", "row", "x*", "branch "] {
            let refused = Err(NoField(wrong.to_string()));
            assert_eq!(of(None, &["model", wrong]), refused, "{wrong}");
            assert_eq!(of(Some(&["model", wrong]), &[]), refused, "{wrong}");
            assert_eq!(of(Some(&[]), &[wrong]), refused, "{wrong}");
        }
    }
}
