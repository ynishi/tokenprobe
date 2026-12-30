//! The form of a row: every member another tool reads of one, as a type.
//!
//! ```text
//! forms! { .. } ─┬─> the types, each written as an object with its fields by name
//!                └─> FORMS: the names of the fields of each ─> tests: what explains the rows
//!                                                              (the first line, `rows --help`)
//!                                                              names these and no other
//! ```
//!
//! An object of the rows is declared here and nowhere else, so that none is left out of `FORMS`. A
//! field is written under its own name: it is given no other by an attribute. What stands after `..`
//! is no field: its members are written among those of the type that holds it.
//!
//! An enum here is one of several objects, or a text in the place of one, and has no name of its own
//! in what is written.

use std::collections::BTreeMap;

use serde::Serialize;

/// Declares the objects, and the list of their fields.
macro_rules! forms {
    ($(
        $(#[$of:meta])*
        struct $name:ident $(<$life:lifetime>)? {
            $($(#[$at:meta])* $field:ident: $holds:ty,)*
            $(..$(#[$among_at:meta])* $among:ident: $members:ty,)*
        }
    )*) => {
        $(
            $(#[$of])*
            #[derive(Serialize)]
            pub(super) struct $name $(<$life>)? {
                $($(#[$at])* pub(super) $field: $holds,)*
                $($(#[$among_at])* #[serde(flatten)] pub(super) $among: $members,)*
            }
        )*
        /// Each object, with the names of its fields.
        #[cfg(test)]
        const FORMS: &[(&str, &[&str])] = &[$((stringify!($name), &[$(stringify!($field)),*])),*];
    };
}

forms! {
    /// The row of a call.
    struct CallLine<'a> {
        row: &'static str,
        call: &'a str,
        session: &'a str,
        /// The one the record names.
        prompt: Option<&'a str>,
        serves: Serves<'a>,
        run: RunOf<'a>,
        skill: Option<SkillOf<'a>>,
        branch: Option<&'a str>,
        worktree: Option<&'a str>,
        repo: Option<&'a str>,
        work: Option<Work<'a>>,
        model: Option<&'a str>,
        purpose: Option<&'a str>,
        at: Option<String>,
        tokens: Option<TokensOf>,
        /// By the name of the line of cost.
        costs: BTreeMap<&'a str, CostOf>,
        reported_cost: Option<&'a str>,
        account: AccountOf<'a>,
        tags: Vec<TagOf<'a>>,
        groups: Vec<&'a str>,
        received: Received<'a>,
    }

    /// The row of a tool call.
    struct ToolCallLine<'a> {
        row: &'static str,
        tool_call: &'a str,
        tool: Option<&'a str>,
        asked_by: Option<&'a str>,
        session: Option<&'a str>,
        serves: Option<Serves<'a>>,
        run: Option<RunOf<'a>>,
        /// None when no record names a commit.
        made: Option<Vec<CommitOf<'a>>>,
        work: Option<Work<'a>>,
        account: AccountOf<'a>,
        tags: Vec<TagOf<'a>>,
        groups: Vec<&'a str>,
    }

    /// The prompt a call served.
    struct ServedPrompt<'a> {
        prompt: &'a str,
        way: &'static str,
        through: Vec<&'a str>,
        continued: Vec<&'a str>,
        strength: &'static str,
    }

    /// Why the prompt a call served is not told.
    struct NotServed<'a> {
        stopped: &'static str,
        at: Option<&'a str>,
    }

    /// The subagent a call is of.
    struct AgentRun<'a> {
        agent: &'a str,
        name: Option<&'a str>,
        started_by: Option<&'a str>,
    }

    /// The skill a call was made in.
    struct SkillOf<'a> {
        name: &'a str,
        loaded_by: Option<&'a str>,
    }

    /// The one piece of work a row served.
    struct OneWork<'a> {
        rests_on: &'static str,
        #[serde(skip_serializing_if = "Option::is_none")]
        prompt: Option<&'a str>,
        strength: &'static str,
        ..told: Told<'a>,
    }

    /// The pieces of work a step told of, when it told of more than one.
    struct SeveralWorks<'a> {
        several: Vec<Told<'a>>,
        rests_on: &'static str,
    }

    /// What is told of a piece of work.
    struct Told<'a> {
        #[serde(skip_serializing_if = "Option::is_none")]
        worktree: Option<&'a str>,
        #[serde(skip_serializing_if = "Option::is_none")]
        branch: Option<&'a str>,
        #[serde(skip_serializing_if = "Option::is_none")]
        repo: Option<&'a str>,
    }

    /// The tokens of a call.
    struct TokensOf {
        input: u64,
        output: u64,
        cache_read: u64,
        cache_write: u64,
        cache_write_split: Option<SplitOf>,
    }

    /// What was written to the cache, by how long it is kept.
    struct SplitOf {
        five_minutes: u64,
        one_hour: u64,
    }

    /// What a line of cost has for a call.
    struct AmountOf {
        usd: String,
    }

    /// Why a line of cost has nothing for a call.
    struct NoAmount {
        absent: &'static str,
    }

    /// A commit a tool call made.
    struct CommitOf<'a> {
        commit: &'a str,
        how: Option<&'static str>,
    }

    /// The account of a row.
    struct Given<'a> {
        id: String,
        path: Vec<&'a str>,
        retired: bool,
        given_as: GivenAs,
        from: GivenBy<'a>,
        strength: &'static str,
    }

    /// Why a row has no account.
    struct Unlabelled<'a> {
        unlabelled: &'static str,
        #[serde(skip_serializing_if = "Option::is_none")]
        chart: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        rule: Option<&'a str>,
        #[serde(skip_serializing_if = "Option::is_none")]
        field: Option<&'static str>,
    }

    /// An account as it was named: in which version of which chart.
    struct GivenAs {
        chart: String,
        version: String,
        account: String,
    }

    /// A tag of a row.
    struct TagOf<'a> {
        tag: String,
        from: Vec<GivenBy<'a>>,
    }

    /// What gave an account or a tag.
    struct GivenBy<'a> {
        by: &'a str,
        at: Option<String>,
        strength: &'static str,
        ..ground: Ground<'a>,
    }

    /// A label gave it.
    struct ByLabel<'a> {
        label: String,
        on: &'static str,
        on_id: &'a str,
        #[serde(skip_serializing_if = "Option::is_none")]
        made_with: Option<&'a str>,
    }

    /// A rule gave it.
    struct ByRule<'a> {
        rule: &'a str,
        when: Asked<'a>,
        rules: String,
    }

    /// What a rule asked, the fields it left out left out.
    struct Asked<'a> {
        #[serde(skip_serializing_if = "Option::is_none")]
        model: Option<&'a str>,
        #[serde(skip_serializing_if = "Option::is_none")]
        agent: Option<&'a str>,
        #[serde(skip_serializing_if = "Option::is_none")]
        purpose: Option<&'a str>,
    }

    /// The account of the row gave it.
    struct OfAccount<'a> {
        of: Box<GivenBy<'a>>,
        ..named: GivenAs,
    }

    /// The work the row served gave it.
    struct OfWork<'a> {
        work: Work<'a>,
    }

    /// How a call was received.
    struct Received<'a> {
        by: &'static str,
        /// Of a call the events alone told of: whether that is as it has to be.
        never_recorded: Option<bool>,
        differences: Vec<DifferenceOf<'a>>,
        copied_in: Vec<&'a str>,
    }

    /// What was said of a call and differs.
    struct DifferenceOf<'a> {
        field: &'static str,
        said: Vec<Said<'a>>,
    }

    /// What one path said.
    struct Said<'a> {
        path: &'static str,
        value: SaidValue<'a>,
    }

    /// The subagent one path said a call is of.
    struct SaidAgent<'a> {
        agent: &'a str,
    }
}

