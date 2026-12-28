//! The rows as JSON lines, for another tool to group and add up.

use crate::reader::domain::time::Timestamp;
use crate::reader::rfc3339::time_text;
use serde_json::{Value, json};
use tokenprobe_core::app::Sorted;
use tokenprobe_core::domain::book::Book;
use tokenprobe_core::domain::call::{Run, Tokens};
use tokenprobe_core::domain::chart::{AccountAt, Chart};
use tokenprobe_core::domain::label::{Strength, Subject};
use tokenprobe_core::domain::made::{Commit, How};
use tokenprobe_core::domain::price::{Absent, Cost, Costs, REPORTED, Tables};
use tokenprobe_core::domain::received::{Difference, Path, Paths};
use tokenprobe_core::domain::route::{Served, Stop};
use tokenprobe_core::domain::row::{CallRow, Ground, Marks, Placed, Row, Source, ToolCallRow, Why};
use tokenprobe_core::domain::rules::{Field, When};
use tokenprobe_core::domain::tree::State;
use tokenprobe_core::domain::words::ChartId;
use uuid::Uuid;

use crate::facts::is_never_recorded;

/// The first line: how to read the others.
pub fn header(book: &Book) -> Value {
    json!({ "tokenprobe_rows": {
        "version": 1,
        "chart": chart(book.charts().used()),
        "cost_lines": cost_lines(book.prices()),
        "conventions": {
            "row": "`call`, or `tool_call`: one has no tokens, they are on the row of the call in `asked_by`",
            "made": format!(
                "of a tool call, the commits its record says it made: `commit` is the hash as the record gives it, most often a short one; `how` is `{}`, `{}`, `{}`, or null when the record does not say, says it in a word not known, or records say it differently; a null `made` does not mean that none was made",
                how_word(How::New),
                how_word(How::Amended),
                how_word(How::CherryPicked),
            ),
            "branch": "of a call, the one its record names, which can be the one the session was on before; null when no record names one or two name others",
            "worktree": "of a call, the name of the directory of the worktree it was made in, without the path; null when it was in none that is known, or two records name others",
            "input": "without cache",
            "tokens": "null when the records of a call differ and no event tells of it; `received.differences` has what each said",
            "costs": "of a call, what it cost on each line of `cost_lines`: `usd`, exact and as text, or `absent`, why the line has none, which is not zero. No line is filled from another, they are not to be added to each other, and none is a bill",
            "reported_cost": "what the provider reported, in USD; not a bill; null when none was reported; the same as the line `reported` of `costs`",
            "prompt": "the one the record names; `serves` is the one the call was made for",
            "account": "one at most: the sums by account make up the whole with the rows that have none",
            "tags": "any number: the sums by tag overlap",
            "from": "what gave it, and on what it rests: a `label` (with `made_with`, the tool call an agent gave it with for its work), a `rule` (its `when` is what it asked and what it read of the call), or, for a tag, the account of the row (`of` says what that one rests on)",
            "time": "RFC 3339 in UTC",
        },
    }})
}

/// The lines of cost, each with its ground.
fn cost_lines(tables: &Tables) -> Value {
    let reported = json!({
        "line": REPORTED,
        "from": "provider",
        "basis": "what the provider reported for the call",
    });
    let computed = tables.all().map(|table| {
        json!({
            "line": table.line.as_str(),
            "from": "prices",
            "basis": table.basis.as_str(),
            "by": table.by.as_str(),
            "at": time_text(Timestamp::from_unix_nanos(table.at.0)),
        })
    });
    std::iter::once(reported).chain(computed).collect()
}

/// The chart the accounts of the rows are of.
fn chart(chart: &Chart) -> Value {
    json!({
        "id": uuid(chart.id().0),
        "name": chart.name().as_str(),
        "version": chart.last().map(|version| uuid(version.0)),
    })
}

/// The last line: a reader that does not find it did not get every row. `labels_waiting` counts
/// the labels whose tool call or subagent is not imported yet; they reach no row above.
/// `passed_over` counts what the ledger could not give back: when it is not zero, a call or a
/// label may be missing above.
pub fn end(sorted: &Sorted) -> Value {
    let is_call = |row: &&Row| matches!(row, Row::Call(_));
    let calls = sorted.rows.iter().filter(is_call).count();
    let passed_over = sorted.book.passed_over();
    json!({ "end": {
        "calls": calls,
        "tool_calls": sorted.rows.len() - calls,
        "labels_waiting": sorted.waiting,
        "passed_over": { "lines": passed_over.lines, "entries": passed_over.entries.len() },
    }})
}

/// The line of a row.
pub fn row(row: &Row, book: &Book) -> Value {
    match row {
        Row::Call(row) => call(row, book),
        Row::ToolCall(row) => tool_call(row, book),
    }
}

