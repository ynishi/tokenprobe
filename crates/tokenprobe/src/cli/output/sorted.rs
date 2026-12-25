//! The lines of `classes --sorted`: the document `tokenprobe.sorted_entries`,
//! the calls as they were sorted (REQ-23, REQ-35, REQ-50, REQ-51, REQ-56;
//! ADR-134, ADR-147).
//!
//! ```text
//! SortedHeader   (the rule that located the ledger, the rules, the chart with
//!                 its accounts, what the kinds were read with, the conventions,
//!                 the notice of the cost)                             first line
//! SortedEntryLine::of(SortedEntry)                                    one line a call
//!                its `work`: SortedEntry::place, as export writes it
//! SortedEnd      (how many entries, what could not be read, the       last line
//!                 files a place is decided from not read)
//! ```
//!
//! It writes what the core holds and decides nothing: the account of a call and
//! the row that gave it are the core's values of the [`SortedEntry`], the place
//! named by [`wire_names`] and the account by the chart. The values
//! of a call are the parts of the one `CallValues` (`output/call.rs`), made by
//! `CallValues::of`, which `ExportCall` holds as well, so they are written as
//! `export` writes them, byte for byte (`Observed`), the time included: a
//! `Moment`, RFC 3339 in UTC, by the one function both documents call.
//!
//! Invariants:
//!
//! - The members and their order are those of the structs, and the names of
//!   the members are the ones of the crate doc's tables.
//! - No path of the ledger and no text of a prompt is written: the ledger is its
//!   `from` and the prompt is the id the record carries, as in an export.
//! - Nothing is added up: a line is one call, and the end line counts lines.

use serde::Serialize;
use tokenprobe::app::ports::KindSource;
use tokenprobe::domain::chart::{AccountId, Chart};
use tokenprobe::domain::classify::{ClassRules, Classification};
use tokenprobe::domain::ids::SessionId;
use tokenprobe::domain::sorted::SortedEntry;
use tokenprobe::domain::uncounted::Damaged;
use tokenprobe::infra::wire_names;

use super::call::{CallIdentity, CallMeasures, CallOrigin, CallPresence, CallPrompt, CallValues};
use super::chart::ChartWithAccounts;
use super::classes::RulesOutput;
use super::{
    Conventions, CostOutput, DamagedFilesOutput, END_KIND, HEADER_KIND, KindSourceOutput,
    LedgerRule, Source, Unreadable,
};

/// The version of the document `tokenprobe.sorted_entries`.
const SORTED_VERSION: u8 = 2;

/// The name of the form of the lines, which the header carries.
const SORTED_FORMAT: &str = "tokenprobe.sorted_entries";

/// The `kind` of the line of one call.
const ENTRY_KIND: &str = "sorted_entry";

/// What the header says the `class` of a line means.
const CLASS_CONVENTION: &str = "the account the call was given, by `place`: `account`, with its id, its name in `chart` and the `row` of the rules that gave it, and in `merged_from` the account the row names when that one was merged into it; `unclassified`, no row covers the call; `not_observed`, what a row read was the purpose of the call, and no event observed the call";

/// What the lines mean: the tokens and the times, which are the members of an
/// export's header (flattened first, so `input` and `time` come first), and the
/// `class`.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct SortedConventions {
    #[serde(flatten)]
    calls: Conventions,
    class: &'static str,
}

/// The first line: the version of the whole document, what the lines are, the
/// rules they were made under, and what the members mean.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct SortedHeader {
    v: u8,
    kind: &'static str,
    format: &'static str,
    ledger: LedgerRule,
    session: Option<String>,
    rules: RulesOutput,
    chart: ChartWithAccounts,
    kind_sources: Vec<KindSourceOutput>,
    conventions: SortedConventions,
    cost: CostOutput,
}

