//! What is told of the calls of a client that is named: in tables of its own, found by every question
//! that finds the other calls, and seen by no program that does not know those tables.

use std::collections::BTreeSet;

use crate::common::*;
use crate::each::rows;
use rusqlite::Connection;
use tokenprobe::store::{FileMark, Position, Store};
use tokenprobe_core::app::intake::{self, Told};
use tokenprobe_core::domain::call::{
    Answers, AskedIn, Asker, Call, Client, How, Notice, Run, Site, Statement, Unasked, WorkPlace,
};
use tokenprobe_core::domain::scope::Family;
use tokenprobe_core::domain::subagent::{Parent, Subagent};
use tokenprobe_core::domain::words::{
    ClientName, CommitHash, Moment, ProviderName, RepoName, ToolName, TurnId, WorktreeName,
};
use tokenprobe_core::ports::{CallRepository, SubagentRepository};

fn turn(id: &str) -> TurnId {
    TurnId::new(id).unwrap()
}

fn client() -> ClientName {
    ClientName::new("other").unwrap()
}

/// What a record of the client says of a call of a run, made at this moment.
fn stated(in_session: &str, run: Run, in_prompt: &str, at: i64) -> Statement {
    Statement {
        run,
        prompt: Some(prompt(in_prompt)),
        at: Some(Moment::at(at)),
        client: Some(Client {
            name: client(),
            provider: Some(ProviderName::new("acme").unwrap()),
        }),
        ..says(in_session)
    }
}

fn of_agent(id: &str) -> Run {
    Run::Agent {
        id: agent(id),
        name: None,
    }
}

fn asked(in_session: &str, by: Asker) -> AskedIn {
    AskedIn {
        session: session(in_session),
        client: Some(client()),
        by,
    }
}

/// A session of the client: a call in a prompt, a subagent it started there and wrote to, with a call
/// of its own, and the tool calls of both.
fn told_by_the_client() -> Told {
    let mut main = Call::named(call("main"));
    main.says(stated("k", Run::Main, "kp", 5));
    main.made_at(Site {
        branch: None,
        worktree: Some(WorktreeName::new("tree").unwrap()),
        repo: None,
    });
    let mut sub = Call::named(call("sub"));
    sub.says(stated("k", of_agent("ka"), "kp", 6));
    sub.answered(key("k", "ka"), Answers::OfTurn(turn("ka1")));
    let mut unasked = Unasked::default();
    let start = unasked.asked_in(tool("start"), asked("k", Asker::Main(prompt("kp"))));
    start.is_of(ToolName::new("Spawn").unwrap());
    start.sent(agent("ka"));
    let by = Asker::Agent {
        id: agent("ka"),
        turn: turn("ka1"),
    };
    let command = unasked.asked_in(tool("command"), asked("k", by));
    let repo = Some(RepoName::new("acme/demo").unwrap());
    let place = WorkPlace::of(repo, Some(WorktreeName::new("tree").unwrap()));
    command.worked_on(place.unwrap());
    let mut subagent = Subagent::named(key("k", "ka"));
    subagent.is_under(Parent::Main);
    subagent.started_by(tool("start"));
    subagent.was_given(turn("ka1"), turn("kp"));
    Told {
        calls: vec![main, sub],
        unasked,
        subagents: vec![subagent],
        ..Told::default()
    }
}

/// A session told without a client, with a call that asked for a tool call.
fn told_without_one() -> Told {
    let mut one = Call::named(call("c"));
    one.says(Statement {
        prompt: Some(prompt("p")),
        at: Some(Moment::at(7)),
        ..says("s")
    });
    one.asked_for(tool("t"));
    Told {
        calls: vec![one],
        ..Told::default()
    }
}

fn take_in(store: &Store, told: Told) {
    intake::take(told, &mut store.calls(), &mut store.subagents()).unwrap();
}

fn database(store: &Store, file: &str) -> Connection {
    Connection::open(store.path().join(file)).unwrap()
}

/// Each statement is in the table of its kind, once, and the call is read back as it was told.
#[test]
fn a_call_of_a_client_is_in_tables_of_its_own_and_read_back() {
    let ledger = ledger("client");
    let store = store(&ledger);
    take_in(&store, told_without_one());
    for _ in 0..2 {
        take_in(&store, told_by_the_client());
    }
    let count = |table| rows(store.path(), "call.db", table);
    assert_eq!((count("statement"), count("client_statement")), (1, 2));
    assert_eq!((count("answer"), count("in_turn")), (0, 1));
    assert_eq!((count("tool_use"), count("asked_in")), (1, 2));
    // The tool and the message of the one, and the place of the other.
    assert_eq!(count("asked_did"), 3);
    assert_eq!(rows(store.path(), "subagent.db", "given_in"), 1);

    let expected = told_by_the_client();
    let of = BTreeSet::from([session("k")]);
    let calls = store.calls();
    assert_eq!(calls.of_sessions(&of).unwrap(), expected.calls);
    assert_eq!(calls.asked_in(&of).unwrap(), expected.unasked);
    assert_eq!(
        store.subagents().of_sessions(&of).unwrap(),
        expected.subagents
    );
    let other = BTreeSet::from([session("s")]);
    assert!(calls.asked_in(&other).unwrap().is_empty());
    assert_eq!(calls.of_sessions(&other).unwrap(), told_without_one().calls);
}

