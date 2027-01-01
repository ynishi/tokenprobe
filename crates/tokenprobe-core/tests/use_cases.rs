//! The use cases on repositories that hold everything in memory, by what the crate gives to others.

use std::cell::{Cell, RefCell};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use tokenprobe_core::app::label::{AccountAsked, Labelled, Wanted};
use tokenprobe_core::app::stopped::Stopped;
use tokenprobe_core::app::{chart, group, intake, label, price, rows, rules};
use tokenprobe_core::domain::call::{
    AskedIn, AskedOn, Asker, Call, Client, Difference, OnStrand, Run, Source, Statement, Tokens,
    ToolUse, Unasked, Unread,
};
use tokenprobe_core::domain::chart::{Change, Chart, ChartRefused, InUse};
use tokenprobe_core::domain::evidence::{KnownBy, Strength, Warrant};
use tokenprobe_core::domain::group::Group;
use tokenprobe_core::domain::label::{Batch, Label, LabelSet, Placed, Subject};
use tokenprobe_core::domain::offer::Offering;
use tokenprobe_core::domain::price::{Draft, LIST, Price, PriceTable, Priced, Rates, Sound};
use tokenprobe_core::domain::provided;
use tokenprobe_core::domain::route::{Served, Stop};
use tokenprobe_core::domain::row::{AskedBy, Desk, Placed as Account, Row, ToolCallRow, Unwritten};
use tokenprobe_core::domain::row::{CallRow, Ground, Why};
use tokenprobe_core::domain::rules::Field;
use tokenprobe_core::domain::rules::{Rules, Wanted as Rule, When};
use tokenprobe_core::domain::scope::Family;
use tokenprobe_core::domain::seen::Sighting;
use tokenprobe_core::domain::strand::Strand;
use tokenprobe_core::domain::subagent::{Parent, Subagent};
use tokenprobe_core::domain::tag::Tag;
use tokenprobe_core::domain::told::Unsure;
use tokenprobe_core::domain::unkept::Unkept;
use tokenprobe_core::domain::words::{
    AccountId, AccountName, AgentId, AgentKey, AgentName, Basis, CallId, ChartId, ChartName,
    ClientName, CommitHash, Digest, GroupName, LineId, Model, Moment, PromptId, Purpose, RuleName,
    SessionId, StrandId, ToolCallId, ToolName, TurnId, Writer,
};
use tokenprobe_core::ports::{
    Agents, Aggregate, CallRepository, ChartRepository, Clock, End, GroupRepository, Ids,
    LabelRepository, OutputFailed, PriceRepository, RepositoryFailed, Revision, RowOutput,
    RulesRepository, SubagentRepository, Unended, Written,
};

type Kept<T> = Result<T, RepositoryFailed>;

/// Counts the writes. One that is told to moves on by itself after it was read, as when another
/// process writes.
#[derive(Default)]
struct Writes {
    at: Cell<u64>,
    another_writes: bool,
}

impl Writes {
    fn revision<A>(&self) -> Revision<A> {
        let read = Revision::read_at(self.at.get());
        if self.another_writes {
            self.at.set(self.at.get() + 1);
        }
        read
    }

    fn follows<A>(&self, after: &Revision<A>) -> bool {
        let follows = after.at() == self.at.get();
        if follows {
            self.at.set(self.at.get() + 1);
        }
        follows
    }
}

#[derive(Default)]
struct Charts {
    held: BTreeMap<ChartId, Chart>,
    in_use: Option<InUse>,
    writes: Writes,
}

impl ChartRepository for Charts {
    fn revision(&self) -> Kept<Revision<Chart>> {
        Ok(self.writes.revision())
    }
    fn in_use(&self) -> Kept<Option<InUse>> {
        Ok(self.in_use)
    }
    fn chart(&self, id: ChartId) -> Kept<Option<Chart>> {
        Ok(self.held.get(&id).cloned())
    }
    fn all(&self) -> Kept<Vec<Chart>> {
        Ok(self.held.values().cloned().collect())
    }
    fn keep(
        &mut self,
        after: Revision<Chart>,
        chart: Option<Unkept<Chart>>,
        chosen: Option<Unkept<InUse>>,
    ) -> Kept<Written> {
        let (chart, chosen) = (chart.map(Unkept::keep), chosen.map(Unkept::keep));
        if !self.writes.follows(&after) {
            return Ok(Written::Moved);
        }
        self.held
            .extend(chart.into_iter().map(|chart| (chart.id(), chart)));
        self.in_use = chosen.or(self.in_use);
        Ok(Written::Kept)
    }
}

#[derive(Default)]
struct InPlace {
    rules: Option<Rules>,
    writes: Writes,
}

impl RulesRepository for InPlace {
    fn revision(&self) -> Kept<Revision<Rules>> {
        Ok(self.writes.revision())
    }
    fn in_place(&self) -> Kept<Option<Rules>> {
        Ok(self.rules.clone())
    }
    fn put(&mut self, after: Revision<Rules>, rules: Unkept<Rules>) -> Kept<Written> {
        let rules = rules.keep();
        if !self.writes.follows(&after) {
            return Ok(Written::Moved);
        }
        self.rules = Some(rules);
        Ok(Written::Kept)
    }
}

#[derive(Default)]
struct Labels {
    held: Vec<Label>,
    placed: BTreeMap<ToolCallId, BTreeSet<Placed>>,
    another_writes: bool,
    /// How many sets each question for those that nothing places was answered with.
    unplaced: RefCell<Vec<usize>>,
}

impl Labels {
    fn set(&self, subject: &Subject) -> LabelSet {
        let labels = self
            .held
            .iter()
            .filter(|label| label.subject() == subject)
            .cloned();
        let placed = match subject {
            Subject::MadeWith(tool_call) => self.placed.get(tool_call),
            _ => None,
        };
        let placed = placed.into_iter().flatten().cloned().collect();
        LabelSet::of(subject.clone(), labels.collect(), placed)
    }
}

impl LabelRepository for Labels {
    fn of(&self, on: &BTreeSet<Subject>) -> Kept<Vec<LabelSet>> {
        Ok(on.iter().map(|subject| self.set(subject)).collect())
    }
    fn placed_in(&self, places: &BTreeSet<Placed>) -> Kept<Vec<LabelSet>> {
        let of = self.placed.iter();
        let of = of.filter(|(_, placed)| !placed.is_disjoint(places));
        Ok(of
            .map(|(tool_call, _)| self.set(&Subject::MadeWith(tool_call.clone())))
            .collect())
    }
    fn unplaced_since(&self, at: Moment) -> Kept<Vec<LabelSet>> {
        let late = self.held.iter().filter(|label| label.evidence().at >= at);
        let subjects: BTreeSet<&Subject> = late.map(Label::subject).collect();
        let nowhere = subjects.into_iter().filter(|subject| match subject {
            Subject::MadeWith(tool_call) => !self.placed.contains_key(tool_call),
            _ => false,
        });
        let sets: Vec<LabelSet> = nowhere.map(|subject| self.set(subject)).collect();
        self.unplaced.borrow_mut().push(sets.len());
        Ok(sets)
    }
    fn all(&self) -> Kept<Vec<LabelSet>> {
        let subjects: BTreeSet<&Subject> = self.held.iter().map(Label::subject).collect();
        Ok(subjects
            .into_iter()
            .map(|subject| self.set(subject))
            .collect())
    }
    fn add(&mut self, batch: Unkept<Batch>) -> Kept<Written> {
        let batch = batch.keep();
        if self.another_writes {
            return Ok(Written::Moved);
        }
        self.held.extend(batch.labels().iter().cloned());
        Ok(Written::Kept)
    }
    fn place(&mut self, tool_call: ToolCallId, made_in: Placed) -> Kept<()> {
        self.placed.entry(tool_call).or_default().insert(made_in);
        Ok(())
    }
}

#[derive(Default)]
struct Calls {
    held: BTreeMap<CallId, Call>,
    unasked: Unasked,
    unread: BTreeSet<Unread>,
    read_since: BTreeSet<Digest>,
    seen: BTreeSet<Sighting>,
    strands: BTreeMap<StrandId, Strand>,
}

impl Calls {
    /// The sessions of all of a strand, and its own.
    fn sessions_of_strand(&self, id: &StrandId) -> BTreeSet<SessionId> {
        let named = self.strands.get(id).into_iter();
        named
            .flat_map(|strand| strand.every_root().each().chain(strand.every_own().each()))
            .cloned()
            .collect()
    }

    /// The sessions of the strands the tool call was asked for on.
    fn sessions_asked_on(&self, tool: &ToolUse) -> BTreeSet<SessionId> {
        let on = tool.every_strand().each();
        on.flat_map(|asked| self.sessions_of_strand(&asked.on.strand))
            .collect()
    }
}

