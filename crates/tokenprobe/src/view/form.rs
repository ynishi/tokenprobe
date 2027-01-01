//! The form of a row: every member another tool reads of one, as a type, and whose field it is.
//!
//! ```text
//! forms! { .. } ─┬─> the types, each written as an object with its fields by name
//!                │     field: type => [owners] ─ `Handed` hands over all of them ─> it is written
//!                └─> FORMS: the names of the fields of each ─> tests: what explains the rows
//!                                                              (the first line, `rows --help`)
//!                                                              names these and no other
//! ```
//!
//! An object of the rows is declared here and nowhere else, so that none is left out of `FORMS`. A
//! field is written under its own name. What stands after `..` is no field: its members are written
//! among those of the type that holds it.
//!
//! An enum here is one of several objects, or a text in the place of one, and has no name of its own
//! in what is written.
//!
//! Each field is also a [`Member`], by which a row can name it: `not_offered` names those the agent
//! of the row does not offer, and writes no name and no owner of its own.
//!
//! # Owners
//!
//! One value stands in several places of a row: the name of a branch in `branch`, in `work` and in a
//! tag. So each place says of which fields of the rows its value is, and it is written only where all
//! of them are handed over, and with them all that it stands in. A place that says `[]` is of what it
//! stands in and of nothing else. None compiles that does not say it.
//!
//! Where the value decides whose it is, a function here says so, and [`Owned`] carries it.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value};
use tokenprobe_core::domain::call::Difference;
use tokenprobe_core::domain::label::Subject;
use tokenprobe_core::domain::price::REPORTED;
use tokenprobe_core::domain::row::{Ground, Marks, Source};
use tokenprobe_core::domain::tag::Tag;

use super::handed::{Field, Handed};

/// What is written of a value where these fields are handed over; none where it is left out.
pub(super) trait Form {
    fn written(&self, handed: &Handed) -> Option<Value>;
}

