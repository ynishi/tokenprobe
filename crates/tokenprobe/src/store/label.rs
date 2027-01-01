//! The labels, by subject, and where the tool calls that gave some were made: `label.db`.
//!
//! Which label holds is for [`LabelSet`] to say, and so is whether a label that is to be kept still
//! follows what is held now.

use std::collections::{BTreeMap, BTreeSet};

use rusqlite::types::Value;
use rusqlite::{Connection, Row, params_from_iter};
use tokenprobe_core::domain::evidence::{Evidence, KnownBy, Strength, Warrant};
use tokenprobe_core::domain::label::{Batch, Label, LabelSet, Placed, Says, Subject};
use tokenprobe_core::domain::unkept::Unkept;
use tokenprobe_core::domain::words::{
    AccountAt, AccountId, ChartId, LabelId, Moment, ToolCallId, VersionId, Writer,
};
use tokenprobe_core::ports::{LabelRepository, RepositoryFailed, Written};

use crate::store::db::File;
use crate::store::failed::Fault;
use crate::store::value::{Id, absent, id, no, number, tag, text, word};

/// The labels of a store.
pub struct LabelStore(pub(crate) File);

impl LabelRepository for LabelStore {
    fn of(&self, on: &BTreeSet<Subject>) -> Result<Vec<LabelSet>, RepositoryFailed> {
        let sets = self
            .0
            .read(|db| on.iter().map(|subject| set(db, subject)).collect())?;
        let none =
            |subject: &Subject| LabelSet::of(subject.clone(), Vec::new(), [].into_iter().collect());
        Ok(sets.unwrap_or_else(|| on.iter().map(none).collect()))
    }

    fn placed_in(&self, places: &BTreeSet<Placed>) -> Result<Vec<LabelSet>, RepositoryFailed> {
        let sets = self.0.read(|db| {
            let mut read = db.prepare_cached(
                "SELECT tool_call FROM placed WHERE kind = ?1 AND made_in = ?2 ORDER BY tool_call",
            )?;
            let mut calls = BTreeSet::new();
            for place in places {
                let place = place.subject();
                let of_place = read.query_map(key(&place), |row| row.get::<_, String>(0))?;
                for call in of_place {
                    calls.insert(call?);
                }
            }
            sets_of(db, calls)
        })?;
        Ok(sets.unwrap_or_default())
    }

    fn unplaced_since(&self, at: Moment) -> Result<Vec<LabelSet>, RepositoryFailed> {
        let sets = self.0.read(|db| {
            let mut read = db.prepare_cached(UNPLACED_SINCE)?;
            let calls = read.query_map([at.nanos()], |row| row.get::<_, String>(0))?;
            let calls: Result<BTreeSet<String>, _> = calls.collect();
            sets_of(db, calls?)
        })?;
        Ok(sets.unwrap_or_default())
    }

    fn all(&self) -> Result<Vec<LabelSet>, RepositoryFailed> {
        let sets = self.0.read(|db| {
            let mut read = db.prepare(&format!("SELECT {COLUMNS} FROM label"))?;
            let mut rows = read.query([])?;
            let mut each: BTreeMap<Subject, Vec<Label>> = BTreeMap::new();
            while let Some(row) = rows.next()? {
                let label = label(row)?;
                each.entry(label.subject().clone()).or_default().push(label);
            }
            let sets = each.into_iter().map(|(subject, labels)| {
                let placed = placed(db, &subject)?;
                Ok(LabelSet::of(subject, labels, placed.into_iter().collect()))
            });
            sets.collect()
        })?;
        Ok(sets.unwrap_or_default())
    }

    fn add(&mut self, batch: Unkept<Batch>) -> Result<Written, RepositoryFailed> {
        if batch.look().labels().is_empty() {
            return Ok(Written::Kept);
        }
        self.0.write(|db| {
            let batch = batch.keep();
            let mut sets: BTreeMap<&Subject, LabelSet> = BTreeMap::new();
            for label in batch.labels() {
                let subject = label.subject();
                if !sets.contains_key(subject) {
                    sets.insert(subject, set(db, subject)?);
                }
                // One batch can put two labels on one slot, the later in place of the earlier.
                let set = sets.get_mut(subject);
                if !set.is_some_and(|set| set.follows(label)) {
                    return Ok(Written::Moved);
                }
            }
            for label in batch.labels() {
                put(db, label)?;
            }
            Ok(Written::Kept)
        })
    }

    fn place(&mut self, tool_call: ToolCallId, made_in: Placed) -> Result<(), RepositoryFailed> {
        let place = made_in.subject();
        let (kind, made_in) = key(&place);
        self.0.write(|db| {
            db.execute(
                "INSERT OR IGNORE INTO placed (tool_call, kind, made_in) VALUES (?1, ?2, ?3)",
                (tool_call.as_str(), kind, made_in),
            )?;
            Ok(())
        })
    }
}