fn sessions_of(call: &Call) -> BTreeSet<SessionId> {
    call.statements().map(|said| said.session.clone()).collect()
}

/// The sessions a run of which is told to have asked for the tool call.
fn asked_in(tool: &ToolUse) -> BTreeSet<SessionId> {
    let runs = tool.everywhere_asked().each();
    runs.map(|run| run.session.clone()).collect()
}

/// Puts the call where it is: in its sessions, or in none.
fn place(family: &mut Family, call: &Call) {
    family.sessions.extend(sessions_of(call));
    if !call.is_told() {
        family.only_named.insert(call.id().clone());
    }
}

impl CallRepository for Calls {
    fn held(&self, ids: &BTreeSet<CallId>) -> Kept<Vec<Call>> {
        Ok(ids
            .iter()
            .filter_map(|id| self.held.get(id).cloned())
            .collect())
    }
    fn take(
        &mut self,
        calls: Vec<Call>,
        unasked: Unasked,
        strands: Vec<Strand>,
        unread: Vec<Unread>,
        read_since: BTreeSet<Digest>,
        seen: BTreeSet<Sighting>,
    ) -> Kept<()> {
        for strand in strands {
            let id = strand.id().clone();
            self.strands
                .entry(id.clone())
                .or_insert_with(|| Strand::named(id))
                .join(strand);
        }
        self.seen.extend(seen);
        self.read_since.extend(read_since);
        self.unasked.join(unasked);
        for call in calls {
            let named = || Call::named(call.id().clone());
            self.held
                .entry(call.id().clone())
                .or_insert_with(named)
                .join(call);
        }
        self.unread.extend(unread);
        Ok(())
    }
    fn sessions(&self) -> Kept<BTreeSet<SessionId>> {
        let told = self.held.values().flat_map(sessions_of);
        let asked = self.unasked.tool_calls().values().flat_map(asked_in);
        let named = self
            .strands
            .keys()
            .flat_map(|id| self.sessions_of_strand(id));
        Ok(told.chain(asked).chain(named).collect())
    }
    fn strands(&self, sessions: &BTreeSet<SessionId>) -> Kept<Vec<Strand>> {
        let of = self.strands.iter();
        let of = of.filter(|(id, _)| !self.sessions_of_strand(id).is_disjoint(sessions));
        Ok(of.map(|(_, strand)| strand.clone()).collect())
    }
    fn shared(&self) -> Kept<Vec<Family>> {
        let mut shared = Vec::new();
        let mut of_tool_calls: BTreeMap<&ToolCallId, Family> = BTreeMap::new();
        for call in self.held.values() {
            let mut own = Family::default();
            place(&mut own, call);
            shared.push(own);
            for id in call.tool_calls().keys() {
                place(of_tool_calls.entry(id).or_default(), call);
            }
        }
        for (id, tool) in self.unasked.tool_calls() {
            let family = of_tool_calls.entry(id).or_default();
            family.sessions.extend(asked_in(tool));
            family.sessions.extend(self.sessions_asked_on(tool));
        }
        shared.extend(of_tool_calls.into_values());
        let mut of_names: BTreeMap<&ToolCallId, Family> = BTreeMap::new();
        for tool in self.unasked.tool_calls().values() {
            for name in tool.every_name().each() {
                let family = of_names.entry(name).or_default();
                family.sessions.extend(self.sessions_asked_on(tool));
            }
        }
        shared.extend(of_names.into_values());
        shared.extend(self.strands.keys().map(|id| Family {
            sessions: self.sessions_of_strand(id),
            ..Family::default()
        }));
        Ok(shared)
    }
    fn of_sessions(&self, sessions: &BTreeSet<SessionId>) -> Kept<Vec<Call>> {
        let told = |call: &&Call| !sessions_of(call).is_disjoint(sessions);
        Ok(self.held.values().filter(told).cloned().collect())
    }
    fn only_named(&self) -> Kept<BTreeSet<CallId>> {
        let named = self.held.values().filter(|call| !call.is_told());
        Ok(named.map(|call| call.id().clone()).collect())
    }
    fn asked_in(&self, sessions: &BTreeSet<SessionId>) -> Kept<Unasked> {
        let mut asked = Unasked::default();
        for (id, tool) in self.unasked.tool_calls() {
            let runs = tool.everywhere_asked().each();
            let mut told_here = false;
            for run in runs.filter(|run| sessions.contains(&run.session)) {
                asked.asked_in(id.clone(), run.clone());
                told_here = true;
            }
            if !self.sessions_asked_on(tool).is_disjoint(sessions) {
                for on in tool.every_strand().each() {
                    asked.asked_on(id.clone(), on.clone());
                }
                told_here = true;
            }
            if told_here {
                let told = asked.tells_of(id.clone());
                let tools = tool.every_tool().each().cloned();
                tools.for_each(|tool| told.is_of(tool));
                let names = tool.every_name().each().cloned();
                names.for_each(|name| told.known_as(name));
                let places = tool.places().iter().cloned();
                places.for_each(|place| told.worked_on(place));
                let to = tool.messaged().iter().cloned();
                to.for_each(|to| told.sent(to));
            }
        }
        Ok(asked)
    }
    fn unasked(&self) -> Kept<Unasked> {
        let mut commits = Unasked::default();
        for (id, tool) in self.unasked.tool_calls() {
            for (hash, ways) in tool.everything_made() {
                commits.made(id.clone(), hash.clone(), None);
                let ways = ways.each();
                ways.for_each(|how| commits.made(id.clone(), hash.clone(), Some(*how)));
            }
        }
        Ok(commits)
    }
    fn seen_in(&self, sessions: &BTreeSet<SessionId>) -> Kept<BTreeSet<Sighting>> {
        let seen = self.seen.iter();
        let seen = seen.filter(|one| sessions.contains(&one.session));
        Ok(seen.cloned().collect())
    }
    fn unread(&self) -> Kept<Vec<Unread>> {
        let left = self.unread.iter();
        let left = left.filter(|one| !self.read_since.contains(&one.digest));
        Ok(left.cloned().collect())
    }
    fn made_in(&self, session: &SessionId, prompt: &PromptId) -> Kept<(Vec<Call>, Unasked)> {
        let made = |said: &Statement| {
            &said.session == session
                && said.run == Run::Main
                && said.prompt.as_ref() == Some(prompt)
        };
        let calls = self.held.values();
        let calls = calls.filter(|call| call.statements().any(made));
        Ok((calls.cloned().collect(), Unasked::default()))
    }
    fn prompts_since(&self, session: &SessionId, at: Moment) -> Kept<Vec<PromptId>> {
        let said = self.held.values().flat_map(Call::statements);
        let said = said.filter(|said| &said.session == session && said.run == Run::Main);
        let mut last: BTreeMap<&PromptId, Moment> = BTreeMap::new();
        for (prompt, made) in said.filter_map(|said| said.prompt.as_ref().zip(said.at)) {
            if made >= at {
                let last = last.entry(prompt).or_insert(made);
                *last = made.max(*last);
            }
        }
        let mut each: Vec<_> = last.into_iter().collect();
        each.sort_by_key(|(prompt, at)| (Reverse(*at), *prompt));
        Ok(each.into_iter().map(|(prompt, _)| prompt.clone()).collect())
    }
}

#[derive(Default)]
struct Subagents(BTreeMap<AgentKey, Subagent>);

impl SubagentRepository for Subagents {
    fn take(&mut self, subagents: Vec<Subagent>) -> Kept<()> {
        for subagent in subagents {
            let key = subagent.key().clone();
            let named = || Subagent::named(key.clone());
            self.0
                .entry(key.clone())
                .or_insert_with(named)
                .join(subagent);
        }
        Ok(())
    }
    fn of_sessions(&self, sessions: &BTreeSet<SessionId>) -> Kept<Vec<Subagent>> {
        let of = self
            .0
            .values()
            .filter(|subagent| sessions.contains(&subagent.key().session));
        Ok(of.cloned().collect())
    }
}

#[derive(Default)]
struct Prices(BTreeMap<LineId, PriceTable<Sound>>);

impl PriceRepository for Prices {
    fn all(&self) -> Kept<Vec<PriceTable<Sound>>> {
        Ok(self.0.values().cloned().collect())
    }
    fn put(&mut self, table: Unkept<PriceTable<Sound>>) -> Kept<()> {
        let table = table.keep();
        self.0.insert(table.line().clone(), table);
        Ok(())
    }
}

#[derive(Default)]
struct Groups(BTreeMap<GroupName, Group>);

