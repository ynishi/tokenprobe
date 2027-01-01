//! What the repositories keep, and what they refuse.

use std::collections::BTreeSet;
use std::path::Path;
use std::thread;
use std::time::Duration;

use crate::common::*;
use tokenprobe::adapters::Known;
use tokenprobe::store::{Mark, Position, Store};
use tokenprobe_core::app::intake::Told;
use tokenprobe_core::app::rows;
use tokenprobe_core::domain::call::{
    Answers, CacheWriteSplit, Call, How, Notice, Path as Way, Ran, Run, Site, Source, Statement,
    Tokens, Unasked, Unread, WorkPlace,
};
use tokenprobe_core::domain::evidence::KnownBy;
use tokenprobe_core::domain::group::Group;
use tokenprobe_core::domain::label::{Placed, Subject};
use tokenprobe_core::domain::price::{Price, PriceTable, Priced, Rates, Sound};
use tokenprobe_core::domain::row::{Desk, Row, Unwritten};
use tokenprobe_core::domain::rules::{Placing, Rules, Wanted, When};
use tokenprobe_core::domain::scope::Family;
use tokenprobe_core::domain::seen::{Look, Say, Sighting, Stand};
use tokenprobe_core::domain::strand::Strand;
use tokenprobe_core::domain::subagent::{Parent, Subagent};
use tokenprobe_core::domain::unkept::Unkept;
use tokenprobe_core::domain::words::{
    AccountId, AgentName, Basis, BranchName, ChartId, CommitHash, Digest, GroupName, LineId, Model,
    Moment, Purpose, Reason, RepoName, ReportedCost, RuleName, RulesId, SkillName, StrandId,
    ToolName, WorktreeName,
};
use tokenprobe_core::ports::{
    CallRepository, ChartRepository, End, GroupRepository, LabelRepository, OutputFailed,
    PriceRepository, RowOutput, RulesRepository, SubagentRepository, Unended, Written,
};

/// A call with a fact of every kind, each member with a value and, beside it, with none.
fn full(id: &str) -> Call {
    let mut full = Call::named(call(id));
    full.says(says("s"));
    full.says(Statement {
        from: Source::Event {
            purpose: Some(Purpose::new("main").unwrap()),
            cost: Some(ReportedCost::new("0.10").unwrap()),
        },
        session: session("other"),
        run: Run::Agent {
            id: agent("a"),
            name: Some(AgentName::new("explore").unwrap()),
        },
        prompt: Some(prompt("p")),
        model: Some(Model::new("m").unwrap()),
        at: Some(Moment::at(-1)),
        tokens: Tokens {
            input: u64::MAX,
            output: 0,
            cache_read: 0,
            cache_write: 5,
            cache_write_split: Some(CacheWriteSplit {
                five_minutes: 2,
                one_hour: 3,
            }),
        },
        client: None,
    });
    for answers in [
        Answers::Opening,
        Answers::Later(None),
        Answers::Later(Some(prompt("p"))),
        Answers::OtherAgent(agent("b")),
        Answers::Copied,
        Answers::Untold,
    ] {
        full.answered(key("s", "a"), answers);
    }
    let repo = || RepoName::new("repo").unwrap();
    let worktree = || WorktreeName::new("tree").unwrap();
    full.made_at(Site {
        branch: Some(BranchName::new("main").unwrap()),
        worktree: Some(worktree()),
        repo: Some(repo()),
    });
    full.made_at(Site {
        branch: Some(BranchName::new("main").unwrap()),
        ..Site::default()
    });
    for by in [None, Some(tool("t"))] {
        let name = SkillName::new("skill").unwrap();
        full.ran_in(Ran { name, by });
    }
    full.noticed(Notice {
        session: session("s"),
        prompt: prompt("p"),
        of: tool("t"),
    });
    let made = full.asked_for(tool("t"));
    made.is_of(ToolName::new("Bash").unwrap());
    made.made(CommitHash::new("a1b2").unwrap(), Some(How::CherryPicked));
    made.made(CommitHash::new("c3d4").unwrap(), None);
    for (repo, worktree) in [
        (Some(repo()), None),
        (Some(repo()), Some(worktree())),
        (None, Some(worktree())),
    ] {
        made.worked_on(WorkPlace::of(repo, worktree).unwrap());
    }
    made.sent(agent("a"));
    full.asked_for(tool("silent"));
    full
}

fn held(store: &Store, id: &str) -> Vec<Call> {
    store.calls().held(&BTreeSet::from([call(id)])).unwrap()
}

#[test]
fn a_store_that_is_not_there_holds_nothing_and_reading_makes_none() {
    let ledger = ledger("absent");
    let store = store(&ledger);
    let subject = Subject::Session(session("s"));

    assert!(store.charts().all().unwrap().is_empty());
    assert!(store.charts().in_use().unwrap().is_none());
    assert!(store.rules().in_place().unwrap().is_none());
    let sets = store
        .labels()
        .of(&on(std::slice::from_ref(&subject)))
        .unwrap();
    assert_eq!(sets.len(), 1);
    assert_eq!(sets[0].subject(), &subject);
    assert!(held(&store, "c").is_empty());
    assert!(store.calls().sessions().unwrap().is_empty());
    let one = BTreeSet::from([session("s")]);
    assert!(store.subagents().of_sessions(&one).unwrap().is_empty());
    assert!(store.prices().all().unwrap().is_empty());
    assert!(store.groups().all().unwrap().is_empty());
    store.migration().finish().unwrap();
    assert!(!store.path().exists());
}

#[test]
fn a_call_is_read_back_with_every_fact_and_again_adds_nothing() {
    let ledger = ledger("union");
    let store = store(&ledger);
    take(&store, vec![full("c")]);
    let kept = held(&store, "c");
    assert_eq!(kept, [full("c")]);
    take(&store, vec![full("c")]);
    assert_eq!(rows(store.path(), "call.db", "statement"), 2);
    assert_eq!(rows(store.path(), "call.db", "site"), 2);
    assert_eq!(rows(store.path(), "call.db", "worked_on"), 3);
    assert_eq!(held(&store, "c"), kept);
}

#[test]
fn two_sources_of_a_call_are_one_in_either_order() {
    let part = |number: u8| {
        let mut part = Call::named(call("c"));
        if number == 0 {
            part.says(says("s"));
            part.asked_for(tool("t")).sent(agent("a"));
        } else {
            part.says(says("other"));
            let hash = CommitHash::new("a1b2").unwrap();
            part.asked_for(tool("t")).made(hash, None);
        }
        part
    };
    let kept = [[0, 1], [1, 0]].map(|order| {
        let ledger = ledger(&format!("order-{}", order[0]));
        let store = store(&ledger);
        for number in order {
            take(&store, vec![part(number)]);
        }
        held(&store, "c")
    });
    assert_eq!(kept[0], kept[1]);
    assert_eq!(kept[0][0].statements().count(), 2);
    assert_eq!(kept[0][0].tool_calls()[&tool("t")].commits().len(), 1);
    assert_eq!(kept[0][0].tool_calls()[&tool("t")].messaged().len(), 1);
}