/// The questions that lead from a session or a prompt to the calls ask both kinds.
#[test]
fn a_call_of_a_client_is_found_as_any_other() {
    let ledger = ledger("client-found");
    let store = store(&ledger);
    take_in(&store, told_without_one());
    take_in(&store, told_by_the_client());
    // One of the first session, too: the client goes on in it.
    let mut late = Call::named(call("late"));
    late.says(stated("s", Run::Main, "q", 9));
    // A session of which a tool call alone is told.
    let mut unasked = Unasked::default();
    unasked.asked_in(tool("alone"), asked("z", Asker::Main(prompt("zp"))));
    take_in(
        &store,
        Told {
            calls: vec![late],
            unasked,
            ..Told::default()
        },
    );
    let calls = store.calls();
    let sessions = ["k", "s", "z"].map(session);
    assert_eq!(calls.sessions().unwrap(), BTreeSet::from(sessions));
    let since = |of: &str, at| calls.prompts_since(&session(of), Moment::at(at)).unwrap();
    assert_eq!(since("s", 0), [prompt("q"), prompt("p")]);
    assert_eq!(since("s", 8), [prompt("q")]);
    // That of the subagent is of no prompt of the session itself.
    assert!(since("k", 6).is_empty());
    let made = |of: &str, in_prompt: &str| {
        let made = calls.made_in(&session(of), &prompt(in_prompt)).unwrap();
        let ids = made.iter().map(|made| made.id().to_string());
        ids.collect::<Vec<_>>()
    };
    assert_eq!(made("k", "kp"), ["main"]);
    assert_eq!(
        (made("s", "p"), made("s", "q")),
        (vec!["c".to_string()], vec!["late".to_string()])
    );
    assert!(calls.only_named().unwrap().is_empty());
}

/// Sessions hang together by one tool call, by one call, and by a notice, whichever table tells of
/// each.
#[test]
fn sessions_of_a_client_hang_together_by_one_id() {
    let ledger = ledger("client-shared");
    let store = store(&ledger);
    let of = |sessions: &[&str], calls: &[&str]| Family {
        sessions: sessions.iter().map(|id| session(id)).collect(),
        only_named: calls.iter().map(|id| call(id)).collect(),
    };
    let shared = || BTreeSet::from_iter(store.calls().shared().unwrap());
    let ask = |id: &str, in_session: &str| {
        let mut unasked = Unasked::default();
        unasked.asked_in(tool(id), asked(in_session, Asker::Main(prompt("p"))));
        Told {
            unasked,
            ..Told::default()
        }
    };
    let calls = |calls: Vec<Call>| Told {
        calls,
        ..Told::default()
    };
    take_in(&store, ask("one", "a"));
    assert!(shared().is_empty());
    take_in(&store, ask("one", "b"));
    let mut expected = BTreeSet::from([of(&["a", "b"], &[])]);
    assert_eq!(shared(), expected);

    // A call of another session asked for it as well, and one no path told of.
    let mut names = Call::named(call("names"));
    names.says(says("c"));
    names.asked_for(tool("two"));
    let mut alone = Call::named(call("alone"));
    alone.asked_for(tool("three"));
    take_in(&store, calls(vec![names, alone]));
    take_in(&store, ask("two", "d"));
    take_in(&store, ask("three", "d"));
    expected.extend([of(&["c", "d"], &[]), of(&["d"], &["alone"])]);
    assert_eq!(shared(), expected);

    // A notice of one session is about a tool call a run of another asked for.
    let mut noticed = Call::named(call("noticed"));
    noticed.says(says("e"));
    noticed.noticed(Notice {
        session: session("e"),
        prompt: prompt("p"),
        of: tool("four"),
    });
    take_in(&store, calls(vec![noticed]));
    take_in(&store, ask("four", "f"));
    expected.insert(of(&["e", "f"], &[]));
    assert_eq!(shared(), expected);

    // One call is told in two sessions, with a client in one of them, or in both.
    let mut told = Call::named(call("told"));
    told.says(says("g"));
    told.says(stated("h", Run::Main, "p", 1));
    let mut both = Call::named(call("both"));
    both.says(stated("i", Run::Main, "p", 1));
    both.says(stated("j", Run::Main, "p", 1));
    take_in(&store, calls(vec![told, both]));
    expected.extend([of(&["g", "h"], &[]), of(&["i", "j"], &[])]);
    assert_eq!(shared(), expected);
}

