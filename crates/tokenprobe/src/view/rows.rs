//! The rows as JSON lines, for another tool to group and add up. What a row is written as stands in
//! `form`; here the row is put in it. The members of every object are written in the order of their
//! names.

use std::collections::BTreeMap;

use crate::adapters::shared::time::time_text;
use crate::adapters::{agent_of, client_name};
use serde::Serialize;
use serde_json::{Value, json};
use tokenprobe_core::domain::aim::{Aim, NO_WORK, One, Several};
use tokenprobe_core::domain::call::{
    Asker, Commit, Difference, How, Named, Path, Paths, Ran, Run, Tokens, Whole, WorkPlace,
};
use tokenprobe_core::domain::chart::Chart;
use tokenprobe_core::domain::evidence::Strength;
use tokenprobe_core::domain::offer::{Lack, Thing};
use tokenprobe_core::domain::price::{Absent, PriceTable, REPORTED, Sound};
use tokenprobe_core::domain::route::{Served, Stop, Way};
use tokenprobe_core::domain::row::{
    AskedBy, CallRow, Cost, Ground, Marks, Placed, Row, Source, ToolCallRow, Why,
};
use tokenprobe_core::domain::rules::{self, When};
use tokenprobe_core::domain::told::Unsure;
use tokenprobe_core::domain::words::{AccountAt, BranchName, LineId, ToolCallId};
use tokenprobe_core::ports::End;
use uuid::Uuid;

use super::form::{self, Member, Owned};
use super::handed::{Field, Handed};

/// The words of the steps that tell a piece of work, as the rows and their first line write them.
const WORKED_ON: &str = "worked_on";
const MADE_IN: &str = "made_in";
const PROMPT: &str = "prompt";
const BRANCH: &str = "branch";
/// The word for the session itself, where a run is told.
const MAIN: &str = "main";

/// The first line.
#[derive(Serialize)]
struct Header<'a> {
    version: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    chart: Option<ChartOf<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cost_lines: Option<Vec<CostLine<'a>>>,
    conventions: BTreeMap<&'static str, String>,
    /// The fields the user does not hand over: what is missing below is not what is not known.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    left_out: Vec<&'static str>,
}

/// The chart the accounts of the rows are of.
#[derive(Serialize)]
struct ChartOf<'a> {
    id: String,
    name: &'a str,
    version: Option<String>,
}

/// A line of cost, with its ground.
#[derive(Serialize)]
struct CostLine<'a> {
    line: &'a str,
    from: &'static str,
    basis: &'a str,
    /// Of prices: who registered them, and when.
    #[serde(skip_serializing_if = "Option::is_none")]
    by: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    at: Option<String>,
}

/// The first line: how to read the others, as far as they are handed over.
pub fn header(used: &Chart, prices: &[PriceTable<Sound>], handed: &Handed) -> Value {
    let mut conventions = conventions();
    conventions.retain(|name, _| is_told(name, handed));
    json!({ "tokenprobe_rows": Header {
        version: 1,
        chart: handed.hands(Field::Account).then(|| chart(used)),
        cost_lines: handed.hands(Field::Costs).then(|| cost_lines(prices, handed)),
        conventions,
        left_out: handed.left_out(),
    } })
}

/// Whether something is handed over that a convention of this name is of.
fn is_told(name: &str, handed: &Handed) -> bool {
    let any = |fields: &[Field]| fields.iter().any(|field| handed.hands(*field));
    match name {
        // `not_offered` is no field to choose: it names what is handed over alone.
        "row" | "not_offered" => true,
        "input" => handed.hands(Field::Tokens),
        "from" => any(&[Field::Account, Field::Tags]),
        "time" => any(&[Field::At, Field::Account, Field::Tags, Field::Costs]),
        name => Field::named(name).is_some_and(|field| handed.hands(field)),
    }
}