/// Declares the objects, each field with its owners, and the list of their fields. A field with
/// `[is_some]` is left out when there is none, and not written as null.
macro_rules! forms {
    ($(
        $(#[$of:meta])*
        struct $name:ident $(<$life:lifetime>)? {
            $($(#[$at:meta])* $field:ident $([$told:ident])?: $holds:ty => [$($owner:ident),*],)*
            $(..$(#[$among_at:meta])* $among:ident: $members:ty,)*
        }
    )*) => {
        $(
            $(#[$of])*
            pub(super) struct $name $(<$life>)? {
                $($(#[$at])* pub(super) $field: $holds,)*
                $($(#[$among_at])* pub(super) $among: $members,)*
            }

            impl $(<$life>)? $name $(<$life>)? {
                /// The object, without what is left out of it.
                pub(super) fn object(&self, handed: &Handed) -> Value {
                    let mut members = Map::new();
                    $(
                        if handed.hands_all(&[$(Field::$owner),*])
                            $(&& self.$field.$told())?
                            && let Some(value) = self.$field.written(handed)
                        {
                            #[cfg(test)]
                            seen::note(stringify!($name), stringify!($field), &value);
                            members.insert(stringify!($field).to_string(), value);
                        }
                    )*
                    $(
                        if let Some(Value::Object(among)) = self.$among.written(handed) {
                            members.extend(among);
                        }
                    )*
                    Value::Object(members)
                }
            }

            impl $(<$life>)? Form for $name $(<$life>)? {
                fn written(&self, handed: &Handed) -> Option<Value> {
                    Some(self.object(handed))
                }
            }

            // Not every field is one a row can be said to lack.
            #[allow(non_upper_case_globals, dead_code)]
            impl $(<$life>)? $name $(<$life>)? {
                $(
                    pub(super) const $field: Member = Member {
                        name: stringify!($field),
                        of: &[$(Field::$owner),*],
                    };
                )*
            }
        )*
        /// Each object, with the names of its fields.
        #[cfg(test)]
        const FORMS: &[(&str, &[&str])] = &[$((stringify!($name), &[$(stringify!($field)),*])),*];
    };
}

/// Declares the enums, and the list of their branches.
macro_rules! one_of {
    ($(
        $(#[$of:meta])*
        enum $name:ident $(<$life:lifetime>)? {
            $($(#[$at:meta])* $branch:ident($holds:ty),)*
        }
    )*) => {
        $(
            $(#[$of])*
            pub(super) enum $name $(<$life>)? {
                $($(#[$at])* $branch($holds),)*
            }

            impl $(<$life>)? Form for $name $(<$life>)? {
                fn written(&self, handed: &Handed) -> Option<Value> {
                    match self {
                        $(Self::$branch(held) => {
                            let value = held.written(handed)?;
                            #[cfg(test)]
                            seen::note(stringify!($name), stringify!($branch), &value);
                            Some(value)
                        })*
                    }
                }
            }
        )*
        /// Each enum, with the names of its branches.
        #[cfg(test)]
        const BRANCHES: &[(&str, &[&str])] =
            &[$((stringify!($name), &[$(stringify!($branch)),*])),*];
    };
}

forms! {
    /// The row of a call.
    struct CallLine<'a> {
        row: &'static str => [],
        call: &'a str => [Call],
        client: &'a str => [Client],
        session: &'a str => [Session],
        /// The one the record names.
        prompt: Option<&'a str> => [Prompt],
        serves: Serves<'a> => [Serves],
        run: RunOf<'a> => [Run],
        skill: Option<SkillOf<'a>> => [Skill],
        branch: Option<&'a str> => [Branch],
        worktree: Option<&'a str> => [Worktree],
        repo: Option<&'a str> => [Repo],
        work: Option<Work<'a>> => [Work],
        model: Option<&'a str> => [Model],
        purpose: Option<&'a str> => [Purpose],
        at: Option<String> => [At],
        tokens: Option<TokensOf> => [Tokens],
        /// By the name of the line of cost.
        costs: BTreeMap<&'a str, Owned<CostOf>> => [Costs],
        reported_cost: Option<&'a str> => [ReportedCost],
        account: AccountOf<'a> => [Account],
        tags: Vec<TagOf<'a>> => [Tags],
        groups: Vec<&'a str> => [Groups],
        received: Received<'a> => [Received],
        not_offered: NotOffered => [],
    }

    /// The row of a tool call.
    struct ToolCallLine<'a> {
        row: &'static str => [],
        tool_call: &'a str => [ToolCall],
        tool: Option<&'a str> => [Tool],
        asked_by: Option<&'a str> => [AskedBy, Call],
        client: Option<&'a str> => [Client],
        session: Option<&'a str> => [Session],
        serves: Option<Serves<'a>> => [Serves],
        run: Option<RunOf<'a>> => [Run],
        /// None when no record names a commit.
        made: Option<Vec<CommitOf<'a>>> => [Made],
        work: Option<Work<'a>> => [Work],
        account: AccountOf<'a> => [Account],
        tags: Vec<TagOf<'a>> => [Tags],
        groups: Vec<&'a str> => [Groups],
        not_offered: NotOffered => [],
    }

    /// The prompt a call served.
    struct ServedPrompt<'a> {
        prompt: &'a str => [Prompt],
        way: &'static str => [],
        through: Vec<&'a str> => [Run],
        continued: Vec<&'a str> => [Prompt],
        strength: &'static str => [],
    }

    /// Why the prompt a call served is not told.
    struct NotServed<'a> {
        stopped: &'static str => [],
        /// The subagent it stopped at.
        at: Option<&'a str> => [Run],
    }

    /// Why it cannot be said which run a row is of.
    struct UntoldRun {
        untold: &'static str => [],
    }

    /// The subagent a call is of.
    struct AgentRun<'a> {
        agent: &'a str => [],
        name: Option<&'a str> => [],
        started_by: Option<&'a str> => [ToolCall],
        /// Written only when what started it only seems so.
        started_by_strength [is_some]: Option<&'static str> => [ToolCall],
    }

    /// The skill a call was made in.
    struct SkillOf<'a> {
        name: &'a str => [],
        loaded_by: Option<&'a str> => [ToolCall],
    }

    /// The one piece of work a row served.
    struct OneWork<'a> {
        rests_on: &'static str => [],
        /// The one that was served.
        prompt [is_some]: Option<&'a str> => [Prompt, Serves],
        strength: &'static str => [],
        ..told: Told<'a>,
    }

    /// The pieces of work a step told of, when it told of more than one.
    struct SeveralWorks<'a> {
        several: Vec<Told<'a>> => [],
        rests_on: &'static str => [],
    }

    /// What is told of a piece of work.
    struct Told<'a> {
        worktree [is_some]: Option<&'a str> => [Worktree],
        branch [is_some]: Option<&'a str> => [Branch],
        repo [is_some]: Option<&'a str> => [Repo],
    }

    /// The tokens of a call.
    struct TokensOf {
        input: u64 => [],
        output: u64 => [],
        cache_read: u64 => [],
        cache_write: u64 => [],
        cache_write_split: Option<SplitOf> => [],
    }

    /// What was written to the cache, by how long it is kept.
    struct SplitOf {
        five_minutes: u64 => [],
        one_hour: u64 => [],
    }

    /// What a line of cost has for a call.
    struct AmountOf {
        usd: String => [],
    }

    /// Why a line of cost has nothing for a call.
    struct NoAmount {
        absent: &'static str => [],
    }

    /// A commit a tool call made.
    struct CommitOf<'a> {
        commit: &'a str => [],
        how: Option<&'static str> => [],
    }

    /// The account of a row.
    struct Given<'a> {
        id: String => [],
        path: Vec<&'a str> => [],
        retired: bool => [],
        given_as: GivenAs => [],
        from: GivenBy<'a> => [],
        strength: &'static str => [],
    }

    /// Why a row has no account.
    struct Unlabelled<'a> {
        unlabelled: &'static str => [],
        chart [is_some]: Option<String> => [],
        rule [is_some]: Option<&'a str> => [],
        /// The word for a field, and not what it holds.
        field [is_some]: Option<&'static str> => [],
    }

    /// An account as it was named: in which version of which chart.
    struct GivenAs {
        chart: String => [],
        version: String => [],
        account: String => [],
    }

    /// A tag of a row, with those of its sources that are handed over ([`tags`]).
    struct TagOf<'a> {
        tag: String => [],
        from: Vec<GivenBy<'a>> => [],
    }

    /// What gave an account or a tag.
    struct GivenBy<'a> {
        by: &'a str => [],
        /// When it was given: not the time of the call.
        at: Option<String> => [],
        strength: &'static str => [],
        ..ground: GroundOf<'a>,
    }

    /// A label gave it.
    struct ByLabel<'a> {
        label: String => [],
        on: &'static str => [],
        on_id: Owned<&'a str> => [],
        made_with [is_some]: Option<&'a str> => [ToolCall],
        /// There, and true, when the label was given afterwards to put an account right.
        corrects [is_some]: Option<bool> => [],
    }

    /// A rule gave it.
    struct ByRule<'a> {
        rule: &'a str => [],
        when: Asked<'a> => [],
        rules: String => [],
    }

    /// What a rule asked, the fields it left out left out: each held for the call.
    struct Asked<'a> {
        model [is_some]: Option<&'a str> => [Model],
        agent [is_some]: Option<&'a str> => [Run],
        purpose [is_some]: Option<&'a str> => [Purpose],
    }

    /// The account of the row gave it.
    struct OfAccount<'a> {
        of: Box<GivenBy<'a>> => [],
        ..named: GivenAs,
    }

    /// The work the row served gave it.
    struct OfWork<'a> {
        work: Work<'a> => [],
    }

    /// How a call was received.
    struct Received<'a> {
        by: &'static str => [],
        /// Of a call the events alone told of: whether that is as it has to be.
        /// The purpose tells it, and it tells some of the purpose.
        never_recorded: Option<bool> => [Purpose],
        differences: Vec<Owned<DifferenceOf<'a>>> => [],
        copied_in: Vec<&'a str> => [Session],
    }

    /// What was said of a call and differs.
    struct DifferenceOf<'a> {
        field: &'static str => [],
        said: Vec<Said<'a>> => [],
    }

    /// What one path said.
    struct Said<'a> {
        path: &'static str => [],
        value: SaidValue<'a> => [],
    }

    /// The subagent one path said a call is of.
    struct SaidAgent<'a> {
        agent: &'a str => [],
    }
}

