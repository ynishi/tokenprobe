//! The outputs of pieces of work: the result of `work start`, `work continue`
//! and `work stop`, the result of `work status` (with the last statement of the
//! work it names: ADR-111), the result of `work say`, and the section `work` of
//! `report --by work` (REQ-40; ADR-106).
//!
//! Nothing here places a call, decides what is open or counts anything: the
//! output writes what the core gave ([`tokenprobe::domain::work`]), with the
//! words of `wire_names`.

use serde::Serialize;
use serde::ser::{SerializeMap, Serializer};
use tokenprobe::app::kept::{KeepOutcome, Kept};
use tokenprobe::app::work::{Marked, MarkedByTool, PlaceAsked, PlaceOutcome, SaidByTool};
use tokenprobe::domain::observation::SeenPlace;
use tokenprobe::domain::place::{NamedBy, NamedWork, RunStop};
use tokenprobe::domain::placement::{
    Basis, DeclaredWork, LineResult, PathSubject, PlacementRefused, PlacementSays, SubjectAsked,
    SubjectKind, WorkDeclaration,
};
use tokenprobe::domain::prompt::PromptRef;
use tokenprobe::domain::totals::{CallSplit, ScopeView, TotalsError};
use tokenprobe::domain::uncounted::DamagedFile;
use tokenprobe::domain::work::{
    KeptWorkMark, KeptWorkStatement, MadeBy, OutsideWork, PlacedBy, StatementKey, StatementsOf,
    Tie, TieSlot, WorkGroup, WorkId, WorkMarks, WorkPlaces, WorkScope, WorkSlot, WorkStatements,
};
use tokenprobe::infra::wire_names;

use super::{
    DamagedFilesOutput, Figures, FindingsOutput, KeptName, Location, Moment, TimeConvention,
    VERSION, figure_lines, findings_lines, findings_lines_at, ledger_line,
};

/// A scope of work marks: its kind, and the session id or the 64 characters
/// that name the worktree.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(super) struct ScopeOutput {
    kind: &'static str,
    id: String,
}

impl ScopeOutput {
    pub(super) fn of(scope: &WorkScope) -> Self {
        Self {
            kind: wire_names::work_scope(scope),
            id: match scope {
                WorkScope::Session(session) => session.as_str().to_owned(),
                WorkScope::Worktree(worktree) => worktree.to_hex(),
            },
        }
    }

    /// `session <id>`, or `worktree <the first 12 characters of its name>`.
    fn words(&self) -> String {
        match self.id.get(..12) {
            Some(short) if self.id.len() == 64 && self.kind == "worktree" => {
                format!("{} {short}", self.kind)
            }
            _ => format!("{} {}", self.kind, self.id),
        }
    }
}

// ---- work start | continue | stop ---------------------------------------------

/// The result of `work start`, `work continue` and `work stop`.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct WorkOutput {
    v: u8,
    ledger: Location,
    kept: KeptName,
    conventions: TimeConvention,
    mark: MarkHeld,
    /// The work the mark closed, when it stopped work or started another.
    closed: Option<String>,
    /// Which prompts the mark reaches: the prompts of its scope submitted after
    /// it. A prompt already submitted keeps the stamp it has.
    reaches: &'static str,
}

/// A work mark as the ledger holds it.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct MarkHeld {
    key: String,
    scope: ScopeOutput,
    says: &'static str,
    /// The work the mark opens; null for a stop.
    work: Option<String>,
    /// The label a start gave; null when it gave none, and for the others.
    label: Option<String>,
    made_at: Moment,
    /// The session it was made in: for a command, the one the agent's
    /// environment named, if any; for one of tokenprobe's tools, its tool
    /// call's.
    made_in: Option<String>,
    /// The tool call that made it, for a mark of one of tokenprobe's tools;
    /// null for a command's (ADR-112).
    tool_call: Option<ToolCallOutput>,
}

/// The tool call that made a mark or a statement: its id and the run it was
/// made in, `"main"` or `{"agent":"<id>"}`.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(super) struct ToolCallOutput {
    call: String,
    run: RunOutput,
}

/// A run, as `tool_call.run` writes it.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum RunOutput {
    Main,
    Agent(String),
}

impl ToolCallOutput {
    /// The tool call of `by`; none for a command.
    pub(super) fn of(by: &MadeBy) -> Option<Self> {
        match by {
            MadeBy::Command { .. } => None,
            MadeBy::Tool { call, run } => Some(Self {
                call: call.call().as_str().to_owned(),
                run: match run {
                    SeenPlace::Main => RunOutput::Main,
                    SeenPlace::Agent(agent) => RunOutput::Agent(agent.as_str().to_owned()),
                },
            }),
        }
    }

    /// The words of the text: `tool call <id> (main run | run <agent>)`.
    pub(super) fn words(&self) -> String {
        match &self.run {
            RunOutput::Main => format!("tool call {} of the main run", self.call),
            RunOutput::Agent(agent) => format!("tool call {} of the run {agent}", self.call),
        }
    }
}

impl MarkHeld {
    fn of(kept: &KeptWorkMark) -> Self {
        let mark = kept.mark();
        let label = match mark.says() {
            tokenprobe::domain::work::WorkSays::Start { label, .. } => {
                label.as_ref().map(|word| word.as_str().to_owned())
            }
            tokenprobe::domain::work::WorkSays::Continue { .. }
            | tokenprobe::domain::work::WorkSays::Stop => None,
        };
        Self {
            key: kept.key().to_hex(),
            scope: ScopeOutput::of(mark.scope()),
            says: wire_names::work_says(mark.says()),
            work: mark.says().opens().map(|work| work.as_str().to_owned()),
            label,
            made_at: Moment::of(mark.made_at()),
            made_in: mark.made_in().map(|session| session.as_str().to_owned()),
            tool_call: ToolCallOutput::of(mark.by()),
        }
    }
}

/// What `reaches` says: a mark applies from the next prompt of its scope.
const REACHES: &str = "prompts_submitted_after";

