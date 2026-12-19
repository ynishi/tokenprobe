//! The command's code: arguments, where the ledger lives, the commands, their
//! output and their error.
//!
//! ```text
//! main ──> Args (args) ──> run ──> files::read (what the user wrote, before any ledger)
//!                             │    location::resolve ──> ledger::open | open_reading
//!                             │
//!                             ├─ import: Ledger::import_transcripts ─> ImportOutput
//!                             ├─ report: Ledger::read_calls ─> Pricing ─> Totals::of ─> ReportOutput
//!                             │            --prices FILE ─> files::read ─┘ (without it: no table)
//!                             │            --by prompt: Ledger::read_submissions ─> Prompts::of
//!                             │              ─> Prompts::split ─> ReportOutput::by_prompt
//!                             ├─ reconcile: Ledger::read_calls ─> Reconciliation::of ─> ReconcileOutput
//!                             ├─ links: --estimates ─> EvidencePolicy ─┐
//!                             │         --prices FILE ─> Pricing ──────┴─ Ledger::links ─> LinksOutput
//!                             ├─ outcomes: --definition FILE | --template NAME ─> Definition ─┐
//!                             │            --prices FILE ─> Pricing ────────────────────────┤
//!                             │            --github OWNER/NAME ─> GitHubEvidence (or none) ─┤
//!                             │            --repository DIR ─> GitEvidence ─────────────────┴─┐
//!                             │              Ledger::outcomes ─> OutcomesOutput <─────────────┘
//!                             │            --template NAME --print ─> the template (no ledger)
//!                             │            --rules FILE | --rules-template NAME
//!                             │              ─> Ledger::classed_outcomes (one read) ─> ClassedOutcomes
//!                             │            --sorted (with rules) ─> SortedEntries::of_outcomes ─> out, a line each
//!                             ├─ measure: --definition FILE | --template NAME, --session, --github, --repository
//!                             │            ─> Ledger::measure ─> ReadMeasure ─> MeasureOutput
//!                             │            (exit 1 when the figures cannot be trusted)
//!                             ├─ correct: made | not-made HASH --session ID [--agent ID]
//!                             │            ─> Proposal ─> Ledger::correct ─> CorrectOutput
//!                             ├─ label: --session ID LABEL ─> Ledger::label ─> LabelOutput
//!                             ├─ work: start ID | continue [ID] | stop ─> Ledger::work_mark ─> WorkOutput
//!                             │        status ─> Ledger::work_marks, work_declarations ─> WorkStatusOutput
//!                             │        declare ID ─> Ledger::work_declare ─> WorkDeclareOutput
//!                             │        place (one | --stdin) ─> Ledger::work_place ─> WorkPlaceOutput | lines
//!                             ├─ classes: --rules FILE | --template NAME ─> ClassRules ─┐
//!                             │           --prices FILE ─> Pricing ─────────────────────┴─┐
//!                             │             Ledger::classes ─> ClassesOutput <────────────┘
//!                             │           --sorted ─> SortedEntries::of ─> out, a line each
//!                             │           --template NAME --print ─> the template (no ledger)
//!                             ├─ export: Ledger::read_calls ─> Pricing ─┬─ json: one line per call ─> out
//!                             │                                         └─ otel-genai: otel_genai::export
//!                             │                                              ─> one line per span ─> out
//!                             ├─ listen: Ledger::receive_events per request ─> StoppedOutput
//!                             ├─ hook: Ledger::hook(input) ─> notices (exit 0 always)
//!                             ├─ mcp: a message of input a line ─> mcp::run ─> a line of out each
//!                             │        (the ledger opened per request: Ledger::work_mark_by_tool,
//!                             │         work_say_by_tool, work_marks)
//!                             └─ setup:  SetupOutput   (no ledger; the hook command is the
//!                             │          absolute path of the running executable, and so is
//!                             │          the command of the server)
//!                             │
//!                      output::{json | text}  ──> Finished: the text main writes to
//!                                                 standard output, the notices it
//!                                                 writes to standard error, and the
//!                                                 exit code
//! ```
//!
//! `import`, `listen` and `hook` open the ledger to write: they create the
//! directory when it is missing, lay out the ledger's own directories in it and
//! write `ledger.json` there (ADR-85). `report`, `reconcile`, `links`,
//! `outcomes`, `measure`, `classes` and `export` open it to read: they lay out
//! nothing, and refuse a directory that is not a ledger (one with no
//! `ledger.json`, or that does not exist) with
//! one line that names it, leaving it as it was, and a ledger of a later version
//! of the format. `work status` reads as they do. `correct`, `label` and the
//! marks of `work` write to a ledger that is there: they
//! open the directory to read first, so that one that is not a ledger is refused
//! and nothing is made in it, and then to write. What the user wrote
//! (`--prices`, `--definition`, `--rules` and the templates) is read by
//! [`files::read`] before the ledger is opened, in every command. `setup`,
//! `outcomes --print` and `classes --print` do not touch a ledger.
//!
//! The rules of this code, stated here and nowhere else:
//!
//! - Nothing here reads the environment, prints or exits: `main` reads the
//!   environment once and hands it in, and [`run`] returns the text to print,
//!   the notices for standard error and the code to exit with ([`Finished`]).
//!   Three exceptions go through what `main` hands in: the line `listen` prints
//!   when it starts to listen goes to `announce`, the lines of `export` (and of
//!   `classes --sorted` and `outcomes --sorted`, which write their lines as
//!   `export` does) go to the writer of standard output, so that the lines are
//!   not formed into one text, and `hook` reads its one input from `input`,
//!   which is standard input, as `work place --stdin` reads its lines there
//!   (every line checked for its form before the ledger is opened). `mcp`
//!   reads its messages from `input` and writes its answers to `out`, a line
//!   each, as the protocol has it.
//! - The commands call the core and format what it returns; what a call is,
//!   whether two paths agree about it, and every sum (over the calls of a
//!   report, and over the deliveries `listen` received), is the core's.
//! - Whether a cost is computed, and from which table, is decided once, by the
//!   [`Pricing`] a command makes from `--prices`; it is the core's value that
//!   says, for each scope, whether a cost was computed, how many calls were
//!   priced and how many were not and why, and which table (`ScopeCost`), and the
//!   output only writes it. The same holds for a call: what the `Pricing` made of
//!   it (`CallCost`) is what `export` writes. A command that does not take
//!   `--prices` (`reconcile`) prices nothing.
//! - Whether estimates count is decided once, by the `EvidencePolicy` that
//!   `--estimates` makes (`policy_of`), and is the one the core's `LinkAccount`
//!   says it worked under: the output writes that, and never the flag.
//! - An answer of "no" is not an error. The code of a command that was able to
//!   answer is in [`Finished`]; a [`CliError`] is only for a command that could
//!   not, and its code is always [`EXIT_COULD_NOT`].
//! - The only numbers made here are the counts of what only the command's own
//!   code sees and the core cannot: how many requests `listen` took in, how
//!   many the ledger could not take and how many it refused. They are counted,
//!   never added up from the core's figures.