impl SortedHeader {
    /// The header of the entries of `session` (or of all), found at the location
    /// that `from` decided, sorted under `rules` (read with `kind_sources`).
    pub(crate) fn new(
        from: Source,
        session: Option<&SessionId>,
        rules: &ClassRules,
        kind_sources: &[KindSource],
    ) -> Self {
        Self {
            v: SORTED_VERSION,
            kind: HEADER_KIND,
            format: SORTED_FORMAT,
            ledger: LedgerRule { from },
            session: session.map(|id| id.as_str().to_owned()),
            rules: RulesOutput::of(rules.reference()),
            chart: ChartWithAccounts::of(rules.chart()),
            kind_sources: kind_sources.iter().map(KindSourceOutput::of).collect(),
            conventions: SortedConventions {
                calls: Conventions::of_calls(),
                class: CLASS_CONVENTION,
            },
            cost: CostOutput::new(),
        }
    }
}

/// An account as a line names it: by its id, and by its name in the version of
/// the chart the header writes.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct AccountNamed {
    account: String,
    name: Option<String>,
}

impl AccountNamed {
    fn of(chart: &Chart, id: AccountId) -> Self {
        Self {
            account: id.to_string(),
            name: chart
                .account(id)
                .map(|account| account.name().as_str().to_owned()),
        }
    }
}

/// The account of a call with the row that gave it, or why it has none.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct ClassPlace {
    place: &'static str,
    account: Option<String>,
    name: Option<String>,
    row: Option<usize>,
    merged_from: Option<AccountNamed>,
}

impl ClassPlace {
    fn of(class: &Classification, chart: &Chart) -> Self {
        let place = wire_names::class_place(class);
        match class {
            Classification::Account { given, row } => {
                let AccountNamed { account, name } = AccountNamed::of(chart, given.account);
                Self {
                    place,
                    account: Some(account),
                    name,
                    row: Some(*row),
                    merged_from: given.merged_from.map(|id| AccountNamed::of(chart, id)),
                }
            }
            Classification::Unclassified | Classification::NotObserved => Self {
                place,
                account: None,
                name: None,
                row: None,
                merged_from: None,
            },
        }
    }
}

/// One call, sorted: its values as an export writes them, and the account it was
/// given.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct SortedEntryLine {
    kind: &'static str,
    #[serde(flatten)]
    identity: CallIdentity,
    agent_types: Vec<String>,
    #[serde(flatten)]
    prompt: CallPrompt,
    #[serde(flatten)]
    origin: CallOrigin,
    #[serde(flatten)]
    presence: CallPresence,
    class: ClassPlace,
    #[serde(flatten)]
    measures: CallMeasures,
}

impl SortedEntryLine {
    /// The line of `entry`, its accounts named by `chart`.
    pub(crate) fn of(entry: &SortedEntry<'_>, chart: &Chart) -> Self {
        let agent_types = entry
            .agents()
            .iter()
            .map(|name| name.as_str().to_owned())
            .collect();
        let class = ClassPlace::of(entry.class(), chart);
        Self::assemble(
            CallValues::of(entry.call(), &entry.place()),
            agent_types,
            class,
        )
    }

    /// The line of a sorted entry holding `values`: the one place the parts go
    /// into the line. `of` and the tests' fixtures call it.
    fn assemble(values: CallValues, agent_types: Vec<String>, class: ClassPlace) -> Self {
        let CallValues {
            identity,
            origin,
            prompt,
            presence,
            measures,
        } = values;
        Self {
            kind: ENTRY_KIND,
            identity,
            agent_types,
            prompt,
            origin,
            presence,
            class,
            measures,
        }
    }
}

/// The last line: how many entries were written, and what could not be read. A
/// reader that did not get it was given a cut document.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct SortedEnd {
    kind: &'static str,
    entries: u64,
    unreadable_records: u64,
    damaged_files: DamagedFilesOutput,
    place_damaged_files: DamagedFilesOutput,
}

