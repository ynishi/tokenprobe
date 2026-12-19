//! The lines of `classes --sorted` and `outcomes --sorted`: the document
//! `tokenprobe.sorted_entries`, the calls as they were sorted (REQ-22, REQ-23,
//! REQ-26, REQ-31, REQ-35; ADR-88, ADR-89, ADR-91).
//!
//! ```text
//! SortedHeader   (the rule that located the ledger, the rules, what the kinds
//!                 were read with, the definition when one is given, the
//!                 conventions, the cost state)                        first line
//! SortedEntryLine::of_classes | of_outcomes
//!                (SortedEntry + what Pricing::price made of its call) one line a call
//!                its `work`: SortedEntry::work, as export writes it
//! SortedEnd      (how many entries, what could not be read, the       last line
//!                 files a place is decided from not read)
//! ```
//!
//! It writes what the core holds and decides nothing: the place of a call on
//! each axis and the row that gave it, the kind of its run and what became of
//! its run (its outcome part and the commits counted as linked to it, a
//! `RunOutcome`) are the core's values of the [`SortedEntry`], named as
//! [`wire_names`] and the rules name them (the same names `classes` and
//! `outcomes` write): the `kind` of the links of a run is
//! [`wire_names::run_links`], and the output only writes the commits of the
//! variant that has them, as `links` writes where following a commit's
//! replacements ended. The values of a call are the parts of the one
//! `CallValues` (`output/call.rs`), made by `CallValues::of`, which `ExportCall`
//! holds as well, so they are written as `export` writes them, byte for byte
//! (`Observed`), the time included: a `Moment`, RFC 3339 in UTC, by the one
//! function both documents call.
//!
//! Invariants:
//!
//! - The members and their order are those of the structs, and the names of
//!   the members are the ones of the crate doc's tables.
//! - No path of the ledger and no text of a prompt is written: the ledger is its
//!   `from` and the prompt is the id the record carries, as in an export.
//! - The `outcome` member is there on a line of `outcomes --sorted` and on no
//!   line of `classes --sorted`, and the `definition` of the header is a
//!   definition for `outcomes` and `null` for `classes`: each is told by the
//!   type of the line and of the header, which each command makes with its own
//!   constructor, and not by a member that may or may not be there.
//! - The `commits` of `outcome.links` are there on the kind `linked` and on no
//!   other, and are never empty: a run with no counted link is `no_link` or
//!   `not_observed`, not an empty list, and the kind is the core's variant, so
//!   that no line names a commit for a run its `part` says has none.

use serde::Serialize;
use serde::ser::{SerializeMap, Serializer};
use tokenprobe::app::ports::KindSource;
use tokenprobe::domain::classify::{ClassRules, Classification, RunKind};
use tokenprobe::domain::commit::CommitHash;
use tokenprobe::domain::ids::SessionId;
use tokenprobe::domain::outcome::{OutcomeAccount, RunOutcome};
use tokenprobe::domain::price::{CallCost, Pricing};
use tokenprobe::domain::sorted::SortedEntry;
use tokenprobe::domain::totals::TotalsError;
use tokenprobe::domain::uncounted::Damaged;
use tokenprobe::domain::work_outcome::ByWorkSlot;
use tokenprobe::infra::wire_names;

use super::call::{CallIdentity, CallMeasures, CallOrigin, CallPresence, CallPrompt, CallValues};
use super::classes::RulesOutput;
use super::outcomes::{ByWorkName, UnitDefinitionOutput};
use super::{
    ComputedStatus, Conventions, CostOutput, DamagedFilesOutput, END_KIND, EstimatesName,
    HEADER_KIND, KindSourceOutput, LedgerRule, Moment, NOTICE, Source, Unreadable,
};

/// The version of the document `tokenprobe.sorted_entries`.
const SORTED_VERSION: u8 = 2;

/// The name of the form of the lines, which the header carries.
const SORTED_FORMAT: &str = "tokenprobe.sorted_entries";

