//! That nothing of a field that is left out is written anywhere.
//!
//! ```text
//! rows with a value of its own in every field ─> all handed over ─> each value is there, and every
//!                                              │                    place of `form` was written
//!                                              └> one left out ──> none of its values is there
//! ```
//!
//! A word is made of the name of the field it is of, between two `=`, so what is looked for is that.
//! `marks` says which ids, numbers and times are of which field.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use tokenprobe_core::domain::aim::{Aim, One, Several};
use tokenprobe_core::domain::call::{
    CacheWriteSplit, Commit, Difference, How, Named, Path, Paths, Ran, Run, Site, Tokens, Whole,
    WorkPlace,
};
use tokenprobe_core::domain::evidence::Strength;
use tokenprobe_core::domain::label::Subject;
use tokenprobe_core::domain::offer::{Lack, Thing};
use tokenprobe_core::domain::price::{Absent, Price, PriceTable, Priced, Rates, Sound, Spent};
use tokenprobe_core::domain::provided;
use tokenprobe_core::domain::route::{Served, Stop, Way};
use tokenprobe_core::domain::row::{
    AskedBy, CallRow, Cost, Ground, Marks, Placed, Row, Source, ToolCallRow, Why,
};
use tokenprobe_core::domain::rules::{self, When};
use tokenprobe_core::domain::tag::Tag;
use tokenprobe_core::domain::told::Unsure;
use tokenprobe_core::domain::words::{
    AccountAt, AccountId, AccountName, AgentId, AgentName, Basis, BranchName, CallId, ChartId,
    ClientName, CommitHash, GroupName, LabelId, LineId, Model, Moment, PromptId, Purpose, RepoName,
    ReportedCost, RuleName, RulesId, SessionId, SkillName, ToolCallId, ToolName, VersionId,
    WorktreeName, Writer,
};
use uuid::Uuid;

use super::form::seen;
use super::handed::{Field, Handed};
use super::rows;
use super::spans::Spans;

/// The first second of the years that tell whose a time is.
const OF_THE_CALL: i64 = 1_609_459_200;
const OF_THE_ACCOUNT: i64 = 1_640_995_200;
const OF_THE_TAGS: i64 = 1_672_531_200;
const OF_THE_PRICES: i64 = 1_704_067_200;

/// The ids of the account and those of the tags.
const ACCOUNT: Range<u128> = 0xacc0..0xacc7;
const TAGS: Range<u128> = 0x7a60..0x7a66;

fn text(of: Field, n: u32) -> String {
    format!("={}={n}", of.name())
}

/// The n-th word of a field.
macro_rules! word {
    ($type:ident, $of:ident, $n:expr) => {
        $type::new(&text(Field::$of, $n)).expect("a word")
    };
}

fn moment(second: i64) -> Moment {
    Moment::at(second * 1_000_000_000)
}

fn tokens() -> Tokens {
    Tokens {
        input: 7_000_001,
        output: 7_000_002,
        cache_read: 7_000_003,
        cache_write: 7_000_004,
        cache_write_split: Some(CacheWriteSplit {
            five_minutes: 3_000_001,
            one_hour: 4_000_003,
        }),
    }
}

/// A line of prices of its own.
fn prices() -> PriceTable<Sound> {
    let price = || Price::new("1").expect("a price");
    let priced = Priced {
        model: word!(Model, Model, 1),
        from: None,
        until: None,
        rates: Rates {
            input: price(),
            output: price(),
            cache_read: price(),
            cache_write_five_minutes: price(),
            cache_write_one_hour: price(),
        },
        over: None,
    };
    let (line, basis) = (word!(LineId, Costs, 1), word!(Basis, Costs, 2));
    let (by, at) = (word!(Writer, Costs, 3), moment(OF_THE_PRICES));
    let table = PriceTable::draft(line, basis, by, at, vec![priced]);
    table.check().expect("a table")
}

fn computed() -> Cost {
    let (model, tokens) = (word!(Model, Model, 1), tokens());
    let spent = Spent {
        model: Some(&model),
        tokens: Some(&tokens),
        at: None,
    };
    Cost::Computed(prices().amount(&spent).expect("an amount"))
}

