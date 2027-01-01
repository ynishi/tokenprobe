//! A client that names the goes of a run by the steps of a strand, and tells of places before its
//! model calls and of what seems to have started a subagent: from the facts of the ledger to the rows.

use std::collections::{BTreeMap, BTreeSet};

use crate::common::*;
use rusqlite::Connection;
use tokenprobe::adapters::Agent;
use tokenprobe::store::{Position, Store};
use tokenprobe_core::app::intake::{self, Told};
use tokenprobe_core::app::label::{self, Wanted};
use tokenprobe_core::app::rows;
use tokenprobe_core::domain::call::{AskedOn, Call, Client, OnStrand, Statement, Unasked};
use tokenprobe_core::domain::evidence::{KnownBy, Strength, Warrant};
use tokenprobe_core::domain::label::Subject;
use tokenprobe_core::domain::offer::{Lack, Offering, Thing};
use tokenprobe_core::domain::route::{Served, Stop, Way};
use tokenprobe_core::domain::row::{CallRow, Desk, Row, Unwritten};
use tokenprobe_core::domain::seen::{Look, Say, Sighting, Stand, StepNumber};
use tokenprobe_core::domain::strand::Strand;
use tokenprobe_core::domain::subagent::Subagent;
use tokenprobe_core::domain::words::{BranchName, ClientName, Moment, StrandId, TurnId};
use tokenprobe_core::ports::{
    Agents, CallRepository, Clock, End, Ids, OutputFailed, RowOutput, SubagentRepository, Unended,
};

fn turn(id: &str) -> TurnId {
    TurnId::new(id).unwrap()
}

fn client() -> ClientName {
    ClientName::new("other").unwrap()
}

/// That client offers what the Antigravity CLI does.
struct Declared;

impl Agents for Declared {
    fn offering(&self) -> Offering {
        let offers = Agent::Antigravity.offers();
        Offering::new(BTreeMap::from([(Some(client()), offers)]))
    }
}

/// The response of a model call of a conversation, in a go of it.
fn model_call(id: &str, own: &str, go: &str, at: i64) -> Call {
    let mut call = Call::named(crate::common::call(id));
    call.says(Statement {
        at: Some(Moment::at(at)),
        client: Some(Client {
            name: client(),
            provider: None,
        }),
        ..says(own)
    });
    call.made_on(Some(OnStrand {
        strand: StrandId::new(&format!("s-{own}")).unwrap(),
        turn: turn(go),
    }));
    call
}

/// The strand of a conversation of the session `q`, with these steps.
fn strand(own: &str, steps: &[(u64, &str)]) -> Strand {
    let mut strand = Strand::named(StrandId::new(&format!("s-{own}")).unwrap());
    strand.is_of(session("q"));
    strand.is_known_as(session(own));
    for (step, go) in steps {
        strand.has_step(StepNumber::counted_from_zero(*step), turn(go));
    }
    strand
}

/// A tool call that was asked for in a go of a conversation.
fn asked_on(unasked: &mut Unasked, id: &str, own: &str, go: &str) {
    let on = OnStrand {
        strand: StrandId::new(&format!("s-{own}")).unwrap(),
        turn: turn(go),
    };
    let by = AskedOn {
        on,
        client: Some(client()),
    };
    unasked
        .asked_on(tool(id), by)
        .known_as(tool(&format!("{id}:1")));
}

/// Where a conversation stood before the model call of a step.
fn called(own: &str, step: u64, branch: &str) -> Sighting {
    Sighting {
        session: session("q"),
        look: Look::Called {
            own: session(own),
            step: StepNumber::counted_from_zero(step),
            within: None,
        },
        stand: Stand {
            branch: Say::Is(BranchName::new(branch).unwrap()),
            worktree: Say::Isnt,
            repo: None,
        },
    }
}

/// The session makes a call in the prompt `e1`, where it starts `a` and writes to it, and one in
/// `e2`. `a` makes a call in the go it was started with and one in a later one.
fn told() -> Told {
    let mut unasked = Unasked::default();
    asked_on(&mut unasked, "start", "q", "e1");
    asked_on(&mut unasked, "message", "q", "e1");
    let mut subagent = Subagent::named(key("q", "a"));
    subagent.started_by(tool("start"), KnownBy::OutOfText);
    subagent.was_sent(tool("message"));
    Told {
        calls: vec![
            model_call("m1", "q", "e1", 1),
            model_call("ca", "a", "a1", 2),
            model_call("ca2", "a", "a2", 3),
            model_call("m2", "q", "e2", 4),
        ],
        unasked,
        strands: vec![
            strand("q", &[(1, "e1"), (4, "e2")]),
            strand("a", &[(0, "a1"), (2, "a2")]),
        ],
        subagents: vec![subagent],
        seen: BTreeSet::from([
            called("q", 1, "one"),
            called("q", 4, "two"),
            called("a", 0, "three"),
            called("a", 2, "three"),
        ]),
        ..Told::default()
    }
}

fn take_in(store: &Store, told: Told) {
    intake::take(told, &mut store.calls(), &mut store.subagents()).unwrap();
}

#[derive(Default)]
struct Collected(Vec<Row>);