impl GroupRepository for Groups {
    fn all(&self) -> Kept<Vec<Group>> {
        Ok(self.0.values().cloned().collect())
    }
    fn put(&mut self, group: Unkept<Group>) -> Kept<()> {
        let group = group.keep();
        self.0.insert(group.name().clone(), group);
        Ok(())
    }
}

/// No agent is said to offer or to lack anything.
struct Undeclared;

impl Agents for Undeclared {
    fn offering(&self) -> Offering {
        Offering::new(BTreeMap::new())
    }
}

struct Noon;

impl Clock for Noon {
    fn now(&self) -> Moment {
        Moment::at(0)
    }
}

struct At(Moment);

impl Clock for At {
    fn now(&self) -> Moment {
        self.0
    }
}

/// Ids counted up, none of which tokenprobe ships.
#[derive(Default)]
struct Counted(u128);

impl Ids for Counted {
    fn next(&mut self) -> u128 {
        self.0 += 1;
        self.0
    }
}

#[derive(Default)]
struct Out {
    rows: Vec<Row>,
    ended: Option<End>,
}

impl RowOutput for Out {
    fn begin(&mut self, _: &Desk) -> Result<Unended, OutputFailed> {
        Ok(Unended::begun())
    }
    fn row(&mut self, row: Unwritten) -> Result<(), OutputFailed> {
        self.rows.push(row.write());
        Ok(())
    }
    fn end(&mut self, begun: Unended, end: End) -> Result<(), OutputFailed> {
        begun.end();
        self.ended = Some(end);
        Ok(())
    }
}

/// Everything there is.
#[derive(Default)]
struct Ledger {
    charts: Charts,
    rules: InPlace,
    labels: Labels,
    calls: Calls,
    subagents: Subagents,
    prices: Prices,
    groups: Groups,
    ids: Counted,
}

impl Ledger {
    fn give(&mut self, wanted: Wanted) -> Result<Labelled, Stopped> {
        let Ledger {
            charts,
            labels,
            ids,
            ..
        } = self;
        label::give(wanted, me(), Warrant::AtWork, &Noon, charts, ids, labels)
    }

    fn change(&mut self, asked: chart::Asked) -> Result<bool, Stopped> {
        chart::change(asked, me(), &Noon, &mut self.charts, &mut self.ids)
    }

    fn put(&mut self, wanted: Vec<Rule>) -> Result<bool, Stopped> {
        let Ledger {
            charts, rules, ids, ..
        } = self;
        rules::put(wanted, me(), &Noon, charts, ids, rules)
    }

    fn take(&mut self, calls: Vec<Call>) -> intake::Taken {
        let told = intake::Told {
            calls,
            ..intake::Told::default()
        };
        intake::take(told, &mut self.calls, &mut self.subagents).unwrap()
    }

    fn write(&self) -> Out {
        let mut out = Out::default();
        let end = rows::write(
            &Undeclared,
            &self.calls,
            &self.charts,
            &self.groups,
            &self.labels,
            &self.prices,
            &mut out,
            &self.rules,
            &self.subagents,
        );
        assert_eq!(out.ended, Some(end.unwrap()));
        out
    }
}

fn me() -> Writer {
    Writer::new("me").unwrap()
}

fn prompt(id: &str) -> PromptId {
    PromptId::new(id).unwrap()
}

fn tool(id: &str) -> ToolCallId {
    ToolCallId::new(id).unwrap()
}

fn key(session: &str, agent: &str) -> AgentKey {
    AgentKey {
        session: SessionId::new(session).unwrap(),
        agent: AgentId::new(agent).unwrap(),
    }
}

/// The name of an account an agent is offered.
fn name() -> String {
    let (charts, rules) = (Charts::default(), InPlace::default());
    let offered = label::offered(&BTreeSet::new(), &charts, &rules).unwrap();
    offered[0].name().to_string()
}

fn wanted(on: Subject, account: AccountAsked) -> Wanted {
    Wanted {
        on: BTreeSet::from([on]),
        account,
        corrects: false,
        tags: BTreeSet::new(),
        no_tags: BTreeSet::new(),
    }
}

const EVENT: Source = Source::Event {
    purpose: None,
    cost: None,
};
const RECORD: Source = Source::Record;

fn call(id: &str, from: Source, session: &str, agent: Option<&str>, at: &str) -> Call {
    let mut call = Call::named(CallId::new(id).unwrap());
    let run = agent.map_or(Run::Main, |id| Run::Agent {
        id: AgentId::new(id).unwrap(),
        name: None,
    });
    call.says(Statement {
        from,
        session: SessionId::new(session).unwrap(),
        run,
        prompt: Some(prompt(at)),
        model: Some(Model::new("m").unwrap()),
        at: None,
        tokens: Tokens {
            input: 1,
            output: 1,
            cache_read: 0,
            cache_write: 0,
            cache_write_split: None,
        },
        client: None,
    });
    call
}

/// REQ-60: the same batch sent twice is kept once, and one that is refused is not kept at all.
#[test]
fn labels_are_given_whole_and_once() {
    let mut ledger = Ledger::default();
    let mut asked = wanted(Subject::Prompt(prompt("p")), AccountAsked::Name(name()));
    asked.on.insert(Subject::Prompt(prompt("q")));
    asked.tags.insert(Tag::new("t").unwrap());
    let all = ledger.give(asked.clone()).unwrap();
    assert_eq!((all.new, all.already), (asked.on.len() * 2, 0));
    let again = ledger.give(asked.clone()).unwrap();
    assert_eq!((again.new, again.already), (0, all.new));

    let held = ledger.labels.held.clone();
    let mut unknown = asked.clone();
    unknown.account = AccountAsked::Name("no such account".to_string());
    unknown.tags.insert(Tag::new("other").unwrap());
    let refused = ledger.give(unknown).unwrap_err();
    assert!(matches!(
        refused,
        Stopped::Chart(ChartRefused::NoSuchName { .. })
    ));
    let nothing = wanted(Subject::Prompt(prompt("p")), AccountAsked::Nothing);
    assert!(matches!(ledger.give(nothing), Err(Stopped::Label(_))));
    ledger.labels.another_writes = true;
    asked.tags.insert(Tag::new("late").unwrap());
    assert!(matches!(
        ledger.give(asked),
        Err(Stopped::Moved(Aggregate::Label))
    ));
    assert_eq!(ledger.labels.held, held);
}

#[test]
fn a_prompt_has_an_account_by_itself_or_by_a_tool_call_made_in_it() {
    let mut ledger = Ledger::default();
    let has = |ledger: &Ledger, id| {
        label::has_account(&Placed::InPrompt(prompt(id)), &ledger.labels).unwrap()
    };
    assert!(!has(&ledger, "p"));
    let made_with = || Subject::MadeWith(tool("t"));
    ledger
        .give(wanted(made_with(), AccountAsked::Name(name())))
        .unwrap();
    assert!(!has(&ledger, "p"), "nothing says where it was made");
    label::placed(tool("t"), Placed::InPrompt(prompt("p")), &mut ledger.labels).unwrap();
    assert!(has(&ledger, "p") && !has(&ledger, "q"));
    ledger
        .give(wanted(made_with(), AccountAsked::TakeBack))
        .unwrap();
    assert!(!has(&ledger, "p"));
    let on = Subject::Prompt(prompt("q"));
    ledger.give(wanted(on, AccountAsked::Name(name()))).unwrap();
    assert!(has(&ledger, "q"));
    // A subagent has one by the same two ways.
    let agent = |id| {
        let work = Placed::InAgent(AgentId::new(id).unwrap());
        label::has_account(&work, &ledger.labels).unwrap()
    };
    assert!(!agent("a"));
    let on = Subject::Agent(AgentId::new("a").unwrap());
    ledger.give(wanted(on, AccountAsked::Name(name()))).unwrap();
    let agent = |id| {
        let work = Placed::InAgent(AgentId::new(id).unwrap());
        label::has_account(&work, &ledger.labels).unwrap()
    };
    assert!(agent("a") && !agent("b"));
}