impl SortedEnd {
    /// The end of a document of `entries` entries, read with `unreadable` beside
    /// them: the records of unreadable input, and the files that could not be
    /// read, whose calls are not among the entries. `place_damaged` is the
    /// files of the whole ledger a place is decided from that could not be
    /// read (the core's `PlaceFacts::damaged`: the prompt and stamp files, the
    /// records of tool calls and runs, the work placements and the work marks,
    /// ADR-112): the calls of their prompts are among the entries. Those of a prompt whose stamp file is one are outside
    /// any work; a prompt file that is one changes only a prompt with no
    /// readable stamp, from `stamp_missing` to `submission_not_seen`.
    pub(crate) fn new(entries: u64, unreadable: Unreadable<'_>, place_damaged: &Damaged) -> Self {
        Self {
            kind: END_KIND,
            entries,
            unreadable_records: unreadable.records,
            damaged_files: DamagedFilesOutput::of(unreadable.damaged),
            place_damaged_files: DamagedFilesOutput::of(place_damaged),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use serde_json::{Value, json};
    use tokenprobe::domain::chart::Lineage;
    use tokenprobe::domain::classify::GivenAccount;
    use tokenprobe::domain::ids::AgentId;
    use tokenprobe::domain::measured::{AbsentReason, Measured};
    use tokenprobe::domain::observation::{Parent, RunRef};
    use tokenprobe::domain::prompt::OutsidePrompt;
    use tokenprobe::domain::time::Timestamp;
    use tokenprobe::domain::work::{CallWork, OutsideWork, PlacedBy, WorkId};
    use tokenprobe::infra::chart_file::provided;
    use tokenprobe::infra::classes::{rules_of, template};

    use super::super::call::{PlacedOutput, WorkPlaceOutput};
    use super::super::{
        AbsentName, CostValue, FindingOutput, Observed, PLACED_CONVENTION, PresenceName, RunName,
        SplitValue, TokenValue, WORK_CONVENTION, time_observed,
    };
    use super::*;

    fn conventional() -> ClassRules {
        let chart = provided().expect("a chart");
        let text = {
            let line = Lineage::of(chart.clone(), |_| Ok::<_, std::convert::Infallible>(None))
                .expect("a lineage");
            template("conventional", chart.id(), &line).expect("a template")
        };
        let written = rules_of(
            std::path::Path::new("the template conventional"),
            text.as_bytes(),
        )
        .expect("rules");
        ClassRules::of(written, chart).expect("rules of the chart")
    }

    fn header() -> SortedHeader {
        SortedHeader::new(Source::Argument, None, &conventional(), &[])
    }

    fn header_value() -> Value {
        serde_json::to_value(header()).expect("a value")
    }

    /// The names of the members of an object. `serde_json` keeps them sorted,
    /// so what is compared is the set of the names; the order the structs write
    /// them in is read from the text, below.
    fn names(value: &Value) -> BTreeSet<&str> {
        value
            .as_object()
            .expect("an object")
            .keys()
            .map(String::as_str)
            .collect()
    }

    fn set<'a>(list: impl IntoIterator<Item = &'a str>) -> BTreeSet<&'a str> {
        list.into_iter().collect()
    }

    /// The values of a call of the run `run`, with `measures` as what was
    /// measured of it.
    fn values(run: RunName, measures: CallMeasures) -> CallValues {
        CallValues {
            identity: CallIdentity::new("req_1", "s1", run),
            origin: CallOrigin::new(
                "m",
                time_observed(&Measured::Present(Timestamp::from_unix_nanos(
                    1_767_225_600_000_000_000,
                ))),
            ),
            prompt: CallPrompt::new(
                Observed {
                    value: Some("p1".to_owned()),
                    absent_reason: None,
                },
                WorkPlaceOutput::of(CallWork::In {
                    work: &WorkId::try_from("issue-151").expect("valid work id"),
                    by: PlacedBy::Stamp,
                }),
                PlacedOutput::own_prompt("p1"),
            ),
            presence: CallPresence::new(PresenceName::of(
                tokenprobe::domain::call::ObservedBy::Both,
            )),
            measures,
        }
    }

    /// The provided account `fix`, given by the second row.
    fn place() -> ClassPlace {
        let chart = provided().expect("a chart");
        ClassPlace::of(
            &Classification::Account {
                given: GivenAccount {
                    account: named(&chart, "fix"),
                    merged_from: None,
                },
                row: 1,
            },
            &chart,
        )
    }

    fn named(chart: &Chart, name: &str) -> AccountId {
        chart
            .accounts()
            .find(|account| account.name().as_str() == name)
            .expect("there")
            .id()
    }