/// The prompt a call served, or why it is not told.
#[derive(Serialize)]
#[serde(untagged)]
pub(super) enum Serves<'a> {
    Prompt(ServedPrompt<'a>),
    Stopped(NotServed<'a>),
}

/// The run a call is of.
#[derive(Serialize)]
#[serde(untagged)]
pub(super) enum RunOf<'a> {
    /// The word for the session itself.
    Main(&'static str),
    Agent(AgentRun<'a>),
}

/// The work of a row.
#[derive(Serialize)]
#[serde(untagged)]
pub(super) enum Work<'a> {
    One(OneWork<'a>),
    Several(SeveralWorks<'a>),
}

/// The amount of a line of cost, or why there is none.
#[derive(Serialize)]
#[serde(untagged)]
pub(super) enum CostOf {
    Amount(AmountOf),
    Absent(NoAmount),
}

/// The account of a row, or why there is none.
#[derive(Serialize)]
#[serde(untagged)]
pub(super) enum AccountOf<'a> {
    Given(Box<Given<'a>>),
    Unlabelled(Unlabelled<'a>),
}

/// What an account or a tag rests on.
#[derive(Serialize)]
#[serde(untagged)]
pub(super) enum Ground<'a> {
    Label(ByLabel<'a>),
    Rule(ByRule<'a>),
    Account(OfAccount<'a>),
    Work(OfWork<'a>),
}

/// What was said of a call.
#[derive(Serialize)]
#[serde(untagged)]
pub(super) enum SaidValue<'a> {
    Tokens(TokensOf),
    /// A name, an id, or the word for the session itself.
    Text(&'a str),
    Agent(SaidAgent<'a>),
}

/// The names of the fields of the rows themselves, and those of the objects inside of them.
#[cfg(test)]
pub fn names() -> (
    std::collections::BTreeSet<&'static str>,
    std::collections::BTreeSet<&'static str>,
) {
    let of_a_row = |name: &str| [stringify!(CallLine), stringify!(ToolCallLine)].contains(&name);
    let (rows, inside): (Vec<_>, Vec<_>) = FORMS.iter().partition(|(name, _)| of_a_row(name));
    let all = |forms: Vec<&(&str, &'static [&'static str])>| {
        let each = forms.into_iter().flat_map(|(_, fields)| *fields);
        each.copied().collect()
    };
    (all(rows), all(inside))
}