/// The account is that of the row: of the labels that come to the prompt, the one that holds.
#[test]
fn an_account_a_tool_call_gave_and_a_hand_took_back_is_none() {
    let mut ledger = Ledger::default();
    let has = |ledger: &Ledger, id| {
        label::has_account(&Placed::InPrompt(prompt(id)), &ledger.labels).unwrap()
    };
    let on = || Subject::Prompt(prompt("p"));
    let made_with = || Subject::MadeWith(tool("t"));
    let place = |ledger: &mut Ledger, id| {
        label::placed(tool("t"), Placed::InPrompt(prompt(id)), &mut ledger.labels).unwrap();
    };
    place(&mut ledger, "p");
    ledger
        .give(wanted(made_with(), AccountAsked::Name(name())))
        .unwrap();
    assert!(has(&ledger, "p"));
    ledger.give(wanted(on(), AccountAsked::TakeBack)).unwrap();
    assert!(!has(&ledger, "p"));
    ledger.take(vec![call("c", RECORD, "s", None, "p")]);
    let out = ledger.write();
    let Row::Call(row) = &out.rows[0] else {
        panic!("{:?}", out.rows)
    };
    assert!(matches!(row.marks.placed, Account::Unlabelled(_)));

    ledger
        .give(wanted(on(), AccountAsked::Name(name())))
        .unwrap();
    assert!(has(&ledger, "p"));
    // A tool call the hook places in two prompts is on neither.
    let mut ledger = Ledger::default();
    ledger
        .give(wanted(made_with(), AccountAsked::Name(name())))
        .unwrap();
    place(&mut ledger, "p");
    place(&mut ledger, "q");
    assert!(!has(&ledger, "p") && !has(&ledger, "q"));
}

/// An estimate is kept and said not to hold where another account was stated, also with a tool call; a
/// correction holds.
#[test]
fn an_estimate_that_does_not_hold_is_kept_and_counted() {
    let mut ledger = Ledger::default();
    let given = |ledger: &mut Ledger, wanted| {
        let Ledger {
            charts,
            labels,
            ids,
            ..
        } = ledger;
        let estimate = Warrant::Afterwards;
        let given = label::give(wanted, me(), estimate, &Noon, charts, ids, labels).unwrap();
        (given.new, given.outweighed)
    };
    let on = || Subject::Prompt(prompt("p"));
    let back = || wanted(on(), AccountAsked::TakeBack);
    assert_eq!(given(&mut ledger, back()), (1, 0));
    let with_a_tool = wanted(Subject::MadeWith(tool("t")), AccountAsked::Name(name()));
    ledger.give(with_a_tool).unwrap();
    label::placed(tool("t"), Placed::InPrompt(prompt("p")), &mut ledger.labels).unwrap();
    // It is held already, and does not hold.
    assert_eq!(given(&mut ledger, back()), (0, 1));
    assert!(label::has_account(&Placed::InPrompt(prompt("p")), &ledger.labels).unwrap());
    let correction = Wanted {
        corrects: true,
        ..back()
    };
    assert_eq!(given(&mut ledger, correction).1, 0);
}

/// The prompts before the one that is worked on, as the rows see them: what a label on the prompt, on
/// its call, on the session or a rule gives an account is not among them.
#[test]
fn the_prompts_without_an_account_are_told_by_the_labels_on_them_and_the_rules() {
    let mut ledger = Ledger::default();
    let made = |id: &str, prompt: &str, at: i64, agent: Option<&str>| {
        let mut made = Call::named(CallId::new(id).unwrap());
        for mut said in call(id, RECORD, "s", agent, prompt).statements().cloned() {
            said.at = Some(Moment::at(at));
            made.says(said);
        }
        made
    };
    ledger.take(vec![
        made("old", "too_old", 1, None),
        made("a", "none", 10, None),
        made("b", "by_prompt", 11, None),
        made("c", "by_call", 12, None),
        made("d", "by_tool", 13, None),
        made("e", "of_an_agent", 14, Some("agent")),
        made("f", "last", 15, None),
        made("g", "now", 16, None),
    ]);
    label::placed(
        tool("t"),
        Placed::InPrompt(prompt("by_tool")),
        &mut ledger.labels,
    )
    .unwrap();
    for on in [
        Subject::Prompt(prompt("by_prompt")),
        Subject::Call(CallId::new("c").unwrap()),
        Subject::MadeWith(tool("t")),
    ] {
        ledger.give(wanted(on, AccountAsked::Name(name()))).unwrap();
    }
    let without = |ledger: &Ledger, but: Option<&str>, most| {
        let but = but.map(prompt);
        let found = rows::without_an_account(
            &SessionId::new("s").unwrap(),
            Moment::at(10),
            but.as_ref(),
            most,
            &ledger.calls,
            &ledger.charts,
            &ledger.labels,
            &ledger.rules,
        );
        found.unwrap()
    };
    assert_eq!(
        without(&ledger, Some("now"), 9),
        [prompt("last"), prompt("none")]
    );
    assert_eq!(without(&ledger, Some("now"), 1), [prompt("last")]);
    // Those that have an account count as well.
    assert_eq!(without(&ledger, Some("now"), 3), [prompt("last")]);
    assert_eq!(without(&ledger, None, 1), [prompt("now")]);

    let session = Subject::Session(SessionId::new("s").unwrap());
    let mut by_session = wanted(session, AccountAsked::Name(name()));
    ledger.give(by_session.clone()).unwrap();
    assert!(without(&ledger, None, 9).is_empty());
    by_session.account = AccountAsked::TakeBack;
    ledger.give(by_session).unwrap();
    assert_eq!(without(&ledger, None, 9).len(), 3);
    // A rule of the user is asked as the rows ask it.
    let account = provided::chart().unwrap().give_named(&name()).unwrap();
    ledger
        .put(vec![Rule {
            name: RuleName::new("r").unwrap(),
            when: When::new(Some(Model::new("m").unwrap()), None, None).unwrap(),
            account: account.at().account,
        }])
        .unwrap();
    assert!(without(&ledger, None, 9).is_empty());
}

/// Of the labels given with a tool call that nothing places, those are read that can have taken what
/// is given again, and none where nothing can: not even asked for.
#[test]
fn the_labels_of_tool_calls_that_came_before_are_not_read_to_give_one() {
    let mut ledger = Ledger::default();
    let tagged = |on: Subject, text: &str| {
        let mut wanted = wanted(on, AccountAsked::Nothing);
        wanted.tags.insert(Tag::new(text).unwrap());
        wanted
    };
    let made_with = |id: String| Subject::MadeWith(tool(&id));
    let at = |ledger: &mut Ledger, now, wanted| {
        let Ledger {
            charts,
            labels,
            ids,
            ..
        } = ledger;
        let clock = At(Moment::at(now));
        label::give(wanted, me(), Warrant::AtWork, &clock, charts, ids, labels).unwrap()
    };
    let on = || Subject::Prompt(prompt("p"));
    for number in 0..50 {
        at(
            &mut ledger,
            1,
            tagged(made_with(format!("old{number}")), "x"),
        );
    }
    // Nothing is held of the prompt yet, and a session has no label of a tool call.
    at(&mut ledger, 2, tagged(on(), "x"));
    let session = || Subject::Session(SessionId::new("s").unwrap());
    at(&mut ledger, 2, tagged(session(), "x"));
    at(&mut ledger, 3, tagged(session(), "x"));
    at(&mut ledger, 3, tagged(on(), "other"));
    assert_eq!(*ledger.labels.unplaced.borrow(), Vec::<usize>::new());

    let again = at(&mut ledger, 4, tagged(on(), "x"));
    assert_eq!((again.new, again.already), (0, 1));
    at(&mut ledger, 5, tagged(made_with("new".to_string()), "x"));
    let again = at(&mut ledger, 6, tagged(on(), "x"));
    assert_eq!((again.new, again.already), (1, 0));
    assert_eq!(*ledger.labels.unplaced.borrow(), [0, 1]);
}

#[test]
fn a_chart_is_copied_used_and_changed() {
    let mut ledger = Ledger::default();
    let chart_name = |text| ChartName::new(text).unwrap();
    assert!(!ledger.change(chart::Asked::Use(provided::CHART)).unwrap());
    // The shipped one is not this ledger's to change.
    let add = |id| Change::Add {
        account: AccountId::of(id),
        name: AccountName::new("mine").unwrap(),
        parent: None,
        tags: BTreeSet::new(),
        description: None,
        origin: None,
    };
    let refused = ledger.change(chart::Asked::Change(vec![add(1000)]));
    assert!(matches!(
        refused,
        Err(Stopped::Chart(ChartRefused::NotOwner(_)))
    ));

    assert!(
        ledger
            .change(chart::Asked::Copy(chart_name("own")))
            .unwrap()
    );
    let (all, used) = chart::all(&ledger.charts).unwrap();
    assert_eq!(all[0].id(), provided::CHART);
    assert_eq!(all.iter().filter(|chart| chart.id() == used).count(), 1);
    assert_ne!(used, provided::CHART);
    assert!(
        ledger
            .change(chart::Asked::Change(vec![add(1000)]))
            .unwrap()
    );
    let on = Subject::Prompt(prompt("p"));
    ledger
        .give(wanted(on, AccountAsked::Name("mine".to_string())))
        .unwrap();
    // The rules that are shipped are in force in a copy, too.
    let (of_copy, _) = rules::in_force(&ledger.charts, &ledger.rules).unwrap();
    let (shipped, _) = rules::in_force(&Charts::default(), &ledger.rules).unwrap();
    assert_eq!(of_copy.in_force().len(), shipped.in_force().len());
    assert!(of_copy.in_force().iter().all(|one| one.shipped));

    let taken = provided::chart().unwrap().carried();
    assert!(matches!(
        ledger.change(chart::Asked::Take(taken)),
        Err(Stopped::Chart(ChartRefused::ChartHeld(_)))
    ));
    let nowhere = ledger.change(chart::Asked::Use(ChartId::of(12345)));
    assert!(matches!(nowhere, Err(Stopped::NoChart(_))));
    ledger.charts.writes.another_writes = true;
    let moved = ledger.change(chart::Asked::Open(chart_name("late")));
    assert!(matches!(moved, Err(Stopped::Moved(Aggregate::Chart))));
}