impl WorkOutput {
    /// The output of a mark that came to `marked`.
    pub(crate) fn new(location: Location, marked: &Marked) -> Self {
        Self {
            v: VERSION,
            ledger: location,
            kept: KeptName(marked.kept().kept()),
            conventions: TimeConvention::new(),
            mark: MarkHeld::of(marked.kept().record()),
            closed: marked.closed().map(|work| work.as_str().to_owned()),
            reaches: REACHES,
        }
    }

    /// The output as plain text, without a final line break.
    pub(crate) fn text(&self) -> String {
        let mut text = self.text_without_reaches();
        text.push('\n');
        text.push_str(
            "reaches: the prompts of the scope submitted after this mark; a prompt already \
             submitted keeps its stamp",
        );
        text
    }

    /// The text but its last line, which says which prompts the mark reaches:
    /// a tool's mark reaches its own prompt as well (ADR-112).
    fn text_without_reaches(&self) -> String {
        let said = self.kept.said("work mark");
        let scope = self.mark.scope.words();
        let what = match (&self.mark.work, self.mark.says) {
            (Some(work), "start") => format!("the work {work} is started in {scope}"),
            (Some(work), _) => format!("the work {work} is continued in {scope}"),
            (None, _) => format!("the work of {scope} is stopped"),
        };
        let mut lines = vec![ledger_line(&self.ledger), format!("{said}: {what}")];
        if let Some(label) = &self.mark.label {
            lines.push(format!("label: {label}"));
        }
        if let Some(closed) = &self.closed {
            lines.push(format!("closed: {closed}"));
        }
        lines.push(format!("made at: {}", self.mark.made_at));
        lines.join("\n")
    }
}

// ---- the tools of mcp (ADR-112) -------------------------------------------------

/// The text the tools `work_start`, `work_continue` and `work_stop` of
/// `tokenprobe mcp` answer with: what `work` writes, the tool call the mark is
/// tied to and, for a call of the main run, the prompt its tie carried; for a
/// tool call whose mark was kept before, that nothing was written again.
pub(crate) fn tool_mark_text(location: Location, marked: &MarkedByTool) -> String {
    let output = WorkOutput::new(location, marked.marked());
    let tied = ToolCallOutput::of(&MadeBy::Tool {
        call: marked.call().clone(),
        run: marked.run().clone(),
    });
    let mut lines = vec![output.text_without_reaches()];
    if let Some(tied) = tied {
        lines.push(format!("tied to: {}", tied.words()));
    }
    if let Some(prompt) = marked.carried().prompt() {
        lines.push(format!("prompt its tie carried: {}", prompt.as_str()));
    }
    let kept = marked.marked().kept();
    let resent = kept.kept() == Kept::Already
        && kept.record().mark().by().same_tool_call(&MadeBy::Tool {
            call: marked.call().clone(),
            run: marked.run().clone(),
        });
    if resent {
        lines.push("this tool call's mark was kept before; nothing was written again".to_owned());
    }
    lines.push(
        "reaches: the prompt this tool call was made in, as a whole, and the prompts of the scope \
         submitted after this mark"
            .to_owned(),
    );
    lines.join("\n")
}

/// The text the tool `work_say` of `tokenprobe mcp` answers with: what
/// `work say` writes, the tool call it is tied to, and, when the statement was
/// already kept, whether this tool call wrote it and who did.
pub(crate) fn tool_say_text(location: Location, said: &SaidByTool) -> String {
    let output = WorkSayOutput::new(location, said.kept());
    let mine = MadeBy::Tool {
        call: said.call().clone(),
        run: said.run().clone(),
    };
    let mut lines = vec![output.text()];
    if let Some(tied) = ToolCallOutput::of(&mine) {
        lines.push(format!("tied to: {}", tied.words()));
    }
    if said.kept().kept() == Kept::Already {
        let found = said.kept().record();
        if said.wrote() {
            lines.push(
                "this tool call's statement was kept before; nothing was written again".to_owned(),
            );
        } else {
            let writer = match ToolCallOutput::of(found.statement().by()) {
                Some(other) => other.words(),
                None => "a `work say` command".to_owned(),
            };
            lines.push(format!(
                "this tool call wrote nothing: the statement kept, which says the same, was made by {writer}"
            ));
        }
    }
    lines.join("\n")
}

/// The text the tool `work_status` of `tokenprobe mcp` answers with: every
/// scope of the ledger that has work open now, with the label of the work, and
/// the files that could not be read.
pub(crate) fn tool_status_text<'d>(
    location: &Location,
    marks: &WorkMarks,
    declared: &DeclaredWork<'_>,
    damaged: impl IntoIterator<Item = &'d DamagedFile>,
) -> String {
    let open = marks.open_now();
    let mut lines = vec![
        ledger_line(location),
        format!("scopes with work open, of the whole ledger: {}", open.len()),
    ];
    for (scope, work) in open {
        lines.push(format!(
            "  {}: {}",
            ScopeOutput::of(scope).words(),
            WorkName::of(work, declared).words()
        ));
    }
    DamagedFilesOutput::of_files(damaged).lines(&mut lines);
    lines.join("\n")
}

// ---- work declare -------------------------------------------------------------

/// The result of `work declare`.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct WorkDeclareOutput {
    v: u8,
    ledger: Location,
    kept: KeptName,
    conventions: TimeConvention,
    work: String,
    /// The label the declaration gave; null when it gave none.
    label: Option<String>,
    declared_at: Moment,
}

impl WorkDeclareOutput {
    /// The output of a declaration that came to `kept`.
    pub(crate) fn new(location: Location, kept: &KeepOutcome<WorkDeclaration>) -> Self {
        let declaration = kept.record();
        Self {
            v: VERSION,
            ledger: location,
            kept: KeptName(kept.kept()),
            conventions: TimeConvention::new(),
            work: declaration.work().as_str().to_owned(),
            label: declaration.label().map(|word| word.as_str().to_owned()),
            declared_at: Moment::of(declaration.declared_at()),
        }
    }