fn account_at() -> AccountAt {
    AccountAt {
        chart: ChartId::of(ACCOUNT.start),
        version: VersionId::of(ACCOUNT.start + 1),
        account: AccountId::of(ACCOUNT.start + 2),
    }
}

/// A label that gave the account, and has every member one can have.
fn label_of_the_account() -> Source {
    let at = moment(OF_THE_ACCOUNT);
    Source {
        by: word!(Writer, Account, 1),
        at: Some(at),
        strength: Strength::Estimate,
        ground: Ground::ByLabel {
            id: LabelId::of(ACCOUNT.start + 3),
            at,
            on: Subject::Prompt(word!(PromptId, Prompt, 1)),
            made_with: Some(word!(ToolCallId, ToolCall, 1)),
            corrects: true,
        },
    }
}

fn rule_of_the_account() -> Source {
    let at = moment(OF_THE_ACCOUNT);
    let (model, agent) = (word!(Model, Model, 2), word!(AgentName, Run, 1));
    let purpose = word!(Purpose, Purpose, 1);
    Source {
        by: word!(Writer, Account, 2),
        at: Some(at),
        strength: Strength::Estimate,
        ground: Ground::ByRule {
            name: word!(RuleName, Account, 3),
            rules: RulesId::of(ACCOUNT.start + 4),
            at,
            read: When::new(Some(model), Some(agent), Some(purpose)).expect("a rule"),
        },
    }
}

fn given(source: Source) -> Placed {
    Placed::Given {
        named: account_at(),
        account: AccountId::of(ACCOUNT.start + 5),
        path: vec![word!(AccountName, Account, 4)],
        retired: false,
        source,
    }
}

/// The tag of the n-th label.
fn tag_of_a_label(n: u32) -> Tag {
    Tag::new(&text(Field::Tags, n)).expect("a tag")
}

/// The tags of labels on every kind of subject, those of the work, and one the account has.
fn marks_of(placed: Placed, work: &Aim) -> Marks {
    let subjects = [
        Subject::Call(word!(CallId, Call, 1)),
        Subject::ToolCall(word!(ToolCallId, ToolCall, 2)),
        Subject::Agent(word!(AgentId, Run, 2)),
        Subject::Prompt(word!(PromptId, Prompt, 2)),
        Subject::Session(word!(SessionId, Session, 1)),
        Subject::MadeWith(word!(ToolCallId, ToolCall, 3)),
    ];
    let at = moment(OF_THE_TAGS);
    let mut tags: BTreeMap<Tag, BTreeSet<Source>> = BTreeMap::new();
    for (n, (id, on)) in (0..).zip(TAGS.zip(subjects)) {
        let source = Source {
            by: word!(Writer, Tags, 100),
            at: Some(at),
            strength: Strength::Record,
            ground: Ground::ByLabel {
                id: LabelId::of(id),
                at,
                on,
                made_with: Some(word!(ToolCallId, ToolCall, 4)),
                corrects: false,
            },
        };
        tags.entry(tag_of_a_label(n)).or_default().insert(source);
    }
    if let Placed::Given { named, source, .. } = &placed {
        let ground = Ground::OfAccount {
            named: *named,
            of: Box::new(source.clone()),
        };
        let source = Source {
            ground,
            ..source.clone()
        };
        let tag = Tag::new(&text(Field::Account, 5)).expect("a tag");
        tags.entry(tag).or_default().insert(source);
    }
    if let Aim::One(one) = work {
        for tag in one.tags() {
            let source = Source {
                by: provided::writer(),
                at: None,
                strength: one.strength(),
                ground: Ground::OfWork(one.clone()),
            };
            tags.entry(tag).or_default().insert(source);
        }
    }
    Marks {
        placed,
        tags,
        groups: BTreeSet::from([word!(GroupName, Groups, 1)]),
    }
}

fn worktree(n: u32) -> WorkPlace {
    WorkPlace::Worktree(Named {
        name: word!(WorktreeName, Worktree, n),
        repo: Some(word!(RepoName, Repo, n)),
    })
}

fn branch(n: u32) -> Named<BranchName> {
    Named {
        name: word!(BranchName, Branch, n),
        repo: Some(word!(RepoName, Repo, n)),
    }
}