#[test]
fn calls_are_found_by_their_sessions_and_those_no_path_told_of_apart() {
    let ledger = ledger("sessions");
    let store = store(&ledger);
    let told = |id: &str, sessions: &[&str]| {
        let mut told = Call::named(call(id));
        sessions.iter().for_each(|of| told.says(says(of)));
        told.asked_for(tool(&format!("of-{id}")));
        told
    };
    let calls = vec![
        told("one", &["a"]),
        told("both", &["a", "b"]),
        told("two", &["b"]),
        told("far", &["c"]),
        told("named", &[]),
    ];
    take(&store, calls);

    let ids = |calls: Vec<Call>| -> Vec<String> {
        calls.iter().map(|call| call.id().to_string()).collect()
    };
    let of = |name: &str| store.calls().of_sessions(&BTreeSet::from([session(name)]));
    assert_eq!(ids(of("a").unwrap()), ["both", "one"]);
    assert_eq!(ids(of("c").unwrap()), ["far"]);
    let only_named = store.calls().only_named().unwrap();
    assert_eq!(only_named, BTreeSet::from([call("named")]));
    let sessions = ["a", "b", "c"].map(session);
    assert_eq!(store.calls().sessions().unwrap(), BTreeSet::from(sessions));
    let of = |sessions: &[&str], calls: &[&str]| Family {
        sessions: sessions.iter().map(|id| session(id)).collect(),
        only_named: calls.iter().map(|id| call(id)).collect(),
    };
    let shared = store.calls().shared().unwrap();
    assert_eq!(shared, [of(&["a", "b"], &[])]);

    // A notice in one session about a tool call of another, one about its own, and one about a tool
    // call no call asked for.
    let noticed = |id: &str, of: &str| {
        let mut noticed = Call::named(call(id));
        noticed.says(says("d"));
        noticed.noticed(Notice {
            session: session("d"),
            prompt: prompt(id),
            of: tool(of),
        });
        noticed.asked_for(tool(&format!("of-{id}")));
        noticed
    };
    let calls = vec![
        noticed("told", "of-far"),
        noticed("own", "of-told"),
        noticed("none", "gone"),
    ];
    take(&store, calls);
    let shared = store.calls().shared().unwrap();
    assert_eq!(shared, [of(&["a", "b"], &[]), of(&["c", "d"], &[])]);

    // Two calls that name one tool call: of two sessions, one of them in no session, and both.
    let asks = |mut asks: Call, tools: &[&str]| {
        tools.iter().for_each(|id| {
            asks.asked_for(tool(id));
        });
        asks
    };
    let calls = vec![
        asks(told("late", &["e"]), &["of-far"]),
        asks(told("named", &[]), &["of-one", "x"]),
        asks(told("gone", &[]), &["x"]),
    ];
    take(&store, calls);
    let shared = BTreeSet::from_iter(store.calls().shared().unwrap());
    let expected = [
        of(&["a", "b"], &[]),
        // The notice in `d` is about a tool call that both are said to have asked for.
        of(&["c", "d", "e"], &[]),
        of(&["c", "e"], &[]),
        of(&["a"], &["named"]),
        of(&[], &["gone", "named"]),
    ];
    assert_eq!(shared, BTreeSet::from(expected));
}

/// ADR-162: the call that asked for the tool call is told before, after or never.
#[test]
fn a_commit_told_without_its_call_is_held_once_and_read_back() {
    let ledger = ledger("unasked");
    let store = store(&ledger);
    let mut told = Unasked::default();
    let hash = |text: &str| CommitHash::new(text).unwrap();
    told.made(tool("t"), hash("a1b2"), None);
    told.made(tool("t"), hash("a1b2"), Some(How::Amended));
    told.made(tool("u"), hash("c3d4"), None);
    let mut calls = store.calls();
    for _ in 0..2 {
        calls
            .take(
                Vec::new(),
                told.clone(),
                Vec::new(),
                Vec::new(),
                BTreeSet::new(),
                BTreeSet::new(),
            )
            .unwrap();
        assert_eq!(store.calls().unasked().unwrap(), told);
    }
    assert_eq!(rows(store.path(), "call.db", "unasked"), 3);
    assert!(store.calls().sessions().unwrap().is_empty());
}

/// What was asked first and what is asked next are of one state, while another process writes.
#[test]
fn what_is_read_piece_by_piece_is_of_one_state_until_the_reader_writes() {
    let ledger = ledger("one-state");
    let store = Store::of(&ledger, Duration::from_millis(50));
    let told = |id: &str, of: &str| {
        let mut told = Call::named(call(id));
        told.says(says(of));
        told
    };
    let all = |calls: &dyn CallRepository| {
        let sessions = calls.sessions().unwrap();
        let of = calls.of_sessions(&BTreeSet::from(["a", "b"].map(session)));
        (sessions.len(), of.unwrap().len())
    };
    // One that was asked before anything was kept.
    let (nothing, early) = (store.calls(), store.subagents());
    let one = BTreeSet::from([session("a")]);
    assert!(nothing.sessions().unwrap().is_empty());
    assert!(early.of_sessions(&one).unwrap().is_empty());
    take(&store, vec![told("c", "a")]);
    let agent = |id: &str| vec![Subagent::named(key("a", id))];
    store.subagents().take(agent("x")).unwrap();
    assert_eq!(all(&nothing), (0, 0));
    assert!(early.of_sessions(&one).unwrap().is_empty());

    let (mut calls, mut subagents) = (store.calls(), store.subagents());
    assert_eq!(calls.sessions().unwrap(), one);
    assert_eq!(subagents.of_sessions(&one).unwrap().len(), 1);
    // The reader keeps no one waiting.
    take(&store, vec![told("c", "b"), told("d", "b")]);
    store.subagents().take(agent("y")).unwrap();
    assert_eq!(all(&calls), (1, 1));
    assert_eq!(subagents.of_sessions(&one).unwrap().len(), 1);
    // It took something in, or had nothing to: from then on it reads what is there.
    calls
        .take(
            vec![told("e", "a")],
            Unasked::default(),
            Vec::new(),
            Vec::new(),
            BTreeSet::new(),
            BTreeSet::new(),
        )
        .unwrap();
    subagents.take(Vec::new()).unwrap();
    assert_eq!(all(&calls), (2, 3));
    assert_eq!(subagents.of_sessions(&one).unwrap().len(), 2);
}

/// Rows that are written while another process takes in more of the call they began with.
struct Meanwhile<'a> {
    store: &'a Store,
    calls: Vec<String>,
}

impl RowOutput for Meanwhile<'_> {
    fn begin(&mut self, _: &Desk) -> Result<Unended, OutputFailed> {
        Ok(Unended::begun())
    }

    fn row(&mut self, row: Unwritten) -> Result<(), OutputFailed> {
        if let Row::Call(row) = row.write() {
            let id = row.whole.id.clone();
            let mut more = Call::named(id.clone());
            more.says(says("z"));
            take(self.store, vec![more]);
            self.calls.push(id.to_string());
        }
        Ok(())
    }

    fn end(&mut self, begun: Unended, _: End) -> Result<(), OutputFailed> {
        begun.end();
        Ok(())
    }
}