    /// The output as plain text, without a final line break.
    pub(crate) fn text(&self) -> String {
        let said = self.kept.said("work declaration");
        let mut lines = vec![
            ledger_line(&self.ledger),
            format!(
                "{said}: the work {} is declared; it opens and closes nothing",
                self.work
            ),
        ];
        if let Some(label) = &self.label {
            lines.push(format!("label: {label}"));
        }
        lines.push(format!("declared at: {}", self.declared_at));
        lines.join("\n")
    }
}

// ---- work say -----------------------------------------------------------------

/// A work statement as the ledger holds it (ADR-111).
#[derive(Debug, PartialEq, Eq, Serialize)]
struct StatementHeld {
    key: String,
    work: String,
    says: &'static str,
    /// The key of the statement of the same work it follows; null for the
    /// first.
    after: Option<String>,
    made_at: Moment,
    /// The session it was made in: for a command, the one the agent's
    /// environment named, if any; for the tool `work_say`, its tool call's.
    made_in: Option<String>,
    /// The tool call that made it, for the tool `work_say`; null for a
    /// command's (ADR-112).
    tool_call: Option<ToolCallOutput>,
}

impl StatementHeld {
    fn of(kept: &KeptWorkStatement) -> Self {
        let statement = kept.statement();
        Self {
            key: kept.key().to_hex(),
            work: statement.work().as_str().to_owned(),
            says: wire_names::work_stated(statement.says()),
            after: statement.after().map(StatementKey::to_hex),
            made_at: Moment::of(statement.made_at()),
            made_in: statement
                .made_in()
                .map(|session| session.as_str().to_owned()),
            tool_call: ToolCallOutput::of(statement.by()),
        }
    }
}

/// The result of `work say`.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct WorkSayOutput {
    v: u8,
    ledger: Location,
    kept: KeptName,
    conventions: TimeConvention,
    statement: StatementHeld,
}

impl WorkSayOutput {
    /// The output of a statement that came to `kept`: for `already`, the last
    /// statement of the work, which says the same.
    pub(crate) fn new(location: Location, kept: &KeepOutcome<KeptWorkStatement>) -> Self {
        Self {
            v: VERSION,
            ledger: location,
            kept: KeptName(kept.kept()),
            conventions: TimeConvention::new(),
            statement: StatementHeld::of(kept.record()),
        }
    }

    /// The output as plain text, without a final line break.
    pub(crate) fn text(&self) -> String {
        let said = self.kept.said("work statement");
        [
            ledger_line(&self.ledger),
            format!(
                "{said}: the work {} is said to be {}",
                self.statement.work, self.statement.says
            ),
            format!("made at: {}", self.statement.made_at),
            "a statement is what was said, kept beside the work: no outcome and no definition \
             reads it"
                .to_owned(),
        ]
        .join("\n")
    }
}

// ---- work place ---------------------------------------------------------------

/// The result of `work place` with one placement that was kept or found kept.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct WorkPlaceOutput {
    v: u8,
    ledger: Location,
    /// `kept` or `already`.
    result: &'static str,
    /// `prompt`, `call` or `commit`.
    subject: &'static str,
    /// The session of a prompt or a call; null for a commit, which is of no
    /// session.
    session: Option<String>,
    /// The prompt id of a prompt, the request id of a call, the full hash of
    /// a commit.
    id: String,
    /// `work`, `none` or `withdraw`.
    says: &'static str,
    /// The work it is put in; null for the others.
    work: Option<String>,
    basis: &'static str,
    method: Option<String>,
    writer: String,
    key: Option<String>,
    batch: Option<String>,
}

impl WorkPlaceOutput {
    /// The output of the one placement of `asked`, which came to `result`.
    pub(crate) fn new(location: Location, asked: &PlaceAsked, result: &LineResult) -> Self {
        let line = asked.lines.first();
        let (subject, session, id) = match line.map(|line| &line.subject) {
            Some(SubjectAsked::Prompt(prompt)) => (
                SubjectKind::Prompt,
                Some(prompt.session().as_str().to_owned()),
                prompt.prompt().as_str().to_owned(),
            ),
            Some(SubjectAsked::Call { session, request }) => (
                SubjectKind::Call,
                Some(session.as_str().to_owned()),
                request.as_str().to_owned(),
            ),
            // A commit is of no session: its id is its full hash.
            Some(SubjectAsked::Commit(commit)) => {
                (SubjectKind::Commit, None, commit.as_str().to_owned())
            }
            None => (SubjectKind::Prompt, Some(String::new()), String::new()),
        };
        Self {
            v: VERSION,
            ledger: location,
            result: wire_names::line_result(result),
            subject: wire_names::placement_subject(subject),
            session,
            id,
            says: line.map_or("", |line| wire_names::placement_says(&line.says)),
            work: line.and_then(|line| match &line.says {
                PlacementSays::Work(work) => Some(work.as_str().to_owned()),
                PlacementSays::NoWork | PlacementSays::Withdraw => None,
            }),
            basis: line.map_or("", |line| wire_names::placement_basis(line.basis)),
            method: line
                .and_then(|line| line.method.as_ref())
                .map(|method| method.as_str().to_owned()),
            writer: asked.writer.as_str().to_owned(),
            key: line
                .and_then(|line| line.key.as_ref())
                .map(|key| key.as_str().to_owned()),
            batch: asked.batch.as_ref().map(|batch| batch.as_str().to_owned()),
        }
    }

    /// The output as plain text, without a final line break.
    pub(crate) fn text(&self) -> String {
        let what = match &self.session {
            Some(session) => format!("the {} {} of the session {session}", self.subject, self.id),
            None => format!("the {} {}", self.subject, self.id),
        };
        let said = match (&self.work, self.says) {
            (Some(work), _) => format!("{what} is placed in the work {work}"),
            (None, "withdraw") => format!("{what} is back at its place without placements"),
            (None, _) => format!("{what} is placed in no work"),
        };
        let mut lines = vec![
            ledger_line(&self.ledger),
            format!("{}: {said}", self.result),
            format!("basis: {}", self.basis),
        ];
        if let Some(method) = &self.method {
            lines.push(format!("method: {method}"));
        }
        lines.push(format!("writer: {}", self.writer));
        if let Some(key) = &self.key {
            lines.push(format!("key: {key}"));
        }
        if let Some(batch) = &self.batch {
            lines.push(format!("batch: {batch}"));
        }
        lines.join("\n")
    }
}