fn call(row: &CallRow, book: &Book) -> Value {
    let whole = &row.whole;
    let call = &whole.call;
    let events_alone = whole.paths == Paths::EventsAlone;
    json!({
        "row": "call",
        "call": call.id.as_str(),
        "session": call.session.as_str(),
        "prompt": call.prompt.as_ref().map(|id| id.as_str()),
        "serves": served(&row.served),
        "run": run(&call.run),
        "branch": row.site.branch.as_ref().map(|name| name.as_str()),
        "worktree": row.site.worktree.as_ref().map(|name| name.as_str()),
        "model": call.model.as_ref().map(|model| model.as_str()),
        "purpose": call.purpose.as_ref().map(|purpose| purpose.as_str()),
        "at": call.at.map(|at| time_text(Timestamp::from_unix_nanos(at.0))),
        "tokens": whole.tokens.as_ref().map(tokens),
        "costs": costs(&row.costs),
        "reported_cost": call.cost.as_ref().map(|cost| cost.as_str()),
        "account": placed(&row.marks.placed, book),
        "tags": tags(&row.marks),
        "groups": groups(&row.marks),
        "received": {
            "by": match whole.paths {
                Paths::Both => "both",
                Paths::EventsAlone => "events",
                Paths::RecordsAlone => "records",
            },
            // Of a call the events alone told of: whether that is as it has to be.
            "never_recorded": events_alone
                .then(|| call.purpose.as_ref().is_some_and(is_never_recorded)),
            "differences": whole.differences.iter().map(difference).collect::<Vec<_>>(),
            "copied_in": whole.copied_in.iter().map(|id| id.as_str()).collect::<Vec<_>>(),
        },
    })
}

fn costs(costs: &Costs) -> Value {
    let each = costs.iter().map(|(line, cost)| {
        let cost = match cost {
            Ok(Cost::Reported(cost)) => json!({ "usd": cost.as_str() }),
            Ok(Cost::Computed(amount)) => json!({ "usd": amount.to_string() }),
            Err(why) => json!({ "absent": absent(*why) }),
        };
        (line.to_string(), cost)
    });
    Value::Object(each.collect())
}

/// Why a line has no amount for a call.
fn absent(why: Absent) -> &'static str {
    match why {
        Absent::NotReported => "not_reported",
        Absent::NoTokens => "tokens_differ",
        Absent::NoModel => "model_not_observed",
        Absent::NoTime => "time_not_observed",
        Absent::ModelNotInTable => "model_not_in_table",
        Absent::NotInEffect => "no_price_at_that_time",
        Absent::NoCacheLifetime => "cache_lifetime_not_observed",
        Absent::TooLarge => "too_large",
    }
}

fn tokens(tokens: &Tokens) -> Value {
    json!({
        "input": tokens.input,
        "output": tokens.output,
        "cache_read": tokens.cache_read,
        "cache_write": tokens.cache_write,
        "cache_write_split": tokens.cache_write_split.map(|split| json!({
            "five_minutes": split.five_minutes,
            "one_hour": split.one_hour,
        })),
    })
}

fn difference(difference: &Difference) -> Value {
    fn said<T>(field: &str, said: &[(Path, T)], value: impl Fn(&T) -> Value) -> Value {
        let each = said.iter().map(|(path, one)| {
            let path = match path {
                Path::Event => "event",
                Path::Record => "record",
            };
            json!({ "path": path, "value": value(one) })
        });
        json!({ "field": field, "said": each.collect::<Vec<_>>() })
    }
    match difference {
        Difference::Tokens(each) => said("tokens", each, tokens),
        Difference::Model(each) => said("model", each, |model| json!(model.as_str())),
        Difference::Session(each) => said("session", each, |id| json!(id.as_str())),
        Difference::Run(each) => said("run", each, |agent| match agent {
            None => json!("main"),
            Some(id) => json!({ "agent": id.as_str() }),
        }),
        Difference::Prompt(each) => said("prompt", each, |id| json!(id.as_str())),
    }
}

fn tool_call(row: &ToolCallRow, book: &Book) -> Value {
    let asked_by = row.asked_by.as_ref();
    json!({
        "row": "tool_call",
        "tool_call": row.id.as_str(),
        "tool": row.tool.as_ref().map(|name| name.as_str()),
        "asked_by": asked_by.map(|(call, _)| call.id.as_str()),
        "session": asked_by.map(|(call, _)| call.session.as_str()),
        "serves": asked_by.map(|(_, prompt)| served(prompt)),
        "run": asked_by.map(|(call, _)| run(&call.run)),
        "made": made(&row.made),
        "account": placed(&row.marks.placed, book),
        "tags": tags(&row.marks),
        "groups": groups(&row.marks),
    })
}

/// The commits a tool call made; null when no record names one.
fn made(commits: &[Commit]) -> Value {
    if commits.is_empty() {
        return Value::Null;
    }
    let each = commits.iter().map(|commit| {
        let how = commit.how.map(how_word);
        json!({ "commit": commit.hash.as_str(), "how": how })
    });
    Value::Array(each.collect())
}