    /// The id of the provided account `fix`, as text.
    fn fix() -> String {
        named(&provided().expect("a chart"), "fix").to_string()
    }

    fn agent_types(agents: &[&str]) -> Vec<String> {
        agents.iter().map(|name| (*name).to_owned()).collect()
    }

    fn line(run: RunName, agents: &[&str]) -> SortedEntryLine {
        let measures = CallMeasures::new(
            Observed {
                value: None,
                absent_reason: Some(AbsentName::of(AbsentReason::NotCarried)),
            },
            Observed {
                value: None,
                absent_reason: Some(AbsentName::of(AbsentReason::NotCarried)),
            },
            Observed::<CostValue> {
                value: None,
                absent_reason: Some(AbsentName::of(AbsentReason::NotCarried)),
            },
            Vec::new(),
        );
        SortedEntryLine::assemble(values(run, measures), agent_types(agents), place())
    }

    /// A line as `line` makes one, but with every value present: tokens, the
    /// split, a reported cost and one mark.
    fn line_with_every_value(run: RunName, agents: &[&str]) -> SortedEntryLine {
        let measures = CallMeasures::new(
            Observed {
                value: Some(TokenValue {
                    input: 10,
                    output: 20,
                    cache_read: 300,
                    cache_write: 40,
                }),
                absent_reason: None,
            },
            Observed {
                value: Some(SplitValue {
                    five_minutes: 40,
                    one_hour: 0,
                }),
                absent_reason: None,
            },
            Observed {
                value: Some(CostValue {
                    currency: "usd",
                    amount: "0.000123".to_owned(),
                }),
                absent_reason: None,
            },
            vec![FindingOutput::SeveralTranscriptObservations { count: 2 }],
        );
        SortedEntryLine::assemble(values(run, measures), agent_types(agents), place())
    }

    #[test]
    fn the_header_names_what_the_lines_are_and_writes_no_path() {
        let value = header_value();
        assert_eq!(
            names(&value),
            set([
                "v",
                "kind",
                "format",
                "ledger",
                "session",
                "rules",
                "chart",
                "kind_sources",
                "conventions",
                "cost"
            ])
        );
        assert_eq!(value["v"], 2);
        assert_eq!(value["kind"], "header");
        assert_eq!(value["format"], "tokenprobe.sorted_entries");
        // The ledger is the rule that found it, and nothing else of it.
        assert_eq!(value["ledger"], json!({ "from": "argument" }));
        assert_eq!(
            names(&value["rules"]),
            set(["id", "version", "date", "sha256"])
        );
        assert!(!value.to_string().contains("path"));
    }