/// The first line of the output of `work place --stdin`.
#[derive(Serialize)]
struct PlaceHead<'a> {
    v: u8,
    batch: Option<&'a str>,
    writer: &'a str,
}

/// The line of the output of `work place --stdin` for one input line.
#[derive(Serialize)]
struct PlaceLine<'a> {
    /// The line of standard input, counted from 1.
    line: usize,
    result: &'static str,
    /// Why it is refused; null for the others.
    reason: Option<&'static str>,
    /// What git answered, for `repository_unreadable`: the one reason whose
    /// word does not say it whole. Null for the others.
    detail: Option<&'a str>,
}

/// The last line of the output of `work place --stdin`: how many lines came to
/// each result, and how much was written.
#[derive(Serialize)]
struct PlaceEnd {
    kept: u64,
    already: u64,
    refused: u64,
    not_checked: u64,
    not_written: u64,
    written: &'static str,
}

/// The output of `work place --stdin`: a JSON line that names the batch and
/// the writer, one for each line of standard input, and one that counts them,
/// each ending in a line break.
///
/// # Errors
///
/// A line could not be made.
pub(crate) fn place_lines_text(
    asked: &PlaceAsked,
    outcome: &PlaceOutcome,
) -> Result<String, serde_json::Error> {
    let mut text = serde_json::to_string(&PlaceHead {
        v: VERSION,
        batch: asked.batch.as_ref().map(|batch| batch.as_str()),
        writer: asked.writer.as_str(),
    })?;
    text.push('\n');
    let mut end = PlaceEnd {
        kept: 0,
        already: 0,
        refused: 0,
        not_checked: 0,
        not_written: 0,
        written: wire_names::written(outcome.written),
    };
    for (number, result) in outcome.lines.iter().enumerate() {
        let count = match result {
            LineResult::Kept => &mut end.kept,
            LineResult::Already => &mut end.already,
            LineResult::Refused(_) => &mut end.refused,
            LineResult::NotChecked => &mut end.not_checked,
            LineResult::NotWritten => &mut end.not_written,
        };
        *count = count.saturating_add(1);
        text.push_str(&serde_json::to_string(&PlaceLine {
            line: number.saturating_add(1),
            result: wire_names::line_result(result),
            reason: match result {
                LineResult::Refused(refused) => Some(wire_names::placement_refused(refused)),
                _ => None,
            },
            detail: match result {
                LineResult::Refused(PlacementRefused::RepositoryUnreadable { reason, .. }) => {
                    Some(reason.as_str())
                }
                _ => None,
            },
        })?);
        text.push('\n');
    }
    text.push_str(&serde_json::to_string(&end)?);
    text.push('\n');
    Ok(text)
}

// ---- work status --------------------------------------------------------------

/// A piece of work with the word it is shown with.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct WorkName {
    work: String,
    label: Option<String>,
}

impl WorkName {
    /// `work` with the label its start or its declaration gave (ADR-110).
    fn of(work: &WorkId, declared: &DeclaredWork<'_>) -> Self {
        Self {
            work: work.as_str().to_owned(),
            label: declared.label_of(work).map(|word| word.as_str().to_owned()),
        }
    }

    /// `issue-12 "fix"`, or `issue-12`.
    fn words(&self) -> String {
        match &self.label {
            Some(label) => format!("{} \"{label}\"", self.work),
            None => self.work.clone(),
        }
    }
}

/// A scope with the work it has open.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct OpenOutput {
    scope: ScopeOutput,
    #[serde(flatten)]
    work: WorkName,
}

/// The last statement of a piece of work (ADR-111): `null` when it has none,
/// `"broken"` when its statements are not one chain, so that none is the last,
/// else what it says and when it was received.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum LastStatement {
    None,
    Broken,
    Said { says: &'static str, made_at: Moment },
}

impl Serialize for LastStatement {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::None => serializer.serialize_none(),
            Self::Broken => serializer.serialize_str(BROKEN),
            Self::Said { says, made_at } => {
                let mut map = serializer.serialize_map(Some(2))?;
                map.serialize_entry("says", says)?;
                map.serialize_entry("made_at", made_at)?;
                map.end()
            }
        }
    }
}

/// What `stated` writes for work whose statements are not one chain.
const BROKEN: &str = "broken";

impl LastStatement {
    pub(super) fn of(work: &WorkId, statements: &WorkStatements) -> Self {
        // Which statement is the last is the core's (`WorkStatements::last`);
        // only why there is none is told apart here.
        match statements.of(work) {
            StatementsOf::Broken(_) => Self::Broken,
            StatementsOf::Chain(_) => match statements.last(work) {
                None => Self::None,
                Some(last) => Self::Said {
                    says: wire_names::work_stated(last.says()),
                    made_at: Moment::of(last.made_at()),
                },
            },
        }
    }

    /// `done, made at …`, `none`, or why none is the last.
    fn words(&self) -> String {
        match self {
            Self::None => "none".to_owned(),
            Self::Broken => "not one chain, so none is the last".to_owned(),
            Self::Said { says, made_at } => format!("{says}, made at {made_at}"),
        }
    }
}

/// The work a status names, with its last statement.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct StatedOutput {
    work: String,
    last: LastStatement,
}

/// The result of `work status`.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct WorkStatusOutput {
    v: u8,
    ledger: Location,
    scope: ScopeOutput,
    /// The work the scope has open; null when it has none.
    open: Option<WorkName>,
    /// The work `work continue` without an id would reopen; null when the
    /// scope's last mark is not a stop.
    last_stopped: Option<WorkName>,
    /// The last statement of the work in `open`, else of the one in
    /// `last_stopped` (ADR-111); null when the scope names neither.
    stated: Option<StatedOutput>,
    /// How many marks the scope has.
    marks: u64,
    /// Every scope of the ledger that has work open, this one included.
    open_scopes: Vec<OpenOutput>,
    damaged_files: DamagedFilesOutput,
}