/// What a program that does not know the client asks of the calls and the subagents. They are its own
/// questions as it wrote them, and not those of the store: these change.
const BEFORE: [&str; 7] = [
    "SELECT DISTINCT session FROM statement",
    "SELECT DISTINCT call FROM tool_use
     WHERE NOT EXISTS (SELECT 1 FROM statement WHERE statement.call = tool_use.call)",
    "SELECT call, session FROM statement WHERE call IN (
         SELECT call FROM statement GROUP BY call HAVING COUNT(DISTINCT session) > 1)",
    "SELECT DISTINCT tool_use.tool_call, statement.session, tool_use.call
     FROM tool_use LEFT JOIN statement ON statement.call = tool_use.call",
    "SELECT prompt FROM statement INDEXED BY statement_in
     WHERE agent IS NULL AND prompt IS NOT NULL",
    "SELECT DISTINCT call FROM statement INDEXED BY statement_in WHERE agent IS NULL",
    "SELECT tool_call, hash, how FROM unasked",
];

/// ADR-172: an older program goes on beside this one. It sees no call of the client and no session of
/// it, so it takes them for no one else's; what it knew it reads as before.
#[test]
fn a_program_that_does_not_know_the_client_sees_none_of_its_calls() {
    let answers = |store: &Store| {
        let db = database(store, "call.db");
        BEFORE.map(|question| {
            let mut read = db.prepare(question).unwrap();
            let columns = read.column_count();
            let rows = read.query_map([], |row| {
                (0..columns)
                    .map(|column| row.get::<_, Option<String>>(column))
                    .collect::<Result<Vec<_>, _>>()
            });
            rows.unwrap().collect::<Result<Vec<_>, _>>().unwrap()
        })
    };
    let ledger = ledger("client-before");
    let store = store(&ledger);
    take_in(&store, told_without_one());
    let before = answers(&store);
    assert_eq!(before[0], [[Some("s".to_string())]]);
    take_in(&store, told_by_the_client());
    assert_eq!(answers(&store), before);
    // The number of the form says that nothing it knew has another meaning: it goes on.
    for file in ["call.db", "subagent.db"] {
        let form: i64 = database(&store, file)
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(form / 1000, 1, "{file}");
    }
}

/// What `listen` keeps until it is taken in says the same afterwards.
#[test]
fn what_a_client_told_comes_out_of_the_event_log_as_it_was() {
    let ledger = ledger("client-received");
    let store = store(&ledger);
    let mut told = told_by_the_client();
    let hash = CommitHash::new("a1b2").unwrap();
    told.unasked.made(tool("command"), hash, Some(How::New));
    let mut received = store.received();
    received.append(&told).unwrap();
    let batch = received.after(Position::default()).unwrap().unwrap();
    assert_eq!(batch.unknown, 0);
    assert_eq!(batch.told.calls, told.calls);
    assert_eq!(batch.told.unasked, told.unasked);
    assert_eq!(batch.told.subagents, told.subagents);
}

/// Two files of one run have a mark each, and a file has the last one.
#[test]
fn how_far_a_file_was_read_is_kept_by_its_name_with_what_it_told() {
    let ledger = ledger("client-followed");
    let store = store(&ledger);
    let mark = |name: &str, of: Option<&str>, size: u64| FileMark {
        client: client(),
        name: name.to_string(),
        session: session("k"),
        agent: of.map(agent),
        size,
        modified: Moment::at(3),
    };
    assert!(store.followed().files(&client()).unwrap().is_empty());
    assert!(!store.path().exists());
    let take = |mark: FileMark, told: Told| {
        let mut calls = store.calls_with_file(mark);
        intake::take(told, &mut calls, &mut store.subagents()).map(|_| ())
    };
    take(mark("one", None, 5), told_by_the_client()).unwrap();
    take(mark("two", Some("ka"), 6), Told::default()).unwrap();
    take(mark("one", None, 7), Told::default()).unwrap();
    let marks = [mark("one", None, 7), mark("two", Some("ka"), 6)];
    assert_eq!(store.followed().files(&client()).unwrap(), marks);
    let other = ClientName::new("another").unwrap();
    assert!(store.followed().files(&other).unwrap().is_empty());
    // They are no marks of the records that are known by their run.
    assert!(store.followed().all().unwrap().is_empty());

    // The mark cannot be kept, and what the file told is not kept either.
    database(&store, "call.db")
        .execute_batch(
            "CREATE TRIGGER refused BEFORE INSERT ON followed_file
             BEGIN SELECT RAISE(ABORT, 'refused'); END",
        )
        .unwrap();
    assert!(take(mark("one", None, 8), told_without_one()).is_err());
    let sessions = store.calls().sessions().unwrap();
    assert_eq!(sessions, BTreeSet::from([session("k")]));
    assert_eq!(store.followed().files(&client()).unwrap(), marks);
}