    #[test]
    fn the_members_are_written_in_the_order_of_the_structs() {
        let header = header();
        let text = serde_json::to_string(&header).expect("text");
        assert!(
            text.starts_with(
                r#"{"v":2,"kind":"header","format":"tokenprobe.sorted_entries","ledger":{"from":"argument"},"session":null,"rules":{"id":"conventional","#
            ),
            "{text}"
        );
        assert!(
            text.contains(r#"},"chart":{"id":"01a2a9b1-3593-7182-b5dd-99abdc4c3442","name":"conventional","version":"#)
                && text.contains(r#","owner":"system","origin":null,"accounts":[{"id":"#),
            "{text}"
        );
        let text = serde_json::to_string(&line(RunName(RunRef::Main), &[])).expect("text");
        assert!(
            text.starts_with(
                r#"{"kind":"sorted_entry","request_id":"req_1","session":"s1","run":{"kind":"main"},"agent_types":[],"prompt":{"value":"p1","absent_reason":null},"work":{"part":"groups","work":"issue-151","tie":"record","by":"stamp"},"placed":{"steps":[],"end":"own_prompt","prompt":"p1","reached_through":null,"prompt_from":null,"instructed_by":null,"stopped_at":null,"marks":[],"late":null},"model":"m","occurred_at":{"value":"2026-01-01T00:00:00Z","absent_reason":null},"presence":"both","class":{"place":"account","account":"#
            ),
            "{text}"
        );
    }

    #[test]
    fn a_line_is_written_byte_for_byte() {
        let expected = concat!(
            r#"{"kind":"sorted_entry","request_id":"req_1","session":"s1","run":{"kind":"main"},"#,
            r#""agent_types":[],"prompt":{"value":"p1","absent_reason":null},"#,
            r#""work":{"part":"groups","work":"issue-151","tie":"record","by":"stamp"},"#,
            r#""placed":{"steps":[],"end":"own_prompt","prompt":"p1","reached_through":null,"prompt_from":null,"instructed_by":null,"stopped_at":null,"marks":[],"late":null},"#,
            r#""model":"m","#,
            r#""occurred_at":{"value":"2026-01-01T00:00:00Z","absent_reason":null},"presence":"both","#,
            r#""class":{"place":"account","account":"FIX","name":"fix","row":1,"merged_from":null},"#,
            r#""tokens":{"value":null,"absent_reason":"not_carried"},"#,
            r#""cache_write_split":{"value":null,"absent_reason":"not_carried"},"#,
            r#""reported_cost":{"value":null,"absent_reason":"not_carried"},"#,
            r#""marks":[]}"#,
        )
        .replace("FIX", &fix());
        assert_eq!(
            serde_json::to_string(&line(RunName(RunRef::Main), &[])).expect("serializes"),
            expected
        );
    }

    #[test]
    fn a_line_with_every_value_is_written_byte_for_byte() {
        let run = RunName(RunRef::Agent {
            id: AgentId::try_from("a1").expect("valid"),
            parent: Parent::Main,
        });
        let expected = concat!(
            r#"{"kind":"sorted_entry","request_id":"req_1","session":"s1","#,
            r#""run":{"kind":"agent","id":"a1","parent":{"kind":"main"}},"#,
            r#""agent_types":["Explore","Plan"],"prompt":{"value":"p1","absent_reason":null},"#,
            r#""work":{"part":"groups","work":"issue-151","tie":"record","by":"stamp"},"#,
            r#""placed":{"steps":[],"end":"own_prompt","prompt":"p1","reached_through":null,"prompt_from":null,"instructed_by":null,"stopped_at":null,"marks":[],"late":null},"#,
            r#""model":"m","#,
            r#""occurred_at":{"value":"2026-01-01T00:00:00Z","absent_reason":null},"presence":"both","#,
            r#""class":{"place":"account","account":"FIX","name":"fix","row":1,"merged_from":null},"#,
            r#""tokens":{"value":{"input":10,"output":20,"cache_read":300,"cache_write":40},"absent_reason":null},"#,
            r#""cache_write_split":{"value":{"five_minutes":40,"one_hour":0},"absent_reason":null},"#,
            r#""reported_cost":{"value":{"currency":"usd","amount":"0.000123"},"absent_reason":null},"#,
            r#""marks":[{"kind":"several_transcript_observations","count":2}]}"#,
        )
        .replace("FIX", &fix());
        assert_eq!(
            serde_json::to_string(&line_with_every_value(run, &["Explore", "Plan"],))
                .expect("serializes"),
            expected
        );
    }

    #[test]
    fn the_header_says_how_a_time_is_written_and_what_a_class_is() {
        let value = header_value();
        let conventions = &value["conventions"];
        assert_eq!(
            names(conventions),
            set(["input", "time", "work", "placed", "class"])
        );
        assert_eq!(
            conventions["input"],
            "excludes cache reads and cache writes"
        );
        assert_eq!(
            conventions["time"],
            "RFC 3339 in UTC: YYYY-MM-DDTHH:MM:SS[.fraction]Z, the fraction of up to 9 digits written only when there is one"
        );
        let said = conventions["class"].as_str().expect("a sentence");
        for place in ["account", "unclassified", "not_observed"] {
            assert!(said.contains(&format!("`{place}`")), "{said}");
        }
        assert_eq!(
            value["cost"],
            json!({ "notice": "The reported cost is not a bill." })
        );
    }

    #[test]
    fn the_conventions_are_written_input_then_time_then_work_then_placed_then_class() {
        let text = serde_json::to_string(&header()).expect("text");
        let at = text.find(r#""conventions":"#).expect("conventions");
        let conventions = &text[at..];
        let expected = format!(
            concat!(
                r#""conventions":{{"input":"excludes cache reads and cache writes","#,
                r#""time":"RFC 3339 in UTC: YYYY-MM-DDTHH:MM:SS[.fraction]Z, the fraction of up to 9 digits written only when there is one","#,
                r#""work":"{work}","placed":"{placed}","#,
                r#""class":"{class}"}},"#,
            ),
            work = WORK_CONVENTION,
            placed = PLACED_CONVENTION,
            class = CLASS_CONVENTION,
        );
        assert!(conventions.starts_with(&expected), "{conventions}");
    }

    #[test]
    fn a_time_with_a_fraction_and_one_without_are_written_as_the_header_says() {
        let at = |nanos| time_observed(&Measured::Present(Timestamp::from_unix_nanos(nanos)));
        let whole = serde_json::to_value(at(1_767_225_600_000_000_000)).expect("a value");
        assert_eq!(whole["value"], "2026-01-01T00:00:00Z");
        assert_eq!(whole["absent_reason"], Value::Null);
        let part = serde_json::to_value(at(1_767_225_603_500_000_000)).expect("a value");
        assert_eq!(part["value"], "2026-01-01T00:00:03.5Z");
        let nine = serde_json::to_value(at(1_767_225_600_000_000_001)).expect("a value");
        assert_eq!(nine["value"], "2026-01-01T00:00:00.000000001Z");
    }

    #[test]
    fn a_time_that_is_absent_is_null_with_its_reason() {
        let absent = time_observed(&Measured::Absent(AbsentReason::NotCarried));
        assert_eq!(
            serde_json::to_value(absent).expect("a value"),
            json!({ "value": null, "absent_reason": "not_carried" })
        );
    }

    #[test]
    fn the_line_of_a_main_run_names_it_and_has_its_prompt() {
        let value = serde_json::to_value(line(RunName(RunRef::Main), &[])).expect("a value");
        assert_eq!(value["run"], json!({ "kind": "main" }));
        assert_eq!(
            value["prompt"],
            json!({ "value": "p1", "absent_reason": null })
        );
        assert_eq!(value["agent_types"], json!([]));
        assert_eq!(value["occurred_at"]["value"], "2026-01-01T00:00:00Z");
    }

    #[test]
    fn the_line_of_an_agent_names_its_id_its_parent_and_the_types_it_was_read_with() {
        let run = RunName(RunRef::Agent {
            id: AgentId::try_from("a1").expect("valid"),
            parent: Parent::Main,
        });
        let value = serde_json::to_value(line(run, &["Explore", "Plan"])).expect("a value");
        assert_eq!(
            value["run"],
            json!({ "kind": "agent", "id": "a1", "parent": { "kind": "main" } })
        );
        assert_eq!(value["agent_types"], json!(["Explore", "Plan"]));
    }

    #[test]
    fn the_class_of_a_line_holds_these_and_no_member_names_a_path_or_a_text() {
        let value = serde_json::to_value(line(RunName(RunRef::Main), &[])).expect("value");
        assert_eq!(
            names(&value["class"]),
            set(["place", "account", "name", "row", "merged_from"])
        );
        // The work of a line is its part with the id or the reason, and, in a
        // group, its tie and what put it there (ADR-110), and nothing else: no
        // label, scope, source or path.
        assert_eq!(names(&value["work"]), set(["part", "work", "tie", "by"]));
        // No member carries a path or the text of a prompt.
        for name in names(&value)
            .into_iter()
            .chain(names(&value["class"]))
            .chain(names(&value["work"]))
        {
            assert!(!name.contains("path"), "{name}");
            assert!(!name.contains("text"), "{name}");
        }
    }

    #[test]
    fn a_class_is_an_account_with_its_row_or_a_place_with_neither() {
        let chart = provided().expect("a chart");
        let (feat, fix) = (named(&chart, "feat"), named(&chart, "fix"));
        let merged = ClassPlace::of(
            &Classification::Account {
                given: GivenAccount {
                    account: fix,
                    merged_from: Some(feat),
                },
                row: 0,
            },
            &chart,
        );
        assert_eq!(
            serde_json::to_value(merged).expect("a value"),
            json!({
                "place": "account", "account": fix.to_string(), "name": "fix", "row": 0,
                "merged_from": { "account": feat.to_string(), "name": "feat" }
            })
        );
        for (class, word) in [
            (Classification::Unclassified, "unclassified"),
            (Classification::NotObserved, "not_observed"),
        ] {
            assert_eq!(
                serde_json::to_value(ClassPlace::of(&class, &chart)).expect("a value"),
                json!({
                    "place": word, "account": null, "name": null, "row": null,
                    "merged_from": null
                })
            );
        }
    }

    #[test]
    fn the_work_of_a_line_is_its_part_with_the_id_or_the_reason() {
        let place = |work| serde_json::to_value(WorkPlaceOutput::of(work)).expect("a value");
        let id = WorkId::try_from("issue-151").expect("valid work id");
        assert_eq!(
            place(CallWork::In {
                work: &id,
                by: PlacedBy::Stamp,
            }),
            json!({ "part": "groups", "work": "issue-151", "tie": "record", "by": "stamp" })
        );
        assert_eq!(
            place(CallWork::In {
                work: &id,
                by: PlacedBy::ToolMark,
            }),
            json!({ "part": "groups", "work": "issue-151", "tie": "record", "by": "tool_mark" })
        );
        for (reason, word) in [
            (OutsideWork::StampedNone, "stamped_none"),
            (OutsideWork::SourcesDisagree, "sources_disagree"),
            (OutsideWork::MarksDisagree, "marks_disagree"),
            (OutsideWork::StampUndecided, "stamp_undecided"),
            (OutsideWork::StampMissing, "stamp_missing"),
            (OutsideWork::SubmissionNotSeen, "submission_not_seen"),
        ] {
            assert_eq!(
                place(CallWork::Outside(reason)),
                json!({ "part": "outside", "reason": word })
            );
        }
        for (path, word) in [
            (OutsidePrompt::EventCarriedNone, "event_carried_none"),
            (
                OutsidePrompt::TranscriptCarriedNone,
                "transcript_carried_none",
            ),
            (
                OutsidePrompt::EventCarriedNoneTranscriptNotRead,
                "event_carried_none_transcript_not_read",
            ),
        ] {
            assert_eq!(
                place(CallWork::NoPrompt(path)),
                json!({ "part": "no_prompt", "reason": word })
            );
        }
        for (basis, word, tie) in [
            (
                tokenprobe::domain::placement::Basis::Estimate,
                "estimate",
                "estimate",
            ),
            (
                tokenprobe::domain::placement::Basis::Stated,
                "stated",
                "record",
            ),
            (tokenprobe::domain::placement::Basis::Test, "test", "record"),
        ] {
            assert_eq!(
                place(CallWork::In {
                    work: &id,
                    by: PlacedBy::Placement(basis),
                }),
                json!({
                    "part": "groups", "work": "issue-151", "tie": tie,
                    "by": "placement", "basis": word
                })
            );
            assert_eq!(
                place(CallWork::PlacedNone(basis)),
                json!({ "part": "outside", "reason": "placed_none", "basis": word })
            );
        }
        for (kind, word) in [
            (tokenprobe::domain::placement::PathSubject::Call, "call"),
            (tokenprobe::domain::placement::PathSubject::Prompt, "prompt"),
        ] {
            assert_eq!(
                place(CallWork::PlacementBroken(kind)),
                json!({ "part": "outside", "reason": "placement_broken", "subject": word })
            );
        }
    }

    #[test]
    fn the_end_counts_the_entries_and_tells_what_could_not_be_read() {
        let damaged = Damaged::default();
        let end = SortedEnd::new(
            3,
            Unreadable {
                records: 2,
                damaged: &damaged,
            },
            &damaged,
        );
        assert_eq!(
            serde_json::to_value(end).expect("a value"),
            json!({
                "kind": "end",
                "entries": 3,
                "unreadable_records": 2,
                "damaged_files": { "count": 0, "files": [] },
                "place_damaged_files": { "count": 0, "files": [] }
            })
        );
    }
}