#[test]
fn a_call_has_one_row_whatever_is_written_while_the_rows_are_made() {
    let ledger = ledger("meanwhile");
    let store = Store::of(&ledger, Duration::from_millis(50));
    let told = |id: &str, of: &str| {
        let mut told = Call::named(call(id));
        told.says(says(of));
        told
    };
    // The session `z` comes last: a call that was written before is then told in it, too.
    take(&store, vec![told("one", "a"), told("two", "z")]);
    let mut out = Meanwhile {
        store: &store,
        calls: Vec::new(),
    };
    rows::write(
        &Known,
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
    assert_eq!(out.calls, ["one", "two"]);
}

#[test]
fn an_input_that_could_not_be_read_is_held_once() {
    let ledger = ledger("unread");
    let store = store(&ledger);
    let unread = |at| Unread {
        digest: Digest::new("d").unwrap(),
        size: 9,
        path: Way::Record,
        why: Reason::new("no JSON").unwrap(),
        at: Moment::at(at),
    };
    for at in [1, 2] {
        let mut calls = store.calls();
        let one = vec![unread(at)];
        calls
            .take(
                Vec::new(),
                Unasked::default(),
                Vec::new(),
                one,
                BTreeSet::new(),
                BTreeSet::new(),
            )
            .unwrap();
    }
    assert_eq!(store.calls().unread().unwrap(), [unread(1)]);
}

/// That it was read stays, whichever of the two is told first, and what could not be read is kept.
#[test]
fn an_input_that_was_read_since_is_told_no_more_in_either_order() {
    let unread = |digest: &str| Unread {
        digest: Digest::new(digest).unwrap(),
        size: 9,
        path: Way::Record,
        why: Reason::new("no JSON").unwrap(),
        at: Moment::at(1),
    };
    let not_read = || (vec![unread("d"), unread("e")], BTreeSet::new());
    let read = || (Vec::new(), BTreeSet::from([unread("d").digest]));
    for (test, order) in [
        ("read_since", vec![not_read(), read(), not_read()]),
        ("read_first", vec![read(), not_read()]),
    ] {
        let store = store(&ledger(test));
        for (unread, read_since) in order {
            let mut calls = store.calls();
            calls
                .take(
                    Vec::new(),
                    Unasked::default(),
                    Vec::new(),
                    unread,
                    read_since,
                    BTreeSet::new(),
                )
                .unwrap();
        }
        assert_eq!(store.calls().unread().unwrap(), [unread("e")], "{test}");
        assert_eq!(rows(store.path(), "call.db", "unread"), 2, "{test}");
    }
}

/// Of the calls a session itself made, by the last one of each prompt.
#[test]
fn the_prompts_of_a_session_are_told_from_a_moment_on_the_last_first() {
    let ledger = ledger("prompts_since");
    let store = store(&ledger);
    let made = |id: &str, of: &str, at: i64, in_session: &str, run: Run| {
        let mut made = Call::named(call(id));
        made.says(Statement {
            prompt: Some(prompt(of)),
            at: Some(Moment::at(at)),
            run,
            ..says(in_session)
        });
        made
    };
    let of_agent = Run::Agent {
        id: agent("a"),
        name: None,
    };
    let since = |at| {
        let calls = store.calls();
        calls.prompts_since(&session("s"), Moment::at(at)).unwrap()
    };
    assert!(since(0).is_empty());
    assert!(!store.path().exists());
    take(
        &store,
        vec![
            made("1", "long", 1, "s", Run::Main),
            made("2", "short", 2, "s", Run::Main),
            made("3", "long", 3, "s", Run::Main),
            made("4", "of_agent", 4, "s", of_agent),
            made("5", "elsewhere", 5, "t", Run::Main),
        ],
    );
    assert_eq!(since(0), [prompt("long"), prompt("short")]);
    assert_eq!(since(3), [prompt("long")]);
    assert!(since(4).is_empty());
    let made_in = |of: &str| {
        let (made, _) = store.calls().made_in(&session("s"), &prompt(of)).unwrap();
        let ids = made.iter().map(|made| made.id().as_str().to_string());
        ids.collect::<BTreeSet<_>>()
    };
    let long = ["1", "3"].map(|id| call(id).as_str().to_string());
    assert_eq!(made_in("long"), BTreeSet::from(long));
    assert!(made_in("of_agent").is_empty() && made_in("elsewhere").is_empty());
}

#[test]
fn a_source_that_says_two_things_is_kept_with_both() {
    let ledger = ledger("disputed");
    let store = store(&ledger);
    let mut disputed = Call::named(call("two"));
    let of = disputed.asked_for(tool("t"));
    of.is_of(ToolName::new("Bash").unwrap());
    of.is_of(ToolName::new("Edit").unwrap());
    let hash = || CommitHash::new("a1b2").unwrap();
    of.made(hash(), Some(How::New));
    of.made(hash(), Some(How::Amended));
    take(&store, vec![disputed.clone()]);
    assert_eq!(held(&store, "two"), [disputed]);

    let mut subagent = Subagent::named(key("s", "a"));
    subagent.began_in(prompt("p"));
    subagent.began_in(prompt("q"));
    store.subagents().take(vec![subagent.clone()]).unwrap();
    let one = BTreeSet::from([session("s")]);
    assert_eq!(store.subagents().of_sessions(&one).unwrap(), [subagent]);
}

#[test]
fn what_sources_say_of_a_subagent_is_joined_and_two_that_differ_stay_two() {
    let ledger = ledger("subagent");
    let store = store(&ledger);
    let told = |tell: &dyn Fn(&mut Subagent)| {
        let mut one = Subagent::named(key("s", "a"));
        tell(&mut one);
        one
    };
    let mut subagents = store.subagents();
    let of = || {
        let one = BTreeSet::from([session("s")]);
        store.subagents().of_sessions(&one).unwrap()
    };
    let bare = Subagent::named(key("s", "bare"));
    subagents.take(vec![bare.clone()]).unwrap();
    subagents
        .take(vec![told(&|one| one.began_in(prompt("p")))])
        .unwrap();
    subagents
        .take(vec![told(&|one| one.is_under(Parent::Main))])
        .unwrap();
    subagents
        .take(vec![told(&|one| one.is_under(Parent::Main))])
        .unwrap();
    subagents
        .take(vec![told(&|one| {
            one.started_by(tool("t"), KnownBy::SameId)
        })])
        .unwrap();
    let whole = told(&|one| {
        one.began_in(prompt("p"));
        one.is_under(Parent::Main);
        one.started_by(tool("t"), KnownBy::SameId);
    });
    assert_eq!(of(), [whole, bare]);

    let under = told(&|one| one.is_under(Parent::Agent(agent("b"))));
    subagents.take(vec![under]).unwrap();
    assert!(of()[0].parent().is_err());
    assert!(of()[0].starter().is_ok());
}

#[test]
fn a_batch_of_labels_is_kept_whole_or_not_at_all() {
    let ledger = ledger("batch");
    let store = store(&ledger);
    let mut labels = store.labels();
    let subjects = on(&[Subject::Session(session("s")), Subject::Prompt(prompt("p"))]);
    let before = labels.of(&subjects).unwrap();
    // The later of two on one slot takes the place of the earlier, within one batch too.
    let first = batch(before.clone(), &["#a", "#b"], 1);
    assert_eq!(labels.add(first).unwrap(), Written::Kept);

    // One of the two subjects was labelled since it was read.
    let mut stale = before;
    stale[0] = labels.of(&subjects).unwrap().swap_remove(0);
    let late = batch(stale, &["#a", "#c"], 10);
    assert_eq!(labels.add(late).unwrap(), Written::Moved);

    assert_eq!(rows(store.path(), "label.db", "label"), 4);
    let sets = labels.all().unwrap();
    assert_eq!(sets, labels.of(&subjects).unwrap());
    assert!(sets.iter().all(|set| set.holding().count() == 2));
}

#[test]
fn an_account_is_read_back_with_the_ids_it_was_given_by() {
    use tokenprobe_core::domain::label::{Asked, Batch, Says};
    use tokenprobe_core::domain::words::LabelId;

    let ledger = ledger("account");
    let store = store(&ledger);
    let mut labels = store.labels();
    let subject = on(&[Subject::MadeWith(tool("t"))]);
    let given = chart(1).look().give(AccountId::of(3)).unwrap();
    let mut give = |asked: Asked, id: u128| {
        let sets = labels.of(&subject).unwrap();
        let batch = Batch::give(sets, &[asked], vec![LabelId::of(id)], &evidence());
        assert_eq!(labels.add(batch.unwrap()).unwrap(), Written::Kept);
        labels.of(&subject).unwrap().swap_remove(0)
    };
    let set = give(Asked::Give(given), 1);
    assert!(gives_account(&set));
    let label = set.holding().next().unwrap();
    assert_eq!(label.says(), &Says::Gives(given.at()));
    assert_eq!(label.evidence(), &evidence());

    let set = give(Asked::TakeBack, 2);
    assert!(!gives_account(&set));
    assert_eq!(
        set.holding().next().unwrap().replaces(),
        Some(LabelId::of(1))
    );
    let set = give(Asked::NoTag(tag("#a")), 3);
    assert_eq!(set.holding().count(), 2);
}

/// An estimate goes beside a record and not in its place, and a correction is read back as one. An
/// older program writes none, and no such column.
#[test]
fn an_estimate_and_a_correction_are_kept_for_what_they_are() {
    use tokenprobe_core::domain::evidence::{Evidence, Warrant};
    use tokenprobe_core::domain::label::{Asked, Batch};
    use tokenprobe_core::domain::words::LabelId;

    let ledger = ledger("corrects");
    let store = store(&ledger);
    let mut labels = store.labels();
    let subject = on(&[Subject::Prompt(prompt("p"))]);
    let given = chart(1).look().give(AccountId::of(3)).unwrap();
    let mut give = |asked: Asked, id: u128, warrant, corrects| {
        let evidence = Evidence {
            warrant,
            corrects,
            ..evidence()
        };
        let sets = labels.of(&subject).unwrap();
        let batch = Batch::give(sets, &[asked], vec![LabelId::of(id)], &evidence);
        assert_eq!(labels.add(batch.unwrap()).unwrap(), Written::Kept);
        let set = labels.of(&subject).unwrap().swap_remove(0);
        let held = set.holding().next().unwrap();
        (held.id(), held.evidence().corrects)
    };
    let (record, estimate) = (Warrant::AtWork, Warrant::Afterwards);
    let account = || Asked::Give(given);
    assert_eq!(give(account(), 1, record, false), (LabelId::of(1), false));
    let taken = give(Asked::TakeBack, 2, estimate, false);
    assert_eq!(taken, (LabelId::of(1), false));
    let taken = give(Asked::TakeBack, 3, estimate, true);
    assert_eq!(taken, (LabelId::of(3), true));

    let db = rusqlite::Connection::open(store.path().join("label.db")).unwrap();
    let count = "SELECT COUNT(*) FROM label WHERE corrects IS NULL";
    let without: i64 = db.query_row(count, [], |row| row.get(0)).unwrap();
    assert_eq!(without, 2);
}

/// What is kept of a label says by what it is known, and the strength beside it is what the rule
/// makes of that: an older program reads it. Read again, the label follows what it rests on, also
/// where another strength stands beside it; and one of a file from before that was kept is as sure
/// as it was written.
#[test]
fn a_label_is_read_by_what_it_rests_on_and_else_by_the_strength_that_was_written() {
    use tokenprobe_core::domain::evidence::{Evidence, Warrant};
    use tokenprobe_core::domain::label::{Asked, Batch};
    use tokenprobe_core::domain::words::LabelId;

    let ledger = ledger("warrant");
    let store = store(&ledger);
    let mut labels = store.labels();
    for (number, warrant) in (1..).zip(Warrant::all()) {
        let subject = on(&[Subject::MadeWith(tool(warrant.word()))]);
        let evidence = Evidence {
            warrant,
            ..evidence()
        };
        let sets = labels.of(&subject).unwrap();
        let asked = [Asked::Tag(tag("#a"))];
        let batch = Batch::give(sets, &asked, vec![LabelId::of(number)], &evidence);
        assert_eq!(labels.add(batch.unwrap()).unwrap(), Written::Kept);
    }
    let held = |labels: &dyn LabelRepository| {
        let all = labels.all().unwrap();
        let mut held: Vec<(String, Warrant)> = all
            .iter()
            .flat_map(|set| set.holding())
            .map(|label| (label.subject().id().to_string(), label.evidence().warrant))
            .collect();
        held.sort();
        held
    };
    let db = rusqlite::Connection::open(store.path().join("label.db")).unwrap();
    let mut read = db.prepare("SELECT warrant, strength FROM label").unwrap();
    let written = read.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    });
    for (warrant, strength) in written.unwrap().map(Result::unwrap) {
        let warrant = Warrant::of_word(&warrant).unwrap();
        assert_eq!(strength, warrant.strength().word(), "{warrant:?}");
    }
    drop(read);

    // The strength beside it says otherwise: what it rests on is followed.
    let kept = held(&labels);
    db.execute_batch("UPDATE label SET strength = 'record'")
        .unwrap();
    assert_eq!(held(&labels), kept);

    // A file of the steps an older program made has no such column.
    db.execute_batch(
        "UPDATE label SET strength = CASE warrant
             WHEN 'at_work' THEN 'record' WHEN 'same_id' THEN 'record' ELSE 'estimate' END;
         ALTER TABLE label DROP COLUMN warrant;",
    )
    .unwrap();
    let form: i64 = db
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    db.pragma_update(None, "user_version", form - 1).unwrap();
    drop(db);
    let reopened = crate::common::store(&ledger);
    let found = held(&reopened.labels());
    // Of one given with a tool call, which is all there is here.
    let expected = [
        ("afterwards", Warrant::ById(KnownBy::PutTogether)),
        ("at_work", Warrant::ById(KnownBy::SameId)),
        ("out_of_text", Warrant::ById(KnownBy::PutTogether)),
        ("put_together", Warrant::ById(KnownBy::PutTogether)),
        ("same_id", Warrant::ById(KnownBy::SameId)),
    ];
    assert_eq!(
        found,
        expected.map(|(id, warrant)| (id.to_string(), warrant))
    );
}

