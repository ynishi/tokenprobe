//! `chart` and `account`: the charts of accounts of a ledger, listed, made,
//! copied, chosen, changed, exported and imported (REQ-41, REQ-42; ADR-147).
//!
//! ```text
//! chart_asked(ChartAction), account_asked(AccountAction) ─> Asked: Reading | Writing
//!   every name, id and file given is read here, before the ledger is opened
//! run(Asked)
//!   Charts            Ledger::charts, used_chart     ─> ChartsOutput
//!   Accounts, Account Ledger::chart                  ─> AccountsOutput, AccountOutput
//!   Export            Ledger::chart ─> chart_file::text_of   the file itself
//!   Log               Ledger::chart                  ─> ChartOutput
//!   Open | Derive     Ledger::{open_chart, derive_chart}, use_chart with --use ┐
//!   Use               Ledger::use_chart                                       ├─> ChartOutput
//!   Import            Ledger::import_chart                                    │
//!   Change            Ledger::change_chart (Keep, or Try with --dry-run)      ┘
//! ```
//!
//! What this module adds to the rules of [`super`]:
//!
//! - It decides nothing: whether a change is accepted, whose a chart is and
//!   which chart is used are the core's.
//! - A command that only reads, and a change that is only tried, open the ledger
//!   to read.
//! - What is read to be shown beside a change is read before the change is
//!   made, so that a change that was made is never told as one that failed.
//!
//! # Errors
//!
//! `ChartWord`, `ChartFile`, `ChartLines` and `ChartLinesFile` for what was
//! given, `ChartNamed` for a chart or an account that is not there, `Chart` for what the ledger could not do, `NotOwnChart` for a change
//! of a chart that belongs to another, and `ChartNotChosen` for a chart that was
//! made and could not be chosen: see [`super::error`].

use std::collections::BTreeSet;

use tokenprobe::app::charts::{self, AccountRef, AskedChange, Changing, ChartError, ChartRef};
use tokenprobe::domain::chart::{
    AccountDescription, AccountName, Chart, ChartName, ChartRefused, TagName,
};
use tokenprobe::domain::ids::{IdError, WriterName};
use tokenprobe::infra::chart_file::{self, account_ref, asked_of, chart_ref};
use tokenprobe::infra::ledger::Ledger;

use super::args::{AccountAction, Args, ChangeArgs, ChartAction};
use super::location::Location;
use super::output::{AccountOutput, AccountsOutput, ChartOutput, ChartVersions, ChartsOutput};
use super::{
    CliError, Environment, Finished, Platform, open_existing, open_existing_to_write, render,
};

/// What `chart` or `account` was asked, with every word given read.
pub(super) enum Asked {
    /// Something to show.
    Read(Reading),
    /// Something to write, or a change to try.
    Write(Writing),
}

/// What is shown.
pub(super) enum Reading {
    /// Every chart.
    Charts,
    /// The accounts of a chart; with `all`, those given no more too.
    Accounts { chart: Option<ChartRef>, all: bool },
    /// One account of a chart.
    Account {
        chart: Option<ChartRef>,
        account: AccountRef,
    },
    /// Every version of a chart.
    Log { chart: Option<ChartRef> },
    /// A chart as a file.
    Export { chart: Option<ChartRef> },
}

/// What is written.
pub(super) enum Writing {
    /// A chart read from a file.
    Import { chart: Box<Chart> },
    /// The choice of a chart.
    Use { chart: ChartRef, writer: WriterName },
    /// An empty chart.
    Open {
        name: ChartName,
        writer: WriterName,
        choose: bool,
    },
    /// A copy of a chart.
    Derive {
        name: ChartName,
        from: Option<ChartRef>,
        writer: WriterName,
        choose: bool,
    },
    /// Changes of a chart, one version of it, kept or only tried.
    Change {
        chart: Option<ChartRef>,
        changes: Vec<AskedChange>,
        writer: WriterName,
        changing: Changing,
    },
}