/// What the first line says of the fields, by the name of the field; `time` is of all that hold one.
fn conventions() -> BTreeMap<&'static str, String> {
    let record = [
        (
            "row",
            "`call`, or `tool_call`: one has no tokens, they are on the row of the call in `asked_by`".to_string(),
        ),
        (
            "made",
            format!(
                "of a tool call, the commits its record says it made: `commit` is the hash as the record gives it, most often a short one; `how` is `{}`, `{}`, `{}`, or null when the record does not say, says it in a word not known, or records say it differently; a null `made` does not mean that none was made",
                How::New.word(),
                How::Amended.word(),
                How::CherryPicked.word(),
            ),
        ),
        (
            "branch",
            "of a call, the one seen while it was made, else the one its record names, which can be the one the session was on before; null when none was checked out, when neither says one, or when two that count the same differ".to_string(),
        ),
        (
            "worktree",
            "of a call, the name of the directory of the worktree it was made in, without the path: as seen while it was made, else as its record says; null when it was in none that is known, or when two that count the same differ".to_string(),
        ),
        (
            "repo",
            "of a call, the repository of the directory it was made in, by the name the user gave it in the settings or at the import: as seen while the call was made, else as its record says; null when the user named none that holds the directory, or when two that count the same differ. It is where the call was made, and `work` says what it was for".to_string(),
        ),
        (
            "run",
            "`main` for the session itself, or the subagent a call is of; `started_by` is the tool call that started that one, null when no record names it or two name others; where no record does and a form no one promises does, `started_by_strength` stands beside it and says that it is an estimate. The row of that tool call says which call asked for it, so what is spent below a call is found by going up from each call; or `untold`, why it cannot be said which run it is of: `not_seen`, or `disputed`; then `session` is the conversation the call names, which can be that of a subagent. On the row of a tool call of which the asking call is not known, the `name` of a subagent is always null: it is on the rows of the calls of that subagent".to_string(),
        ),
        (
            "skill",
            "of a call, the skill its record says it was made in; null when it names none or two records name others. A record can stop naming the skill while its work goes on. `loaded_by` is the tool call that loaded it, which tells one use of a skill from another; it is null when a person began the skill, when the record does not lead to it, and on the calls of a subagent that was started in the skill: the way to it is `started_by` of `run`".to_string(),
        ),
        (
            "client",
            "the program that made a call, or asked for a tool call; null on the row of a tool call of which that is not known".to_string(),
        ),
        ("input", "without cache".to_string()),
        (
            "tokens",
            "null when the records of a call differ and no event tells of it; `received.differences` has what each said".to_string(),
        ),
        (
            "costs",
            "of a call, what it cost on each line of `cost_lines`: `usd`, exact and as text, or `absent`, why the line has none, which is not zero. No line is filled from another, they are not to be added to each other, and none is a bill".to_string(),
        ),
        (
            "reported_cost",
            "what the provider reported, in USD; not a bill; null when none was reported; the same as the line `reported` of `costs`".to_string(),
        ),
        (
            "prompt",
            "the one the record names; `serves` is the one the call was made for".to_string(),
        ),
        (
            "serves",
            format!(
                "the prompt the call was made for, and `way`, what led to it: `{}`, the ids the records and the events give; `{}`, the prompt a subagent was started in, which stands while no record of its calls is read and is always an `{}`; or `{}`, a way on which an id was put together or taken out of a text, or on which no id says which instruction was answered, always an `{}`. `through` has the subagents the way went by. `stopped` says why no prompt is told: `{}`, among others, when the agent of the row does not offer it",
                way_word(Way::Records),
                way_word(Way::Start),
                Strength::Estimate.word(),
                way_word(Way::Form),
                Strength::Estimate.word(),
                stopped(Stop::NotOffered),
            ),
        ),
        (
            "not_offered",
            format!(
                "what the agent of this row does not offer, by the member the row has no value for, as `run.name` for the `name` of `run`, with why: `{}`, the agent does not tell it; `{}`, no id says it; `{}`, tokenprobe does not read it. Left out when there is none. A null that is not named here means what the description of its field says",
                lack(Lack::NotTold),
                lack(Lack::NoId),
                lack(Lack::NotRead),
            ),
        ),
        (
            "account",
            "one at most: the sums by account make up the whole with the rows that have none".to_string(),
        ),
        ("tags", "any number: the sums by tag overlap".to_string()),
        (
            "work",
            format!(
                "the piece of work the row served: `worktree` or `branch` names it and `repo` its repository, by the name the user gave it in the settings or at the import; `repo` alone says no piece of work, and is left out when it is not known. `rests_on` is the first step that told of any: `{WORKED_ON}`, what the tool calls of the call worked on; `{MADE_IN}`, where the call was made; `{PROMPT}`, what the calls of the same prompt (`prompt`) worked on; `{BRANCH}`, the branch, {} aside. It is worked out when the rows are written, and `strength` is always `{}`. `several`, with `rests_on`, lists them in the same form when that step had more than one: none is chosen. A step that tells of one repository alone leaves the name to the later ones, which can name only what is of that repository. null when nothing tells of it. Of a tool call, what it worked on itself comes before the work of its call. Whether the work counts as an outcome is not said",
                NO_WORK.map(|branch| format!("`{branch}`")).join(" and "),
                Strength::Estimate.word(),
            ),
        ),
        (
            "from",
            format!(
                "what gave it, and on what it rests: a `label` (with `made_with`, the tool call an agent gave it with for its work, and `corrects`, true when it was given afterwards to put an account right; an `{}` without it gives an account only where no label states one), a `rule` (its `when` is what it asked and what it read of the call), for a tag, the account of the row (`of` says what that one rests on), or, for the tags tokenprobe gives of the work the row served and of its repository, `work` (as `work` of the row, its `rests_on` `{WORKED_ON}`, `{MADE_IN}`, `{PROMPT}` or `{BRANCH}`), whose `at` is null",
                Strength::Estimate.word(),
            ),
        ),
        ("time", "RFC 3339 in UTC".to_string()),
    ];
    BTreeMap::from(record)
}