impl RowOutput for Collected {
    fn begin(&mut self, _: &Desk) -> Result<Unended, OutputFailed> {
        Ok(Unended::begun())
    }

    fn row(&mut self, row: Unwritten) -> Result<(), OutputFailed> {
        self.0.push(row.write());
        Ok(())
    }

    fn end(&mut self, begun: Unended, _: End) -> Result<(), OutputFailed> {
        begun.end();
        Ok(())
    }
}

fn written(store: &Store) -> Vec<Row> {
    let mut out = Collected::default();
    rows::write(
        &Declared,
        &store.calls(),
        &store.charts(),
        &store.groups(),
        &store.labels(),
        &store.prices(),
        &mut out,
        &store.rules(),
        &store.subagents(),
    )
    .unwrap();
    out.0
}

fn row_of<'a>(rows: &'a [Row], id: &str) -> &'a CallRow {
    let found = rows.iter().find_map(|row| match row {
        Row::Call(row) if row.whole.id.as_str() == id => Some(row),
        Row::Call(_) | Row::ToolCall(_) => None,
    });
    found.unwrap()
}

fn branch(rows: &[Row], id: &str) -> Option<String> {
    let branch = row_of(rows, id).site.branch.as_ref();
    branch.map(|name| name.as_str().to_string())
}

#[test]
fn the_rows_have_the_places_the_start_and_the_prompt_of_what_is_told_by_steps() {
    let ledger = ledger("steps-rows");
    let store = store(&ledger);
    take_in(&store, told());
    let rows = written(&store);
    let branches = ["m1", "m2", "ca", "ca2"].map(|id| branch(&rows, id));
    assert_eq!(
        branches,
        ["one", "two", "three", "three"].map(|name| Some(name.to_string()))
    );
    assert_first_and_later_go(&rows);
    for id in ["ca", "ca2"] {
        let started_by = &row_of(&rows, id).started_by;
        assert_eq!(*started_by, Some((tool("start"), Strength::Estimate)));
    }

    // The session writes to it again in `e2`, and no go begins.
    let mut unasked = Unasked::default();
    asked_on(&mut unasked, "again", "q", "e2");
    let mut subagent = Subagent::named(key("q", "a"));
    subagent.was_sent(tool("again"));
    let more = Told {
        unasked,
        subagents: vec![subagent],
        ..Told::default()
    };
    take_in(&store, more);
    assert_first_and_later_go(&written(&store));
}

/// The first go serves the prompt the subagent was started in, and of the later one which prompt it
/// served is not offered, whatever was sent to it.
fn assert_first_and_later_go(rows: &[Row]) {
    let first = row_of(rows, "ca");
    let Served::Prompt { id, way, .. } = &first.served else {
        panic!("{:?}", first.served)
    };
    assert_eq!((id, *way), (&prompt("e1"), Way::Form));
    assert_eq!(first.lacks.get(&Thing::LaterInstruction), None);
    let later = row_of(rows, "ca2");
    let Served::Stopped { why, .. } = &later.served else {
        panic!("{:?}", later.served)
    };
    assert_eq!(*why, Stop::NotOffered);
    let lack = later.lacks.get(&Thing::LaterInstruction);
    assert_eq!(lack, Some(&Lack::NoId));
}

#[test]
fn the_order_in_which_it_comes_and_a_second_delivery_change_no_row() {
    let whole = ledger("steps-whole");
    let whole = store(&whole);
    take_in(&whole, told());
    let expected = format!("{:?}", written(&whole));

    let parts = ledger("steps-parts");
    let parts = store(&parts);
    let all = told();
    for _ in 0..2 {
        // What hooks tell first, then the events, the last ones first.
        let hooks = Told {
            seen: all.seen.clone(),
            subagents: all.subagents.clone(),
            ..Told::default()
        };
        take_in(&parts, hooks);
        let strands = Told {
            strands: all.strands.clone(),
            unasked: all.unasked.clone(),
            ..Told::default()
        };
        take_in(&parts, strands);
        for call in all.calls.iter().rev() {
            let one = Told {
                calls: vec![call.clone()],
                ..Told::default()
            };
            take_in(&parts, one);
        }
    }
    assert_eq!(format!("{:?}", written(&parts)), expected);
}

/// What `listen` keeps until it is taken in says the same afterwards.
#[test]
fn steps_places_and_what_seems_to_have_started_come_out_of_the_event_log_as_they_were() {
    let ledger = ledger("steps-received");
    let store = store(&ledger);
    let told = told();
    let mut received = store.received();
    received.append(&told).unwrap();
    let batch = received.after(Position::default()).unwrap().unwrap();
    assert_eq!(batch.unknown, 0);
    assert_eq!(batch.told.seen, told.seen);
    assert_eq!(batch.told.subagents, told.subagents);
    let mut strands = told.strands.clone();
    strands.sort_by(|one, other| one.id().cmp(other.id()));
    assert_eq!(batch.told.strands, strands);
}