one_of! {
    /// The prompt a call served, or why it is not told.
    enum Serves<'a> {
        Prompt(ServedPrompt<'a>),
        Stopped(NotServed<'a>),
    }

    /// The run a call is of.
    enum RunOf<'a> {
        /// The word for the session itself.
        Main(&'static str),
        Agent(AgentRun<'a>),
        Untold(UntoldRun),
    }

    /// The work of a row.
    enum Work<'a> {
        One(OneWork<'a>),
        Several(SeveralWorks<'a>),
    }

    /// The amount of a line of cost, or why there is none.
    enum CostOf {
        Amount(AmountOf),
        Absent(NoAmount),
    }

    /// The account of a row, or why there is none.
    enum AccountOf<'a> {
        Given(Box<Given<'a>>),
        Unlabelled(Unlabelled<'a>),
    }

    /// What an account or a tag rests on.
    enum GroundOf<'a> {
        Label(ByLabel<'a>),
        Rule(ByRule<'a>),
        Account(OfAccount<'a>),
        Work(OfWork<'a>),
    }

    /// What was said of a call.
    enum SaidValue<'a> {
        Tokens(TokensOf),
        /// A name, an id, or the word for the session itself.
        Text(&'a str),
        Agent(SaidAgent<'a>),
    }
}

/// A field of an object of the rows: its name, and whose it is.
#[derive(Clone, Copy, Debug)]
pub(super) struct Member {
    pub(super) name: &'static str,
    pub(super) of: &'static [Field],
}

/// The names of these members joined by a dot: how `not_offered` names what a path leads to.
pub(super) fn dotted(path: &[Member]) -> String {
    let names: Vec<&str> = path.iter().map(|one| one.name).collect();
    names.join(".")
}

/// What the agent of a row does not offer of what the row has no value for: each by its members,
/// from the row down, with why.
pub(super) struct NotOffered(pub(super) Vec<(&'static [Member], &'static str)>);

impl Form for NotOffered {
    /// Each under the names of its members joined by a dot, where the fields of all of them are
    /// handed over; none where none is left.
    fn written(&self, handed: &Handed) -> Option<Value> {
        let each = self.0.iter();
        let each = each.filter(|(path, _)| path.iter().all(|one| handed.hands_all(one.of)));
        let members: Map<String, Value> = each
            .map(|(path, why)| (dotted(path), Value::from(*why)))
            .collect();
        (!members.is_empty()).then_some(Value::Object(members))
    }
}

/// A value whose owners what it is decides. In a list or a map it is left out as a whole.
pub(super) struct Owned<T> {
    pub(super) of: &'static [Field],
    pub(super) held: T,
}

impl<T: Form> Form for Owned<T> {
    fn written(&self, handed: &Handed) -> Option<Value> {
        if handed.hands_all(self.of) {
            self.held.written(handed)
        } else {
            None
        }
    }
}

/// Whose the id of the subject of a label is. A row takes the labels of what it belongs to: a tool
/// call those of the call that asked for it, and each those of the prompt that was served. So the id
/// tells what `asked_by` and `serves` tell, and is of these too.
pub(super) fn of_subject(subject: &Subject) -> &'static [Field] {
    match subject {
        Subject::Call(_) => &[Field::Call, Field::AskedBy],
        Subject::ToolCall(_) | Subject::MadeWith(_) => &[Field::ToolCall],
        Subject::Agent(_) => &[Field::Run],
        Subject::Prompt(_) => &[Field::Prompt, Field::Serves],
        Subject::Session(_) => &[Field::Session],
    }
}

/// Whose the values are that were said and differ.
pub(super) fn of_difference(difference: &Difference) -> &'static [Field] {
    match difference {
        Difference::Tokens(_) => &[Field::Tokens],
        Difference::Model(_) => &[Field::Model],
        Difference::Session(_) => &[Field::Session],
        Difference::Run(_) => &[Field::Run],
        Difference::Prompt(_) => &[Field::Prompt],
    }
}

/// Whose a line of cost is, beside `costs`.
pub(super) fn of_line(line: &str) -> &'static [Field] {
    if line == REPORTED {
        &[Field::ReportedCost]
    } else {
        &[]
    }
}

/// Whose a tag is by this source, beside `tags`: those of the fields tokenprobe made it of. What a
/// person or an agent gave is of no other, whatever it says.
fn of_tag(tag: &Tag, source: &Source) -> &'static [Field] {
    match &source.ground {
        Ground::ByLabel { .. } | Ground::ByRule { .. } => &[],
        Ground::OfAccount { .. } => &[Field::Account],
        Ground::OfWork(_) => match tag.kind() {
            Some("worktree") => &[Field::Work, Field::Worktree],
            Some("branch") => &[Field::Work, Field::Branch],
            Some("repo") => &[Field::Work, Field::Repo],
            // It says something of the work, and not of which field.
            _ => &[Field::Work, Field::Worktree, Field::Branch, Field::Repo],
        },
    }
}

/// The tags of a row, each with those of its sources that are handed over. One that has none left is
/// left out: nothing else says that it is there.
pub(super) fn tags<'a>(marks: &'a Marks, handed: &Handed) -> Vec<(&'a Tag, Vec<&'a Source>)> {
    let left = |(tag, from): (&'a Tag, &'a BTreeSet<Source>)| {
        let from = from.iter();
        let from = from.filter(|source| handed.hands_all(of_tag(tag, source)));
        (tag, from.collect::<Vec<_>>())
    };
    let tags = marks.tags.iter().map(left);
    tags.filter(|(_, from)| !from.is_empty()).collect()
}

impl Form for &str {
    fn written(&self, _: &Handed) -> Option<Value> {
        Some(Value::from(*self))
    }
}

impl Form for String {
    fn written(&self, _: &Handed) -> Option<Value> {
        Some(Value::from(self.as_str()))
    }
}

impl Form for u64 {
    fn written(&self, _: &Handed) -> Option<Value> {
        Some(Value::from(*self))
    }
}

impl Form for bool {
    fn written(&self, _: &Handed) -> Option<Value> {
        Some(Value::from(*self))
    }
}

impl<T: Form> Form for Box<T> {
    fn written(&self, handed: &Handed) -> Option<Value> {
        self.as_ref().written(handed)
    }
}

/// That there is none is written as null.
impl<T: Form> Form for Option<T> {
    fn written(&self, handed: &Handed) -> Option<Value> {
        match self {
            Some(held) => held.written(handed),
            None => Some(Value::Null),
        }
    }
}

impl<T: Form> Form for Vec<T> {
    fn written(&self, handed: &Handed) -> Option<Value> {
        let each = self.iter().filter_map(|one| one.written(handed));
        Some(Value::Array(each.collect()))
    }
}

impl<T: Form> Form for BTreeMap<&str, T> {
    fn written(&self, handed: &Handed) -> Option<Value> {
        let each = self.iter().filter_map(|(name, one)| {
            let value = one.written(handed)?;
            Some((name.to_string(), value))
        });
        Some(Value::Object(each.collect()))
    }
}

/// The names of the fields of the rows themselves, and those of the objects inside of them.
#[cfg(test)]
pub fn names() -> (BTreeSet<&'static str>, BTreeSet<&'static str>) {
    let of_a_row = |name: &str| [stringify!(CallLine), stringify!(ToolCallLine)].contains(&name);
    let (rows, inside): (Vec<_>, Vec<_>) = FORMS.iter().partition(|(name, _)| of_a_row(name));
    let all = |forms: Vec<&(&str, &'static [&'static str])>| {
        let each = forms.into_iter().flat_map(|(_, fields)| *fields);
        each.copied().collect()
    };
    (all(rows), all(inside))
}

/// Which fields and which branches of what is declared here a test wrote with something in them.
#[cfg(test)]
pub(super) mod seen {
    use std::cell::RefCell;
    use std::collections::BTreeSet;

    use serde_json::Value;

    /// The name of a type, and that of a field or of a branch of it.
    pub type Place = (&'static str, &'static str);

    thread_local! {
        static SEEN: RefCell<BTreeSet<Place>> = const { RefCell::new(BTreeSet::new()) };
    }

    pub fn note(of: &'static str, place: &'static str, value: &Value) {
        let is_nothing = match value {
            Value::Null => true,
            Value::Array(each) => each.is_empty(),
            Value::Object(members) => members.is_empty(),
            Value::Bool(_) | Value::Number(_) | Value::String(_) => false,
        };
        if !is_nothing {
            SEEN.with_borrow_mut(|seen| seen.insert((of, place)));
        }
    }

    /// Those since it was last asked, on this thread.
    pub fn taken() -> BTreeSet<Place> {
        SEEN.take()
    }

    /// All there are.
    pub fn every() -> BTreeSet<Place> {
        let types = super::FORMS.iter().chain(super::BRANCHES);
        let places = types.flat_map(|(of, places)| places.iter().map(|place| (*of, *place)));
        places.collect()
    }
}