/// The `kind` of the line of one call.
const ENTRY_KIND: &str = "sorted_entry";

/// What the header says `not_observed` means, on each axis it is a place of.
const NOT_OBSERVED_CONVENTION: &str = "class: what a row read was the purpose of the call, and no event observed the call; outcome: the run has no counted link and the ledger holds no commit sighting of its session";

/// What the header says the commits of `outcome.links` are, and how lines of
/// several commits add up.
const LINKS_CONVENTION: &str = "outcome.links: the commits counted as linked to the call's run, each by its full hash as links writes it in links[].commit, in the order of the hashes; no_link and not_observed when the run has no counted link, as part says. A call is under every commit its run is linked to, and its tokens are not split among them: the lines of one commit are the calls of the runs linked to it, and lines summed over several commits count a run linked to more than one of them once for each";

/// What the lines mean: the tokens and the times, which are the members of an
/// export's header (flattened first, so `input` and `time` come first), the
/// place `not_observed` and the commits of a run (`links`).
#[derive(Debug, PartialEq, Eq, Serialize)]
struct SortedConventions {
    #[serde(flatten)]
    calls: Conventions,
    not_observed: &'static str,
    links: &'static str,
    work_outcome: &'static str,
}

/// What the header says the `work_outcome` of a line is (ADR-111).
const WORK_OUTCOME_CONVENTION: &str = "work_outcome: null under a definition of unit run; under the unit work, what came of the piece of work the call's place is in, as outcomes writes it in work.parts: {\"part\":<yield, loss, pending, unknown, mixed, no_link or not_observed>,\"tie\":<record or estimate>}, or, when the call is in no piece of work, {\"part\":\"outside\",\"reason\"} or {\"part\":\"no_prompt\",\"reason\"} with the reason; the place is read as the definition's estimates says, so under estimates excluded it can differ from the line's work, which every placement acts on; the lines of a part, each work_outcome.tie apart, add up to that part of outcomes";

/// The outcome definition the parts of the runs were judged under, as the header
/// names it: what names it, which evidence counted, when it was judged and
/// whether GitHub was asked.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct DefinitionHeader {
    #[serde(flatten)]
    named: UnitDefinitionOutput,
    estimates: EstimatesName,
    judged_at: Moment,
    github: Option<String>,
}

impl DefinitionHeader {
    /// The definition `account` judged under, with its unit (ADR-111) and the
    /// repository `--github` was given, none when it was not.
    pub(crate) fn of(account: &OutcomeAccount, github: Option<&str>) -> Self {
        Self {
            named: UnitDefinitionOutput::of(account),
            estimates: EstimatesName(account.estimates()),
            judged_at: Moment::of(account.judged_at()),
            github: github.map(str::to_owned),
        }
    }
}

/// The first line: the version of the whole document, what the lines are, the
/// rules (and the definition) they were made under, and what the members mean.
///
/// `D` is what the `definition` member holds, and the command says it by the
/// type: `()`, written as `null`, for `classes`, which judges no outcome, and a
/// [`DefinitionHeader`] for `outcomes`.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct SortedHeader<D> {
    v: u8,
    kind: &'static str,
    format: &'static str,
    ledger: LedgerRule,
    session: Option<String>,
    rules: RulesOutput,
    kind_sources: Vec<KindSourceOutput>,
    definition: D,
    conventions: SortedConventions,
    cost: CostOutput,
}

impl SortedHeader<()> {
    /// The header of the entries of `classes` of `session` (or of all), found at
    /// the location that `from` decided, sorted under `rules` (read with
    /// `kind_sources`), priced as `pricing` says. It names no definition.
    pub(crate) fn of_classes(
        from: Source,
        session: Option<&SessionId>,
        rules: &ClassRules,
        kind_sources: &[KindSource],
        pricing: &Pricing<'_>,
    ) -> Self {
        Self::new(from, session, rules, kind_sources, (), pricing)
    }
}