/// A newer program can keep a word this one does not know of how the id of a tool call is known.
/// The rows are not stopped by it: it is an estimate.
#[test]
fn what_is_known_in_a_word_that_is_not_known_is_an_estimate() {
    use tokenprobe_core::domain::evidence::Strength;

    let ledger = ledger("known_by");
    let store = store(&ledger);
    let mut one = Subagent::named(key("s", "a"));
    one.started_by(tool("t"), KnownBy::PutTogether);
    store.subagents().take(vec![one]).unwrap();
    let db = rusqlite::Connection::open(store.path().join("subagent.db")).unwrap();
    for word in ["'carried_by_hand'", "NULL"] {
        db.execute_batch(&format!("UPDATE seems_started_by SET known_by = {word}"))
            .unwrap();
        let of = BTreeSet::from([session("s")]);
        let read = crate::common::store(&ledger)
            .subagents()
            .of_sessions(&of)
            .unwrap();
        let starter = read[0].starter();
        assert_eq!(starter, Ok((&tool("t"), Strength::Estimate)), "{word}");
    }
}

#[test]
fn a_tool_call_the_hook_placed_is_found_by_its_prompt() {
    let ledger = ledger("placed");
    let store = store(&ledger);
    let place = |id: &str| BTreeSet::from([Placed::InPrompt(prompt(id))]);
    let mut labels = store.labels();
    let subject = Subject::MadeWith(tool("t"));
    labels
        .place(tool("t"), Placed::InPrompt(prompt("p")))
        .unwrap();
    labels
        .place(tool("t"), Placed::InPrompt(prompt("p")))
        .unwrap();
    labels
        .place(tool("u"), Placed::InAgent(agent("a")))
        .unwrap();
    let sets = labels.of(&on(std::slice::from_ref(&subject))).unwrap();
    labels.add(batch(sets, &["#a"], 1)).unwrap();

    let given = labels.placed_in(&place("p")).unwrap();
    assert_eq!(given.len(), 1);
    assert_eq!(given[0].subject(), &subject);
    assert_eq!(given[0].placed(), Some(&Placed::InPrompt(prompt("p"))));
    assert_eq!(given[0].holding().count(), 1);
    assert!(labels.placed_in(&place("q")).unwrap().is_empty());
    assert_eq!(labels.all().unwrap(), given);
    let since = |at| store.labels().unplaced_since(Moment::at(at)).unwrap();
    let at = evidence().at.nanos();
    assert!(since(at).is_empty());
    let nowhere = BTreeSet::from([Subject::MadeWith(tool("nowhere"))]);
    let sets = labels.of(&nowhere).unwrap();
    labels.add(batch(sets, &["#b"], 2)).unwrap();
    assert_eq!(since(at), labels.of(&nowhere).unwrap());
    assert!(since(at + 1).is_empty());

    // The hook says another prompt of it: neither is chosen.
    labels
        .place(tool("t"), Placed::InPrompt(prompt("q")))
        .unwrap();
    assert_eq!(labels.placed_in(&place("p")).unwrap()[0].placed(), None);
}