mod args;
mod classes;
mod correct;
mod error;
mod export;
mod files;
mod hook;
mod label;
mod links;
mod listen;
mod location;
mod mcp;
mod measure;
mod outcomes;
mod output;
mod reconcile;
mod setup;
mod sorted;
mod work;

use std::io::{Read, Write};
use std::path::Path;

use serde::Serialize;
use tokenprobe::app::ports::{Scope, StoreError};
use tokenprobe::domain::ids::SessionId;
use tokenprobe::domain::link::links::EvidencePolicy;
use tokenprobe::domain::price::Pricing;
use tokenprobe::domain::prompt::Prompts;
use tokenprobe::domain::totals::Totals;
use tokenprobe::domain::uncounted::Damaged;
use tokenprobe::infra::ledger::{Ledger, OpenError, open, open_reading};

pub(crate) use args::{Args, is_hook_usage_error};
pub(crate) use error::{CliError, EXIT_COULD_NOT};
pub(crate) use hook::{drain, usage_notice};
pub(crate) use location::{Environment, Platform};

use args::{Command, ExportFormat, ReportBy};
use files::Wanted;
use location::{Location, resolve};
use output::{ImportOutput, ReportOutput, SetupOutput, Unreadable, WorkSection};
use tokenprobe::domain::placement::DeclaredWork;
use tokenprobe::domain::work::WorkPlaces;