const COLUMNS: &str = "id, subject_kind, subject, says, tag, chart, version, account, writer, \
                       at_unix_nanos, strength, replaces, corrects, warrant";

/// The tool calls that gave a label at a moment or later and that nothing places. The index is named,
/// so that no other way through the labels is ever taken: this one passes by what came before.
const UNPLACED_SINCE: &str = "SELECT DISTINCT subject FROM label INDEXED BY label_made_with
     WHERE subject_kind = 'made_with' AND at_unix_nanos >= ?1
     AND NOT EXISTS (SELECT 1 FROM placed WHERE tool_call = label.subject)";

/// The set of each of these tool calls.
fn sets_of(db: &Connection, calls: BTreeSet<String>) -> Result<Vec<LabelSet>, Fault> {
    let sets = calls.into_iter().map(|call| {
        let call = word(call, ToolCallId::kept)?;
        set(db, &Subject::MadeWith(call))
    });
    sets.collect()
}

/// The labels of a subject and where it was made, in the order of nothing: the set decides.
fn set(db: &Connection, subject: &Subject) -> Result<LabelSet, Fault> {
    let mut read = db.prepare_cached(&format!(
        "SELECT {COLUMNS} FROM label WHERE subject_kind = ?1 AND subject = ?2"
    ))?;
    let mut rows = read.query(key(subject))?;
    let mut labels = Vec::new();
    while let Some(row) = rows.next()? {
        labels.push(label(row)?);
    }
    let placed = placed(db, subject)?.into_iter().collect();
    Ok(LabelSet::of(subject.clone(), labels, placed))
}

fn placed(db: &Connection, subject: &Subject) -> Result<Vec<Placed>, Fault> {
    let Subject::MadeWith(tool_call) = subject else {
        return Ok(Vec::new());
    };
    let mut read = db.prepare_cached("SELECT kind, made_in FROM placed WHERE tool_call = ?1")?;
    let mut rows = read.query([tool_call.as_str()])?;
    let mut placed = Vec::new();
    while let Some(row) = rows.next()? {
        let made_in = subject_of(&row.get::<_, String>(0)?, &row.get::<_, String>(1)?)?;
        let place = made_in.place();
        placed.push(place.ok_or_else(|| no("place of a tool call")(&made_in))?);
    }
    Ok(placed)
}

/// The words a subject is kept by.
fn key(subject: &Subject) -> (&'static str, &str) {
    (subject.kind(), subject.id())
}

fn subject_of(kind: &str, id: &str) -> Result<Subject, Fault> {
    Subject::kept(kind, id).map_err(|why| no("subject of a label")(&why))
}

/// Keeps a label, once.
pub(crate) fn put(db: &Connection, label: &Label) -> Result<(), Fault> {
    let bytes = |number: u128| Value::Blob(id(number).to_vec());
    let (says, given) = match label.says() {
        Says::Gives(at) => ("account", Some(at)),
        Says::TakesBack => ("no_account", None),
        Says::Tag(_) => ("tag", None),
        Says::NoTag(_) => ("no_tag", None),
    };
    let tag = match label.says() {
        Says::Tag(tag) | Says::NoTag(tag) => Some(tag.as_str()),
        Says::Gives(_) | Says::TakesBack => None,
    };
    let of = |number: Option<u128>| number.map_or(Value::Null, bytes);
    let (kind, subject) = key(label.subject());
    let evidence = label.evidence();
    let mut add = db.prepare_cached(&format!(
        "INSERT INTO label ({COLUMNS})
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)"
    ))?;
    add.execute(params_from_iter([
        bytes(label.id().number()),
        text(kind),
        text(subject),
        text(says),
        absent(tag),
        of(given.map(|at| at.chart.number())),
        of(given.map(|at| at.version.number())),
        of(given.map(|at| at.account.number())),
        text(&evidence.by),
        Value::Integer(evidence.at.nanos()),
        // The answer of the rule as it is now, which an older program reads.
        text(evidence.strength().word()),
        of(label.replaces().map(LabelId::number)),
        if evidence.corrects {
            Value::Integer(1)
        } else {
            Value::Null
        },
        text(evidence.warrant.word()),
    ]))?;
    Ok(())
}

/// What a label rests on: what was kept of it, which the strength is worked out from. Where nothing
/// was, as an older program kept none, or in a word of a newer one, it is what a label of this
/// strength on this subject rested on when it was given, so that it is as sure as it was written.
/// Of the labels given with a tool call, which the MCP tool alone makes, the estimates were all of
/// an id that was put together.
pub(crate) fn warrant_of(word: Option<&str>, strength: Strength, subject: &Subject) -> Warrant {
    if let Some(warrant) = word.and_then(Warrant::of_word) {
        return warrant;
    }
    match (subject, strength) {
        (Subject::MadeWith(_), Strength::Record) => Warrant::ById(KnownBy::SameId),
        (Subject::MadeWith(_), Strength::Estimate) => Warrant::ById(KnownBy::PutTogether),
        (
            Subject::Call(_)
            | Subject::ToolCall(_)
            | Subject::Agent(_)
            | Subject::Prompt(_)
            | Subject::Session(_),
            Strength::Record,
        ) => Warrant::AtWork,
        (
            Subject::Call(_)
            | Subject::ToolCall(_)
            | Subject::Agent(_)
            | Subject::Prompt(_)
            | Subject::Session(_),
            Strength::Estimate,
        ) => Warrant::Afterwards,
    }
}