fn whole(run: Run, paths: Paths) -> Whole {
    let differs = |input| Tokens {
        input,
        cache_write_split: None,
        ..tokens()
    };
    Whole {
        id: word!(CallId, Call, 2),
        session: word!(SessionId, Session, 2),
        run: Ok(run),
        carried_prompt: Some(word!(PromptId, Prompt, 3)),
        model: Some(word!(Model, Model, 1)),
        purpose: Some(word!(Purpose, Purpose, 2)),
        at: Some(moment(OF_THE_CALL)),
        cost: Some(word!(ReportedCost, ReportedCost, 1)),
        tokens: Some(tokens()),
        paths,
        differences: vec![
            Difference::Tokens(vec![
                (Path::Event, differs(7_100_001)),
                (Path::Record, differs(7_100_002)),
            ]),
            Difference::Model(vec![(Path::Event, word!(Model, Model, 3))]),
            Difference::Session(vec![(Path::Event, word!(SessionId, Session, 3))]),
            Difference::Run(vec![
                (Path::Event, None),
                (Path::Record, Some(word!(AgentId, Run, 3))),
            ]),
            Difference::Prompt(vec![(Path::Event, word!(PromptId, Prompt, 4))]),
        ],
        copied_in: BTreeSet::from([word!(SessionId, Session, 4)]),
        client: None,
    }
}

fn of_an_agent() -> Whole {
    let run = Run::Agent {
        id: word!(AgentId, Run, 4),
        name: Some(word!(AgentName, Run, 5)),
    };
    whole(run, Paths::Both)
}

fn served() -> Served {
    Served::Prompt {
        id: word!(PromptId, Prompt, 5),
        way: Way::Records,
        through: vec![word!(AgentId, Run, 6)],
        continued: vec![word!(PromptId, Prompt, 6)],
    }
}

fn stopped() -> Served {
    Served::Stopped {
        why: Stop::Disputed,
        at: Some(word!(AgentId, Run, 7)),
    }
}

fn call(whole: Whole, served: Served, placed: Placed, work: Aim) -> CallRow {
    CallRow {
        carried: whole.carried_prompt.clone(),
        whole,
        served,
        started_by: Some((word!(ToolCallId, ToolCall, 5), Strength::Estimate)),
        site: Site {
            branch: Some(word!(BranchName, Branch, 1)),
            worktree: Some(word!(WorktreeName, Worktree, 1)),
            repo: Some(word!(RepoName, Repo, 1)),
        },
        skill: Some(Ran {
            name: word!(SkillName, Skill, 1),
            by: Some(word!(ToolCallId, ToolCall, 6)),
        }),
        costs: BTreeMap::from([
            (
                LineId::new("reported").expect("a line"),
                Ok(Cost::Reported(word!(ReportedCost, ReportedCost, 1))),
            ),
            (word!(LineId, Costs, 1), Ok(computed())),
            (word!(LineId, Costs, 4), Err(Absent::NoModel)),
        ]),
        marks: marks_of(placed, &work),
        work,
        lacks: BTreeMap::from([
            (Thing::LaterInstruction, Lack::NoId),
            (Thing::CacheLifetime, Lack::NotRead),
            (Thing::Purpose, Lack::NotTold),
        ]),
    }
}

fn tool_call(asked_by: Whole, served: Served, placed: Placed, work: Aim) -> ToolCallRow {
    let commit = Commit {
        hash: CommitHash::new("c0337e57ed").expect("a hash"),
        how: Some(How::New),
    };
    ToolCallRow {
        id: word!(ToolCallId, ToolCall, 7),
        tool: Some(word!(ToolName, Tool, 1)),
        asked_by: AskedBy::Call {
            whole: asked_by,
            served,
            started_by: Some((word!(ToolCallId, ToolCall, 8), Strength::Record)),
        },
        made: vec![commit],
        marks: marks_of(placed, &work),
        work,
        lacks: BTreeMap::from([(Thing::AskedBy, Lack::NoId)]),
    }
}