/// Every row of every table a program of before the steps asks, by file.
fn held_before(store: &Store) -> Vec<String> {
    const NEW: [&str; 4] = ["strand_step", "called_at", "seems_started_by", "sent_to"];
    let mut held = Vec::new();
    for file in ["call.db", "subagent.db"] {
        let db = Connection::open(store.path().join(file)).unwrap();
        let mut tables = db
            .prepare("SELECT name FROM sqlite_schema WHERE type = 'table' ORDER BY name")
            .unwrap();
        let tables = tables.query_map([], |row| row.get::<_, String>(0)).unwrap();
        for table in tables.map(Result::unwrap) {
            if NEW.contains(&table.as_str()) {
                continue;
            }
            let mut read = db.prepare(&format!("SELECT * FROM {table}")).unwrap();
            let columns = read.column_count();
            let rows = read
                .query_map([], |row| {
                    (0..columns)
                        .map(|column| row.get::<_, rusqlite::types::Value>(column))
                        .collect::<Result<Vec<_>, _>>()
                })
                .unwrap();
            for row in rows {
                held.push(format!("{file} {table} {:?}", row.unwrap()));
            }
        }
        let form: i64 = db
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        // A program refuses another thousand alone.
        assert_eq!(form / 1000, 1);
    }
    held
}

/// A word of a newer program of how the id of such a tool call is known stops no row, and a file of
/// a program that kept none is read as it was: either way what is there is an estimate, and the
/// rows are the same.
#[test]
fn a_ledger_that_does_not_say_how_an_id_is_known_gives_the_same_rows() {
    let ledger = ledger("steps-unsaid");
    let before = store(&ledger);
    take_in(&before, told());
    let of_rows = |store: &Store| {
        let rows = written(store);
        ["m1", "m2", "ca", "ca2"].map(|id| {
            let row = row_of(&rows, id);
            (row.served.clone(), row.started_by.clone())
        })
    };
    let expected = of_rows(&before);
    let db = Connection::open(before.path().join("subagent.db")).unwrap();
    db.execute_batch("UPDATE seems_started_by SET known_by = 'carried_by_hand'")
        .unwrap();
    assert_eq!(of_rows(&store(&ledger)), expected);
    db.execute_batch("ALTER TABLE seems_started_by DROP COLUMN known_by")
        .unwrap();
    let form: i64 = db
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    db.pragma_update(None, "user_version", form - 1).unwrap();
    drop(db);
    assert_eq!(of_rows(&store(&ledger)), expected);
}

/// ADR-172: what is told by steps, and what only seems so, is in tables of its own, so a program
/// that does not know them reads what it read before.
#[test]
fn a_program_that_does_not_know_steps_reads_the_ledger_as_before() {
    let ledger = ledger("steps-before");
    let store = store(&ledger);
    let all = told();
    let without_steps = all.strands.iter().map(|one| {
        let mut bare = Strand::named(one.id().clone());
        for root in one.every_root().each() {
            bare.is_of(root.clone());
        }
        for own in one.every_own().each() {
            bare.is_known_as(own.clone());
        }
        bare
    });
    let before = Told {
        calls: all.calls.clone(),
        unasked: all.unasked.clone(),
        strands: without_steps.collect(),
        subagents: vec![Subagent::named(key("q", "a"))],
        ..Told::default()
    };
    take_in(&store, before);
    let held = held_before(&store);
    take_in(&store, told());
    assert_eq!(held_before(&store), held);
    let of = BTreeSet::from([session("q")]);
    assert_eq!(store.calls().seen_in(&of).unwrap(), all.seen);
    assert_eq!(store.subagents().of_sessions(&of).unwrap(), all.subagents);
}

struct Noon;

impl Clock for Noon {
    fn now(&self) -> Moment {
        Moment::at(0)
    }
}

struct Counted(u128);

impl Ids for Counted {
    fn next(&mut self) -> u128 {
        self.0 += 1;
        self.0
    }
}

fn give(store: &Store, on: Subject) {
    let offered = label::offered(&BTreeSet::new(), &store.charts(), &store.rules()).unwrap();
    let wanted = Wanted {
        on: BTreeSet::from([on]),
        account: label::AccountAsked::Name(offered[0].name().to_string()),
        corrects: false,
        tags: BTreeSet::new(),
        no_tags: BTreeSet::new(),
    };
    label::give(
        wanted,
        me(),
        Warrant::AtWork,
        &Noon,
        &store.charts(),
        &mut Counted(0),
        &mut store.labels(),
    )
    .unwrap();
}

/// A go of the session itself is a message of it, and one of a subagent is none.
#[test]
fn the_earlier_messages_without_an_account_are_the_goes_of_the_session_itself() {
    let ledger = ledger("steps-earlier");
    let store = store(&ledger);
    take_in(&store, told());
    let without = || {
        rows::without_an_account(
            &session("q"),
            Moment::at(0),
            None,
            5,
            &store.calls(),
            &store.charts(),
            &store.labels(),
            &store.rules(),
        )
        .unwrap()
    };
    assert_eq!(without(), [prompt("e2"), prompt("e1")]);
    // Given with a tool call that is known by another name, which the go alone leads to.
    give(&store, Subject::MadeWith(tool("start:1")));
    assert_eq!(without(), [prompt("e2")]);
}