/// The label of a row with [`COLUMNS`].
fn label(row: &Row) -> Result<Label, Fault> {
    let text_in = |column: &str| row.get::<_, String>(column);
    let subject = subject_of(&text_in("subject_kind")?, &text_in("subject")?)?;
    let of_tag = || tag(&row.get::<_, String>("tag")?);
    let of = |column: &str| Ok::<_, Fault>(number(row.get::<_, Id>(column)?));
    let says = match row.get::<_, String>("says")?.as_str() {
        "account" => Says::Gives(AccountAt {
            chart: ChartId::of(of("chart")?),
            version: VersionId::of(of("version")?),
            account: AccountId::of(of("account")?),
        }),
        "no_account" => Says::TakesBack,
        "tag" => Says::Tag(of_tag()?),
        "no_tag" => Says::NoTag(of_tag()?),
        other => return Err(no("label")(&other)),
    };
    let strength = text_in("strength")?;
    let strength = Strength::of_word(&strength).ok_or_else(|| no("strength")(&strength))?;
    let warrant = row.get::<_, Option<String>>("warrant")?;
    let evidence = Evidence {
        by: word(text_in("writer")?, Writer::kept)?,
        at: Moment::at(row.get("at_unix_nanos")?),
        warrant: warrant_of(warrant.as_deref(), strength, &subject),
        corrects: row.get::<_, Option<bool>>("corrects")?.unwrap_or(false),
    };
    let replaces = row.get::<_, Option<Id>>("replaces")?;
    let replaces = replaces.map(|id| LabelId::of(number(id)));
    Ok(Label::kept(
        LabelId::of(of("id")?),
        subject,
        says,
        evidence,
        replaces,
    ))
}

#[cfg(test)]
mod tests {
    use rusqlite::StatementStatus;

    use super::*;

    /// How much SQLite does to find what a tool call may have taken since a moment, with so many
    /// labels of tool calls that came before it and one that came after.
    fn steps(before: u128) -> i32 {
        let db = Connection::open_in_memory().unwrap();
        for step in crate::store::LABEL.steps {
            db.execute_batch(step).unwrap();
        }
        for number in 0..=before {
            let subject = Subject::MadeWith(ToolCallId::new(&format!("t{number}")).unwrap());
            let evidence = Evidence {
                by: Writer::new("me").unwrap(),
                at: Moment::at(if number == before { 9 } else { 1 }),
                warrant: Warrant::AtWork,
                corrects: false,
            };
            let says = Says::Tag(tag("#a").unwrap());
            put(
                &db,
                &Label::kept(LabelId::of(number), subject, says, evidence, None),
            )
            .unwrap();
        }
        let mut read = db.prepare(UNPLACED_SINCE).unwrap();
        let found = read.query_map([9], |row| row.get::<_, String>(0)).unwrap();
        assert_eq!(found.count(), 1);
        read.get_status(StatementStatus::VmStep)
    }

    #[test]
    fn the_labels_of_tool_calls_that_came_before_cost_a_label_nothing() {
        assert_eq!(steps(1), steps(500));
    }

    #[test]
    fn a_label_rests_on_what_was_kept_and_else_on_what_keeps_its_strength() {
        let tool_call = Subject::MadeWith(ToolCallId::new("t").unwrap());
        let session =
            Subject::Session(tokenprobe_core::domain::words::SessionId::new("s").unwrap());
        for (subject, strength, warrant) in [
            (&tool_call, Strength::Record, Warrant::ById(KnownBy::SameId)),
            (
                &tool_call,
                Strength::Estimate,
                Warrant::ById(KnownBy::PutTogether),
            ),
            (&session, Strength::Record, Warrant::AtWork),
            (&session, Strength::Estimate, Warrant::Afterwards),
        ] {
            for word in [None, Some("seen_by_a_newer_program")] {
                let found = warrant_of(word, strength, subject);
                assert_eq!(found, warrant, "{subject:?} {strength:?} {word:?}");
                assert_eq!(found.strength(), strength);
            }
        }
        // A word that is kept holds, whatever strength stands beside it.
        let found = warrant_of(Some("out_of_text"), Strength::Record, &session);
        assert_eq!(found, Warrant::ById(KnownBy::OutOfText));
    }
}