/// Rows that together have something in every place there is.
fn all() -> Vec<Row> {
    let in_prompt = Aim::One(One::Prompt {
        id: word!(PromptId, Prompt, 7),
        place: worktree(2),
    });
    let of_a_branch = Aim::One(One::Branch(branch(2)));
    let places = BTreeSet::from([worktree(3), worktree(4)]);
    let branches = BTreeSet::from([branch(3), branch(4)]);
    let other_chart = Why::OtherChart(ChartId::of(ACCOUNT.start + 6));
    let not_observed = Why::NotObserved(word!(RuleName, Account, 6), rules::Field::Model);
    let main = |paths| whole(Run::Main, paths);
    let calls = [
        call(
            of_an_agent(),
            served(),
            given(label_of_the_account()),
            in_prompt.clone(),
        ),
        call(
            main(Paths::EventsAlone),
            stopped(),
            given(rule_of_the_account()),
            of_a_branch,
        ),
        call(
            main(Paths::RecordsAlone),
            stopped(),
            Placed::Unlabelled(other_chart),
            Aim::Several(Several::WorkedOn(places)),
        ),
        // One of which it cannot be said which run it is of.
        call(
            Whole {
                run: Err(Unsure::NotSeen),
                ..main(Paths::EventsAlone)
            },
            stopped(),
            Placed::Unlabelled(Why::NoCall),
            Aim::Untold,
        ),
    ];
    let tool_calls = [
        tool_call(
            of_an_agent(),
            served(),
            given(rule_of_the_account()),
            in_prompt,
        ),
        tool_call(
            main(Paths::Both),
            stopped(),
            Placed::Unlabelled(not_observed),
            Aim::Several(Several::Branch(branches)),
        ),
    ];
    let calls = calls.into_iter().map(|row| Row::Call(Box::new(row)));
    let tool_calls = tool_calls.into_iter();
    let tool_calls = tool_calls.map(|row| Row::ToolCall(Box::new(row)));
    calls.chain(tool_calls).collect()
}

/// What tells that something of the field is written: its words, its name as that of a member, and
/// what no word can say.
fn marks(field: Field) -> Vec<String> {
    let ids = |ids: Range<u128>| ids.map(|id| Uuid::from_u128(id).to_string());
    let texts = |texts: &[&str]| -> Vec<String> { texts.iter().map(|s| s.to_string()).collect() };
    let word = format!("={}=", field.name());
    let mut marks = match field {
        Field::Serves => texts(&["tokenprobe.prompt."]),
        Field::Received => texts(&["tokenprobe.received_by"]),
        Field::Client => texts(&["tokenprobe.client"]),
        // The call that asked has the word of `call`: that it is gone from the rows of tool calls is seen
        // by a test of its own.
        Field::AskedBy => Vec::new(),
        // The time a label was given at is written under the same name.
        Field::At => return texts(&["2021-01-01"]),
        Field::Work => texts(&["#worktree:=", "#branch:=", "#repo:="]),
        Field::Made => texts(&["c0337e57ed"]),
        Field::Tokens => texts(&["700000", "710000", "300000", "400000", "21000008"]),
        Field::Costs => {
            let Cost::Computed(amount) = computed() else {
                unreachable!("it is computed")
            };
            vec![word, amount.to_string(), "2024-01-01".to_string()]
        }
        Field::Account => {
            let chart = Uuid::from_u128(provided::CHART.number()).to_string();
            let more = [word, chart, "2022-01-01".to_string()];
            ids(ACCOUNT).chain(more).collect()
        }
        Field::Tags => {
            let more = [word, "2023-01-01".to_string()];
            ids(TAGS).chain(more).collect()
        }
        Field::Call
        | Field::ToolCall
        | Field::Session
        | Field::Prompt
        | Field::Model
        | Field::Purpose
        | Field::Run
        | Field::Tool
        | Field::Skill
        | Field::Branch
        | Field::Worktree
        | Field::Repo
        | Field::ReportedCost
        | Field::Groups => vec![word],
    };
    marks.push(format!("\"{}\":", field.name()));
    marks
}

fn of_rows(handed: &Handed) -> String {
    let chart = provided::chart().expect("a chart");
    let mut lines = vec![rows::header(&chart, &[prices()], handed).to_string()];
    lines.extend(all().iter().map(|row| rows::row(row, handed).to_string()));
    lines.join("\n")
}