/// The tables in the order of their lines, the one tokenprobe provides among the others.
pub fn by_line(tables: &[PriceTable<Sound>]) -> impl Iterator<Item = &PriceTable<Sound>> {
    let each: BTreeMap<&LineId, _> = tables.iter().map(|table| (table.line(), table)).collect();
    each.into_values()
}

/// The lines of cost that are handed over, each with its ground.
fn cost_lines<'a>(tables: &'a [PriceTable<Sound>], handed: &Handed) -> Vec<CostLine<'a>> {
    let reported = CostLine {
        line: REPORTED,
        from: "provider",
        basis: "what the provider reported for the call",
        by: None,
        at: None,
    };
    let computed = by_line(tables).map(|table| CostLine {
        line: table.line().as_str(),
        from: "prices",
        basis: table.basis().as_str(),
        by: Some(table.by().as_str()),
        at: Some(time_text(table.at())),
    });
    let lines = std::iter::once(reported).chain(computed);
    lines
        .filter(|one| handed.hands_all(form::of_line(one.line)))
        .collect()
}

fn chart(chart: &Chart) -> ChartOf<'_> {
    ChartOf {
        id: uuid(chart.id().number()),
        name: chart.name().as_str(),
        version: chart.last().map(|version| uuid(version.number())),
    }
}

/// What of an older ledger is not among the rows, as the last line counts it.
#[derive(Serialize)]
pub struct PassedOver {
    /// The lines something of could not be read on.
    pub lines: usize,
    /// The entries of a kind that is not known.
    pub unknown: u64,
}

/// The last line.
#[derive(Serialize)]
struct Ending<'a> {
    calls: u64,
    tool_calls: u64,
    labels_waiting: usize,
    passed_over: &'a PassedOver,
}

/// The last line: a reader that does not find it did not get every row. `labels_waiting` counts
/// the labels of what neither an event nor a session record has told of yet; they reach no row above.
/// `passed_over` counts what the ledger of before could not give (`lines`) and the entries of a
/// kind this tokenprobe does not know (`unknown`): when the first is not zero, a call or a label
/// may be missing above.
pub fn end(end: &End, passed_over: &PassedOver) -> Value {
    json!({ "end": Ending {
        calls: end.calls,
        tool_calls: end.tool_calls,
        labels_waiting: end.labels_waiting,
        passed_over,
    } })
}

/// The line of a row, with what is handed over of it.
pub fn row(row: &Row, handed: &Handed) -> Value {
    match row {
        Row::Call(row) => call(row, handed).object(handed),
        Row::ToolCall(row) => tool_call(row, handed).object(handed),
    }
}