#[test]
fn labels_that_many_processes_give_at_once_are_all_kept() {
    const PROCESSES: u128 = 20;
    let ledger = ledger("many");
    // The first of them makes the store, whichever it is. Each has files of its own open.
    thread::scope(|scope| {
        for number in 0..PROCESSES {
            let ledger = &ledger;
            scope.spawn(move || {
                let mut labels = store(ledger).labels();
                let own = on(&[Subject::Session(session(&format!("s{number}")))]);
                let batch = batch(labels.of(&own).unwrap(), &["#a"], number * 100);
                assert_eq!(labels.add(batch).unwrap(), Written::Kept);

                let shared = on(&[Subject::Session(session("shared"))]);
                let tag = format!("#t{number}");
                for again in 1.. {
                    let sets = labels.of(&shared).unwrap();
                    let batch =
                        crate::common::batch(sets, &["#same", &tag], number * 100 + again * 2);
                    if labels.add(batch).unwrap() == Written::Kept {
                        break;
                    }
                }
            });
        }
    });
    let sets = store(&ledger).labels().all().unwrap();
    assert_eq!(sets.len() as u128, PROCESSES + 1);
    let shared = Subject::Session(session("shared"));
    let shared = sets.iter().find(|set| set.subject() == &shared).unwrap();
    assert_eq!(shared.holding().count() as u128, PROCESSES + 1);
}

#[test]
fn a_file_that_is_damaged_loses_its_aggregate_alone_and_says_which() {
    let ledger = ledger("damaged");
    let store = store(&ledger);
    take(&store, vec![full("c")]);
    std::fs::remove_file(store.path().join("call.db-wal")).ok();
    std::fs::remove_file(store.path().join("call.db-shm")).ok();
    std::fs::write(
        store.path().join("call.db"),
        "no database at all".repeat(99),
    )
    .unwrap();

    let mut labels = store.labels();
    let subject = on(&[Subject::Session(session("s"))]);
    let batch = batch(labels.of(&subject).unwrap(), &["#a"], 1);
    assert_eq!(labels.add(batch).unwrap(), Written::Kept);

    let failed = store.calls().sessions().unwrap_err().why.to_string();
    for said in ["call.db", "the calls", "import"] {
        assert!(failed.contains(said), "{said}: {failed}");
    }
}

#[test]
fn a_chart_and_the_choice_of_it_are_kept_together_and_not_over_another_write() {
    let ledger = ledger("chart");
    let store = store(&ledger);
    let mut charts = store.charts();
    let (first, second) = (charts.revision().unwrap(), charts.revision().unwrap());
    let own = chart(1);
    let chosen = own.look().choose();
    let kept = own.look().clone();
    assert_eq!(
        charts.keep(first, Some(own), Some(chosen)).unwrap(),
        Written::Kept
    );
    assert_eq!(charts.chart(ChartId::of(1)).unwrap(), Some(kept.clone()));
    assert_eq!(charts.in_use().unwrap().unwrap().chart(), ChartId::of(1));
    assert_eq!(charts.chart(ChartId::of(9)).unwrap(), None);

    // Read before the first was kept.
    let other = chart(10);
    assert_eq!(
        charts.keep(second, Some(other), None).unwrap(),
        Written::Moved
    );
    assert_eq!(charts.all().unwrap(), std::slice::from_ref(&kept));

    let next = kept.change(signed(5), vec![add(6, "test")]).unwrap();
    let expected = next.look().clone();
    let after = charts.revision().unwrap();
    assert_eq!(charts.keep(after, Some(next), None).unwrap(), Written::Kept);
    assert_eq!(charts.all().unwrap(), [expected]);
}

#[test]
fn the_charts_come_in_the_order_of_their_ids() {
    let ledger = ledger("chart-order");
    let mut charts = store(&ledger).charts();
    for id in [1 << 100, 1, 1 << 64] {
        let after = charts.revision().unwrap();
        charts.keep(after, Some(chart(id)), None).unwrap();
    }
    let ids = charts
        .all()
        .unwrap()
        .into_iter()
        .map(|chart| chart.id().number());
    assert_eq!(ids.collect::<Vec<_>>(), [1, 1 << 64, 1 << 100]);
}

#[test]
fn the_last_rules_are_in_place_and_not_put_over_others() {
    let ledger = ledger("rules");
    let store = store(&ledger);
    let mut rules = store.rules();
    let used = chart(1).keep();
    let nothing = Rules::kept(placing(0), ChartId::of(0), Vec::new());
    let place = |id: u128, name: &str| {
        let when = When::new(
            Some(Model::new("m").unwrap()),
            None,
            Some(Purpose::new("title").unwrap()),
        );
        let wanted = vec![Wanted {
            name: RuleName::new(name).unwrap(),
            when: when.unwrap(),
            account: AccountId::of(3),
        }];
        Rules::place(&nothing, &used, wanted, placing(id))
            .unwrap()
            .unwrap()
    };
    let (first, second) = (rules.revision().unwrap(), rules.revision().unwrap());
    assert_eq!(rules.put(first, place(1, "one")).unwrap(), Written::Kept);
    assert_eq!(rules.put(second, place(2, "two")).unwrap(), Written::Moved);
    assert_eq!(rules.in_place().unwrap(), Some(place(1, "one").keep()));

    let after = rules.revision().unwrap();
    assert_eq!(rules.put(after, place(3, "three")).unwrap(), Written::Kept);
    assert_eq!(rules.in_place().unwrap(), Some(place(3, "three").keep()));
}