fn of_spans(handed: &Handed) -> String {
    let spans = Spans::of(handed.clone()).expect("the time is handed over");
    let lines = all().into_iter().filter_map(|row| match row {
        Row::Call(row) => spans.line(&row).expect("a count"),
        Row::ToolCall(_) => None,
    });
    let lines: Vec<String> = lines.map(|line| line.to_string()).collect();
    lines.join("\n")
}

fn handed(allow: Option<&[&str]>, deny: &[&str]) -> Handed {
    let texts = |names: &[&str]| -> Vec<String> { names.iter().map(|s| s.to_string()).collect() };
    Handed::of(allow.map(texts).as_deref(), &texts(deny)).expect("fields")
}

/// That nothing of the field is in what is written, and that it is named as left out.
fn has_nothing_of(field: Field, handed: &Handed) {
    let mut outputs = vec![of_rows(handed)];
    if handed.hands(Field::At) {
        outputs.push(of_spans(handed));
    }
    for output in outputs {
        for mark in marks(field) {
            let line = output.lines().find(|line| line.contains(&mark));
            assert!(line.is_none(), "{field:?} is left out: {mark} in {line:?}");
        }
        for line in output.lines().take(1) {
            let named = format!("\"{}\"", field.name());
            assert!(line.contains("left_out") && line.contains(&named));
        }
    }
}

/// Without this the tests below could look for what is never written. A place of `form` that no row
/// here has something in is one they say nothing of.
#[test]
fn the_rows_of_these_tests_have_something_in_every_place() {
    seen::taken();
    let handed = Handed::all();
    let rows = of_rows(&handed);
    let (seen, every) = (seen::taken(), seen::every());
    let missing: Vec<_> = every.difference(&seen).collect();
    assert!(missing.is_empty(), "nothing is written in {missing:?}");

    let both = format!("{rows}\n{}", of_spans(&handed));
    for field in Field::ALL {
        for mark in marks(*field) {
            assert!(both.contains(&mark), "{field:?}: {mark} is nowhere");
        }
    }
    assert!(!both.contains("left_out"));
}

#[test]
fn nothing_of_a_field_that_is_denied_is_written() {
    for field in Field::ALL {
        has_nothing_of(*field, &handed(None, &[field.name()]));
    }
}

#[test]
fn nothing_of_the_one_field_that_is_not_allowed_is_written() {
    for field in Field::ALL {
        let others = Field::ALL.iter().filter(|other| *other != field);
        let others: Vec<_> = others.map(|other| other.name()).collect();
        has_nothing_of(*field, &handed(Some(&others), &[]));
    }
}

/// A field that is allowed brings nothing of the others along, such as a tag that is made of them.
#[test]
fn a_field_that_is_allowed_alone_brings_no_other_along() {
    for field in Field::ALL {
        let alone = handed(Some(&[field.name()]), &[]);
        let with_the_time = handed(Some(&[field.name(), "at"]), &[]);
        for handed in [alone, with_the_time] {
            for other in Field::ALL.iter().filter(|other| !handed.hands(**other)) {
                has_nothing_of(*other, &handed);
            }
        }
    }
}

#[test]
fn with_no_field_allowed_a_row_says_what_it_is_of_and_no_more() {
    let none = handed(Some(&[]), &[]);
    for row in all() {
        let of = match &row {
            Row::Call(_) => "call",
            Row::ToolCall(_) => "tool_call",
        };
        let written = rows::row(&row, &none);
        assert_eq!(written, serde_json::json!({ "row": of }));
    }
}

/// A member that is left out is not named as one the agent does not offer.
#[test]
fn what_is_left_out_is_not_named_as_not_offered() {
    let row = call(
        of_an_agent(),
        served(),
        given(label_of_the_account()),
        Aim::Untold,
    );
    let row = Row::Call(Box::new(row));
    let written = |handed: &Handed| rows::row(&row, handed)["not_offered"].clone();
    let all = serde_json::json!({
        "purpose": "not_told",
        "serves.prompt": "no_id",
        "tokens.cache_write_split": "not_read",
    });
    assert_eq!(written(&Handed::all()), all);
    let two = serde_json::json!({ "serves.prompt": "no_id" });
    assert_eq!(written(&handed(None, &["tokens", "purpose"])), two);
    let none = handed(None, &["tokens", "purpose", "prompt"]);
    assert_eq!(written(&none), serde_json::Value::Null);
}