#[test]
fn rules_are_put_in_place_whole() {
    let mut ledger = Ledger::default();
    let shipped = provided::chart().unwrap();
    let account = shipped.give_named(&name()).unwrap().at().account;
    let rule = |name: &str, account| Rule {
        name: RuleName::new(name).unwrap(),
        when: When::new(Some(Model::new("m").unwrap()), None, None).unwrap(),
        account,
    };
    assert!(ledger.put(vec![rule("r", account)]).unwrap());
    assert!(!ledger.put(vec![rule("r", account)]).unwrap());
    let refused = ledger.put(vec![rule("s", account), rule("t", AccountId::of(1))]);
    assert!(matches!(refused, Err(Stopped::Rule(refused)) if refused.rule.as_str() == "t"));
    let (ruling, _) = rules::in_force(&ledger.charts, &ledger.rules).unwrap();
    let names: Vec<&str> = ruling
        .in_force()
        .iter()
        .map(|one| one.rule.name().as_str())
        .collect();
    assert_eq!(names, ["r"]);
    ledger.rules.writes.another_writes = true;
    let moved = ledger.put(vec![rule("late", account)]);
    assert!(matches!(moved, Err(Stopped::Moved(Aggregate::Rules))));
}

#[test]
fn an_agent_is_not_offered_what_the_rules_give_the_calls_around_the_work() {
    let (charts, in_place) = (Charts::default(), InPlace::default());
    let (ruling, _) = rules::in_force(&charts, &in_place).unwrap();
    let purposes: BTreeSet<Purpose> = ruling
        .in_force()
        .iter()
        .filter_map(|one| one.rule.when().purpose().cloned())
        .collect();
    assert!(!purposes.is_empty());
    let around = label::offered(&purposes, &charts, &in_place).unwrap();
    let all = label::offered(&BTreeSet::new(), &charts, &in_place).unwrap();
    assert!(!around.is_empty() && around.len() < all.len());
}

#[test]
fn prices_are_registered_over_those_of_their_line() {
    let mut prices = Prices::default();
    let table = |line: &str, price: &str| -> PriceTable<Draft> {
        let price = Price::new(price).unwrap();
        let rates = Rates {
            input: price,
            output: price,
            cache_read: price,
            cache_write_five_minutes: price,
            cache_write_one_hour: price,
        };
        let priced = Priced {
            model: Model::new("m").unwrap(),
            from: None,
            until: None,
            rates,
            over: None,
        };
        let (line, basis) = (LineId::new(line).unwrap(), Basis::new("a bill").unwrap());
        PriceTable::draft(line, basis, me(), Moment::at(0), vec![priced])
    };
    assert!(price::register(table("own", "1"), &mut prices).unwrap());
    assert!(!price::register(table("own", "1"), &mut prices).unwrap());
    assert!(price::register(table("own", "2"), &mut prices).unwrap());
    let taken = price::register(table(LIST, "1"), &mut prices);
    assert!(matches!(taken, Err(Stopped::Prices(_))));
    let all = price::all(&prices).unwrap();
    let lines: Vec<&str> = all.iter().map(|table| table.line().as_str()).collect();
    assert_eq!(lines, [LIST, "own"]);
}

#[test]
fn a_group_is_said_anew_only_when_it_gathers_something_else() {
    let mut groups = Groups::default();
    let name = GroupName::new("g").unwrap();
    let tags = |text| BTreeSet::from([Tag::new(text).unwrap()]);
    assert!(group::say(name.clone(), tags("a"), &mut groups).unwrap());
    assert!(!group::say(name.clone(), tags("a"), &mut groups).unwrap());
    assert!(group::say(name, tags("b"), &mut groups).unwrap());
    let all = group::all(&groups).unwrap();
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].tags(), &tags("b"));
}

/// The order of the sources, and one read again, change nothing that is held.
#[test]
fn what_is_taken_in_is_joined_and_counted() {
    let event = || call("c", EVENT, "s", None, "p");
    let record = || call("c", RECORD, "s", None, "p");
    let mut ledger = Ledger::default();
    let mut named = Call::named(CallId::new("only").unwrap());
    named.asked_for(tool("t"));
    let first = ledger.take(vec![event(), event(), named]);
    assert_eq!(
        (first.new, first.joined, first.again, first.same),
        (1, 0, 0, 0)
    );
    let second = ledger.take(vec![record()]);
    assert_eq!((second.joined, second.differing), (1, 0));
    let third = ledger.take(vec![record(), event()]);
    assert_eq!((third.same, third.new), (1, 0));
    let other = ledger.take(vec![call("c", RECORD, "s", None, "q")]);
    assert_eq!((other.again, other.differing), (1, 1));

    let mut turned = Ledger::default();
    turned.take(vec![call("c", RECORD, "s", None, "q"), record()]);
    turned.take(vec![event()]);
    let of = |ledger: &Ledger| ledger.calls.held[&CallId::new("c").unwrap()].clone();
    assert_eq!(of(&turned), of(&ledger));
}

/// REQ-59: what the hook tells of a start gives a subagent the account of its prompt before any
/// record is read.
#[test]
fn a_subagent_has_the_account_of_the_prompt_it_began_in() {
    let mut ledger = Ledger::default();
    ledger.take(vec![
        call("c", EVENT, "s", Some("a"), "late"),
        call("main", EVENT, "s", None, "p"),
    ]);
    intake::began(key("s", "a"), prompt("p"), &mut ledger.subagents).unwrap();
    let mut under = Subagent::named(key("s", "a"));
    under.is_under(Parent::Main);
    let told = intake::Told {
        subagents: vec![under],
        ..intake::Told::default()
    };
    intake::take(told, &mut ledger.calls, &mut ledger.subagents).unwrap();
    let on = Subject::Prompt(prompt("p"));
    ledger.give(wanted(on, AccountAsked::Name(name()))).unwrap();
    let out = ledger.write();
    let strengths = out.rows.iter().map(|row| match row {
        Row::Call(row) => match &row.marks.placed {
            Account::Given { source, path, .. } => {
                assert_eq!(path.last().map(AccountName::as_str), Some(name().as_str()));
                (row.whole.id.to_string(), source.strength)
            }
            Account::Unlabelled(why) => panic!("{why:?}"),
        },
        Row::ToolCall(row) => panic!("{row:?}"),
    });
    let strengths: BTreeMap<String, Strength> = strengths.collect();
    assert_eq!(strengths["c"], Strength::Estimate);
    assert_eq!(strengths["main"], Strength::Record);
}

/// The rows of tool calls, by their ids; no tool call has two.
fn tool_rows(out: &Out) -> BTreeMap<&str, &ToolCallRow> {
    let each = out.rows.iter().filter_map(|row| match row {
        Row::ToolCall(row) => Some((row.id.as_str(), &**row)),
        Row::Call(_) => None,
    });
    let rows: BTreeMap<_, _> = each.clone().collect();
    assert_eq!(rows.len(), each.count());
    rows
}