impl WorkStatusOutput {
    /// What `marks` say of `scope`, with the files that could not be read
    /// (`damaged`: the mark files, then the declaration files, as the app's
    /// `WorkFacts::damaged` gives them, then the statement files). The label of
    /// each piece of work is the one `declared` gives: its start's or its
    /// declaration's (ADR-110); the last statement is the one `statements`
    /// holds (ADR-111).
    pub(crate) fn new<'d>(
        location: Location,
        scope: &WorkScope,
        marks: &WorkMarks,
        declared: &DeclaredWork<'_>,
        statements: &WorkStatements,
        damaged: impl IntoIterator<Item = &'d DamagedFile>,
    ) -> Self {
        let named = marks.open(scope).or_else(|| marks.last_stopped(scope));
        Self {
            v: VERSION,
            ledger: location,
            scope: ScopeOutput::of(scope),
            open: marks.open(scope).map(|work| WorkName::of(work, declared)),
            last_stopped: marks
                .last_stopped(scope)
                .map(|work| WorkName::of(work, declared)),
            stated: named.map(|work| StatedOutput {
                work: work.as_str().to_owned(),
                last: LastStatement::of(work, statements),
            }),
            marks: u64::try_from(marks.chain(scope).len()).unwrap_or(u64::MAX),
            open_scopes: marks
                .open_now()
                .into_iter()
                .map(|(scope, work)| OpenOutput {
                    scope: ScopeOutput::of(scope),
                    work: WorkName::of(work, declared),
                })
                .collect(),
            damaged_files: DamagedFilesOutput::of_files(damaged),
        }
    }

    /// The output as plain text, without a final line break.
    pub(crate) fn text(&self) -> String {
        let mut lines = vec![
            ledger_line(&self.ledger),
            format!("scope: {}", self.scope.words()),
            match &self.open {
                Some(open) => format!("open: {}", open.words()),
                None => "open: no work".to_owned(),
            },
        ];
        if let Some(stopped) = &self.last_stopped {
            lines.push(format!("last stopped: {}", stopped.words()));
        }
        if let Some(stated) = &self.stated {
            lines.push(format!(
                "last statement of {}: {}",
                stated.work,
                stated.last.words()
            ));
        }
        lines.push(format!("marks of the scope: {}", self.marks));
        lines.push(format!(
            "scopes with work open, of the whole ledger: {}",
            self.open_scopes.len()
        ));
        for open in &self.open_scopes {
            lines.push(format!("  {}: {}", open.scope.words(), open.work.words()));
        }
        self.damaged_files.lines(&mut lines);
        lines.join("\n")
    }
}

// ---- report --by work ---------------------------------------------------------

/// The calls of `report --by work` bundled by the piece of work their place
/// names (ADR-110): the stamp of the prompt their route reached (a call of the
/// main run by its own prompt id, a call of a subagent's run by the
/// instruction it answers: ADR-109), or a work placement of the call or of
/// that prompt. What the core's [`WorkPlaces`] decided of each call, and the
/// figures of [`WorkPlaces::split`] and [`WorkPlaces::split_ties`], which sum
/// the same placed calls.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct WorkSection {
    /// The files of the whole ledger that could not be read: those a place is
    /// decided from (the work placement files among them), then the work mark
    /// files, then the work declaration files.
    damaged_files: DamagedFilesOutput,
    groups: Vec<WorkGroupOutput>,
    outside: OutsideWorkOutput,
    no_prompt: NoPromptOutput,
    findings: WorkFindings,
}

/// A piece of work that has a call in range. Its calls and figures are in two
/// ties that are never added into one figure (REQ-4, REQ-11; ADR-110):
/// `record`, the calls the stamp and the route, or a placement of basis
/// `stated` or `test`, put in it, and `estimate`, the calls a placement of
/// basis `estimate` put in it. Both are always written, a tie with no call
/// included.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct WorkGroupOutput {
    #[serde(flatten)]
    name: WorkName,
    /// Whether a scope has it open now.
    open: bool,
    /// The prompts the routes of its calls reached; a call whose route
    /// reached no prompt adds none. Not added up across parts.
    prompts: u64,
    sessions: Vec<String>,
    first_call_at: Option<Moment>,
    #[serde(flatten)]
    ties: GroupTies,
}

/// The calls of a part, with their figures and findings.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct PartFigures {
    calls: u64,
    #[serde(flatten)]
    figures: Figures,
    findings: FindingsOutput,
}

impl PartFigures {
    fn of(view: ScopeView<'_>) -> Result<Self, TotalsError> {
        let totals = view.totals();
        Ok(Self {
            calls: totals.calls(),
            figures: Figures::of(view)?,
            findings: FindingsOutput::of(totals.tokens().findings()),
        })
    }
}

/// The tie `record` of a group: its calls and figures, and `by`, the same
/// apart by what put the calls there (`stamp`, `tool_mark`, `stated`,
/// `test`), which add up to it.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct RecordOutput {
    #[serde(flatten)]
    sum: PartFigures,
    by: RecordBy,
}

/// The parts of `record.by`, each named by `wire_names::placed_by` for the
/// stamp and `wire_names::placement_basis` for a placement.
#[derive(Debug, PartialEq, Eq)]
struct RecordBy(Vec<(&'static str, PartFigures)>);

impl Serialize for RecordBy {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (name, part) in &self.0 {
            map.serialize_entry(name, part)?;
        }
        map.end()
    }
}

/// The two ties of a group, written as the members `record` and `estimate`
/// (`wire_names::tie`).
#[derive(Debug, PartialEq, Eq)]
struct GroupTies {
    record: RecordOutput,
    estimate: PartFigures,
}

impl Serialize for GroupTies {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(2))?;
        map.serialize_entry(wire_names::tie(Tie::Record), &self.record)?;
        map.serialize_entry(wire_names::tie(Tie::Estimate), &self.estimate)?;
        map.end()
    }
}