fn call<'a>(row: &'a CallRow, handed: &Handed) -> form::CallLine<'a> {
    let whole = &row.whole;
    let events_alone = whole.paths == Paths::EventsAlone;
    form::CallLine {
        row: "call",
        call: whole.id.as_str(),
        client: client_of(whole),
        session: whole.session.as_str(),
        prompt: row.carried.as_ref().map(|id| id.as_str()),
        serves: served(&row.served),
        run: run(whole, row.started_by.as_ref()),
        skill: row.skill.as_ref().map(skill),
        branch: row.site.branch.as_ref().map(|name| name.as_str()),
        worktree: row.site.worktree.as_ref().map(|name| name.as_str()),
        repo: row.site.repo.as_ref().map(|name| name.as_str()),
        work: work(&row.work),
        model: whole.model.as_ref().map(|model| model.as_str()),
        purpose: whole.purpose.as_ref().map(|purpose| purpose.as_str()),
        at: whole.at.map(time_text),
        tokens: whole.tokens.as_ref().map(tokens),
        costs: costs(&row.costs),
        reported_cost: whole.cost.as_ref().map(|cost| cost.as_str()),
        account: placed(&row.marks.placed),
        tags: tags(&row.marks, handed),
        groups: groups(&row.marks),
        received: form::Received {
            by: match whole.paths {
                Paths::Both => "both",
                Paths::EventsAlone => "events",
                Paths::RecordsAlone => "records",
            },
            never_recorded: events_alone.then(|| {
                let agent = agent_of(whole.client.as_ref());
                let purpose = whole.purpose.as_ref();
                agent.is_some_and(|agent| agent.never_records(purpose))
            }),
            differences: whole.differences.iter().map(difference).collect(),
            copied_in: whole.copied_in.iter().map(|id| id.as_str()).collect(),
        },
        not_offered: not_offered(&row.lacks),
    }
}

/// The members of a row that say this thing, from the row down: the one place that says it. A row of
/// a tool call has its run and its prompt under the names the row of a call has them under.
fn member_of(thing: Thing) -> &'static [Member] {
    use form::{AgentRun, CallLine, CommitOf, ServedPrompt, SkillOf, TokensOf, ToolCallLine};
    match thing {
        Thing::Model => &[CallLine::model],
        Thing::At => &[CallLine::at],
        Thing::Purpose => &[CallLine::purpose],
        Thing::ReportedCost => &[CallLine::reported_cost],
        Thing::CacheLifetime => &[CallLine::tokens, TokensOf::cache_write_split],
        Thing::Skill => &[CallLine::skill],
        Thing::SkillLoader => &[CallLine::skill, SkillOf::loaded_by],
        Thing::Branch => &[CallLine::branch],
        Thing::Worktree => &[CallLine::worktree],
        Thing::Repo => &[CallLine::repo],
        // A row is of the session itself or of a subagent, and has one of the two.
        Thing::Prompt | Thing::PromptOfSubagent => &[CallLine::prompt],
        Thing::AgentName => &[CallLine::run, AgentRun::name],
        Thing::StartedBy => &[CallLine::run, AgentRun::started_by],
        Thing::LaterInstruction => &[CallLine::serves, ServedPrompt::prompt],
        Thing::Continued => &[CallLine::serves, ServedPrompt::continued],
        Thing::Tool => &[ToolCallLine::tool],
        Thing::AskedBy => &[ToolCallLine::asked_by],
        Thing::WorkedOn => &[ToolCallLine::work],
        Thing::Made => &[ToolCallLine::made],
        Thing::MadeHow => &[ToolCallLine::made, CommitOf::how],
    }
}

/// Why an agent does not offer a thing, as the rows write it.
fn lack(why: Lack) -> &'static str {
    match why {
        Lack::NotTold => "not_told",
        Lack::NoId => "no_id",
        Lack::NotRead => "not_read",
    }
}

/// The key `not_offered` names this thing by, for a test to hold the rows against what an agent
/// declares.
pub fn member_key(thing: Thing) -> String {
    form::dotted(member_of(thing))
}

fn not_offered(lacks: &BTreeMap<Thing, Lack>) -> form::NotOffered {
    let each = lacks.iter();
    let each = each.map(|(thing, why)| (member_of(*thing), lack(*why)));
    form::NotOffered(each.collect())
}

/// The name of the program that made a call.
fn client_of(whole: &Whole) -> &str {
    client_name(whole.client.as_ref().map(|client| &client.name))
}

fn costs(costs: &BTreeMap<LineId, Result<Cost, Absent>>) -> BTreeMap<&str, Owned<form::CostOf>> {
    let amount = |usd| form::CostOf::Amount(form::AmountOf { usd });
    let each = costs.iter().map(|(line, cost)| {
        let held = match cost {
            Ok(Cost::Reported(cost)) => amount(cost.to_string()),
            Ok(Cost::Computed(computed)) => amount(computed.to_string()),
            Err(why) => form::CostOf::Absent(form::NoAmount {
                absent: absent(*why),
            }),
        };
        let line = line.as_str();
        let of = form::of_line(line);
        (line, Owned { of, held })
    });
    each.collect()
}