fn placing(id: u128) -> Placing {
    Placing {
        id: RulesId::of(id),
        by: me(),
        at: Moment::at(3),
    }
}

fn table(line: &str, price: &str) -> Unkept<PriceTable<Sound>> {
    let rates = |input: &str| {
        let price = |text: &str| Price::new(text).unwrap();
        Rates {
            input: price(input),
            output: price("15"),
            cache_read: price("0.000001"),
            cache_write_five_minutes: price("3.75"),
            cache_write_one_hour: price("18446744073709.551615"),
        }
    };
    let prices = vec![Priced {
        model: Model::new("m").unwrap(),
        from: Some(Moment::at(1)),
        until: None,
        rates: rates(price),
        over: Some((200_000, rates("0"))),
    }];
    let (line, basis) = (LineId::new(line).unwrap(), Basis::new("a page").unwrap());
    let draft = PriceTable::draft(line, basis, me(), Moment::at(2), prices);
    draft.check().unwrap().register(None).unwrap()
}

#[test]
fn a_price_table_is_kept_exactly_and_the_later_one_of_a_line_holds() {
    let ledger = ledger("price");
    let mut prices = store(&ledger).prices();
    prices.put(table("own", "2.50")).unwrap();
    prices.put(table("also", "3")).unwrap();
    prices.put(table("own", "4")).unwrap();
    let all = [table("also", "3").keep(), table("own", "4").keep()];
    assert_eq!(prices.all().unwrap(), all);
}

#[test]
fn the_later_group_of_a_name_holds() {
    let ledger = ledger("group");
    let mut groups = store(&ledger).groups();
    let say = |name: &str, tags: &[&str]| {
        let tags = tags.iter().map(|text| tag(text)).collect();
        Group::say(None, GroupName::new(name).unwrap(), tags).unwrap()
    };
    groups.put(say("b", &["#a"])).unwrap();
    groups.put(say("a", &["#issue:1"])).unwrap();
    groups.put(say("b", &[])).unwrap();
    let all = [say("a", &["#issue:1"]).keep(), say("b", &[]).keep()];
    assert_eq!(groups.all().unwrap(), all);
}

#[test]
fn a_file_that_another_process_keeps_locked_is_said_to_be() {
    let ledger = ledger("locked");
    let mut groups = store(&ledger).groups();
    let say = || Group::say(None, GroupName::new("a").unwrap(), BTreeSet::new()).unwrap();
    groups.put(say()).unwrap();
    let store = Store::of(&ledger, Duration::from_millis(50));
    let other = rusqlite::Connection::open(store.path().join("group.db")).unwrap();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();

    let failed = store.groups().put(say()).unwrap_err().why.to_string();
    assert!(failed.contains("locked by another process"), "{failed}");
    // Neither a reader nor the file of another aggregate waits for it.
    assert_eq!(store.groups().all().unwrap().len(), 1);
    store.prices().put(table("own", "1")).unwrap();
}

#[test]
fn a_file_of_a_newer_form_is_refused_and_one_with_more_steps_is_not() {
    let ledger = ledger("newer");
    let store = store(&ledger);
    let say = || Group::say(None, GroupName::new("a").unwrap(), BTreeSet::new()).unwrap();
    store.groups().put(say()).unwrap();
    let form = |form: i64| {
        let db = rusqlite::Connection::open(store.path().join("group.db")).unwrap();
        db.pragma_update(None, "user_version", form).unwrap();
    };
    form(1900);
    assert_eq!(store.groups().all().unwrap().len(), 1);
    store.groups().put(say()).unwrap();

    form(2001);
    for failed in [store.groups().all().err(), store.groups().put(say()).err()] {
        let failed = failed.unwrap().why.to_string();
        assert!(failed.contains("newer tokenprobe"), "{failed}");
        assert!(failed.contains("group.db"), "{failed}");
    }
    assert!(store.prices().all().unwrap().is_empty());
}

/// How a record stood, in the session `s`.
fn mark(of: Option<&str>, size: u64) -> Mark {
    Mark {
        session: session("s"),
        agent: of.map(agent),
        size,
        modified: Moment::at(size.cast_signed()),
        beside: 1,
    }
}

fn take_with(store: &Store, mark: Mark, calls: Vec<Call>) -> Result<(), String> {
    let nothing = (Unasked::default(), Vec::new());
    let taken = store.calls_with(mark).take(
        calls,
        nothing.0,
        Vec::new(),
        nothing.1,
        BTreeSet::new(),
        BTreeSet::new(),
    );
    taken.map_err(|failed| failed.why.to_string())
}

#[test]
fn what_a_record_told_and_how_far_it_was_read_are_kept_together_or_not_at_all() {
    let ledger = ledger("followed");
    let store = store(&ledger);
    let marks = || store.followed().of(&session("s")).unwrap();
    assert!(marks().is_empty() && !store.path().exists());

    take_with(&store, mark(None, 5), vec![full("c")]).unwrap();
    take_with(&store, mark(Some("a"), 6), vec![full("d")]).unwrap();
    assert_eq!(marks(), [mark(None, 5), mark(Some("a"), 6)]);
    assert_eq!(held(&store, "c"), [full("c")]);
    // A record that says nothing more is read all the same, and the last mark is the one.
    take_with(&store, mark(None, 7), Vec::new()).unwrap();
    assert_eq!(marks(), [mark(None, 7), mark(Some("a"), 6)]);
    assert_eq!(store.followed().all().unwrap(), marks());
    assert!(store.followed().of(&session("other")).unwrap().is_empty());

    // The last thing the write does fails, and the calls before it are not kept either.
    let db = rusqlite::Connection::open(store.path().join("call.db")).unwrap();
    db.execute_batch(
        "CREATE TRIGGER refused BEFORE INSERT ON followed
         BEGIN SELECT RAISE(ABORT, 'refused'); END",
    )
    .unwrap();
    assert!(take_with(&store, mark(None, 8), vec![full("e")]).is_err());
    assert!(held(&store, "e").is_empty());
    assert_eq!(marks(), [mark(None, 7), mark(Some("a"), 6)]);
}

#[test]
fn since_when_records_are_followed_is_said_once() {
    let ledger = ledger("followed_since");
    let store = store(&ledger);
    let at = Moment::at;
    // Asking makes nothing; beginning does.
    assert_eq!(store.followed().since(at(1)).unwrap(), None);
    assert!(!store.path().exists());
    assert_eq!(store.followed().begin(at(2)).unwrap(), at(2));
    assert_eq!(store.followed().begin(at(3)).unwrap(), at(2));
    assert_eq!(store.followed().since(at(4)).unwrap(), Some(at(2)));
    // A file that something else made says it from when it is first asked.
    std::fs::remove_dir_all(store.path()).unwrap();
    take(&store, vec![full("c")]);
    assert_eq!(store.followed().since(at(5)).unwrap(), Some(at(5)));
    assert_eq!(store.followed().since(at(6)).unwrap(), Some(at(5)));
    // Who asks for what is said waits for no other process that writes.
    let other = rusqlite::Connection::open(store.path().join("call.db")).unwrap();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    assert_eq!(store.followed().begin(at(7)).unwrap(), at(5));
    assert_eq!(store.followed().since(at(8)).unwrap(), Some(at(5)));
}

