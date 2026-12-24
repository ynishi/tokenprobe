//! The outputs of pieces of work: the result of `work start`, `work continue`
//! and `work stop`, of `work status`, of `work declare` and of `work place`
//! (REQ-40; ADR-106).
//!
//! Nothing here places a call, decides what is open or counts anything: the
//! output writes what the core gave ([`tokenprobe::domain::work`]), with the
//! words of `wire_names`.

use serde::Serialize;
use tokenprobe::app::kept::{KeepOutcome, Kept};
use tokenprobe::app::work::{Marked, MarkedByTool, PlaceAsked, PlaceOutcome};
use tokenprobe::domain::observation::SeenPlace;
use tokenprobe::domain::placement::{
    DeclaredWork, LineResult, PlacementRefused, PlacementSays, SubjectAsked, SubjectKind,
    WorkDeclaration,
};
use tokenprobe::domain::uncounted::DamagedFile;
use tokenprobe::domain::work::{KeptWorkMark, MadeBy, WorkId, WorkMarks, WorkScope};
use tokenprobe::infra::wire_names;

use super::{DamagedFilesOutput, KeptName, Location, Moment, TimeConvention, VERSION, ledger_line};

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

/// The tool call that made a mark: its id and the run it was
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
    /// How many marks the scope has.
    marks: u64,
    /// Every scope of the ledger that has work open, this one included.
    open_scopes: Vec<OpenOutput>,
    damaged_files: DamagedFilesOutput,
}

impl WorkStatusOutput {
    /// What `marks` say of `scope`, with the files that could not be read
    /// (`damaged`: the mark files, then the declaration files). The label of
    /// each piece of work is the one `declared` gives: its start's or its
    /// declaration's (ADR-110).
    pub(crate) fn new<'d>(
        location: Location,
        scope: &WorkScope,
        marks: &WorkMarks,
        declared: &DeclaredWork<'_>,
        damaged: impl IntoIterator<Item = &'d DamagedFile>,
    ) -> Self {
        Self {
            v: VERSION,
            ledger: location,
            scope: ScopeOutput::of(scope),
            open: marks.open(scope).map(|work| WorkName::of(work, declared)),
            last_stopped: marks
                .last_stopped(scope)
                .map(|work| WorkName::of(work, declared)),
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