/// How a commit came about, as the rows and their first line write it.
fn how_word(how: How) -> &'static str {
    match how {
        How::New => "new",
        How::Amended => "amended",
        How::CherryPicked => "cherry_picked",
    }
}

fn run(run: &Run) -> Value {
    match run {
        Run::Main => json!("main"),
        Run::Agent { id, name } => {
            json!({ "agent": id.as_str(), "name": name.as_ref().map(|name| name.as_str()) })
        }
    }
}

fn tags(marks: &Marks) -> Vec<Value> {
    let tags = marks.tags.iter();
    tags.map(|(tag, from)| {
        json!({ "tag": tag.to_string(), "from": from.iter().map(source).collect::<Vec<_>>() })
    })
    .collect()
}

fn groups(marks: &Marks) -> Vec<&str> {
    marks.groups.iter().map(|name| name.as_str()).collect()
}

fn placed(placed: &Placed, book: &Book) -> Value {
    let accounts = book.charts().used().accounts();
    match placed {
        Placed::Given {
            named,
            account,
            source: from,
        } => json!({
            "id": uuid(account.0),
            "path": accounts.path(*account).iter().map(|name| name.as_str()).collect::<Vec<_>>(),
            "retired": accounts.account(*account).is_some_and(|at| at.state() == State::Retired),
            "given_as": given_as(named),
            "from": source(from),
            "strength": strength(from.strength),
        }),
        Placed::Unlabelled(why) => {
            let mut value = json!({ "unlabelled": unlabelled(why) });
            match why {
                Why::OtherChart(ChartId(id)) => value["chart"] = json!(uuid(*id)),
                Why::NotObserved(rule, field) => {
                    value["rule"] = json!(rule.as_str());
                    value["field"] = json!(match field {
                        Field::Model => "model",
                        Field::Agent => "agent",
                        Field::Purpose => "purpose",
                    });
                }
                Why::Retired(rule) => value["rule"] = json!(rule.as_str()),
                Why::NotCovered | Why::NoCall => {}
            }
            value
        }
    }
}

fn given_as(at: &AccountAt) -> Value {
    json!({ "chart": uuid(at.chart.0), "version": uuid(at.version.0), "account": uuid(at.account.0) })
}

fn served(served: &Served) -> Value {
    match served {
        Served::Prompt {
            id,
            through,
            continued,
        } => json!({
            "prompt": id.as_str(),
            "through": through.iter().map(|agent| agent.as_str()).collect::<Vec<_>>(),
            "continued": continued.iter().map(|prompt| prompt.as_str()).collect::<Vec<_>>(),
            "strength": strength(served.strength()),
        }),
        Served::Stopped { why, at } => json!({
            "stopped": stopped(*why),
            "at": at.as_ref().map(|agent| agent.as_str()),
        }),
    }
}

/// An account or a tag's source, with all it rests on, as every output takes it from here.
pub fn source(source: &Source) -> Value {
    let mut value = match &source.ground {
        Ground::Label { id, on, made_with } => {
            let (on, on_id) = match on {
                Subject::Call(id) => ("call", id.as_str()),
                Subject::Prompt(id) => ("prompt", id.as_str()),
                Subject::Session(id) => ("session", id.as_str()),
                Subject::Agent(id) => ("agent", id.as_str()),
                Subject::ToolCall(id) => ("tool_call", id.as_str()),
                // One that waits for its record reaches no row.
                Subject::MadeWith(id) => ("made_with", id.as_str()),
            };
            let mut value = json!({ "label": uuid(id.0), "on": on, "on_id": on_id });
            if let Some(tool_call) = made_with {
                value["made_with"] = json!(tool_call.as_str());
            }
            value
        }
        Ground::Rule { name, rules, read } => json!({
            "rule": name.as_str(),
            "when": asked(read),
            "rules": uuid(rules.0),
        }),
        Ground::Account { named, of } => {
            let mut value = given_as(named);
            value["of"] = self::source(of);
            value
        }
    };
    value["by"] = json!(source.by.as_str());
    value["at"] = json!(time_text(Timestamp::from_unix_nanos(source.at.0)));
    value["strength"] = json!(strength(source.strength));
    value
}

/// What a rule asked, the fields it left out left out.
fn asked(when: &When) -> Value {
    let fields = [
        ("model", when.model().map(|model| model.as_str())),
        ("agent", when.agent().map(|agent| agent.as_str())),
        ("purpose", when.purpose().map(|purpose| purpose.as_str())),
    ];
    let asked = fields
        .into_iter()
        .filter_map(|(field, value)| Some((field.to_string(), json!(value?))));
    Value::Object(asked.collect())
}

fn uuid(id: u128) -> String {
    Uuid::from_u128(id).to_string()
}

/// How sure, as every output writes it.
pub fn strength(strength: Strength) -> &'static str {
    match strength {
        Strength::Record => "record",
        Strength::Estimate => "estimate",
    }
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