#[test]
fn a_file_of_the_calls_from_before_the_marks_gets_them() {
    let ledger = ledger("before_followed");
    let store = store(&ledger);
    take(&store, vec![full("c")]);
    let db = rusqlite::Connection::open(store.path().join("call.db")).unwrap();
    db.execute_batch(
        "DROP TABLE followed; DROP TABLE followed_since;
         DROP TABLE client_statement; DROP TABLE in_turn; DROP TABLE asked_in;
         DROP TABLE asked_did; DROP TABLE followed_file; DROP TABLE strand;
         DROP TABLE made_on; DROP TABLE asked_on; DROP TABLE strand_step;
         DROP TABLE called_at;",
    )
    .unwrap();
    let form: i64 = db
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    // The step that made the marks, and the three after it.
    db.pragma_update(None, "user_version", form - 4).unwrap();
    drop(db);
    assert!(store.followed().all().unwrap().is_empty());
    take_with(&store, mark(None, 5), Vec::new()).unwrap();
    assert_eq!(store.followed().all().unwrap(), [mark(None, 5)]);
    assert_eq!(held(&store, "c"), [full("c")]);
}

#[cfg(unix)]
#[test]
fn the_store_is_its_owners_alone() {
    use std::os::unix::fs::PermissionsExt;

    let ledger = ledger("owner");
    let store = store(&ledger);
    let calls = store.calls();
    take(&store, vec![full("c")]);
    calls.sessions().unwrap();
    let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(store.path()), 0o700);
    // The files beside it are there as long as one has it open.
    for file in ["call.db", "call.db-wal", "call.db-shm"] {
        assert_eq!(mode(&store.path().join(file)), 0o600, "{file}");
    }
}

/// Something of every kind a delivery can tell, each member with a value.
fn everything() -> Told {
    let mut subagent = Subagent::named(key("s", "a"));
    subagent.started_by(tool("t"), KnownBy::SameId);
    subagent.is_under(Parent::Main);
    subagent.is_under(Parent::Agent(agent("b")));
    subagent.began_in(prompt("p"));
    let hash = CommitHash::new("a1b2").unwrap();
    let mut unasked = Unasked::default();
    unasked.made(tool("alone"), hash, Some(How::New));
    Told {
        calls: vec![full("c")],
        unasked,
        strands: vec![{
            let mut strand = Strand::named(StrandId::new("k").unwrap());
            strand.is_of(session("s"));
            strand.is_known_as(session("other"));
            strand
        }],
        subagents: vec![subagent],
        unread: vec![Unread {
            digest: Digest::new("d").unwrap(),
            size: 9,
            path: Way::Event,
            why: Reason::new("no JSON").unwrap(),
            at: Moment::at(7),
        }],
        // An import alone tells of one.
        read_since: BTreeSet::new(),
        seen: looks("s"),
    }
}

/// A look of each kind in a session: at a place that has each name, that has none, and of which none
/// could be told.
fn looks(in_session: &str) -> BTreeSet<Sighting> {
    let named = Stand {
        branch: Say::Is(BranchName::new("main").unwrap()),
        worktree: Say::Is(WorktreeName::new("tree").unwrap()),
        repo: Some(RepoName::new("acme/demo").unwrap()),
    };
    let without = Stand {
        branch: Say::Isnt,
        worktree: Say::Isnt,
        repo: None,
    };
    let untold = Stand {
        branch: Say::Unsaid,
        worktree: Say::Unsaid,
        repo: None,
    };
    let in_agent = Look::Asked {
        tool_call: tool("t"),
        within: Some(Placed::InAgent(agent("a"))),
    };
    let in_no_run = Look::Asked {
        tool_call: tool("u"),
        within: None,
    };
    let ended = Look::Ended(Placed::InPrompt(prompt("p")));
    let all = [(in_agent, named), (in_no_run, without), (ended, untold)];
    let all = all.into_iter().map(|(look, stand)| Sighting {
        session: session(in_session),
        look,
        stand,
    });
    all.collect()
}

/// Takes in what was seen, and nothing else.
fn see(store: &Store, seen: BTreeSet<Sighting>) {
    let mut calls = store.calls();
    calls
        .take(
            Vec::new(),
            Unasked::default(),
            Vec::new(),
            Vec::new(),
            BTreeSet::new(),
            seen,
        )
        .unwrap();
}

#[test]
fn what_was_seen_is_given_for_the_sessions_asked_for_alone() {
    let ledger = ledger("seen_in");
    let store = store(&ledger);
    // The same again adds nothing.
    for of in ["s", "other", "s"] {
        see(&store, looks(of));
    }
    let seen_in = |sessions: &[&str]| {
        let sessions = sessions.iter().map(|id| session(id)).collect();
        store.calls().seen_in(&sessions).unwrap()
    };
    assert_eq!(seen_in(&["s"]), looks("s"));
    assert_eq!(seen_in(&["other", "none"]), looks("other"));
    let both: BTreeSet<Sighting> = looks("s").into_iter().chain(looks("other")).collect();
    assert_eq!(seen_in(&["s", "other"]), both);
    assert!(seen_in(&["none"]).is_empty() && seen_in(&[]).is_empty());
}

/// As a program of another version, or a hand, could have written them.
#[test]
fn columns_of_a_look_that_do_not_go_together_are_refused() {
    let ledger = ledger("seen_refused");
    let store = store(&ledger);
    see(&store, looks("s"));
    let db = rusqlite::Connection::open(store.path().join("call.db")).unwrap();
    let put = |in_session: &str, columns: &str, values: &str| {
        let add =
            format!("INSERT INTO seen (said, session, {columns}) VALUES (x'00', ?1, {values})");
        db.execute(&add, [in_session]).unwrap();
        store
            .calls()
            .seen_in(&BTreeSet::from([session(in_session)]))
    };
    for (what, columns, values) in [
        (
            "two runs",
            "tool_call, agent, prompt, look",
            "'t', 'a', 'p', 'asked'",
        ),
        ("asked for no tool call", "prompt, look", "'p', 'asked'"),
        ("the end of no run", "look", "'ended'"),
        (
            "the end of a tool call",
            "tool_call, prompt, look",
            "'t', 'p', 'ended'",
        ),
        ("another look", "tool_call, look", "'t', 'later'"),
        (
            "another head",
            "tool_call, look, head",
            "'t', 'asked', 'later'",
        ),
        (
            "a branch and none",
            "tool_call, look, head, branch",
            "'t', 'asked', 'none', 'main'",
        ),
        (
            "another tree",
            "tool_call, look, tree",
            "'t', 'asked', 'later'",
        ),
    ] {
        let refused = put(what, columns, values).expect_err(what).why.to_string();
        assert!(refused.contains("no sighting"), "{what}: {refused}");
    }
    let right = put("right", "tool_call, look", "'t', 'asked'").unwrap();
    assert_eq!(right.len(), 1);
}

/// That a session made a call of this id.
fn one_call(id: &str) -> Told {
    let mut one = Call::named(call(id));
    one.says(says("s"));
    Told {
        calls: vec![one],
        ..Told::default()
    }
}

type Parts = (
    Vec<Call>,
    Unasked,
    Vec<Subagent>,
    Vec<Unread>,
    BTreeSet<Sighting>,
    Vec<Strand>,
);

fn parts(told: Told) -> Parts {
    let Told {
        calls,
        unasked,
        strands,
        subagents,
        unread,
        read_since: _,
        seen,
    } = told;
    (calls, unasked, subagents, unread, seen, strands)
}