/// The exit code of a command that did what it was asked, and whose answer is
/// "yes" where it asks a question.
pub(crate) const EXIT_OK: u8 = 0;

/// The exit code of a command that answered "no"; the rule is the last one of
/// the list in the module doc, and the code's meaning is in the "Exit codes"
/// part of the crate doc.
pub(crate) const EXIT_DISAGREE: u8 = 1;

/// What a command that was able to answer leaves for `main`: the text to print
/// on standard output, ending in a line break, the notices for standard error,
/// and the code to exit with.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Finished {
    /// The text for standard output; empty for a command that wrote its output
    /// to the writer it was given (`export`).
    pub(crate) text: String,
    /// What the command has to say besides its answer, a sentence each, without
    /// a line break. `main` writes each as a line of standard error, after the
    /// output, as `tokenprobe: notice: <sentence>`. A notice is not an error: it
    /// does not change the code.
    pub(crate) notices: Vec<String>,
    /// The exit code: [`EXIT_OK`] or [`EXIT_DISAGREE`].
    pub(crate) code: u8,
}

impl Finished {
    /// A command that did what it was asked, with nothing more to say.
    fn done(text: String) -> Self {
        Self {
            text,
            notices: Vec::new(),
            code: EXIT_OK,
        }
    }
}

/// Runs the command `args` asks for and returns what it prints on standard
/// output, ending in a line break, with the code to exit with.
///
/// `announce` is how a command that runs for a long time says something before
/// it ends: it prints the text it is given at once. Only `listen` calls it, once.
///
/// `out` is the writer of standard output that the second exception of the
/// rules above names, and `input` is the reader of standard input that the third
/// names, which only `hook` reads.
pub(crate) fn run(
    args: &Args,
    environment: &Environment,
    platform: Platform,
    announce: &mut dyn FnMut(&str) -> Result<(), CliError>,
    out: &mut dyn Write,
    input: &mut dyn Read,
) -> Result<Finished, CliError> {
    match &args.command {
        Command::Hook => Ok(hook::run(
            args.ledger.as_deref(),
            environment,
            platform,
            input,
        )),
        Command::Mcp => mcp::run(
            &LedgerOpener {
                args,
                environment,
                platform,
            },
            input,
            out,
        ),
        Command::Listen { port } => {
            let location = resolve(args.ledger.as_deref(), environment, platform)?;
            let ledger = open_ledger(&location)?;
            listen::run(args.json, *port, location, ledger, announce).map(Finished::done)
        }
        Command::Setup { port, .. } => {
            let (output, notices) = setup::run(*port, environment.executable.as_deref())?;
            let text = render(args.json, &output, SetupOutput::text)?;
            Ok(Finished {
                text,
                notices,
                code: EXIT_OK,
            })
        }
        Command::Import { path } => {
            let location = resolve(args.ledger.as_deref(), environment, platform)?;
            let ledger = open_ledger(&location)?;
            let output = import(&ledger, location, path)?;
            render(args.json, &output, ImportOutput::text).map(Finished::done)
        }
        Command::Report {
            session,
            prices,
            by,
        } => {
            let session = parse_session(session.as_deref())?;
            // What the user wrote is read before the ledger is opened, so that a
            // table that is wrong is refused before the ledger is touched.
            let given = files::read(&Wanted {
                prices: prices.as_deref(),
                ..Wanted::default()
            })?;
            let (location, ledger) = open_existing(args, environment, platform)?;
            let output = report(&ledger, location, session.as_ref(), &given.pricing(), *by)?;
            render(args.json, &output, ReportOutput::text).map(Finished::done)
        }
        Command::Reconcile { session } => {
            let session = parse_session(session.as_deref())?;
            let (location, ledger) = open_existing(args, environment, platform)?;
            reconcile::run(args.json, &ledger, location, session.as_ref())
        }
        Command::Links {
            session,
            estimates,
            prices,
        } => {
            let session = parse_session(session.as_deref())?;
            let given = files::read(&Wanted {
                prices: prices.as_deref(),
                ..Wanted::default()
            })?;
            let (location, ledger) = open_existing(args, environment, platform)?;
            links::run(
                args.json,
                &ledger,
                location,
                session.as_ref(),
                policy_of(*estimates),
                &given.pricing(),
            )
        }
        Command::Outcomes {
            definition,
            template,
            print,
            session,
            prices,
            repository,
            github,
            rules,
            rules_template,
            sorted,
        } => outcomes::run(
            args,
            environment,
            platform,
            out,
            &outcomes::Asked {
                definition: definition.as_deref(),
                template: template.as_deref(),
                print: *print,
                session: session.as_deref(),
                prices: prices.as_deref(),
                repository: repository.as_deref(),
                github: github.as_deref(),
                rules: rules.as_deref(),
                rules_template: rules_template.as_deref(),
                sorted: *sorted,
            },
        ),
        Command::Measure {
            definition,
            template,
            session,
            repository,
            github,
        } => measure::run(
            args,
            environment,
            platform,
            &measure::Asked {
                definition: definition.as_deref(),
                template: template.as_deref(),
                session: session.as_deref(),
                repository: repository.as_deref(),
                github: github.as_deref(),
            },
        ),
        Command::Label { session, label } => {
            // The words are checked before the ledger is opened, so that an id
            // that is wrong touches no ledger.
            let (session, text) = label::words_of(session, label)?;
            let (location, ledger) = open_existing_to_write(args, environment, platform)?;
            label::run(args.json, &ledger, location, session, text)
        }
        Command::Work { action } => {
            // The words are checked before the ledger is opened, so that an id
            // that is wrong touches no ledger.
            match work::asked_of(action, environment)? {
                work::Asked::Mark(asked, scope) => {
                    let (location, ledger) = open_existing_to_write(args, environment, platform)?;
                    work::mark(args.json, &ledger, location, asked, scope, environment)
                }
                work::Asked::Status(scope) => {
                    let (location, ledger) = open_existing(args, environment, platform)?;
                    work::status(args.json, &ledger, location, scope)
                }
                work::Asked::Declare(id, label) => {
                    let (location, ledger) = open_existing_to_write(args, environment, platform)?;
                    work::declare(args.json, &ledger, location, id, label, environment)
                }
                work::Asked::Say(id, says) => {
                    let (location, ledger) = open_existing_to_write(args, environment, platform)?;
                    work::say(args.json, &ledger, location, id, says, environment)
                }
                work::Asked::Export {
                    definition,
                    template,
                    repository,
                    github,
                } => work::export(
                    args,
                    environment,
                    platform,
                    out,
                    &work::ExportAsked {
                        definition: definition.as_deref(),
                        template: template.as_deref(),
                        repository: repository.as_deref(),
                        github: github.as_deref(),
                    },
                ),
                work::Asked::Place(asked) => {
                    let (location, ledger) = open_existing_to_write(args, environment, platform)?;
                    work::place(args.json, &ledger, location, asked)
                }
                work::Asked::PlaceStdin {
                    writer,
                    batch,
                    repository,
                } => {
                    // Every line is read and checked for its form before the
                    // ledger is opened.
                    let lines = work::read_lines(input)?;
                    let (_, ledger) = open_existing_to_write(args, environment, platform)?;
                    work::place_lines(
                        &ledger,
                        tokenprobe::app::work::PlaceAsked {
                            lines,
                            writer,
                            batch,
                            made_in: work::session_of(environment),
                        },
                        &repository,
                    )
                }
            }
        }
        Command::Classes {
            rules,
            template,
            print,
            session,
            prices,
            sorted,
        } => classes::run(
            args,
            environment,
            platform,
            out,
            &classes::Asked {
                rules: rules.as_deref(),
                template: template.as_deref(),
                print: *print,
                session: session.as_deref(),
                prices: prices.as_deref(),
                sorted: *sorted,
            },
        ),
        Command::Correct { says } => {
            // The words are checked before the ledger is opened, so that a hash
            // or an id that is wrong touches no ledger.
            let proposal = correct::proposal_of(says)?;
            let (location, ledger) = open_existing_to_write(args, environment, platform)?;
            correct::run(args.json, &ledger, location, proposal)
        }
        Command::Export {
            format,
            session,
            prices,
        } => {
            let session = parse_session(session.as_deref())?;
            // The table is read before the ledger is opened and before a line is
            // written, so a table that is wrong leaves the output empty.
            let given = files::read(&Wanted {
                prices: prices.as_deref(),
                ..Wanted::default()
            })?;
            let (location, ledger) = open_existing(args, environment, platform)?;
            let pricing = given.pricing();
            // `--json` changes nothing: an export is always JSON.
            match format {
                ExportFormat::Json => {
                    export::run(out, &ledger, location.from, session.as_ref(), &pricing)
                }
                ExportFormat::OtelGenai => {
                    export::run_otel_genai(out, &ledger, session.as_ref(), &pricing)
                }
            }
        }
    }
}

