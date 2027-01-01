//! The facts told of calls and of subagents: which tables there are, and which columns each has.
//!
//! ```text
//! Call, Subagent, .. ─> Fact ─┬─> a row of its table, held once      `call.db`, `subagent.db`
//!                             └─> JSON ─> Fact ─> a row of its table  `events.db`, and out of it
//! ```
//!
//! All that is written is made of the columns named here: the rows, the digest that keeps a row from
//! being held twice, and what is put into the event log. The order of the columns is part of that
//! digest, so it never changes, and a column that is added comes last.
//!
//! What reads the tables names the columns it reads itself (`TABLES` of `call` and of `subagent`). A
//! column that is added here has to be added there too, or what it says is lost on the way out of the
//! event log. A test takes a value in every column through it.
//!
//! A table or a column this program does not know is refused when a fact is read from JSON, and never
//! passed over: what it says would be lost in silence. A column with no value is not written there,
//! so that one a newer program adds is met only where it says something.

use rusqlite::Connection;
use rusqlite::types::Value;
use serde::{Deserialize, Serialize};

use crate::store::failed::Fault;
use crate::store::value::{Columns, insert, keep_said};

/// Of which aggregate a fact is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Of {
    Call,
    Subagent,
}

/// What a column of a fact can hold.
trait Column {
    fn value(self) -> Value;
}

impl Column for String {
    fn value(self) -> Value {
        Value::Text(self)
    }
}

impl Column for i64 {
    fn value(self) -> Value {
        Value::Integer(self)
    }
}

/// SQLite holds no number without a sign, so the bits are kept as they are.
impl Column for u64 {
    fn value(self) -> Value {
        Value::Integer(self.cast_signed())
    }
}

impl<T: Column> Column for Option<T> {
    fn value(self) -> Value {
        self.map_or(Value::Null, Column::value)
    }
}

/// A fact as a row of its table.
struct Row {
    of: Of,
    table: &'static str,
    columns: Columns,
}