/// Puts an event into the log as another program could.
fn put_event(store: &Store, kind: &str, data: &str) {
    let db = rusqlite::Connection::open(store.path().join("events.db")).unwrap();
    db.execute(
        "INSERT INTO events (stream, seq, epoch_ms, kind, schema_version, meta, data)
         SELECT stream, next_seq, 0, ?1, 1, '{}', ?2 FROM stream_seq",
        [kind, data],
    )
    .unwrap();
    db.execute("UPDATE stream_seq SET next_seq = next_seq + 1", [])
        .unwrap();
}

#[test]
fn what_is_received_is_read_back_as_it_was_told() {
    let ledger = ledger("received");
    let store = store(&ledger);
    let mut received = store.received();
    received.append(&everything()).unwrap();
    // Of a delivery that tells of no call, too.
    let tied = || {
        let mut named = Call::named(call("named"));
        named.asked_for(tool("t"));
        Told {
            calls: vec![named],
            ..Told::default()
        }
    };
    let unread = || Told {
        unread: everything().unread,
        ..Told::default()
    };
    received.append(&Told::default()).unwrap();
    let mut at = Position::default();
    let first = received.after(at).unwrap().unwrap();
    assert_eq!((first.unknown, first.known_to), (0, first.last));
    assert_eq!(first.last.since(at), 1);
    assert_eq!(parts(first.told), parts(everything()));
    at = first.last;
    let others: [fn() -> Told; 2] = [tied, unread];
    for told in others {
        received.append(&told()).unwrap();
        let next = received.after(at).unwrap().unwrap();
        assert_eq!(next.last.since(at), 1);
        assert_eq!(parts(next.told), parts(told()));
        at = next.last;
    }
    assert!(received.after(at).unwrap().is_none());
}

#[test]
fn where_nothing_was_received_there_is_nothing_to_take_in_and_nothing_is_made() {
    let ledger = ledger("nothing_received");
    let store = store(&ledger);
    let mut received = store.received();
    assert!(received.waiting().unwrap().is_none());
    assert!(received.after(Position::default()).unwrap().is_none());
    received.took(Position::default()).unwrap();
    assert!(!received.forget().unwrap());
    received.check().unwrap();
    assert!(!store.path().exists());
}

#[test]
fn what_is_not_known_is_counted_and_keeps_nothing_after_it_back() {
    let ledger = ledger("not_known");
    let store = store(&ledger);
    let mut received = store.received();
    received.append(&one_call("one")).unwrap();
    put_event(&store, "later", "{}");
    let tie = |id: &str| format!(r#"{{"tool_use":{{"call":"{id}","tool_call":"t"}}}}"#);
    for (id, later) in [
        ("table", r#"{"later":{"call":"c"}}"#),
        (
            "column",
            r#"{"site":{"call":"c","branch":"main","later":1}}"#,
        ),
        (
            "word",
            r#"{"made":{"call":"c","tool_call":"t","hash":"a1b2","how":"later"}}"#,
        ),
    ] {
        put_event(
            &store,
            "told",
            &format!(r#"{{"facts":[{later},{}]}}"#, tie(id)),
        );
    }
    received.append(&one_call("two")).unwrap();

    let batch = received.after(Position::default()).unwrap().unwrap();
    assert_eq!(batch.unknown, 4);
    assert_eq!(batch.known_to.since(Position::default()), 1);
    assert_eq!(batch.last.since(Position::default()), 6);
    let ids: Vec<&str> = batch
        .told
        .calls
        .iter()
        .map(|call| call.id().as_str())
        .collect();
    assert_eq!(ids, ["one", "table", "column", "word", "two"]);
}

/// An older program refuses a later form. When this fails after an update of the event log, the new
/// form takes another name, and what waits under the old one is taken in first.
#[test]
fn the_form_of_the_event_log_stays_as_it_is() {
    let ledger = ledger("event_log_form");
    let store = store(&ledger);
    store.received().append(&one_call("one")).unwrap();
    let db = rusqlite::Connection::open(store.path().join("events.db")).unwrap();
    let form: i64 = db
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(form, 5);
}

#[cfg(unix)]
#[test]
fn a_store_put_in_the_place_of_another_is_the_one_that_is_appended_to() {
    use std::os::unix::fs::PermissionsExt;

    let ledger = ledger("event_log_replaced");
    let store = store(&ledger);
    let mut received = store.received();
    received.append(&one_call("one")).unwrap();
    for file in ["events.db", "events.db-wal", "events.db-shm"] {
        let found = std::fs::metadata(store.path().join(file)).unwrap();
        assert_eq!(found.permissions().mode() & 0o777, 0o600, "{file}");
    }
    let away = store.path().with_extension("away");
    std::fs::rename(store.path(), &away).unwrap();
    received.append(&one_call("two")).unwrap();
    received.append(&one_call("three")).unwrap();
    assert_eq!(rows(&away, "events.db", "events"), 1);
    assert_eq!(rows(store.path(), "events.db", "events"), 2);
}

#[test]
fn events_that_were_taken_in_are_removed_once_there_are_enough_and_no_others() {
    let ledger = ledger("event_log_removed");
    let store = store(&ledger);
    let mut received = store.received();
    let told = one_call("one");
    for _ in 0..1001 {
        received.append(&told).unwrap();
    }
    let waiting = received.waiting().unwrap().unwrap();
    assert!(!received.forget().unwrap());
    assert_eq!(rows(store.path(), "events.db", "events"), 1001);
    received.took(waiting.last).unwrap();
    received.append(&told).unwrap();
    assert!(!received.forget().unwrap());
    assert_eq!(rows(store.path(), "events.db", "events"), 1);
    let waiting = received.waiting().unwrap().unwrap();
    assert_eq!(waiting.last.since(waiting.checkpoint), 1);
}

/// The event log tries for a part of the time alone; the delivery has all of it.
#[test]
fn a_delivery_waits_for_the_event_log_as_long_as_it_says() {
    let ledger = ledger("events_locked");
    let mut received = Store::of(&ledger, Duration::from_secs(4)).received();
    received.append(&one_call("one")).unwrap();
    let other = rusqlite::Connection::open(store(&ledger).path().join("events.db")).unwrap();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    let holds = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(2300));
        other.execute_batch("ROLLBACK").unwrap();
    });
    received.append(&one_call("two")).unwrap();
    holds.join().unwrap();
    received.close();
}

#[test]
fn a_damaged_event_log_is_said_with_what_to_do_and_costs_no_aggregate() {
    let ledger = ledger("event_log_damaged");
    let store = store(&ledger);
    take(&store, vec![full("c")]);
    let mut received = store.received();
    received.append(&one_call("one")).unwrap();
    // One that is still open would write over what is put there.
    received.close();
    let file = store.path().join("events.db");
    std::fs::write(file, "no database at all".repeat(99)).unwrap();
    for failed in [
        store.received().check().unwrap_err(),
        store.received().append(&one_call("two")).unwrap_err(),
    ] {
        let failed = failed.to_string();
        for said in ["events.db is damaged", "-wal", "-shm", "import", "purpose"] {
            assert!(failed.contains(said), "{said}: {failed}");
        }
    }
    assert_eq!(held(&store, "c"), [full("c")]);
}

pub(crate) fn rows(store: &Path, file: &str, table: &str) -> i64 {
    let db = rusqlite::Connection::open(store.join(file)).unwrap();
    let count = format!("SELECT COUNT(*) FROM {table}");
    db.query_row(&count, [], |row| row.get(0)).unwrap()
}