/// Why a line has no amount for a call. That no event told of it is said by `received`.
pub fn absent(why: Absent) -> &'static str {
    match why {
        Absent::NoEvent | Absent::NotReported => "not_reported",
        Absent::NoTokens => "tokens_differ",
        Absent::NoModel => "model_not_observed",
        Absent::NoTime => "time_not_observed",
        Absent::ModelNotInTable => "model_not_in_table",
        Absent::NotInEffect => "no_price_at_that_time",
        Absent::NoCacheLifetime => "cache_lifetime_not_observed",
        Absent::TooLarge => "too_large",
    }
}

fn tokens(tokens: &Tokens) -> form::TokensOf {
    form::TokensOf {
        input: tokens.input,
        output: tokens.output,
        cache_read: tokens.cache_read,
        cache_write: tokens.cache_write,
        cache_write_split: tokens.cache_write_split.map(|split| form::SplitOf {
            five_minutes: split.five_minutes,
            one_hour: split.one_hour,
        }),
    }
}

fn difference(difference: &Difference) -> Owned<form::DifferenceOf<'_>> {
    fn said<'a, T>(
        field: &'static str,
        said: &'a [(Path, T)],
        value: impl Fn(&'a T) -> form::SaidValue<'a>,
    ) -> form::DifferenceOf<'a> {
        let each = said.iter().map(|(path, one)| form::Said {
            path: path.word(),
            value: value(one),
        });
        form::DifferenceOf {
            field,
            said: each.collect(),
        }
    }
    use form::SaidValue::{Agent, Text, Tokens};
    let held = match difference {
        Difference::Tokens(each) => said("tokens", each, |one| Tokens(tokens(one))),
        Difference::Model(each) => said("model", each, |model| Text(model.as_str())),
        Difference::Session(each) => said("session", each, |id| Text(id.as_str())),
        Difference::Run(each) => said("run", each, |agent| match agent {
            None => Text(MAIN),
            Some(id) => Agent(form::SaidAgent { agent: id.as_str() }),
        }),
        Difference::Prompt(each) => said("prompt", each, |id| Text(id.as_str())),
    };
    let of = form::of_difference(difference);
    Owned { of, held }
}

fn tool_call<'a>(row: &'a ToolCallRow, handed: &Handed) -> form::ToolCallLine<'a> {
    // The call, the client, the session, the prompt served and the run, as far as each is known.
    let (asked_by, client, session, serves, run) = match &row.asked_by {
        AskedBy::Call {
            whole,
            served: prompt,
            started_by,
        } => (
            Some(whole.id.as_str()),
            Some(client_of(whole)),
            Some(whole.session.as_str()),
            Some(served(prompt)),
            Some(run(whole, started_by.as_ref())),
        ),
        AskedBy::Run {
            asked,
            served: prompt,
            started_by,
        } => (
            None,
            Some(client_name(asked.client.as_ref())),
            Some(asked.session.as_str()),
            Some(served(prompt)),
            Some(run_asking(&asked.by, started_by.as_ref())),
        ),
        AskedBy::Unplaced {
            client,
            why,
            served: stop,
        } => (
            None,
            Some(client_name(client.as_ref())),
            None,
            Some(served(stop)),
            Some(untold(*why)),
        ),
        AskedBy::Unknown => (None, None, None, None, None),
    };
    form::ToolCallLine {
        row: "tool_call",
        tool_call: row.id.as_str(),
        tool: row.tool.as_ref().map(|name| name.as_str()),
        asked_by,
        client,
        session,
        serves,
        run,
        made: made(&row.made),
        work: work(&row.work),
        account: placed(&row.marks.placed),
        tags: tags(&row.marks, handed),
        groups: groups(&row.marks),
        not_offered: not_offered(&row.lacks),
    }
}

impl<'a> From<&'a WorkPlace> for form::Told<'a> {
    fn from(place: &'a WorkPlace) -> form::Told<'a> {
        form::Told {
            worktree: match place {
                WorkPlace::Worktree(named) => Some(named.name.as_str()),
                WorkPlace::Repo(_) => None,
            },
            branch: None,
            repo: place.repo().map(|repo| repo.as_str()),
        }
    }
}

impl<'a> From<&'a Named<BranchName>> for form::Told<'a> {
    fn from(branch: &'a Named<BranchName>) -> form::Told<'a> {
        form::Told {
            worktree: None,
            branch: Some(branch.name.as_str()),
            repo: branch.repo.as_ref().map(|repo| repo.as_str()),
        }
    }
}

/// The work of a row; none when nothing tells of it.
fn work(aim: &Aim) -> Option<form::Work<'_>> {
    match aim {
        Aim::One(one) => Some(one_work(one)),
        Aim::Several(several) => Some(several_works(several)),
        Aim::Untold => None,
    }
}