macro_rules! facts {
    ($(
        $(#[$doc:meta])*
        $fact:ident = $table:tt of $of:ident { $($column:ident: $holds:ty,)* }
    )*) => {
        /// One fact: a row that is held once, however often it is told.
        #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(deny_unknown_fields)]
        pub(crate) enum Fact {
            $(
                $(#[$doc])*
                #[serde(rename = $table)]
                $fact { $($column: $holds,)* },
            )*
        }

        impl Fact {
            /// Every column there is, each after its table.
            #[cfg(test)]
            const COLUMNS: &[(&str, &str)] = &[$($(($table, stringify!($column)),)*)*];

            fn row(self) -> Row {
                match self {
                    $(Fact::$fact { $($column,)* } => Row {
                        of: Of::$of,
                        table: $table,
                        columns: vec![$((stringify!($column), Column::value($column)),)*],
                    },)*
                }
            }
        }
    };
}

facts! {
    /// What one record or one event says of a call.
    Statement = "statement" of Call {
        call: String,
        path: String,
        session: String,
        agent: Option<String>,
        agent_name: Option<String>,
        prompt: Option<String>,
        model: Option<String>,
        purpose: Option<String>,
        at_unix_nanos: Option<i64>,
        reported_cost: Option<String>,
        input: u64,
        output: u64,
        cache_read: u64,
        cache_write: u64,
        five_minutes: Option<u64>,
        one_hour: Option<u64>,
    }
    /// What a call of a subagent answers.
    Answer = "answer" of Call {
        call: String,
        session: String,
        agent: String,
        answers: String,
        prompt: Option<String>,
        other: Option<String>,
    }
    /// Where a call was made.
    Site = "site" of Call {
        call: String,
        branch: Option<String>,
        worktree: Option<String>,
        repo: Option<String>,
    }
    /// The skill a call was made in.
    Skill = "skill" of Call {
        call: String,
        skill: String,
        loaded_by: Option<String>,
    }
    /// The notice a call answers.
    Notice = "notice" of Call {
        call: String,
        session: String,
        prompt: String,
        tool_call: String,
    }
    /// That a call asked for a tool call.
    ToolUse = "tool_use" of Call {
        call: String,
        tool_call: String,
        tool: Option<String>,
    }
    /// A commit that a tool call of a call made.
    Made = "made" of Call {
        call: String,
        tool_call: String,
        hash: String,
        how: Option<String>,
    }
    /// A place that a tool call worked on.
    WorkedOn = "worked_on" of Call {
        call: String,
        tool_call: String,
        worktree: Option<String>,
        repo: Option<String>,
    }
    /// A message that a tool call sent to a subagent.
    Sent = "sent" of Call {
        call: String,
        tool_call: String,
        agent: String,
    }
    /// A commit of a tool call of which it is not said which call asked for it.
    Unasked = "unasked" of Call {
        tool_call: String,
        hash: String,
        how: Option<String>,
    }
    /// An input that could not be read. Its digest names it, so it is the one fact without `said`.
    Unread = "unread" of Call {
        digest: String,
        size: u64,
        path: String,
        why: String,
        at_unix_nanos: i64,
    }
    /// What was looked at of a place while the work went on. It is of no one call.
    Seen = "seen" of Call {
        session: String,
        tool_call: Option<String>,
        agent: Option<String>,
        prompt: Option<String>,
        look: String,
        head: Option<String>,
        branch: Option<String>,
        tree: Option<String>,
        worktree: Option<String>,
        repo: Option<String>,
    }
    /// What one record or one event says of a call of a client that is named. The columns up to the
    /// client are those of [`Fact::Statement`].
    ClientStatement = "client_statement" of Call {
        call: String,
        path: String,
        session: String,
        agent: Option<String>,
        agent_name: Option<String>,
        prompt: Option<String>,
        model: Option<String>,
        purpose: Option<String>,
        at_unix_nanos: Option<i64>,
        reported_cost: Option<String>,
        input: u64,
        output: u64,
        cache_read: u64,
        cache_write: u64,
        five_minutes: Option<u64>,
        one_hour: Option<u64>,
        client: String,
        provider: Option<String>,
    }
    /// The go of a subagent whose instruction a call answers.
    InTurn = "in_turn" of Call {
        call: String,
        session: String,
        agent: String,
        turn: String,
    }
    /// The run that asked for a tool call, where it is not said by which call. It is of no one call.
    AskedIn = "asked_in" of Call {
        session: String,
        tool_call: String,
        client: Option<String>,
        agent: Option<String>,
        turn: String,
    }
    /// One thing of a tool call of which it is not said which call asked for it.
    AskedDid = "asked_did" of Call {
        tool_call: String,
        tool: Option<String>,
        worktree: Option<String>,
        repo: Option<String>,
        sent_to: Option<String>,
        known_as: Option<String>,
    }
    /// One thing told of a strand: the session all of it is of, or the one the run has alone.
    Strand = "strand" of Call {
        strand: String,
        root: Option<String>,
        own: Option<String>,
    }
    /// The strand and the go of it a call was made on; neither of one that named none.
    MadeOn = "made_on" of Call {
        call: String,
        strand: Option<String>,
        turn: Option<String>,
    }
    /// The strand and the go of it a tool call was asked for on, where it is not said by which call.
    /// It is of no one call.
    AskedOn = "asked_on" of Call {
        tool_call: String,
        strand: String,
        turn: String,
        client: Option<String>,
    }
    /// The go of a run in which the instruction of a go of a subagent was given.
    GivenIn = "given_in" of Subagent {
        session: String,
        agent: String,
        turn: String,
        in_turn: String,
    }
    /// That there is a subagent.
    Subagent = "subagent" of Subagent {
        session: String,
        agent: String,
    }
    /// The tool call that started a subagent.
    StartedBy = "started_by" of Subagent {
        session: String,
        agent: String,
        tool_call: String,
    }
    /// What started a subagent; no parent stands for the session itself.
    IsUnder = "is_under" of Subagent {
        session: String,
        agent: String,
        parent: Option<String>,
    }
    /// The prompt a subagent began in.
    BeganIn = "began_in" of Subagent {
        session: String,
        agent: String,
        prompt: String,
    }
    /// The go a step of a strand is of.
    StrandStep = "strand_step" of Call {
        strand: String,
        step: u64,
        turn: String,
    }
    /// Where a run stood before a model was called in it. It is of no one call.
    CalledAt = "called_at" of Call {
        session: String,
        own: String,
        step: u64,
        head: Option<String>,
        branch: Option<String>,
        tree: Option<String>,
        worktree: Option<String>,
        repo: Option<String>,
    }
    /// A tool call that started a subagent and whose id is no record, with by what it is known.
    SeemsStartedBy = "seems_started_by" of Subagent {
        session: String,
        agent: String,
        tool_call: String,
        known_by: Option<String>,
    }
    /// A tool call that sent a subagent a message.
    SentTo = "sent_to" of Subagent {
        session: String,
        agent: String,
        tool_call: String,
    }
}

impl Fact {
    /// Adds the row when it is not held.
    pub fn keep(self, db: &Connection) -> Result<(), Fault> {
        let is_named_by_its_digest = matches!(self, Fact::Unread { .. });
        let Row { table, columns, .. } = self.row();
        if is_named_by_its_digest {
            insert(db, table, columns)
        } else {
            keep_said(db, table, columns)
        }
    }

    /// Of which aggregate it is.
    pub fn of(&self) -> Of {
        self.clone().row().of
    }

    /// What a column of it says, if it has that column and it is a text.
    pub fn text(&self, column: &str) -> Option<String> {
        let mut columns = self.clone().row().columns.into_iter();
        columns.find_map(|(name, value)| match value {
            Value::Text(text) if name == column => Some(text),
            _ => None,
        })
    }

    /// It as JSON, without the columns that have no value.
    pub fn written(&self) -> Result<serde_json::Value, Fault> {
        let mut written = serde_json::to_value(self)?;
        for columns in written
            .as_object_mut()
            .into_iter()
            .flat_map(|of| of.values_mut())
        {
            if let Some(columns) = columns.as_object_mut() {
                columns.retain(|_, value| !value.is_null());
            }
        }
        Ok(written)
    }
}

/// Facts to test with.
#[cfg(test)]
pub(crate) mod samples {
    use super::Fact;

    /// Facts that together have a value in every column of every table. Each is with its digest, as
    /// it was before facts were written to an event log; an unread input has none, and what was seen
    /// and what is told with a client or a run came after that.
    pub(crate) fn every() -> Vec<(Fact, Option<&'static str>)> {
        let text = |text: &str| text.to_string();
        let some = |text: &str| Some(text.to_string());
        let did = |tool, worktree: Option<String>, sent_to| Fact::AskedDid {
            tool_call: text("t"),
            tool,
            repo: worktree.as_ref().map(|_| text("repo")),
            worktree,
            sent_to,
            known_as: None,
        };
        vec![
            (
                Fact::Statement {
                    call: text("c"),
                    path: text("event"),
                    session: text("s"),
                    agent: some("a"),
                    agent_name: some("explore"),
                    prompt: some("p"),
                    model: some("m"),
                    purpose: some("main"),
                    at_unix_nanos: Some(7),
                    reported_cost: some("0.10"),
                    input: 1,
                    output: 2,
                    cache_read: 3,
                    cache_write: 9,
                    five_minutes: Some(4),
                    one_hour: Some(5),
                },
                Some("f38bf58c857ba9eb4b316d9907898820dd4bdc9157a9b1ccf972d13fc9167e64"),
            ),
            (
                Fact::Answer {
                    call: text("c"),
                    session: text("s"),
                    agent: text("a"),
                    answers: text("later"),
                    prompt: some("p"),
                    other: None,
                },
                Some("11741e6aa798ca5bff3a3f0dfa8a25094ed4303c144fbc3768129b259f0c93e4"),
            ),
            (
                Fact::Answer {
                    call: text("c"),
                    session: text("s"),
                    agent: text("a"),
                    answers: text("other_agent"),
                    prompt: None,
                    other: some("b"),
                },
                Some("bdb229a623a3385bfab82129c43904cc7fd6fc437f8a244e79cb4365275c2594"),
            ),
            (
                Fact::Site {
                    call: text("c"),
                    branch: some("main"),
                    worktree: some("tree"),
                    repo: some("repo"),
                },
                Some("c09d0e8425893882d8e58de45bd9b62d78911e9e6f06ef9e8fcf36c4c8887279"),
            ),
            (
                Fact::Skill {
                    call: text("c"),
                    skill: text("skill"),
                    loaded_by: some("t"),
                },
                Some("733deb54b7cfdc4bb1a614e79cffc54e548747b24d9970bddc6785a41d3a32ae"),
            ),
            (
                Fact::Notice {
                    call: text("c"),
                    session: text("s"),
                    prompt: text("p"),
                    tool_call: text("t"),
                },
                Some("5f62e6bb2f3fccb0df78d38d015a55f41d17991708c525273ffcff2d483599f0"),
            ),
            (
                Fact::ToolUse {
                    call: text("c"),
                    tool_call: text("t"),
                    tool: some("Bash"),
                },
                Some("e37e255d4a64a1223c286d0ba56b8c42c51131bc8d7bcbc0c0543437706111ba"),
            ),
            (
                Fact::Made {
                    call: text("c"),
                    tool_call: text("t"),
                    hash: text("a1b2"),
                    how: some("new"),
                },
                Some("ae0e55c2b019154aed0a0fa2f14776c4e1ec0d8888886b343afb98d44f08620f"),
            ),
            (
                Fact::WorkedOn {
                    call: text("c"),
                    tool_call: text("t"),
                    worktree: some("tree"),
                    repo: some("repo"),
                },
                Some("0ffeaad5054e23f2c8d1f3374ac05fe3f551c0a8a2bd7fc9d95c5f2eea093f6c"),
            ),
            (
                Fact::Sent {
                    call: text("c"),
                    tool_call: text("t"),
                    agent: text("b"),
                },
                Some("a5df806bb19b7040690c91685057c5a5f2cef7138bb2d044716005bd1634ff3c"),
            ),
            (
                Fact::Unasked {
                    tool_call: text("t"),
                    hash: text("a1b2"),
                    how: some("new"),
                },
                Some("bc39b751d79fc3d550c837b1eb39f63564871ade68e1135b00900692201b4186"),
            ),
            (
                Fact::Unread {
                    digest: text("d"),
                    size: 9,
                    path: text("event"),
                    why: text("no JSON"),
                    at_unix_nanos: 7,
                },
                None,
            ),
            (
                Fact::Seen {
                    session: text("s"),
                    tool_call: some("t"),
                    agent: some("a"),
                    prompt: None,
                    look: text("asked"),
                    head: None,
                    branch: some("main"),
                    tree: None,
                    worktree: some("tree"),
                    repo: some("repo"),
                },
                None,
            ),
            (
                Fact::Seen {
                    session: text("s"),
                    tool_call: None,
                    agent: None,
                    prompt: some("p"),
                    look: text("ended"),
                    head: some("none"),
                    branch: None,
                    tree: some("none"),
                    worktree: None,
                    repo: None,
                },
                None,
            ),
            (
                Fact::Subagent {
                    session: text("s"),
                    agent: text("a"),
                },
                Some("3084a2c04f6f6815901bb340aad19b065da94add7c8b2ed734837785ec72810c"),
            ),
            (
                Fact::StartedBy {
                    session: text("s"),
                    agent: text("a"),
                    tool_call: text("t"),
                },
                Some("7a85acf2fa6b3c7b79a4fe1ac839af2ca2e25c4ee13d9dc30996ca2c58be1d05"),
            ),
            (
                Fact::IsUnder {
                    session: text("s"),
                    agent: text("a"),
                    parent: some("b"),
                },
                Some("951d3190e4e5f56bdcb20c9ed5714ea2e1df162d44bea55ea95ae4d311ab32ca"),
            ),
            (
                Fact::BeganIn {
                    session: text("s"),
                    agent: text("a"),
                    prompt: text("p"),
                },
                Some("9e1701a2b9029888be955876415de24554fb93b806fa491cd14e1ffa79b72ca4"),
            ),
            (
                Fact::ClientStatement {
                    call: text("c"),
                    path: text("event"),
                    session: text("s"),
                    agent: some("a"),
                    agent_name: some("explore"),
                    prompt: some("p"),
                    model: some("m"),
                    purpose: some("main"),
                    at_unix_nanos: Some(7),
                    reported_cost: some("0.10"),
                    input: 1,
                    output: 2,
                    cache_read: 3,
                    cache_write: 9,
                    five_minutes: Some(4),
                    one_hour: Some(5),
                    client: text("other"),
                    provider: some("acme"),
                },
                None,
            ),
            (
                Fact::InTurn {
                    call: text("c"),
                    session: text("s"),
                    agent: text("a"),
                    turn: text("a1"),
                },
                None,
            ),
            (
                Fact::AskedIn {
                    session: text("s"),
                    tool_call: text("t"),
                    client: some("other"),
                    agent: some("a"),
                    turn: text("a1"),
                },
                None,
            ),
            (did(some("Bash"), None, None), None),
            (did(None, some("tree"), None), None),
            (did(None, None, some("b")), None),
            (
                Fact::AskedDid {
                    tool_call: text("t"),
                    tool: None,
                    worktree: None,
                    repo: None,
                    sent_to: None,
                    known_as: some("k:1"),
                },
                None,
            ),
            (
                Fact::Strand {
                    strand: text("k"),
                    root: some("r"),
                    own: None,
                },
                None,
            ),
            (
                Fact::Strand {
                    strand: text("k"),
                    root: None,
                    own: some("s"),
                },
                None,
            ),
            (
                Fact::MadeOn {
                    call: text("c"),
                    strand: some("k"),
                    turn: some("e"),
                },
                None,
            ),
            (
                Fact::AskedOn {
                    tool_call: text("t"),
                    strand: text("k"),
                    turn: text("e"),
                    client: some("other"),
                },
                None,
            ),
            (
                Fact::GivenIn {
                    session: text("s"),
                    agent: text("a"),
                    turn: text("a1"),
                    in_turn: text("p"),
                },
                None,
            ),
            (
                Fact::StrandStep {
                    strand: text("k"),
                    step: 4,
                    turn: text("e"),
                },
                None,
            ),
            (
                Fact::CalledAt {
                    session: text("s"),
                    own: text("o"),
                    step: 4,
                    head: None,
                    branch: some("main"),
                    tree: None,
                    worktree: some("tree"),
                    repo: some("repo"),
                },
                None,
            ),
            (
                Fact::CalledAt {
                    session: text("s"),
                    own: text("o"),
                    step: 5,
                    head: some("none"),
                    branch: None,
                    tree: some("none"),
                    worktree: None,
                    repo: None,
                },
                None,
            ),
            (
                Fact::SeemsStartedBy {
                    session: text("s"),
                    agent: text("a"),
                    tool_call: text("t"),
                    known_by: some("put_together"),
                },
                None,
            ),
            (
                Fact::SentTo {
                    session: text("s"),
                    agent: text("a"),
                    tool_call: text("t"),
                },
                None,
            ),
        ]
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::store::value::said;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    /// The digests are those of the rows that are already held.
    #[test]
    fn the_digest_of_a_fact_stays_as_it_was() {
        let text = |text: &str| text.to_string();
        let statement = Fact::Statement {
            call: text("req_1"),
            path: text("event"),
            session: text("s"),
            agent: None,
            agent_name: None,
            prompt: Some(text("p")),
            model: Some(text("model-a")),
            purpose: None,
            at_unix_nanos: Some(7),
            reported_cost: None,
            input: 1,
            output: 2,
            cache_read: 3,
            cache_write: 4,
            five_minutes: None,
            one_hour: None,
        };
        let is_under = Fact::IsUnder {
            session: text("s"),
            agent: text("a"),
            parent: None,
        };
        let without_some = [
            (
                statement,
                "319b0ec0718c1a1bcbf4fbd9d834b302a9b2d1e5a8ad5914f900fc37d2dfd350",
            ),
            (
                is_under,
                "3084a2c04f6f6815901bb340aad19b065da94add7c8b2ed734837785ec72810c",
            ),
        ];
        let every = samples::every().into_iter();
        let every = every.filter_map(|(fact, digest)| Some((fact, digest?)));
        for (fact, digest) in without_some.into_iter().chain(every) {
            let columns = fact.clone().row().columns;
            assert_eq!(hex(&said(&columns)), digest, "{fact:?}");
        }
    }

    /// What is tested with the samples is then tested of every column, also of one that is added.
    #[test]
    fn the_samples_have_a_value_in_every_column() {
        let mut with_a_value = BTreeSet::new();
        for (fact, _) in samples::every() {
            let Row { table, columns, .. } = fact.row();
            for (column, value) in columns {
                if value != Value::Null {
                    with_a_value.insert((table, column));
                }
            }
        }
        let every: BTreeSet<_> = Fact::COLUMNS.iter().copied().collect();
        assert_eq!(with_a_value, every);
    }

    #[test]
    fn a_table_or_a_column_that_is_not_known_is_refused() {
        let read = |text: &str| serde_json::from_str::<Fact>(text);
        assert!(read(r#"{"is_under":{"session":"s","agent":"a"}}"#).is_ok());
        assert!(read(r#"{"is_under":{"session":"s","agent":"a","later":1}}"#).is_err());
        assert!(read(r#"{"later":{"session":"s"}}"#).is_err());
    }
}