/// What put a call of a group's `record` there, in the order `record.by`
/// writes them.
const RECORD_BY: [PlacedBy; 4] = [
    PlacedBy::Stamp,
    PlacedBy::ToolMark,
    PlacedBy::Placement(Basis::Stated),
    PlacedBy::Placement(Basis::Test),
];

/// The name of a part of `record.by`.
const fn record_by_name(by: PlacedBy) -> &'static str {
    match by {
        PlacedBy::Stamp => wire_names::placed_by(&PlacedBy::Stamp),
        PlacedBy::ToolMark => wire_names::placed_by(&PlacedBy::ToolMark),
        PlacedBy::Placement(basis) => wire_names::placement_basis(basis),
    }
}

/// Counts keyed by a word: the bases of `placed_none` or the kinds of subject
/// of `placement_broken`, every one present, 0 included.
#[derive(Debug, PartialEq, Eq)]
struct WordCounts(Vec<(&'static str, u64)>);

impl Serialize for WordCounts {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (word, number) in &self.0 {
            map.serialize_entry(word, number)?;
        }
        map.end()
    }
}

impl WordCounts {
    /// Every basis of [`Basis::ALL`] with its count in `counts`.
    fn of_bases(counts: &std::collections::BTreeMap<Basis, u64>) -> Self {
        Self(
            Basis::ALL
                .into_iter()
                .map(|basis| {
                    (
                        wire_names::placement_basis(basis),
                        counts.get(&basis).copied().unwrap_or(0),
                    )
                })
                .collect(),
        )
    }

    /// Every kind of [`PathSubject::ALL`] with its count in `counts`: a call's
    /// path names no commit, so `commit` is no key (ADR-114).
    fn of_kinds(counts: &std::collections::BTreeMap<PathSubject, u64>) -> Self {
        Self(
            PathSubject::ALL
                .into_iter()
                .map(|kind| {
                    (
                        wire_names::placement_subject(kind.kind()),
                        counts.get(&kind).copied().unwrap_or(0),
                    )
                })
                .collect(),
        )
    }

    /// `word count`, joined by a comma.
    fn words(&self) -> String {
        self.0
            .iter()
            .map(|(word, number)| format!("{word} {number}"))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// The calls outside any work because of their work placements, counted per
/// basis (`placed_none`) or per kind of subject (`placement_broken`): the
/// calls; the prompts their routes reached; and, for a call whose route
/// reached no prompt, its run (a session and an agent id, or the main run)
/// in place of a prompt (ADR-110).
#[derive(Debug, PartialEq, Eq, Serialize)]
struct LateOutsideOutput {
    calls: WordCounts,
    prompts: WordCounts,
    runs: WordCounts,
}

impl LateOutsideOutput {
    fn words(&self) -> String {
        format!(
            "calls: {}; prompts: {}; runs: {}",
            self.calls.words(),
            self.prompts.words(),
            self.runs.words()
        )
    }
}

/// Counts per reason a prompt is in no piece of work: one member for each
/// reason, 0 included, named by `wire_names::outside_work`.
#[derive(Debug, PartialEq, Eq)]
struct OutsideReasons(Vec<(OutsideWork, u64)>);

impl Serialize for OutsideReasons {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (reason, number) in &self.0 {
            map.serialize_entry(wire_names::outside_work(*reason), number)?;
        }
        map.end()
    }
}

impl OutsideReasons {
    fn of(counts: &std::collections::BTreeMap<OutsideWork, u64>) -> Self {
        Self(
            counts
                .iter()
                .map(|(reason, number)| (*reason, *number))
                .collect(),
        )
    }

    /// `reason count`, joined by a comma.
    fn words(&self) -> String {
        self.0
            .iter()
            .map(|(reason, number)| format!("{} {number}", wire_names::outside_work(*reason)))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// Counts per reason the route of a call of a subagent's run reached no prompt
/// (ADR-109): one member for each of the 18 reasons, 0 included, in the order
/// of [`RunStop::ALL`], named by `wire_names::run_stop`.
#[derive(Debug, PartialEq, Eq)]
struct RunReasons(Vec<(RunStop, u64)>);

impl Serialize for RunReasons {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (reason, number) in &self.0 {
            map.serialize_entry(wire_names::run_stop(*reason), number)?;
        }
        map.end()
    }
}

impl RunReasons {
    /// Every reason of [`RunStop::ALL`] with its count in `counts`; a reason
    /// `counts` does not hold is 0.
    fn of(counts: &std::collections::BTreeMap<RunStop, u64>) -> Self {
        Self(
            RunStop::ALL
                .into_iter()
                .map(|reason| (reason, counts.get(&reason).copied().unwrap_or(0)))
                .collect(),
        )
    }

    /// `reason count`, joined by a comma.
    fn words(&self) -> String {
        self.0
            .iter()
            .map(|(reason, number)| format!("{} {number}", wire_names::run_stop(*reason)))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// The calls outside any piece of work, with one set of figures for all of
/// them: those whose route reached a prompt that is in no piece of work, with
/// how many calls (`reasons`) and prompts (`prompts`) for each reason; and
/// those of a subagent's run whose route reached no prompt, with how many calls
/// (`run_reasons`) and runs (`runs`, a run being a session and an agent id)
/// for each reason (ADR-109); and those a work placement put in no work
/// (`placed_none`) or whose work placements are not one chain
/// (`placement_broken`, ADR-110). The calls of `reasons`, `run_reasons`,
/// `placed_none.calls` and `placement_broken.calls` add up to `calls`; the
/// prompts and runs of these parts are not added up, since one prompt's calls
/// can be in several parts.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct OutsideWorkOutput {
    reasons: OutsideReasons,
    prompts: OutsideReasons,
    run_reasons: RunReasons,
    runs: RunReasons,
    placed_none: LateOutsideOutput,
    placement_broken: LateOutsideOutput,
    calls: u64,
    #[serde(flatten)]
    figures: Figures,
    findings: FindingsOutput,
}

/// The calls placed as calls of a main run (a call of a main run, or a response
/// of one copied into a subagent's file) that carry no prompt id: their work is
/// not observed.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct NoPromptOutput {
    calls: u64,
    #[serde(flatten)]
    figures: Figures,
    findings: FindingsOutput,
}

/// What the work marks and the stamps say beside the figures.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct WorkFindings {
    /// The prompts a call in range outside any work reached, whose stamp and
    /// tools' marks named different work (`sources_disagree`,
    /// `marks_disagree`).
    disagreements: Vec<NamedPromptOutput>,
    /// The prompts a call in range outside any work reached, whose stamp did
    /// not decide while a tool's mark named work: the work it named is held
    /// back, and the prompt keeps the stamp's reason (ADR-112).
    held_back: Vec<NamedPromptOutput>,
    /// The marks of tokenprobe's tools whose tool call's route reached no
    /// prompt, per reason the route stopped, 0 included: of the whole ledger,
    /// since a mark is not a call of the range (ADR-112).
    tool_marks_unplaced: RunReasons,
    /// The scopes of the whole ledger that have work open now.
    open_work: Vec<OpenOutput>,
    /// The work a start or a work declaration declared that has no call in
    /// range. Never a group.
    work_without_calls: Vec<String>,
}

/// A prompt outside any work, its reason, and the work each of its sources
/// named.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct NamedPromptOutput {
    session: String,
    prompt: String,
    reason: &'static str,
    named: Vec<NamedOutput>,
}

/// A piece of work with the sources that named it: the words of the stamp's
/// sources and `tool_mark`, and, when a tool's mark named it, the keys of
/// those marks.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct NamedOutput {
    work: String,
    from: Vec<&'static str>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    marks: Vec<String>,
}