impl SortedHeader<DefinitionHeader> {
    /// The header of the entries of `outcomes`, as [`SortedHeader::of_classes`]
    /// makes one, under `definition`, which the parts of the runs were judged
    /// under.
    pub(crate) fn of_outcomes(
        from: Source,
        session: Option<&SessionId>,
        rules: &ClassRules,
        kind_sources: &[KindSource],
        definition: DefinitionHeader,
        pricing: &Pricing<'_>,
    ) -> Self {
        Self::new(from, session, rules, kind_sources, definition, pricing)
    }
}

impl<D> SortedHeader<D> {
    fn new(
        from: Source,
        session: Option<&SessionId>,
        rules: &ClassRules,
        kind_sources: &[KindSource],
        definition: D,
        pricing: &Pricing<'_>,
    ) -> Self {
        Self {
            v: SORTED_VERSION,
            kind: HEADER_KIND,
            format: SORTED_FORMAT,
            ledger: LedgerRule { from },
            session: session.map(|id| id.as_str().to_owned()),
            rules: RulesOutput::of(rules.reference()),
            kind_sources: kind_sources.iter().map(KindSourceOutput::of).collect(),
            definition,
            conventions: SortedConventions {
                calls: Conventions::of_calls(),
                not_observed: NOT_OBSERVED_CONVENTION,
                links: LINKS_CONVENTION,
                work_outcome: WORK_OUTCOME_CONVENTION,
            },
            cost: CostOutput {
                computed: ComputedStatus::of_pricing(pricing),
                notice: NOTICE,
            },
        }
    }
}

/// Where a call is on each axis, with the row that gave it, and the kind of its
/// run. Every place is a name: a kind of the rules, `unclassified`,
/// `not_observed`, a share, and for a run `mixed` too.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct ClassPlaces {
    kind: String,
    kind_row: Option<usize>,
    share: &'static str,
    share_row: Option<usize>,
    run_kind: String,
}

impl ClassPlaces {
    fn of(class: &Classification, run_kind: RunKind, rules: &ClassRules) -> Self {
        Self {
            kind: wire_names::kind_slot(rules, class.kind()).to_owned(),
            kind_row: class.kind_row(),
            share: wire_names::share_slot(class.share()),
            share_row: class.share_row(),
            run_kind: wire_names::run_kind_of(rules, run_kind).to_owned(),
        }
    }
}

/// What became of the run of a call, as `outcomes` names it: its outcome part
/// and the links it has, both read from the one value of the core.
#[derive(Debug, PartialEq, Eq)]
struct OutcomePlace<'a>(RunOutcome<'a>);

impl Serialize for OutcomePlace<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(2))?;
        map.serialize_entry("part", wire_names::outcome_part(self.0.part()))?;
        map.serialize_entry("links", &RunLinks(self.0))?;
        map.end()
    }
}

/// The links of the run of a call: the kind from [`wire_names::run_links`], and
/// the commits where the run has some.
#[derive(Debug, PartialEq, Eq)]
struct RunLinks<'a>(RunOutcome<'a>);

impl Serialize for RunLinks<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("kind", wire_names::run_links(self.0))?;
        match self.0 {
            RunOutcome::Linked(run) => {
                let commits: Vec<&str> = run.commits().map(CommitHash::as_str).collect();
                map.serialize_entry("commits", &commits)?;
            }
            RunOutcome::Unlinked(_) => {}
        }
        map.end()
    }
}

/// What a line of `classes` adds to the members every line has: nothing. It is
/// flattened into the line, so it writes no member.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct NoOutcome {}

/// What a line of `outcomes` adds: the `outcome` member. It is flattened into
/// the line, so the member is written where the line holds it.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct WithOutcome<'a> {
    outcome: OutcomePlace<'a>,
    /// What came of the piece of work of the call (ADR-111); `null` under a
    /// definition of unit `run`.
    work_outcome: Option<ByWorkName>,
}