/// A tag a person or an agent gave stays, whatever it names.
#[test]
fn a_tag_of_a_label_stays_where_the_one_made_of_the_work_is_left_out() {
    let work = Aim::One(One::WorkedOn(worktree(2)));
    let made = Tag::new(&format!("worktree:{}", text(Field::Worktree, 2))).expect("a tag");
    let mut marks = marks_of(given(label_of_the_account()), &work);
    let labels = marks.tags[&tag_of_a_label(0)].clone();
    let from = marks.tags.get_mut(&made).expect("the tag of the work");
    from.extend(labels);
    assert_eq!(from.len(), 2);

    let without = handed(None, &["worktree"]);
    let left = super::form::tags(&marks, &without);
    let of_it = left.iter().find(|(tag, _)| **tag == made);
    let (_, from) = of_it.expect("the tag of the label");
    assert_eq!(from.len(), 1);
    assert!(matches!(from[0].ground, Ground::ByLabel { .. }));
}

/// The spans of a session that is not handed over have no id in common.
#[test]
fn the_trace_of_a_span_says_nothing_of_a_session_that_is_left_out() {
    let trace = |handed: &Handed, session: u32, id: u32| {
        let mut of = whole(Run::Main, Paths::Both);
        of.session = word!(SessionId, Session, session);
        of.id = word!(CallId, Call, id);
        let account = given(label_of_the_account());
        let row = call(of, stopped(), account, Aim::Untold);
        let spans = Spans::of(handed.clone()).expect("the time is handed over");
        let line = spans.line(&row).expect("a count").expect("a time");
        line["resourceSpans"][0]["scopeSpans"][0]["spans"][0]["traceId"].clone()
    };
    let every = Handed::all();
    assert!(trace(&every, 1, 1).is_string());
    assert_eq!(trace(&every, 1, 1), trace(&every, 1, 2));
    assert_ne!(trace(&every, 1, 1), trace(&every, 2, 1));
    let without = handed(None, &["session"]);
    assert_ne!(trace(&without, 1, 1), trace(&without, 1, 2));
    assert_eq!(trace(&without, 1, 1), trace(&without, 2, 1));
}

#[test]
fn there_are_no_spans_without_the_time() {
    assert!(Spans::of(handed(None, &["at"])).is_err());
}

/// An account that was given by a label on this.
fn labelled(on: Subject) -> Placed {
    let at = moment(OF_THE_ACCOUNT);
    given(Source {
        by: word!(Writer, Account, 1),
        at: Some(at),
        strength: Strength::Record,
        ground: Ground::ByLabel {
            id: LabelId::of(ACCOUNT.start + 3),
            at,
            on,
            made_with: None,
            corrects: false,
        },
    })
}

#[test]
fn a_tool_call_does_not_tell_who_asked_by_the_label_it_has_from_there() {
    let asks = of_an_agent();
    let id = asks.id.as_str().to_string();
    let placed = labelled(Subject::Call(asks.id.clone()));
    let row = Row::ToolCall(Box::new(tool_call(asks, served(), placed, Aim::Untold)));
    let whole = rows::row(&row, &Handed::all()).to_string();
    assert!(whole.matches(&id).count() > 1, "{whole}");
    let line = rows::row(&row, &handed(None, &["asked_by"])).to_string();
    assert!(!line.contains(&id), "{line}");
}

#[test]
fn the_prompt_that_was_served_is_not_told_by_a_label_or_by_the_work() {
    let placed = labelled(Subject::Prompt(word!(PromptId, Prompt, 5)));
    let work = Aim::One(One::Prompt {
        id: word!(PromptId, Prompt, 6),
        place: worktree(2),
    });
    let row = Row::Call(Box::new(call(of_an_agent(), served(), placed, work)));
    let told = |handed: &Handed| {
        let line = rows::row(&row, handed).to_string();
        ["=prompt=5", "=prompt=6"].map(|id| line.contains(id))
    };
    assert_eq!(told(&Handed::all()), [true, true]);
    assert_eq!(told(&handed(None, &["serves"])), [false, false]);
}