impl NamedPromptOutput {
    fn of(prompt: &PromptRef, reason: OutsideWork, named: &NamedWork) -> Self {
        Self {
            session: prompt.session().as_str().to_owned(),
            prompt: prompt.prompt().as_str().to_owned(),
            reason: wire_names::outside_work(reason),
            named: named
                .named()
                .iter()
                .map(|(work, from)| NamedOutput::of(work, from))
                .collect(),
        }
    }
}

impl NamedOutput {
    /// `work` and what named it: each source of the stamp by its word, in the
    /// order the sources are declared, then `tool_mark` once when a tool's
    /// mark named it, with the key of each such mark.
    fn of(work: &WorkId, from: &std::collections::BTreeSet<NamedBy>) -> Self {
        let mut words = Vec::new();
        let mut marks = Vec::new();
        for named in from {
            match named {
                NamedBy::Stamp(source) => words.push(wire_names::stamp_source(*source)),
                NamedBy::ToolMark(key) => marks.push(key.to_hex()),
            }
        }
        if !marks.is_empty() {
            words.push(wire_names::placed_by(&PlacedBy::ToolMark));
        }
        Self {
            work: work.as_str().to_owned(),
            from: words,
            marks,
        }
    }
}

impl WorkGroupOutput {
    /// The group, with its ties read from `ties` and the parts of its
    /// `record.by` from `split`: both sums of the same placed calls.
    fn of<'a>(
        group: &'a WorkGroup,
        split: &CallSplit<WorkSlot<'a>>,
        ties: &CallSplit<TieSlot<'a>>,
    ) -> Result<Self, TotalsError> {
        let work = group.work();
        let mut by = Vec::with_capacity(RECORD_BY.len());
        for placed in RECORD_BY {
            by.push((
                record_by_name(placed),
                PartFigures::of(split.part(WorkSlot::In { work, by: placed }))?,
            ));
        }
        let record = RecordOutput {
            sum: PartFigures::of(ties.part(TieSlot::In {
                work,
                tie: Tie::Record,
            }))?,
            by: RecordBy(by),
        };
        let estimate = PartFigures::of(ties.part(TieSlot::In {
            work,
            tie: Tie::Estimate,
        }))?;
        Ok(Self {
            name: WorkName {
                work: group.work().as_str().to_owned(),
                label: group.label().map(|word| word.as_str().to_owned()),
            },
            open: group.open(),
            prompts: u64::try_from(group.prompts().len()).unwrap_or(u64::MAX),
            sessions: group
                .sessions()
                .into_iter()
                .map(|session| session.as_str().to_owned())
                .collect(),
            first_call_at: group.first_call_at().map(Moment::of),
            ties: GroupTies { record, estimate },
        })
    }
}

/// A line for each prompt of `prompts`: its id, session and reason, and the
/// work each source named.
fn named_prompt_lines(lines: &mut Vec<String>, prompts: &[NamedPromptOutput]) {
    for one in prompts {
        let named = one
            .named
            .iter()
            .map(|named| format!("{} by {}", named.work, named.from.join(" and ")))
            .collect::<Vec<_>>()
            .join("; ");
        lines.push(format!(
            "  prompt {} (session {}), {}: {named}",
            one.prompt, one.session, one.reason
        ));
    }
}

/// `1 piece of work`, `2 pieces of work`.
fn work_phrase(number: usize) -> String {
    if number == 1 {
        "1 piece of work".to_owned()
    } else {
        format!("{number} pieces of work")
    }
}