/// One call, sorted: its values as an export writes them, the places it was
/// given, and, from `outcomes`, the outcome part of its run and the commits
/// counted as linked to it.
///
/// `O` is what the command adds after the `class` member: [`NoOutcome`] for
/// `classes` and [`WithOutcome`] for `outcomes`, as the core's `SortedEntry` is
/// told by its own type argument. A line of `classes` cannot hold an `outcome`
/// and a line of `outcomes` cannot be without one.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct SortedEntryLine<O> {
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
    class: ClassPlaces,
    #[serde(flatten)]
    outcome: O,
    #[serde(flatten)]
    measures: CallMeasures,
}

impl SortedEntryLine<NoOutcome> {
    /// The line of an entry of `classes`, with what the run's [`Pricing`] made of
    /// its call.
    pub(crate) fn of_classes(
        entry: &SortedEntry<'_, ()>,
        rules: &ClassRules,
        cost: &CallCost<'_>,
    ) -> Result<Self, TotalsError> {
        Self::of(entry, rules, NoOutcome {}, cost)
    }
}

impl<'a> SortedEntryLine<WithOutcome<'a>> {
    /// The line of an entry of `outcomes`, with what became of its run (the part
    /// and the commits it is linked to), what came of the piece of work of its
    /// call under the unit `work` (`work`, the core's
    /// `WorkOutcomes::slot_of_call`: the part with the tie the judgement read,
    /// none under the unit `run`) and what the run's [`Pricing`] made of its
    /// call.
    pub(crate) fn of_outcomes(
        entry: &SortedEntry<'a, RunOutcome<'a>>,
        rules: &ClassRules,
        work: Option<ByWorkSlot>,
        cost: &CallCost<'_>,
    ) -> Result<Self, TotalsError> {
        let outcome = WithOutcome {
            outcome: OutcomePlace(entry.outcome()),
            work_outcome: work.map(ByWorkName),
        };
        Self::of(entry, rules, outcome, cost)
    }
}

impl<O> SortedEntryLine<O> {
    fn of<P: Copy>(
        entry: &SortedEntry<'_, P>,
        rules: &ClassRules,
        outcome: O,
        cost: &CallCost<'_>,
    ) -> Result<Self, TotalsError> {
        let agent_types = entry
            .agents()
            .iter()
            .map(|name| name.as_str().to_owned())
            .collect();
        let class = ClassPlaces::of(entry.class(), entry.run_kind(), rules);
        Ok(Self::assemble(
            CallValues::of(entry.call(), cost, &entry.place())?,
            agent_types,
            class,
            outcome,
        ))
    }