/// ADR-156: when two records name different calls, the row says that the call is not known: one row,
/// whatever sessions the calls are of, and also when a tool call alone names one of them.
#[test]
fn a_tool_call_two_calls_are_said_to_have_asked_for_has_one_row_with_neither() {
    let asking = |mut call: Call, tools: &[&str]| {
        for id in tools {
            let _: &mut ToolUse = call.asked_for(tool(id));
        }
        call
    };
    let named = |id: &str| Call::named(CallId::new(id).unwrap());
    let mut ledger = Ledger::default();
    ledger.take(vec![
        asking(call("one", RECORD, "s", None, "p"), &["both", "own"]),
        asking(call("two", RECORD, "r", None, "q"), &["both"]),
        asking(call("three", RECORD, "x", None, "z"), &["named"]),
        // It ties a call of no session to one of `x`, and with it what that one alone names.
        asking(named("only"), &["named", "far"]),
        asking(named("other"), &["far", "alone"]),
    ]);
    ledger
        .give(wanted(
            Subject::ToolCall(tool("both")),
            AccountAsked::Name(name()),
        ))
        .unwrap();
    let out = ledger.write();
    let rows = tool_rows(&out);
    let asked_by = |id: &str| match &rows[id].asked_by {
        AskedBy::Call { whole, .. } => Some(whole.id.as_str()),
        AskedBy::Run { .. } | AskedBy::Unplaced { .. } | AskedBy::Unknown => None,
    };
    assert_eq!(
        rows.keys().copied().collect::<Vec<_>>(),
        ["alone", "both", "far", "named", "own"]
    );
    assert_eq!(asked_by("own"), Some("one"));
    for id in ["alone", "both", "far", "named"] {
        assert_eq!(asked_by(id), None, "{id}");
    }
    assert!(matches!(rows["both"].marks.placed, Account::Given { .. }));
    assert_eq!(out.ended.unwrap().labels_waiting, 0);
}

/// ADR-162: a commit is on the row of its tool call whether a source told of the call before it,
/// after it, or never.
#[test]
fn a_commit_told_without_its_call_is_on_the_row_of_its_tool_call_in_either_order() {
    let commit = || {
        let mut unasked = Unasked::default();
        let hash = CommitHash::new("a1b2c3d").unwrap();
        unasked.made(tool("t"), hash, None);
        intake::Told {
            unasked,
            ..intake::Told::default()
        }
    };
    let asks = || {
        let mut asks = call("c", RECORD, "s", None, "p");
        asks.asked_for(tool("t"));
        intake::Told {
            calls: vec![asks],
            ..intake::Told::default()
        }
    };
    let rows = |sources: Vec<intake::Told>| {
        let mut ledger = Ledger::default();
        for told in sources {
            intake::take(told, &mut ledger.calls, &mut ledger.subagents).unwrap();
        }
        let out = ledger.write();
        assert_eq!(tool_rows(&out)["t"].made.len(), 1);
        format!("{:?}", out.rows)
    };
    let alone = rows(vec![commit(), commit()]);
    assert!(alone.contains("asked_by: Unknown"), "{alone}");
    let before = rows(vec![commit(), asks()]);
    assert!(before.contains("asked_by: Call"), "{before}");
    assert_eq!(rows(vec![asks(), commit(), commit()]), before);
}

/// ADR-156: a tool call is one row also where runs of different sessions are told to have asked for
/// it, and none is taken. One that a single run asked for says it, and has the commit told apart.
#[test]
fn a_tool_call_that_runs_asked_for_has_one_row_whatever_sessions_they_are_of() {
    let told = |in_session: &str, tools: &[&str]| {
        let mut unasked = Unasked::default();
        for id in tools {
            let asked = AskedIn {
                session: SessionId::new(in_session).unwrap(),
                client: None,
                by: Asker::Main(prompt("p")),
            };
            unasked.asked_in(tool(id), asked);
        }
        intake::Told {
            unasked,
            ..intake::Told::default()
        }
    };
    let commit = || {
        let mut unasked = Unasked::default();
        let hash = CommitHash::new("a1b2c3d").unwrap();
        unasked.made(tool("own"), hash, None);
        intake::Told {
            unasked,
            ..intake::Told::default()
        }
    };
    // A call of another session names one of them.
    let asks = || {
        let mut asks = call("c", RECORD, "x", None, "p");
        asks.asked_for(tool("named"));
        intake::Told {
            calls: vec![asks],
            ..intake::Told::default()
        }
    };
    let sources: [&dyn Fn() -> intake::Told; 4] = [
        &|| told("s", &["both", "own", "named"]),
        &|| told("r", &["both"]),
        &commit,
        &asks,
    ];
    let written = |order: &[usize]| {
        let mut ledger = Ledger::default();
        for source in order {
            let told = sources[*source]();
            intake::take(told, &mut ledger.calls, &mut ledger.subagents).unwrap();
        }
        let out = ledger.write();
        let rows = tool_rows(&out);
        assert_eq!(rows.len(), 3);
        assert!(matches!(rows["both"].asked_by, AskedBy::Unknown));
        assert!(matches!(rows["named"].asked_by, AskedBy::Call { .. }));
        let AskedBy::Run { asked, served, .. } = &rows["own"].asked_by else {
            panic!("{:?}", rows["own"].asked_by);
        };
        assert_eq!(asked.session.as_str(), "s");
        assert_eq!(served.prompt(), Some(&prompt("p")));
        assert_eq!(rows["own"].made.len(), 1);
        format!("{:?}", out.rows)
    };
    let there = written(&[0, 1, 2, 3]);
    assert_eq!(written(&[3, 2, 1, 0, 1, 0]), there);
}

#[test]
fn every_call_and_tool_call_has_one_row_and_the_end_counts_them() {
    let mut ledger = Ledger::default();
    let mut asks = call("a", RECORD, "s", None, "p");
    asks.asked_for(tool("t"));
    let mut named = Call::named(CallId::new("only").unwrap());
    named.asked_for(tool("u"));
    ledger.take(vec![
        asks,
        named,
        call("shared", RECORD, "s", None, "p"),
        call("shared", RECORD, "r", None, "q"),
        call("apart", RECORD, "x", None, "z"),
    ]);
    let nothing = |on| wanted(on, AccountAsked::Name(name()));
    ledger.give(nothing(Subject::ToolCall(tool("u")))).unwrap();
    ledger
        .give(nothing(Subject::ToolCall(tool("mistyped"))))
        .unwrap();
    let out = ledger.write();
    let mut calls = Vec::new();
    let mut tool_calls = Vec::new();
    for row in &out.rows {
        match row {
            Row::Call(row) => calls.push(row.whole.id.as_str()),
            Row::ToolCall(row) => tool_calls.push(row.id.as_str()),
        }
    }
    calls.sort_unstable();
    tool_calls.sort_unstable();
    assert_eq!(calls, ["a", "apart", "shared"]);
    assert_eq!(tool_calls, ["t", "u"]);
    let end = out.ended.unwrap();
    assert_eq!(end.calls, calls.len() as u64);
    assert_eq!(end.tool_calls, tool_calls.len() as u64);
    assert_eq!(end.labels_waiting, 1);
    assert_eq!(rows::sessions(&ledger.calls).unwrap().len(), 3);
    assert!(rows::unread(&ledger.calls).unwrap().is_empty());
}

// What follows is of a client that tells a run by a strand: its events of a response name the
// conversation of the run alone, and those of its tool calls that of the session. All ids are made
// up.

fn client() -> ClientName {
    ClientName::new("acme").unwrap()
}

fn session(id: &str) -> SessionId {
    SessionId::new(id).unwrap()
}

fn on(strand: &str, turn: &str) -> OnStrand {
    OnStrand {
        strand: StrandId::new(strand).unwrap(),
        turn: TurnId::new(turn).unwrap(),
    }
}

/// What one delivery tells.
#[derive(Clone, Default)]
struct Delivery {
    calls: Vec<Call>,
    unasked: Unasked,
    strands: Vec<Strand>,
}

impl Delivery {
    fn with(mut self, other: Delivery) -> Delivery {
        self.calls.extend(other.calls);
        self.unasked.join(other.unasked);
        self.strands.extend(other.strands);
        self
    }

    fn told(self) -> intake::Told {
        intake::Told {
            calls: self.calls,
            unasked: self.unasked,
            strands: self.strands,
            ..intake::Told::default()
        }
    }
}

/// The event of a response: it names the conversation of the run, and the strand when it has one.
fn usage(id: &str, conversation: &str, made: Option<OnStrand>) -> Delivery {
    let mut call = Call::named(CallId::new(id).unwrap());
    call.says(Statement {
        from: EVENT,
        session: session(conversation),
        run: Run::Main,
        prompt: None,
        model: Some(Model::new("m").unwrap()),
        at: None,
        tokens: Tokens {
            input: 1,
            output: 1,
            cache_read: 0,
            cache_write: 0,
            cache_write_split: None,
        },
        client: Some(Client {
            name: client(),
            provider: None,
        }),
    });
    call.made_on(made.clone());
    let mut strands = Vec::new();
    if let Some(made) = made {
        let mut strand = Strand::named(made.strand);
        strand.is_known_as(session(conversation));
        strands.push(strand);
    }
    Delivery {
        calls: vec![call],
        strands,
        ..Delivery::default()
    }
}

/// The event of a step: it names the strand and the session all of it belongs to.
fn step(strand: &str, root: &str) -> Delivery {
    let mut told = Strand::named(StrandId::new(strand).unwrap());
    told.is_of(session(root));
    Delivery {
        strands: vec![told],
        ..Delivery::default()
    }
}