/// The session id given to `--session`, found valid before the ledger is
/// touched.
fn parse_session(session: Option<&str>) -> Result<Option<SessionId>, CliError> {
    session
        .map(SessionId::try_from)
        .transpose()
        .map_err(CliError::Session)
}

/// The calls of one session, or of all.
fn scope(session: Option<&SessionId>) -> Scope {
    match session {
        None => Scope::All,
        Some(id) => Scope::Session(id.clone()),
    }
}

/// Where the ledger is and the ledger itself, for a command that only reads: it
/// is opened to read, which lays out nothing, and a directory that is not a
/// ledger is refused and left as it was (ADR-85).
fn open_existing(
    args: &Args,
    environment: &Environment,
    platform: Platform,
) -> Result<(Location, Ledger), CliError> {
    let location = resolve(args.ledger.as_deref(), environment, platform)?;
    let ledger = open_reading_ledger(&location)?;
    Ok((location, ledger))
}

/// Where the ledger is and the ledger itself, for a command that writes to a
/// ledger that is there (`correct`, `label`): the directory is first opened to
/// read, so that one that is not a ledger is refused and nothing is made in it,
/// and only then opened to write.
fn open_existing_to_write(
    args: &Args,
    environment: &Environment,
    platform: Platform,
) -> Result<(Location, Ledger), CliError> {
    let location = resolve(args.ledger.as_deref(), environment, platform)?;
    open_reading_ledger(&location)?;
    let ledger = open_ledger(&location)?;
    Ok((location, ledger))
}