/// The lines of two calls, without a field in which alone they differ.
fn alike(of: impl Fn(&Handed) -> [String; 2], field: &str) {
    let [one, other] = of(&Handed::all());
    assert_ne!(one, other);
    let [one, other] = of(&handed(None, &[field]));
    assert_eq!(one, other);
}

#[test]
fn nothing_tells_two_calls_apart_that_differ_in_the_purpose_alone() {
    let of = |handed: &Handed| {
        ["compact", "other"].map(|purpose| {
            let mut whole = whole(Run::Main, Paths::EventsAlone);
            whole.purpose = Some(Purpose::new(purpose).expect("a word"));
            let placed = given(label_of_the_account());
            let row = Row::Call(Box::new(call(whole, stopped(), placed, Aim::Untold)));
            rows::row(&row, handed).to_string()
        })
    };
    alike(of, "purpose");
}

#[test]
fn nothing_tells_two_calls_apart_that_were_received_another_way() {
    let calls = || {
        [Paths::RecordsAlone, Paths::Both].map(|paths| {
            let mut whole = whole(Run::Main, paths);
            whole.cost = None;
            call(whole, stopped(), given(label_of_the_account()), Aim::Untold)
        })
    };
    let of_rows = |handed: &Handed| {
        calls().map(|row| rows::row(&Row::Call(Box::new(row)), handed).to_string())
    };
    let of_spans = |handed: &Handed| {
        let spans = Spans::of(handed.clone()).expect("the time is handed over");
        calls().map(|row| {
            let line = spans.line(&row).expect("a count");
            line.expect("a time").to_string()
        })
    };
    alike(of_rows, "received");
    alike(of_spans, "received");
}

/// Of a tool call of which it is not known who asked for it, the field is there and says nothing.
#[test]
fn the_client_of_a_tool_call_nothing_is_known_of_is_null() {
    let found = all().into_iter().find_map(|row| match row {
        Row::ToolCall(row) => Some(row),
        Row::Call(_) => None,
    });
    let mut row = found.expect("a tool call");
    row.asked_by = AskedBy::Unknown;
    let line = rows::row(&Row::ToolCall(row), &Handed::all());
    assert_eq!(line.get("client"), Some(&serde_json::Value::Null));
}

/// A run that cannot be said is written with why, never as the session itself; the row of a tool call
/// that such a run asked for says its client and no session.
#[test]
fn a_run_that_cannot_be_said_is_written_with_why() {
    let whole = Whole {
        run: Err(Unsure::Disputed),
        ..whole(Run::Main, Paths::EventsAlone)
    };
    let row = Row::Call(Box::new(call(
        whole,
        stopped(),
        Placed::Unlabelled(Why::NoCall),
        Aim::Untold,
    )));
    let line = rows::row(&row, &Handed::all());
    assert_eq!(line["run"], serde_json::json!({ "untold": "disputed" }));

    let mut row = tool_call(of_an_agent(), served(), labelled_tool_call(), Aim::Untold);
    row.asked_by = AskedBy::Unplaced {
        client: Some(ClientName::new("acme").expect("a word")),
        why: Unsure::NotSeen,
        served: Served::Stopped {
            why: Stop::RunNotSeen,
            at: None,
        },
    };
    let line = rows::row(&Row::ToolCall(Box::new(row)), &Handed::all());
    assert_eq!(line["run"], serde_json::json!({ "untold": "not_seen" }));
    assert_eq!(line["serves"]["stopped"], "run_not_seen");
    assert_eq!(line["serves"]["at"], serde_json::Value::Null);
    assert_eq!(line["client"], "acme");
    assert!(line["tool"].is_string());
    assert_eq!(line["session"], serde_json::Value::Null);
    assert_eq!(line["asked_by"], serde_json::Value::Null);
}

fn labelled_tool_call() -> Placed {
    labelled(Subject::ToolCall(word!(ToolCallId, ToolCall, 7)))
}