/// The event of a tool call, which the client knows by `name` too.
fn used(id: &str, name: &str, strand: &str, turn: &str, root: &str) -> Delivery {
    let mut unasked = Unasked::default();
    let asked = AskedOn {
        on: on(strand, turn),
        client: Some(client()),
    };
    let told = unasked.asked_on(tool(id), asked);
    told.is_of(ToolName::new("run").unwrap());
    told.known_as(tool(name));
    step(strand, root).with(Delivery {
        unasked,
        ..Delivery::default()
    })
}

/// A session with one call, and a subagent `c` of it with one.
fn one_and_a_child() -> [Delivery; 4] {
    [
        usage("main", "r", Some(on("k0", "e0"))),
        step("k0", "r"),
        usage("sub", "c", Some(on("k1", "e1"))),
        step("k1", "r"),
    ]
}

fn ledger_of(deliveries: impl IntoIterator<Item = Delivery>) -> Ledger {
    let mut ledger = Ledger::default();
    for delivery in deliveries {
        intake::take(delivery.told(), &mut ledger.calls, &mut ledger.subagents).unwrap();
    }
    ledger
}

fn tell(ledger: &mut Ledger, delivery: Delivery) {
    intake::take(delivery.told(), &mut ledger.calls, &mut ledger.subagents).unwrap();
}

fn call_rows(out: &Out) -> BTreeMap<&str, &CallRow> {
    let each = out.rows.iter().filter_map(|row| match row {
        Row::Call(row) => Some((row.whole.id.as_str(), &**row)),
        Row::ToolCall(_) => None,
    });
    each.collect()
}

/// The rows as text, in an order of their own.
fn written(ledger: &Ledger) -> Vec<String> {
    let mut rows: Vec<String> = ledger
        .write()
        .rows
        .iter()
        .map(|row| format!("{row:?}"))
        .collect();
    rows.sort();
    rows
}

fn run_of_agent(id: &str) -> Run {
    Run::Agent {
        id: AgentId::new(id).unwrap(),
        name: None,
    }
}

fn stopped_for(served: &Served) -> Option<Stop> {
    match served {
        Served::Stopped { why, .. } => Some(*why),
        Served::Prompt { .. } => None,
    }
}

/// The account a row has, by its name; none when it has none.
fn account_of(row: &CallRow) -> Option<&str> {
    match &row.marks.placed {
        Account::Given { path, .. } => path.last().map(AccountName::as_str),
        Account::Unlabelled(_) => None,
    }
}

/// The names of two accounts an agent is offered.
fn two_names() -> [String; 2] {
    let (charts, rules) = (Charts::default(), InPlace::default());
    let offered = label::offered(&BTreeSet::new(), &charts, &rules).unwrap();
    [offered[0].name().to_string(), offered[1].name().to_string()]
}

/// An account given for a tool call by the id the client knows it by.
fn label_by(ledger: &mut Ledger, name_of_tool: &str, account: String, warrant: Warrant) {
    let on = Subject::MadeWith(tool(name_of_tool));
    give_at(ledger, on, account, warrant);
}

fn give_at(ledger: &mut Ledger, on: Subject, account: String, warrant: Warrant) {
    let Ledger {
        charts,
        labels,
        ids,
        ..
    } = ledger;
    let asked = wanted(on, AccountAsked::Name(account));
    label::give(asked, me(), warrant, &Noon, charts, ids, labels).unwrap();
}

/// The events in one delivery or each in its own, in either order, come to the same rows.
#[test]
fn the_rows_of_strands_are_the_same_however_the_events_came() {
    let all = || {
        let [a, b, c, d] = one_and_a_child();
        [a, b, c, d, used("x", "k1:1", "k1", "e1", "r")]
    };
    let one_by_one = ledger_of(all());
    let turned = ledger_of(all().into_iter().rev());
    let at_once = ledger_of([all().into_iter().fold(Delivery::default(), Delivery::with)]);
    let twice = ledger_of(all().into_iter().chain(all()));
    let expected = written(&one_by_one);
    for ledger in [turned, at_once, twice] {
        assert_eq!(written(&ledger), expected);
    }
    let out = one_by_one.write();
    let calls = call_rows(&out);
    assert_eq!(calls["main"].whole.run, Ok(Run::Main));
    assert_eq!(calls["main"].served.prompt(), Some(&prompt("e0")));
    assert_eq!(calls["sub"].whole.session, session("r"));
    assert_eq!(calls["sub"].whole.run, Ok(run_of_agent("c")));
    assert_eq!(stopped_for(&calls["sub"].served), Some(Stop::AnswerNotSeen));
    assert_eq!(rows::sessions(&one_by_one.calls).unwrap().len(), 2);
}

/// What only the event of its response tells of is not the session itself; it is the
/// subagent once a step says of which session it is.
#[test]
fn a_call_is_of_no_run_until_its_strand_stands() {
    let mut ledger = ledger_of([usage("sub", "c", Some(on("k1", "e1")))]);
    let out = ledger.write();
    let row = call_rows(&out)["sub"];
    assert_eq!(row.whole.session, session("c"));
    assert_eq!(row.whole.run, Err(Unsure::NotSeen));
    assert_eq!(stopped_for(&row.served), Some(Stop::RunNotSeen));
    assert_eq!(row.served.prompt(), None);
    tell(&mut ledger, step("k1", "r"));
    let out = ledger.write();
    let row = call_rows(&out)["sub"];
    assert_eq!(
        (row.whole.session.clone(), row.whole.run.clone()),
        (session("r"), Ok(run_of_agent("c")))
    );
}

/// A call with no strand, and one with two, are of no run that can be said.
#[test]
fn a_call_without_a_strand_or_with_two_that_differ_says_why() {
    let ledger = ledger_of([
        usage("none", "c", None),
        usage("two", "d", Some(on("k1", "e1"))),
        usage("two", "d", Some(on("k2", "e1"))),
        step("k1", "r"),
        step("k2", "r"),
        usage("roots", "g", Some(on("k3", "e1"))),
        step("k3", "r"),
        step("k3", "q"),
    ]);
    let out = ledger.write();
    let calls = call_rows(&out);
    assert_eq!(calls["none"].whole.run, Err(Unsure::NotSeen));
    assert_eq!(calls["two"].whole.run, Err(Unsure::Disputed));
    assert_eq!(calls["roots"].whole.run, Err(Unsure::Disputed));
    assert_eq!(stopped_for(&calls["roots"].served), Some(Stop::RunDisputed));
}

/// The row of a tool call of which no run can be said keeps its tool and its client, and
/// a label given with it waits.
#[test]
fn a_tool_call_of_a_strand_that_does_not_stand_keeps_its_tool_and_its_label_waits() {
    let mut ledger = ledger_of([used("x", "k1:1", "k1", "e1", "r")]);
    label_by(
        &mut ledger,
        "k1:1",
        name(),
        Warrant::ById(KnownBy::PutTogether),
    );
    let out = ledger.write();
    let row = tool_rows(&out)["x"];
    let AskedBy::Unplaced {
        client: of,
        why,
        served,
    } = &row.asked_by
    else {
        panic!("{:?}", row.asked_by)
    };
    assert_eq!((of.as_ref(), *why), (Some(&client()), Unsure::NotSeen));
    assert_eq!(stopped_for(served), Some(Stop::RunNotSeen));
    assert_eq!(row.tool.as_ref().map(ToolName::as_str), Some("run"));
    assert_eq!(out.ended.unwrap().labels_waiting, 1);
    // Two conversations claim the strand: not "not seen yet".
    tell(&mut ledger, usage("one", "c", Some(on("k1", "e1"))));
    tell(&mut ledger, usage("other", "d", Some(on("k1", "e1"))));
    let out = ledger.write();
    let AskedBy::Unplaced { why, .. } = &tool_rows(&out)["x"].asked_by else {
        panic!("placed")
    };
    assert_eq!(*why, Unsure::Disputed);
    assert_eq!(out.ended.unwrap().labels_waiting, 1);
}

/// Two goes of one strand are one run. The row of the session itself says why it has no prompt.
#[test]
fn a_call_said_of_two_goes_of_one_strand_has_its_run_and_no_prompt() {
    let ledger = ledger_of([
        usage("main", "r", Some(on("k0", "e0"))),
        usage("main", "r", Some(on("k0", "e1"))),
        step("k0", "r"),
        usage("sub", "c", Some(on("k1", "e2"))),
        usage("sub", "c", Some(on("k1", "e3"))),
        step("k1", "r"),
    ]);
    let out = ledger.write();
    let calls = call_rows(&out);
    assert_eq!(calls["main"].whole.run, Ok(Run::Main));
    assert_eq!(stopped_for(&calls["main"].served), Some(Stop::NoPrompt));
    assert!(
        matches!(
            &calls["main"].whole.differences[..],
            [Difference::Prompt(each)] if each.len() == 2
        ),
        "{:?}",
        calls["main"].whole.differences
    );
    assert_eq!(calls["sub"].whole.run, Ok(run_of_agent("c")));
    assert_eq!(calls["sub"].served.prompt(), None);
}