/// `text` as a value of the core, `what` naming it in the error.
fn word<T>(what: &'static str, text: &str) -> Result<T, CliError>
where
    T: for<'a> TryFrom<&'a str, Error = IdError>,
{
    T::try_from(text).map_err(|source| CliError::ChartWord { what, source })
}

fn chart_named(text: &str) -> Result<ChartRef, CliError> {
    chart_ref(text).map_err(|source| CliError::ChartWord {
        what: "the chart",
        source,
    })
}

fn chart_or_used(text: Option<&String>) -> Result<Option<ChartRef>, CliError> {
    text.map(|text| chart_named(text)).transpose()
}

fn account_named(text: &str) -> Result<AccountRef, CliError> {
    account_ref(text).map_err(|source| CliError::ChartWord {
        what: "the account",
        source,
    })
}

fn writer_of(text: &str) -> Result<WriterName, CliError> {
    word("the name given to --writer", text)
}

fn tags_of(given: &[String]) -> Result<BTreeSet<TagName>, CliError> {
    given.iter().map(|text| word("the tag", text)).collect()
}

/// What `chart` was asked.
pub(super) fn chart_asked(action: &ChartAction) -> Result<Asked, CliError> {
    let reading = |chart: &Option<String>| chart_or_used(chart.as_ref());
    Ok(match action {
        ChartAction::List => Asked::Read(Reading::Charts),
        ChartAction::Log { chart } => Asked::Read(Reading::Log {
            chart: reading(chart)?,
        }),
        ChartAction::Export { chart } => Asked::Read(Reading::Export {
            chart: reading(chart)?,
        }),
        ChartAction::Import { file } => Asked::Write(Writing::Import {
            chart: Box::new(chart_file::read(file)?),
        }),
        ChartAction::Use { chart, writer } => Asked::Write(Writing::Use {
            chart: chart_named(chart)?,
            writer: writer_of(writer)?,
        }),
        ChartAction::New {
            name,
            writer,
            choose,
        } => Asked::Write(Writing::Open {
            name: word("the name of the chart", name)?,
            writer: writer_of(writer)?,
            choose: *choose,
        }),
        ChartAction::Derive {
            name,
            from,
            writer,
            choose,
        } => Asked::Write(Writing::Derive {
            name: word("the name of the chart", name)?,
            from: reading(from)?,
            writer: writer_of(writer)?,
            choose: *choose,
        }),
        ChartAction::Apply { file, change } => {
            let text =
                std::fs::read_to_string(file).map_err(|source| CliError::ChartLinesFile {
                    path: file.clone(),
                    source,
                })?;
            let changes = asked_of(&text).map_err(|source| CliError::ChartLines {
                path: file.clone(),
                source,
            })?;
            changing(change, changes)?
        }
    })
}

/// What `account` was asked.
pub(super) fn account_asked(action: &AccountAction) -> Result<Asked, CliError> {
    let description = |text: &str| word::<AccountDescription>("the description", text);
    let name_of = |text: &str| word::<AccountName>("the name of the account", text);
    let (asked, change) = match action {
        AccountAction::List { chart, all } => {
            return Ok(Asked::Read(Reading::Accounts {
                chart: chart_or_used(chart.as_ref())?,
                all: *all,
            }));
        }
        AccountAction::Show { account, chart } => {
            return Ok(Asked::Read(Reading::Account {
                chart: chart_or_used(chart.as_ref())?,
                account: account_named(account)?,
            }));
        }
        AccountAction::Add {
            name,
            description: said,
            under,
            tags,
            change,
        } => (
            AskedChange::Add {
                name: name_of(name)?,
                description: said.as_deref().map(description).transpose()?,
                parent: under.as_deref().map(account_named).transpose()?,
                tags: tags_of(tags)?,
            },
            change,
        ),
        AccountAction::Rename {
            account,
            name,
            change,
        } => (
            AskedChange::Rename {
                account: account_named(account)?,
                name: name_of(name)?,
            },
            change,
        ),
        // The parser gives one of a description and --clear, and one of --under
        // and --top.
        AccountAction::Describe {
            account,
            description: said,
            clear: _,
            change,
        } => (
            AskedChange::Describe {
                account: account_named(account)?,
                description: said.as_deref().map(description).transpose()?,
            },
            change,
        ),
        AccountAction::Move {
            account,
            under,
            top: _,
            change,
        } => (
            AskedChange::Move {
                account: account_named(account)?,
                parent: under.as_deref().map(account_named).transpose()?,
            },
            change,
        ),
        AccountAction::Tag {
            account,
            add,
            remove,
            change,
        } => (
            AskedChange::Tag {
                account: account_named(account)?,
                add: tags_of(add)?,
                remove: tags_of(remove)?,
            },
            change,
        ),
        AccountAction::Merge { from, into, change } => (
            AskedChange::Merge {
                from: account_named(from)?,
                into: account_named(into)?,
            },
            change,
        ),
        AccountAction::Retire { account, change } => (
            AskedChange::Retire {
                account: account_named(account)?,
            },
            change,
        ),
        AccountAction::Restore { account, change } => (
            AskedChange::Restore {
                account: account_named(account)?,
            },
            change,
        ),
    };
    changing(change, vec![asked])
}

fn changing(change: &ChangeArgs, changes: Vec<AskedChange>) -> Result<Asked, CliError> {
    Ok(Asked::Write(Writing::Change {
        chart: chart_or_used(change.chart.as_ref())?,
        changes,
        writer: writer_of(&change.writer)?,
        changing: if change.dry_run {
            Changing::Try
        } else {
            Changing::Keep
        },
    }))
}

/// Does what `asked` says and writes what came of it.
pub(super) fn run(
    args: &Args,
    environment: &Environment,
    platform: Platform,
    asked: Asked,
) -> Result<Finished, CliError> {
    let text = match asked {
        Asked::Read(asked) => {
            let (location, ledger) = open_existing(args, environment, platform)?;
            show(args.json, &ledger, location, asked)?
        }
        Asked::Write(asked) => {
            // A change that is only tried writes nothing.
            let (location, ledger) = if matches!(
                asked,
                Writing::Change {
                    changing: Changing::Try,
                    ..
                }
            ) {
                open_existing(args, environment, platform)?
            } else {
                open_existing_to_write(args, environment, platform)?
            };
            let output = write(&ledger, location, asked)?;
            render(args.json, &output, ChartOutput::text)?
        }
    };
    Ok(Finished::done(text))
}

/// The text of what `asked` shows.
fn show(
    json: bool,
    ledger: &Ledger,
    location: Location,
    asked: Reading,
) -> Result<String, CliError> {
    match asked {
        Reading::Charts => {
            let charts = ledger.charts().map_err(unread)?;
            let used = ledger.used_chart().map_err(unread)?;
            let output = ChartsOutput::new(location, &charts, used);
            render(json, &output, ChartsOutput::text)
        }
        Reading::Accounts { chart, all } => {
            let chart = ledger.chart(chart.as_ref()).map_err(unread)?;
            let output = AccountsOutput::new(location, &chart, all);
            render(json, &output, AccountsOutput::text)
        }
        Reading::Account { chart, account } => {
            let chart = ledger.chart(chart.as_ref()).map_err(unread)?;
            let account = charts::account(&chart, account).map_err(unread)?;
            let output = AccountOutput::new(location, &chart, account);
            render(json, &output, AccountOutput::text)
        }
        Reading::Log { chart } => {
            let chart = ledger.chart(chart.as_ref()).map_err(unread)?;
            let used = ledger.used_chart().map_err(unread)? == chart.id();
            let output = ChartOutput::new(location, &chart, used, ChartVersions::Held);
            render(json, &output, ChartOutput::text)
        }
        // The file, whatever --json says.
        Reading::Export { chart } => {
            let chart = ledger.chart(chart.as_ref()).map_err(unread)?;
            chart_file::text_of(&chart).map_err(CliError::Json)
        }
    }
}

/// Does what `asked` says, or tries it.
fn write(ledger: &Ledger, location: Location, asked: Writing) -> Result<ChartOutput, CliError> {
    let used = ledger.used_chart().map_err(unread)?;
    let (chart, versions, chosen) = match asked {
        Writing::Import { chart } => {
            let imported = ledger
                .import_chart(*chart)
                .map_err(|source| CliError::Chart {
                    what: "the chart is not taken in whole",
                    source,
                })?;
            (
                imported.chart,
                ChartVersions::Written(imported.written),
                false,
            )
        }
        Writing::Use { chart, writer } => {
            let chart = ledger.chart(Some(&chart)).map_err(unread)?;
            ledger
                .use_chart(&chart, writer)
                .map_err(|source| CliError::Chart {
                    what: "the chart is not chosen",
                    source,
                })?;
            (chart, ChartVersions::Written(0), true)
        }
        Writing::Open {
            name,
            writer,
            choose,
        } => {
            let chart = ledger.open_chart(name, writer.clone()).map_err(not_made)?;
            choose_made(ledger, &chart, writer, choose)?;
            (chart, ChartVersions::Written(1), choose)
        }
        Writing::Derive {
            name,
            from,
            writer,
            choose,
        } => {
            let source = ledger.chart(from.as_ref()).map_err(unread)?;
            let chart = ledger
                .derive_chart(&source, name, writer.clone())
                .map_err(not_made)?;
            choose_made(ledger, &chart, writer, choose)?;
            (chart, ChartVersions::Written(1), choose)
        }
        Writing::Change {
            chart,
            changes,
            writer,
            changing,
        } => {
            let chart = ledger.chart(chart.as_ref()).map_err(unread)?;
            let changed = ledger
                .change_chart(&chart, changes, writer, changing)
                .map_err(|source| not_changed(&chart, used == chart.id(), source))?;
            let versions = match changing {
                Changing::Keep => ChartVersions::Written(1),
                Changing::Try => ChartVersions::Tried(1),
            };
            (changed, versions, false)
        }
    };
    let used = chosen || used == chart.id();
    Ok(ChartOutput::new(location, &chart, used, versions))
}

/// Chooses a chart that was just made, when that was asked.
fn choose_made(
    ledger: &Ledger,
    chart: &Chart,
    writer: WriterName,
    choose: bool,
) -> Result<(), CliError> {
    if !choose {
        return Ok(());
    }
    ledger
        .use_chart(chart, writer)
        .map_err(|source| CliError::ChartNotChosen {
            chart: chart.id(),
            source,
        })
}

/// A chart or an account that is not there is told by itself; anything else is
/// a ledger that cannot be read.
fn unread(source: ChartError) -> CliError {
    match source {
        ChartError::NoChart(_)
        | ChartError::NoChartNamed(_)
        | ChartError::SeveralCharts(_)
        | ChartError::NoAccountNamed(_)
        | ChartError::Refused(_) => CliError::ChartNamed(source),
        source => CliError::Chart {
            what: "the ledger's charts cannot be read",
            source,
        },
    }
}

fn not_made(source: ChartError) -> CliError {
    CliError::Chart {
        what: "the chart is not made",
        source,
    }
}

/// A change `chart` did not take. For a chart of another, the commands that copy
/// it are told.
fn not_changed(chart: &Chart, used: bool, source: ChartError) -> CliError {
    match source {
        ChartError::Refused(ChartRefused::NotOwner) => CliError::NotOwnChart {
            name: chart.opening().name.as_str().to_owned(),
            chart: chart.id(),
            used,
        },
        source => CliError::Chart {
            what: "the chart is not changed",
            source,
        },
    }
}