fn one_work(one: &One) -> form::Work<'_> {
    let (told, rests_on, prompt) = match one {
        One::WorkedOn(place) => (place.into(), WORKED_ON, None),
        One::MadeIn(place) => (place.into(), MADE_IN, None),
        One::Prompt { id, place } => (place.into(), PROMPT, Some(id.as_str())),
        One::Branch(branch) => (branch.into(), BRANCH, None),
    };
    form::Work::One(form::OneWork {
        rests_on,
        prompt,
        strength: one.strength().word(),
        told,
    })
}

fn several_works(several: &Several) -> form::Work<'_> {
    let (several, rests_on) = match several {
        Several::WorkedOn(places) => (places.iter().map(form::Told::from).collect(), WORKED_ON),
        Several::MadeIn(places) => (places.iter().map(form::Told::from).collect(), MADE_IN),
        Several::Prompt(places) => (places.iter().map(form::Told::from).collect(), PROMPT),
        Several::Branch(names) => (names.iter().map(form::Told::from).collect(), BRANCH),
    };
    form::Work::Several(form::SeveralWorks { several, rests_on })
}

/// The commits a tool call made; none when no record names one.
fn made(commits: &[Commit]) -> Option<Vec<form::CommitOf<'_>>> {
    let each = commits.iter().map(|commit| form::CommitOf {
        commit: commit.hash.as_str(),
        how: commit.how.map(How::word),
    });
    (!commits.is_empty()).then(|| each.collect())
}

/// The run the call is of, with the tool call that started it.
fn run<'a>(whole: &'a Whole, started_by: Option<&'a (ToolCallId, Strength)>) -> form::RunOf<'a> {
    match &whole.run {
        Ok(Run::Main) => form::RunOf::Main(MAIN),
        Ok(Run::Agent { id, name }) => form::RunOf::Agent(form::AgentRun {
            agent: id.as_str(),
            name: name.as_ref().map(|name| name.as_str()),
            started_by: started_by.map(|(id, _)| id.as_str()),
            started_by_strength: seeming(started_by),
        }),
        Err(why) => untold(*why),
    }
}

/// The word of how sure it is what started a subagent, where that only seems so.
fn seeming(started_by: Option<&(ToolCallId, Strength)>) -> Option<&'static str> {
    match started_by {
        Some((_, strength @ Strength::Estimate)) => Some(strength.word()),
        Some((_, Strength::Record)) | None => None,
    }
}

/// Why it cannot be said which run it is of.
fn untold<'a>(why: Unsure) -> form::RunOf<'a> {
    let untold = match why {
        Unsure::NotSeen => "not_seen",
        Unsure::Disputed => "disputed",
    };
    form::RunOf::Untold(form::UntoldRun { untold })
}

/// The run that asked for a tool call, by no call that is known: the name of a subagent is on its calls.
fn run_asking<'a>(
    by: &'a Asker,
    started_by: Option<&'a (ToolCallId, Strength)>,
) -> form::RunOf<'a> {
    match by {
        Asker::Main(_) => form::RunOf::Main(MAIN),
        Asker::Agent { id, .. } => form::RunOf::Agent(form::AgentRun {
            agent: id.as_str(),
            name: None,
            started_by: started_by.map(|(id, _)| id.as_str()),
            started_by_strength: seeming(started_by),
        }),
    }
}

fn skill(ran: &Ran) -> form::SkillOf<'_> {
    form::SkillOf {
        name: ran.name.as_str(),
        loaded_by: ran.by.as_ref().map(|id| id.as_str()),
    }
}

fn tags<'a>(marks: &'a Marks, handed: &Handed) -> Vec<form::TagOf<'a>> {
    let tags = form::tags(marks, handed).into_iter();
    tags.map(|(tag, from)| form::TagOf {
        tag: tag.to_string(),
        from: from.into_iter().map(given_by).collect(),
    })
    .collect()
}

fn groups(marks: &Marks) -> Vec<&str> {
    marks.groups.iter().map(|name| name.as_str()).collect()
}