/// The request of a subagent names it, so its label is put on it: with no event of the tool call, and
/// where two tool calls are known by one name. It waits where the strand says another run.
#[test]
fn a_label_of_a_request_that_names_a_subagent_waits_only_where_the_strand_says_another() {
    let labelled = |tool_events: Vec<Delivery>| {
        let mut ledger = ledger_of(one_and_a_child().into_iter().chain(tool_events));
        let in_child = Placed::InAgent(AgentId::new("c").unwrap());
        label::placed(tool("k1:1"), in_child, &mut ledger.labels).unwrap();
        label_by(
            &mut ledger,
            "k1:1",
            name(),
            Warrant::ById(KnownBy::PutTogether),
        );
        let out = ledger.write();
        let calls = call_rows(&out);
        let has = |call: &str| account_of(calls[call]).is_some();
        let waiting = out.ended.as_ref().unwrap().labels_waiting;
        (has("sub"), has("main"), waiting)
    };
    // No event of the tool call.
    assert_eq!(labelled(Vec::new()), (true, false, 0));
    // Two tool calls are known by the name.
    let two = vec![
        used("x", "k1:1", "k1", "e1", "r"),
        used("y", "k1:1", "k1", "e1", "r"),
    ];
    assert_eq!(labelled(two), (true, false, 0));
    // The strand of the tool call is that of the session itself.
    let another = vec![used("x", "k1:1", "k0", "e0", "r")];
    assert_eq!(labelled(another), (false, false, 1));
}

/// A name that is the id of a tool call means that one, and not one that is known by it.
#[test]
fn a_label_means_the_tool_call_that_has_the_id_before_one_known_by_it() {
    let [a, b, c, d] = one_and_a_child();
    let of_child = used("k0:1", "another-name", "k1", "e1", "r");
    let of_session = used("x", "k0:1", "k0", "e0", "r");
    let mut ledger = ledger_of([a, b, c, d, of_child, of_session]);
    label_by(
        &mut ledger,
        "k0:1",
        name(),
        Warrant::ById(KnownBy::PutTogether),
    );
    let out = ledger.write();
    let calls = call_rows(&out);
    assert_eq!(account_of(calls["sub"]), Some(name().as_str()));
    assert_eq!(account_of(calls["main"]), None);
}

/// A rule that asks for an agent holds of no call whose run cannot be said.
#[test]
fn a_rule_that_asks_for_an_agent_does_not_hold_of_a_run_that_cannot_be_said() {
    let mut ledger = ledger_of([usage("sub", "c", Some(on("k1", "e1")))]);
    let account = provided::chart().unwrap().give_named(&name()).unwrap().at();
    let rule = Rule {
        name: RuleName::new("explore").unwrap(),
        when: When::new(None, Some(AgentName::new("explore").unwrap()), None).unwrap(),
        account: account.account,
    };
    ledger.put(vec![rule]).unwrap();
    let out = ledger.write();
    let placed = &call_rows(&out)["sub"].marks.placed;
    assert!(
        matches!(
            placed,
            Account::Unlabelled(Why::NotObserved(_, Field::Agent))
        ),
        "{placed:?}"
    );
}

/// The sessions of one root hang together also when no call is of the root itself, and those of
/// another root do not.
#[test]
fn the_strands_of_one_session_are_one_family() {
    let mut ledger = ledger_of([
        usage("c1", "c", Some(on("k1", "e1"))),
        step("k1", "r"),
        usage("d1", "d", Some(on("k2", "e2"))),
        step("k2", "r"),
        usage("z1", "z", Some(on("k3", "e3"))),
        step("k3", "q"),
        used("only", "k4:1", "k4", "e4", "t"),
    ]);
    give_at(
        &mut ledger,
        Subject::Session(session("r")),
        name(),
        Warrant::AtWork,
    );
    let out = ledger.write();
    let calls = call_rows(&out);
    assert_eq!(account_of(calls["c1"]), Some(name().as_str()));
    assert_eq!(account_of(calls["d1"]), Some(name().as_str()));
    assert_eq!(account_of(calls["z1"]), None);
    assert!(tool_rows(&out).contains_key("only"));
}

/// A label given with the name of a tool call reaches what it was made in, and the row
/// says the tool call it means. Two that are known by one name are not chosen between.
#[test]
fn a_label_given_with_another_name_of_a_tool_call_reaches_when_one_has_it() {
    let [a, b, c, d] = one_and_a_child();
    let mut ledger = ledger_of([a, b, c, d, used("x", "k0:1", "k0", "e0", "r")]);
    label_by(
        &mut ledger,
        "k0:1",
        name(),
        Warrant::ById(KnownBy::PutTogether),
    );
    let out = ledger.write();
    let row = call_rows(&out)["main"];
    let Account::Given { source, .. } = &row.marks.placed else {
        panic!("{:?}", row.marks.placed)
    };
    assert_eq!(source.strength, Strength::Estimate);
    assert!(
        matches!(&source.ground, Ground::ByLabel { made_with: Some(id), .. } if *id == tool("x"))
    );
    assert_eq!(out.ended.unwrap().labels_waiting, 0);
    tell(&mut ledger, used("y", "k0:1", "k0", "e0", "r"));
    let out = ledger.write();
    assert_eq!(account_of(call_rows(&out)["main"]), None);
    assert_eq!(out.ended.unwrap().labels_waiting, 1);
}

/// Who gives a label where, and what it reaches.
#[test]
fn a_label_reaches_the_go_of_the_session_or_all_of_the_subagent() {
    let [first, second] = two_names();
    // The label of the session itself: all calls of its go, not those of a later go, and not those
    // of a subagent.
    let mut ledger = ledger_of(one_and_a_child());
    tell(&mut ledger, usage("more", "r", Some(on("k0", "e0"))));
    tell(&mut ledger, usage("later", "r", Some(on("k0", "e9"))));
    label_by(
        &mut ledger,
        "k0:1",
        first.clone(),
        Warrant::ById(KnownBy::PutTogether),
    );
    // It waits until the event of the tool call comes.
    assert_eq!(ledger.write().ended.unwrap().labels_waiting, 1);
    tell(&mut ledger, used("x", "k0:1", "k0", "e0", "r"));
    let out = ledger.write();
    let calls = call_rows(&out);
    assert_eq!(account_of(calls["main"]), Some(first.as_str()));
    assert_eq!(account_of(calls["more"]), Some(first.as_str()));
    assert_eq!(account_of(calls["later"]), None);
    assert_eq!(account_of(calls["sub"]), None);

    // The label of a subagent: all calls of the subagent, in every go of it.
    tell(&mut ledger, usage("sub2", "c", Some(on("k1", "e8"))));
    tell(&mut ledger, used("y", "k1:1", "k1", "e1", "r"));
    label_by(
        &mut ledger,
        "k1:1",
        second.clone(),
        Warrant::ById(KnownBy::PutTogether),
    );
    let out = ledger.write();
    let calls = call_rows(&out);
    assert_eq!(account_of(calls["sub"]), Some(second.as_str()));
    assert_eq!(account_of(calls["sub2"]), Some(second.as_str()));
    assert_eq!(account_of(calls["main"]), Some(first.as_str()));

    // One stated on the subagent, as the session itself gives it by name, holds over its estimate.
    let agent = Subject::Agent(AgentId::new("c").unwrap());
    give_at(&mut ledger, agent, first.clone(), Warrant::AtWork);
    let out = ledger.write();
    assert_eq!(account_of(call_rows(&out)["sub"]), Some(first.as_str()));
}

/// REQ-59: an account stated on the session holds over the estimate of a tool call.
#[test]
fn an_account_stated_on_the_session_holds_over_the_label_of_a_tool_call() {
    let [first, second] = two_names();
    let [a, b, c, d] = one_and_a_child();
    let mut ledger = ledger_of([a, b, c, d, used("x", "k0:1", "k0", "e0", "r")]);
    label_by(
        &mut ledger,
        "k0:1",
        first,
        Warrant::ById(KnownBy::PutTogether),
    );
    let on = Subject::Session(session("r"));
    give_at(&mut ledger, on, second.clone(), Warrant::AtWork);
    let out = ledger.write();
    assert_eq!(account_of(call_rows(&out)["main"]), Some(second.as_str()));
}