impl WorkSection {
    /// What `places`, `split` and `ties` say, with the files of the place
    /// facts, the mark files and the declaration files that could not be read
    /// (`damaged`, in that order, as the app's `WorkFacts::damaged` gives
    /// them). `split` and `ties` must be [`WorkPlaces::split`] and
    /// [`WorkPlaces::split_ties`] of `places`; `declared` gives the label of
    /// each piece of work open (ADR-110).
    pub(crate) fn of<'a, 'd>(
        places: &'a WorkPlaces<'_>,
        split: &CallSplit<WorkSlot<'a>>,
        ties: &CallSplit<TieSlot<'a>>,
        declared: &DeclaredWork<'_>,
        damaged: impl IntoIterator<Item = &'d DamagedFile>,
    ) -> Result<Self, TotalsError> {
        let mut groups = Vec::new();
        for group in places.groups() {
            groups.push(WorkGroupOutput::of(group, split, ties)?);
        }
        let outside = split.part(WorkSlot::Outside);
        let outside_totals = outside.totals();
        let unknown = split.part(WorkSlot::NoPrompt);
        let unknown_totals = unknown.totals();
        Ok(Self {
            damaged_files: DamagedFilesOutput::of_files(damaged),
            groups,
            outside: OutsideWorkOutput {
                reasons: OutsideReasons::of(places.outside_calls()),
                prompts: OutsideReasons::of(places.outside_prompts()),
                run_reasons: RunReasons::of(places.run_stopped_calls()),
                runs: RunReasons::of(places.run_stopped_runs()),
                placed_none: LateOutsideOutput {
                    calls: WordCounts::of_bases(places.placed_none_calls()),
                    prompts: WordCounts::of_bases(places.placed_none_prompts()),
                    runs: WordCounts::of_bases(places.placed_none_runs()),
                },
                placement_broken: LateOutsideOutput {
                    calls: WordCounts::of_kinds(places.placement_broken_calls()),
                    prompts: WordCounts::of_kinds(places.placement_broken_prompts()),
                    runs: WordCounts::of_kinds(places.placement_broken_runs()),
                },
                calls: outside_totals.calls(),
                figures: Figures::of(outside)?,
                findings: FindingsOutput::of(outside_totals.tokens().findings()),
            },
            no_prompt: NoPromptOutput {
                calls: unknown_totals.calls(),
                figures: Figures::of(unknown)?,
                findings: FindingsOutput::of(unknown_totals.tokens().findings()),
            },
            findings: WorkFindings {
                disagreements: places
                    .disagreements()
                    .map(|(prompt, reason, named)| NamedPromptOutput::of(prompt, reason, named))
                    .collect(),
                held_back: places
                    .held_back()
                    .map(|(prompt, reason, named)| NamedPromptOutput::of(prompt, reason, named))
                    .collect(),
                tool_marks_unplaced: RunReasons::of(
                    &places
                        .tool_marks_unplaced()
                        .map(|(reason, number)| (reason, u64::try_from(number).unwrap_or(u64::MAX)))
                        .collect(),
                ),
                open_work: places
                    .open_work()
                    .iter()
                    .map(|(scope, work)| OpenOutput {
                        scope: ScopeOutput::of(scope),
                        work: WorkName::of(work, declared),
                    })
                    .collect(),
                work_without_calls: places
                    .work_without_calls()
                    .iter()
                    .map(|work| work.as_str().to_owned())
                    .collect(),
            },
        })
    }

    /// The lines of the work section of the text, after the heading's lines.
    pub(crate) fn lines(&self, lines: &mut Vec<String>) {
        lines.push(format!(
            "damaged files a place or a piece of work is read from: {}, of the whole ledger",
            self.damaged_files.count
        ));
        for file in &self.damaged_files.files {
            lines.push(format!("  {}: {}", file.path, file.reason));
        }
        lines.push(format!(
            "by work: {} with calls",
            work_phrase(self.groups.len())
        ));
        for group in &self.groups {
            let first = match group.first_call_at {
                Some(at) => at.to_string(),
                None => "no call carries a time".to_owned(),
            };
            let open = if group.open { " (open)" } else { "" };
            lines.push(format!(
                "work {}{open}  prompts: {}  sessions: {}  first call: {first}",
                group.name.words(),
                group.prompts,
                group.sessions.len()
            ));
            let record = &group.ties.record;
            lines.push(format!(
                "  by record (stamp, tool_mark, stated, test): calls: {}",
                record.sum.calls
            ));
            figure_lines(lines, &record.sum.figures, "    ");
            findings_lines_at(lines, &record.sum.findings, "    ");
            for (name, part) in &record.by.0 {
                lines.push(format!("    {name}: calls: {}", part.calls));
            }
            let estimate = &group.ties.estimate;
            lines.push(format!(
                "  by estimate, never added to the record: calls: {}",
                estimate.calls
            ));
            figure_lines(lines, &estimate.figures, "    ");
            findings_lines_at(lines, &estimate.findings, "    ");
        }
        lines.push(format!(
            "outside any work: calls by reason: {}",
            self.outside.reasons.words()
        ));
        lines.push(format!(
            "  prompts by reason: {}",
            self.outside.prompts.words()
        ));
        lines.push(format!(
            "  calls of a subagent's run whose route reached no prompt, by reason: {}",
            self.outside.run_reasons.words()
        ));
        lines.push(format!("  runs by reason: {}", self.outside.runs.words()));
        lines.push(format!(
            "  placed in no work by a work placement, by basis: {}",
            self.outside.placed_none.words()
        ));
        lines.push(format!(
            "  work placements not one chain, by subject: {}",
            self.outside.placement_broken.words()
        ));
        lines.push(format!("  calls: {}", self.outside.calls));
        figure_lines(lines, &self.outside.figures, "  ");
        findings_lines(lines, &self.outside.findings);
        lines.push(
            "no prompt id: calls placed as calls of a main run; the work of these calls is not observed"
                .to_owned(),
        );
        lines.push(format!("  calls: {}", self.no_prompt.calls));
        figure_lines(lines, &self.no_prompt.figures, "  ");
        findings_lines(lines, &self.no_prompt.findings);
        lines.push(format!(
            "prompts whose sources disagree: {}",
            self.findings.disagreements.len()
        ));
        named_prompt_lines(lines, &self.findings.disagreements);
        lines.push(format!(
            "prompts whose stamp did not decide, with work a tool's mark named held back: {}",
            self.findings.held_back.len()
        ));
        named_prompt_lines(lines, &self.findings.held_back);
        lines.push(format!(
            "marks of tokenprobe's tools whose tool call reached no prompt, of the whole ledger, by reason: {}",
            self.findings.tool_marks_unplaced.words()
        ));
        lines.push(format!(
            "work open now, of the whole ledger: {}",
            self.findings.open_work.len()
        ));
        for open in &self.findings.open_work {
            lines.push(format!("  {}: {}", open.scope.words(), open.work.words()));
        }
        lines.push(format!(
            "work started or declared with no call in range: {}",
            self.findings.work_without_calls.len()
        ));
        for work in &self.findings.work_without_calls {
            lines.push(format!("  {work}"));
        }
    }
}