fn placed(placed: &Placed) -> form::AccountOf<'_> {
    match placed {
        Placed::Given {
            named,
            account,
            path,
            retired,
            source,
        } => form::AccountOf::Given(Box::new(form::Given {
            id: uuid(account.number()),
            path: path.iter().map(|name| name.as_str()).collect(),
            retired: *retired,
            given_as: given_as(named),
            from: given_by(source),
            strength: source.strength.word(),
        })),
        Placed::Unlabelled(why) => {
            let (chart, rule, field) = match why {
                Why::OtherChart(id) => (Some(uuid(id.number())), None, None),
                Why::NotObserved(rule, field) => {
                    let field = match field {
                        rules::Field::Model => "model",
                        rules::Field::Agent => "agent",
                        rules::Field::Purpose => "purpose",
                    };
                    (None, Some(rule.as_str()), Some(field))
                }
                Why::Retired(rule) => (None, Some(rule.as_str()), None),
                Why::NotCovered | Why::NoCall => (None, None, None),
            };
            form::AccountOf::Unlabelled(form::Unlabelled {
                unlabelled: unlabelled(why),
                chart,
                rule,
                field,
            })
        }
    }
}

fn given_as(at: &AccountAt) -> form::GivenAs {
    form::GivenAs {
        chart: uuid(at.chart.number()),
        version: uuid(at.version.number()),
        account: uuid(at.account.number()),
    }
}

fn served(served: &Served) -> form::Serves<'_> {
    match served {
        Served::Prompt {
            id,
            way,
            through,
            continued,
        } => form::Serves::Prompt(form::ServedPrompt {
            prompt: id.as_str(),
            way: way_word(*way),
            through: through.iter().map(|agent| agent.as_str()).collect(),
            continued: continued.iter().map(|prompt| prompt.as_str()).collect(),
            strength: served.way_to(id).word(),
        }),
        Served::Stopped { why, at } => form::Serves::Stopped(form::NotServed {
            stopped: stopped(*why),
            at: at.as_ref().map(|agent| agent.as_str()),
        }),
    }
}

/// What led to the prompt a call served, as the rows and their first line write it.
fn way_word(way: Way) -> &'static str {
    match way {
        Way::Records => "records",
        Way::Start => "start",
        Way::Form => "form",
    }
}

/// An account or a tag's source, with all it rests on that is handed over, as every output takes it
/// from here.
pub fn source(source: &Source, handed: &Handed) -> Value {
    given_by(source).object(handed)
}

fn given_by(source: &Source) -> form::GivenBy<'_> {
    let ground = match &source.ground {
        Ground::ByLabel {
            id,
            on,
            made_with,
            corrects,
            ..
        } => form::GroundOf::Label(form::ByLabel {
            label: uuid(id.number()),
            on: on.kind(),
            on_id: Owned {
                of: form::of_subject(on),
                held: on.id(),
            },
            made_with: made_with.as_ref().map(|id| id.as_str()),
            corrects: corrects.then_some(true),
        }),
        Ground::ByRule {
            name, rules, read, ..
        } => form::GroundOf::Rule(form::ByRule {
            rule: name.as_str(),
            when: asked(read),
            rules: uuid(rules.number()),
        }),
        Ground::OfAccount { named, of } => form::GroundOf::Account(form::OfAccount {
            of: Box::new(given_by(of)),
            named: given_as(named),
        }),
        Ground::OfWork(one) => form::GroundOf::Work(form::OfWork {
            work: one_work(one),
        }),
    };
    form::GivenBy {
        by: source.by.as_str(),
        at: source.at.map(time_text),
        strength: source.strength.word(),
        ground,
    }
}

fn asked(when: &When) -> form::Asked<'_> {
    form::Asked {
        model: when.model().map(|model| model.as_str()),
        agent: when.agent().map(|agent| agent.as_str()),
        purpose: when.purpose().map(|purpose| purpose.as_str()),
    }
}

fn uuid(id: u128) -> String {
    Uuid::from_u128(id).to_string()
}

/// Why the prompt a call served cannot be told, as every output writes it.
pub fn stopped(why: Stop) -> &'static str {
    match why {
        Stop::NoPrompt => "no_prompt",
        Stop::AnswerNotSeen => "answer_not_seen",
        Stop::AnswerUntold => "answer_untold",
        Stop::FromOtherAgent => "from_other_agent",
        Stop::NotConfirmed => "not_confirmed",
        Stop::StartNotSeen => "start_not_seen",
        Stop::ToolCallNotSeen => "tool_call_not_seen",
        Stop::Disputed => "disputed",
        Stop::Loops => "loops",
        Stop::RunNotSeen => "run_not_seen",
        Stop::RunDisputed => "run_disputed",
        Stop::NotOffered => "not_offered",
    }
}