    /// The line of a sorted entry holding `values`: the one place the parts go
    /// into the line. `of` and the tests' fixtures call it.
    fn assemble(
        values: CallValues,
        agent_types: Vec<String>,
        class: ClassPlaces,
        outcome: O,
    ) -> Self {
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
            outcome,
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
    use tokenprobe::domain::ids::AgentId;
    use tokenprobe::domain::link::links::EvidencePolicy;
    use tokenprobe::domain::link_account::UnlinkedRun;
    use tokenprobe::domain::measured::{AbsentReason, Measured};
    use tokenprobe::domain::observation::{Parent, RunRef};
    use tokenprobe::domain::outcome::{
        DefinitionDigest, DefinitionId, DefinitionRef, DefinitionVersion,
    };
    use tokenprobe::domain::price::TableDate;
    use tokenprobe::domain::prompt::OutsidePrompt;
    use tokenprobe::domain::time::Timestamp;
    use tokenprobe::domain::work::{CallWork, OutsideWork, PlacedBy, WorkId};
    use tokenprobe::infra::classes::{rules_of, template};

    use super::super::call::{PlacedOutput, WorkPlaceOutput};
    use super::super::outcomes::DefinitionOutput;
    use super::super::{
        AbsentName, CallCostOutput, CostValue, FindingOutput, Observed, PLACED_CONVENTION,
        PresenceName, RunName, SplitValue, TableRefOutput, TokenValue, WORK_CONVENTION,
        time_observed,
    };
    use super::*;

    fn conventional() -> ClassRules {
        let text = template("conventional").expect("a template");
        rules_of(
            std::path::Path::new("the template conventional"),
            text.as_bytes(),
        )
        .expect("rules")
    }

    fn reference() -> DefinitionRef {
        DefinitionRef::new(
            DefinitionId::try_from("test").expect("valid"),
            DefinitionVersion::try_from("1").expect("valid"),
            TableDate::new(20_800).expect("in range"),
            DefinitionDigest::from_sha256(&[7; 32]),
        )
    }

    fn classes_header() -> SortedHeader<()> {
        SortedHeader::of_classes(
            Source::Argument,
            None,
            &conventional(),
            &[],
            &Pricing::NoTable,
        )
    }

    /// The header of `classes` when no definition is given, and of `outcomes`
    /// under it when one is.
    fn header_value(definition: Option<DefinitionHeader>) -> Value {
        match definition {
            None => serde_json::to_value(classes_header()),
            Some(definition) => serde_json::to_value(SortedHeader::of_outcomes(
                Source::Argument,
                None,
                &conventional(),
                &[],
                definition,
                &Pricing::NoTable,
            )),
        }
        .expect("a value")
    }

    /// The `outcome` member of a line of `outcomes`, of a run that became
    /// `outcome`. A run with a link is made by the program tests, since the
    /// core gives no way to make one without the ledger it is linked in.
    fn outcome(outcome: RunOutcome<'_>) -> WithOutcome<'_> {
        WithOutcome {
            outcome: OutcomePlace(outcome),
            work_outcome: None,
        }
    }

    const WITHOUT_LINK: RunOutcome<'static> = RunOutcome::Unlinked(UnlinkedRun::Sighted);
    const NOT_OBSERVED: RunOutcome<'static> = RunOutcome::Unlinked(UnlinkedRun::NotObserved);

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

    fn places() -> ClassPlaces {
        ClassPlaces {
            kind: "fix".to_owned(),
            kind_row: Some(1),
            share: "not_observed",
            share_row: None,
            run_kind: "not_observed".to_owned(),
        }
    }

    fn agent_types(agents: &[&str]) -> Vec<String> {
        agents.iter().map(|name| (*name).to_owned()).collect()
    }

    fn line<O>(run: RunName, agents: &[&str], outcome: O) -> SortedEntryLine<O> {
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
            CallCostOutput::NotComputed {
                state: "not_computed",
            },
            Vec::new(),
        );
        SortedEntryLine::assemble(
            values(run, measures),
            agent_types(agents),
            places(),
            outcome,
        )
    }

    /// A line as `line` makes one, but with every value present: tokens, the
    /// split, a reported cost, a computed cost of a table, and one mark.
    fn line_with_every_value<O>(run: RunName, agents: &[&str], outcome: O) -> SortedEntryLine<O> {
        let measures = CallMeasures::new(
            Observed {
                value: Some(TokenValue {
                    input: 10,
                    output: 20,
                    cache_read: 300,
                    cache_write: 40,
                    total: 370,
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
            CallCostOutput::Priced {
                state: "priced",
                table: TableRefOutput {
                    version: "example-2026-12".to_owned(),
                    date: "2026-12-01".to_owned(),
                    currency: "usd",
                    sha256: format!("ab{}0f", "00".repeat(30)),
                },
                value: CostValue {
                    currency: "usd",
                    amount: "0.00021".to_owned(),
                },
            },
            vec![FindingOutput::SeveralTranscriptObservations { count: 2 }],
        );
        SortedEntryLine::assemble(
            values(run, measures),
            agent_types(agents),
            places(),
            outcome,
        )
    }

    #[test]
    fn the_header_names_what_the_lines_are_and_writes_no_path() {
        let value = header_value(None);
        assert_eq!(
            names(&value),
            set([
                "v",
                "kind",
                "format",
                "ledger",
                "session",
                "rules",
                "kind_sources",
                "definition",
                "conventions",
                "cost"
            ])
        );
        assert_eq!(value["v"], 2);
        assert_eq!(value["kind"], "header");
        assert_eq!(value["format"], "tokenprobe.sorted_entries");
        // The ledger is the rule that found it, and nothing else of it.
        assert_eq!(value["ledger"], json!({ "from": "argument" }));
        assert_eq!(value["definition"], Value::Null);
        assert_eq!(
            names(&value["rules"]),
            set(["id", "version", "date", "sha256"])
        );
        assert!(!value.to_string().contains("path"));
    }

    #[test]
    fn the_members_are_written_in_the_order_of_the_structs() {
        let header = classes_header();
        let text = serde_json::to_string(&header).expect("text");
        assert!(
            text.starts_with(
                r#"{"v":2,"kind":"header","format":"tokenprobe.sorted_entries","ledger":{"from":"argument"},"session":null,"rules":{"id":"conventional","#
            ),
            "{text}"
        );
        let text = serde_json::to_string(&line(RunName(RunRef::Main), &[], outcome(WITHOUT_LINK)))
            .expect("text");
        assert!(
            text.starts_with(
                r#"{"kind":"sorted_entry","request_id":"req_1","session":"s1","run":{"kind":"main"},"agent_types":[],"prompt":{"value":"p1","absent_reason":null},"work":{"part":"groups","work":"issue-151","tie":"record","by":"stamp"},"placed":{"steps":[],"end":"own_prompt","prompt":"p1","reached_through":null,"prompt_from":null,"instructed_by":null,"stopped_at":null,"marks":[],"late":null},"model":"m","occurred_at":{"value":"2026-01-01T00:00:00Z","absent_reason":null},"presence":"both","class":{"kind":"fix","kind_row":1,"share":"not_observed","share_row":null,"run_kind":"not_observed"},"outcome":{"part":"no_link","links":{"kind":"no_link"}},"work_outcome":null,"tokens":"#
            ),
            "{text}"
        );
    }

    #[test]
    fn a_line_of_classes_is_written_byte_for_byte() {
        let expected = concat!(
            r#"{"kind":"sorted_entry","request_id":"req_1","session":"s1","run":{"kind":"main"},"#,
            r#""agent_types":[],"prompt":{"value":"p1","absent_reason":null},"#,
            r#""work":{"part":"groups","work":"issue-151","tie":"record","by":"stamp"},"#,
            r#""placed":{"steps":[],"end":"own_prompt","prompt":"p1","reached_through":null,"prompt_from":null,"instructed_by":null,"stopped_at":null,"marks":[],"late":null},"#,
            r#""model":"m","#,
            r#""occurred_at":{"value":"2026-01-01T00:00:00Z","absent_reason":null},"presence":"both","#,
            r#""class":{"kind":"fix","kind_row":1,"share":"not_observed","share_row":null,"run_kind":"not_observed"},"#,
            r#""tokens":{"value":null,"absent_reason":"not_carried"},"#,
            r#""cache_write_split":{"value":null,"absent_reason":"not_carried"},"#,
            r#""reported_cost":{"value":null,"absent_reason":"not_carried"},"#,
            r#""computed_cost":{"state":"not_computed"},"marks":[]}"#,
        );
        assert_eq!(
            serde_json::to_string(&line(RunName(RunRef::Main), &[], NoOutcome {}))
                .expect("serializes"),
            expected
        );
    }

    #[test]
    fn a_line_of_outcomes_with_every_value_is_written_byte_for_byte() {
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
            r#""class":{"kind":"fix","kind_row":1,"share":"not_observed","share_row":null,"run_kind":"not_observed"},"#,
            r#""outcome":{"part":"no_link","links":{"kind":"no_link"}},"work_outcome":null,"#,
            r#""tokens":{"value":{"input":10,"output":20,"cache_read":300,"cache_write":40,"total":370},"absent_reason":null},"#,
            r#""cache_write_split":{"value":{"five_minutes":40,"one_hour":0},"absent_reason":null},"#,
            r#""reported_cost":{"value":{"currency":"usd","amount":"0.000123"},"absent_reason":null},"#,
            r#""computed_cost":{"state":"priced","table":TABLE,"value":{"currency":"usd","amount":"0.00021"}},"#,
            r#""marks":[{"kind":"several_transcript_observations","count":2}]}"#,
        )
        .replace(
            "TABLE",
            &format!(
                r#"{{"version":"example-2026-12","date":"2026-12-01","currency":"usd","sha256":"ab{}0f"}}"#,
                "00".repeat(30)
            ),
        );
        assert_eq!(
            serde_json::to_string(&line_with_every_value(
                run,
                &["Explore", "Plan"],
                outcome(WITHOUT_LINK)
            ))
            .expect("serializes"),
            expected
        );
    }

    #[test]
    fn the_header_names_the_definition_when_the_parts_of_the_runs_are_given() {
        let named = DefinitionHeader {
            named: UnitDefinitionOutput {
                named: DefinitionOutput::of(&reference()),
                unit: "run",
            },
            estimates: EstimatesName(EvidencePolicy::RecordsOnly),
            judged_at: Moment::of(Timestamp::from_unix_nanos(1_797_415_200_000_000_000)),
            github: None,
        };
        let value = header_value(Some(named));
        assert_eq!(
            names(&value["definition"]),
            set([
                "id",
                "version",
                "date",
                "sha256",
                "unit",
                "estimates",
                "judged_at",
                "github"
            ])
        );
        assert_eq!(value["definition"]["estimates"], "excluded");
        assert_eq!(value["definition"]["judged_at"], "2026-12-16T10:00:00Z");
        assert_eq!(value["definition"]["github"], Value::Null);
    }

    #[test]
    fn the_header_says_how_a_time_is_written_and_what_not_observed_is() {
        let value = header_value(None);
        let conventions = &value["conventions"];
        assert_eq!(
            names(conventions),
            set([
                "input",
                "time",
                "work",
                "placed",
                "not_observed",
                "links",
                "work_outcome"
            ])
        );
        assert_eq!(
            conventions["input"],
            "excludes cache reads and cache writes"
        );
        assert_eq!(
            conventions["time"],
            "RFC 3339 in UTC: YYYY-MM-DDTHH:MM:SS[.fraction]Z, the fraction of up to 9 digits written only when there is one"
        );
        let said = conventions["not_observed"].as_str().expect("a sentence");
        assert!(said.contains("purpose"), "{said}");
        assert!(said.contains("commit sighting"), "{said}");
        assert_eq!(value["cost"]["computed"]["state"], "not_computed");
        // Both headers carry the sentence on the commits of a run, which names
        // where `links` writes them and says a run under several commits is
        // counted once for each.
        let outcomes = header_value(Some(DefinitionHeader {
            named: UnitDefinitionOutput {
                named: DefinitionOutput::of(&reference()),
                unit: "run",
            },
            estimates: EstimatesName(EvidencePolicy::RecordsOnly),
            judged_at: Moment::of(Timestamp::from_unix_nanos(1_797_415_200_000_000_000)),
            github: None,
        }));
        for value in [&value, &outcomes] {
            assert_eq!(value["v"], 2);
            let said = value["conventions"]["links"].as_str().expect("a sentence");
            assert!(said.contains("links[].commit"), "{said}");
            assert!(said.contains("once for each"), "{said}");
            assert!(said.contains("not split"), "{said}");
        }
    }

    #[test]
    fn the_conventions_are_written_input_then_time_then_work_then_placed_then_not_observed_then_links()
     {
        let text = serde_json::to_string(&classes_header()).expect("text");
        let at = text.find(r#""conventions":"#).expect("conventions");
        let conventions = &text[at..];
        let expected = format!(
            concat!(
                r#""conventions":{{"input":"excludes cache reads and cache writes","#,
                r#""time":"RFC 3339 in UTC: YYYY-MM-DDTHH:MM:SS[.fraction]Z, the fraction of up to 9 digits written only when there is one","#,
                r#""work":"{work}","placed":"{placed}","#,
                r#""not_observed":"{not_observed}","links":"{links}","work_outcome":"{work_outcome}"}},"#,
            ),
            work = WORK_CONVENTION,
            placed = PLACED_CONVENTION,
            not_observed = NOT_OBSERVED_CONVENTION,
            links = LINKS_CONVENTION,
            work_outcome = WORK_OUTCOME_CONVENTION.replace('"', "\\\""),
        );
        assert!(conventions.starts_with(&expected), "{conventions}");
    }

    #[test]
    fn the_sentence_on_the_links_of_a_run_names_the_words_the_core_writes_for_none() {
        // The sentence writes the two words by hand, so that a word the core
        // changes is seen here and not left in the header.
        for word in [wire_names::NO_LINK, wire_names::NOT_OBSERVED] {
            assert!(
                LINKS_CONVENTION.contains(word),
                "{word} is not in {LINKS_CONVENTION}"
            );
        }
        // The header writes the sentence as it is.
        let value = header_value(None);
        assert_eq!(value["conventions"]["links"], LINKS_CONVENTION);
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
    fn the_line_of_a_main_run_names_it_as_report_does_and_has_its_prompt() {
        let value =
            serde_json::to_value(line(RunName(RunRef::Main), &[], NoOutcome {})).expect("a value");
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
        let value =
            serde_json::to_value(line(run, &["Explore", "Plan"], NoOutcome {})).expect("a value");
        assert_eq!(
            value["run"],
            json!({ "kind": "agent", "id": "a1", "parent": { "kind": "main" } })
        );
        assert_eq!(value["agent_types"], json!(["Explore", "Plan"]));
    }

    #[test]
    fn the_class_and_the_outcome_of_a_line_hold_these_and_no_member_names_a_path_or_a_text() {
        let classes =
            serde_json::to_value(line(RunName(RunRef::Main), &[], NoOutcome {})).expect("value");
        let outcomes =
            serde_json::to_value(line(RunName(RunRef::Main), &[], outcome(NOT_OBSERVED)))
                .expect("value");
        assert_eq!(
            names(&classes["class"]),
            set(["kind", "kind_row", "share", "share_row", "run_kind"])
        );
        // The member `outcome` holds the part, then the links; a run with no
        // counted link has no `commits`, not an empty list, and says which of
        // the two it is as its part does.
        assert_eq!(
            outcomes["outcome"],
            json!({ "part": "not_observed", "links": { "kind": "not_observed" } })
        );
        let without = serde_json::to_value(line(RunName(RunRef::Main), &[], outcome(WITHOUT_LINK)))
            .expect("value");
        assert_eq!(
            without["outcome"],
            json!({ "part": "no_link", "links": { "kind": "no_link" } })
        );
        for value in [&outcomes, &without] {
            assert!(value["outcome"]["links"].get("commits").is_none());
        }
        // A place no row gave has no row, and is not a kind.
        assert_eq!(classes["class"]["share"], "not_observed");
        assert_eq!(classes["class"]["share_row"], Value::Null);
        // The work of a line is its part with the id or the reason, and, in a
        // group, its tie and what put it there (ADR-110), and nothing else: no
        // label, scope, source or path.
        assert_eq!(names(&classes["work"]), set(["part", "work", "tie", "by"]));
        // No member carries a path or the text of a prompt.
        for name in names(&classes)
            .into_iter()
            .chain(names(&classes["class"]))
            .chain(names(&classes["work"]))
        {
            assert!(!name.contains("path"), "{name}");
            assert!(!name.contains("text"), "{name}");
        }
    }

    #[test]
    fn the_work_of_a_line_is_written_in_the_words_of_report_by_work() {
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