/// Whether a request of `mcp` reads the ledger or writes to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Access {
    /// To read, as `work status` does.
    Read,
    /// To write to a ledger that is there, as the marks of `work` do.
    Write,
}

/// How `mcp` opens the ledger for a request: the server opens it anew for
/// each, and a test gives one of its own.
pub(crate) trait Opener {
    /// Where the ledger is, and the ledger, opened for `access`.
    ///
    /// # Errors
    ///
    /// What opening it the way the commands do returns.
    fn open(&self, access: Access) -> Result<(Location, Ledger), CliError>;
}

/// The ledger the arguments and the environment name, opened as the `work`
/// commands open it.
struct LedgerOpener<'a> {
    args: &'a Args,
    environment: &'a Environment,
    platform: Platform,
}

impl Opener for LedgerOpener<'_> {
    fn open(&self, access: Access) -> Result<(Location, Ledger), CliError> {
        match access {
            Access::Read => open_existing(self.args, self.environment, self.platform),
            Access::Write => open_existing_to_write(self.args, self.environment, self.platform),
        }
    }
}

/// The ledger opened to write, which makes the directory, its layout and the
/// marker when they are missing: for `import`, `listen` and `hook`.
fn open_ledger(location: &Location) -> Result<Ledger, CliError> {
    open(&location.path).map_err(|source| CliError::Open {
        path: location.path.clone(),
        source,
    })
}