/// Why a row has no account, as every output writes it.
pub fn unlabelled(why: &Why) -> &'static str {
    match why {
        Why::NotCovered => "not_covered",
        Why::NotObserved(..) => "not_observed",
        Why::OtherChart(_) => "other_chart",
        Why::Retired(_) => "account_retired",
        Why::NoCall => "call_not_known",
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use clap::CommandFactory;
    use tokenprobe_core::domain::provided;
    use tokenprobe_core::domain::words::{PromptId, RepoName};

    use super::form::Form;
    use super::*;

    /// The first line explains the words the rows use for a step.
    #[test]
    fn the_steps_of_the_rows_are_those_the_first_line_explains() {
        let place = WorkPlace::Repo(RepoName::new("acme/demo").expect("a name"));
        let told = [
            One::WorkedOn(place.clone()),
            One::MadeIn(place.clone()),
            One::Prompt {
                id: PromptId::new("p1").expect("an id"),
                place,
            },
            One::Branch(Named {
                name: BranchName::new("feat/login").expect("a name"),
                repo: None,
            }),
        ];
        let all = Handed::all();
        let chart = provided::chart().expect("a chart");
        let header = header(&chart, &[provided::prices()], &all);
        let conventions = &header["tokenprobe_rows"]["conventions"];
        for one in told {
            let written = work(&Aim::One(one)).written(&all).expect("the work");
            let step = written["rests_on"].as_str().expect("a step");
            for key in ["work", "from"] {
                let said = conventions[key].as_str().expect("a text");
                assert!(said.contains(&format!("`{step}`")), "{key}: {step}");
            }
        }
    }

    /// Every thing is said of members the rows have, and no two under one name but where a row has
    /// one of the two alone.
    #[test]
    fn each_thing_is_of_members_the_rows_have() {
        let (rows, inside) = form::names();
        let mut keys = BTreeMap::new();
        for &thing in Thing::ALL {
            let path = member_of(thing);
            let (first, rest) = path.split_first().expect("a member");
            assert!(rows.contains(first.name), "{thing:?}");
            assert!(
                rest.iter().all(|one| inside.contains(one.name)),
                "{thing:?}"
            );
            let key: Vec<_> = path.iter().map(|one| one.name).collect();
            if let Some(other) = keys.insert(key.join("."), thing) {
                assert_eq!((other, thing), (Thing::Prompt, Thing::PromptOfSubagent));
            }
        }
    }

    /// The first line names a field by its name, and none that no row has.
    #[test]
    fn the_first_line_explains_fields_the_rows_have() {
        let (rows, inside) = form::names();
        for name in conventions().into_keys().filter(|name| *name != "time") {
            assert!(rows.contains(name) || inside.contains(name), "{name}");
        }
    }

    /// Each can be chosen, and what is explained is explained while its field is handed over.
    #[test]
    fn the_fields_to_choose_from_are_those_of_the_rows() {
        let (mut rows, _) = form::names();
        // Neither is one to choose.
        assert!(rows.remove("row"));
        assert!(rows.remove("not_offered"));
        let fields: BTreeSet<_> = Field::ALL.iter().map(|field| field.name()).collect();
        assert_eq!(fields, rows);
        let all = Handed::all();
        for name in conventions().into_keys() {
            assert!(is_told(name, &all), "{name}");
        }
    }

    #[test]
    fn the_help_of_rows_names_every_field_and_no_other() {
        let (rows, inside) = form::names();
        let mut command = crate::Cli::command();
        let command = command.find_subcommand_mut("rows").expect("the command");
        let help = command.render_long_help().to_string();
        let (_, list) = help
            .split_once("These are all the fields:")
            .expect("a list");
        let (list, _) = list.split_once("No text of a prompt").expect("its end");
        let named: BTreeSet<&str> = list
            .lines()
            .filter_map(|line| line.trim().strip_prefix("- ")?.split_once(':'))
            .flat_map(|(names, _)| names.split(',').map(str::trim))
            .collect();
        assert_eq!(named, rows);
        // What stands between two of them is a name.
        let named: BTreeSet<&str> = list.split('`').skip(1).step_by(2).collect();
        let missing: Vec<_> = inside.difference(&named).collect();
        assert!(missing.is_empty(), "the help leaves out {missing:?}");
        let words = [Way::Records, Way::Start, Way::Form].map(way_word);
        let other: Vec<_> = named
            .iter()
            .filter(|name| !inside.contains(*name) && !rows.contains(*name))
            .filter(|name| !words.contains(name))
            .collect();
        assert!(
            other.is_empty(),
            "the help names {other:?}, and no row has it"
        );
    }
}