/// The ledger opened to read. A directory that is not a ledger, one that does
/// not exist included, is [`CliError::NotALedger`]; a ledger of a later version
/// of the format is refused as every open that fails is.
fn open_reading_ledger(location: &Location) -> Result<Ledger, CliError> {
    open_reading(&location.path).map_err(|source| match source {
        OpenError::Store(StoreError::NotALedger { .. }) => CliError::NotALedger {
            path: location.path.clone(),
        },
        source => CliError::Open {
            path: location.path.clone(),
            source,
        },
    })
}

/// What could not be counted beside the figures of a read: the records of
/// unreadable input the ledger holds, and the `damaged` files the read met.
fn unreadable<'a>(ledger: &Ledger, damaged: &'a Damaged) -> Result<Unreadable<'a>, CliError> {
    let records = ledger.unreadable_count().map_err(CliError::Unreadable)?;
    Ok(Unreadable { records, damaged })
}

fn import(ledger: &Ledger, location: Location, path: &Path) -> Result<ImportOutput, CliError> {
    let report = ledger
        .import_transcripts(path)
        .map_err(|source| CliError::Import {
            path: path.to_path_buf(),
            source,
        })?;
    let unreadable_records = ledger.unreadable_count().map_err(CliError::Unreadable)?;
    Ok(ImportOutput::new(location, &report, unreadable_records))
}

fn report(
    ledger: &Ledger,
    location: Location,
    session: Option<&SessionId>,
    pricing: &Pricing<'_>,
    by: ReportBy,
) -> Result<ReportOutput, CliError> {
    let read = ledger
        .read_calls(&scope(session))
        .map_err(CliError::Calls)?;
    let totals = Totals::of(read.calls(), pricing)?;
    let unreadable = unreadable(ledger, read.damaged())?;
    match by {
        ReportBy::Run => Ok(ReportOutput::new(location, session, &totals, unreadable)?),
        ReportBy::Prompt => {
            // The submissions of the whole ledger; `Prompts::of` narrows them to
            // the session of the range, and holds the calls its split sums.
            let (submissions, damaged_prompt_files) =
                ledger.read_submissions().map_err(CliError::Submissions)?;
            let prompts = Prompts::of(
                session,
                read.calls(),
                &submissions,
                damaged_prompt_files.count(),
            );
            let split = prompts.split(pricing)?;
            Ok(ReportOutput::by_prompt(
                location,
                session,
                &totals,
                unreadable,
                &prompts,
                &split,
                &damaged_prompt_files,
            )?)
        }
        ReportBy::Work => {
            // The stamps, the submissions, the records of runs and the marks of
            // the whole ledger: a call finds the stamp of the prompt its place
            // reaches in its own session, and `WorkPlaces` holds the calls its
            // split sums, each in the place the place facts say, as the lines
            // of `export` write it. A file that cannot be read costs what it
            // held, so the facts carry every file of those kinds that could not
            // be read, shown beside the counts.
            let facts = ledger.work_facts().map_err(CliError::WorkFacts)?;
            let declared = DeclaredWork::of(facts.marks(), facts.declarations());
            let places = WorkPlaces::of(read.calls(), facts.placed(), &declared, facts.marks());
            let split = places.split(pricing)?;
            let ties = places.split_ties(pricing)?;
            let section = WorkSection::of(&places, &split, &ties, &declared, facts.damaged())?;
            Ok(ReportOutput::by_work(
                location, session, &totals, unreadable, section,
            )?)
        }
    }
}

/// Whether estimates count in this run: made once from `--estimates`, and the
/// one place the flag becomes a policy. Without the flag only a record counts
/// (ADR-11).
fn policy_of(estimates: bool) -> EvidencePolicy {
    if estimates {
        EvidencePolicy::WithEstimates
    } else {
        EvidencePolicy::RecordsOnly
    }
}

/// The output as one JSON document, or as text, with a final line break.
fn render<T: Serialize>(
    json: bool,
    output: &T,
    text: impl FnOnce(&T) -> String,
) -> Result<String, CliError> {
    let mut rendered = if json {
        serde_json::to_string(output).map_err(CliError::Json)?
    } else {
        text(output)
    };
    rendered.push('\n');
    Ok(rendered)
}
