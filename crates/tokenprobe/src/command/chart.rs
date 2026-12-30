//! `chart`: the charts of accounts.

use std::io::{self, Write};
use std::path::{Path, PathBuf};

use clap::{Args, Subcommand};
use tokenprobe_core::app;
use tokenprobe_core::app::chart::Asked;
use tokenprobe_core::domain::chart::{Account, Change, Chart, Owner, State};
use tokenprobe_core::domain::words::{
    AccountId, AccountName, ChartId, ChartName, Description, Writer,
};
use tokenprobe_core::ports::Ids;
use uuid::Uuid;

use super::label::tags;
use super::spaced;
use crate::Outcome;
use crate::system::{self, NewIds, SystemClock, tried};

#[derive(Args)]
pub struct ChartArgs {
    /// Who makes the change; a version of a chart names it.
    #[arg(long, value_name = "WRITER", default_value = "owner", global = true)]
    by: String,
    #[command(subcommand)]
    action: Action,
}

/// What is said of an account is of the chart in use, by the name of the account.
#[derive(Subcommand)]
enum Action {
    /// The charts of the ledger, the one in use marked.
    All,
    /// Every account of the chart in use.
    List,
    /// Make a chart with no account, and use it.
    New { name: String },
    /// Make a copy of the chart in use to change, and use it. Labels given before are read
    /// through it.
    Copy { name: String },
    /// Label with this chart from now on: its name, or its id.
    Use { chart: String },
    /// Give the chart in use another name. A ledger that took it in has the new one once it takes
    /// it in again.
    Name { name: String },
    /// Write the chart in use, with its versions, as a file for another ledger.
    Export,
    /// Take in a chart another ledger wrote. `use` it to label with it.
    Import { file: PathBuf },
    #[command(flatten)]
    Account(OfAccount),
}

impl ChartArgs {
    /// Whether it does nothing but write out.
    pub fn only_writes_out(&self) -> bool {
        match self.action {
            Action::All | Action::List | Action::Export => true,
            Action::New { .. }
            | Action::Copy { .. }
            | Action::Use { .. }
            | Action::Name { .. }
            | Action::Import { .. }
            | Action::Account(_) => false,
        }
    }
}

/// What changes the accounts of the chart in use.
#[derive(Subcommand)]
enum OfAccount {
    /// Add an account.
    Add {
        name: String,
        #[arg(long, value_name = "ACCOUNT")]
        under: Option<String>,
        #[arg(long = "tag", value_name = "TAG")]
        tags: Vec<String>,
        /// What belongs to it; an agent that labels its work reads this.
        #[arg(long, value_name = "TEXT")]
        description: Option<String>,
    },
    /// Say what belongs to an account; without a text, take that back.
    Describe {
        account: String,
        description: Option<String>,
    },
    /// Give an account another name; labels stay with it.
    Rename { account: String, name: String },
    /// Put an account under another, or at the top.
    Move {
        account: String,
        #[arg(long, value_name = "ACCOUNT")]
        under: Option<String>,
    },
    /// Say all the tags of an account. The rows labelled with it from now on have them; those
    /// labelled before keep the ones it had.
    Tags { account: String, tags: Vec<String> },
    /// Give an account no more.
    Retire { account: String },
    /// Give a retired account again.
    Restore { account: String },
    /// Read the labels of an account as another.
    Merge { from: String, into: String },
}

pub fn run(ledger: &Path, args: ChartArgs) -> Outcome<()> {
    let store = system::store(ledger);
    let used = || app::reading::used(&store.charts());
    let asked = match args.action {
        Action::All => {
            let (charts, used) = app::chart::all(&store.charts())?;
            return shown(charts.iter().map(|chart| line_of(chart, used)));
        }
        Action::List => {
            let chart = used()?;
            let accounts = chart.accounts().accounts();
            let mut lines: Vec<String> = accounts
                .map(|(id, account)| account_line(&chart, id, account))
                .collect();
            lines.sort();
            return shown(lines.into_iter());
        }
        Action::Export => {
            let text = tokenprobe_store::file_of(&used()?.carried())?;
            return shown(std::iter::once(text));
        }
        Action::New { name } => Asked::Open(ChartName::new(&name)?),
        Action::Copy { name } => Asked::Copy(ChartName::new(&name)?),
        Action::Name { name } => Asked::Rename(ChartName::new(&name)?),
        Action::Use { chart } => {
            let (charts, _) = app::chart::all(&store.charts())?;
            Asked::Use(chosen(&charts, &chart)?)
        }
        Action::Import { file } => {
            let failed = |why: String| format!("{}: {why}", file.display());
            let text = std::fs::read_to_string(&file).map_err(|error| failed(error.to_string()))?;
            let carried = tokenprobe_store::of_file(&text);
            Asked::Take(carried.map_err(|error| failed(error.to_string()))?)
        }
        Action::Account(action) => Asked::Change(vec![change(&used()?, action)?]),
    };
    let clock = SystemClock::started()?;
    let by = Writer::new(&args.by)?;
    tried(|| {
        let (asked, by) = (again(&asked), by.clone());
        app::chart::change(asked, by, &clock, &mut store.charts(), &mut NewIds)
    })?;
    Ok(())
}

/// What is asked, to ask it once more.
fn again(asked: &Asked) -> Asked {
    match asked {
        Asked::Open(name) => Asked::Open(name.clone()),
        Asked::Copy(name) => Asked::Copy(name.clone()),
        Asked::Use(id) => Asked::Use(*id),
        Asked::Rename(name) => Asked::Rename(name.clone()),
        Asked::Change(changes) => Asked::Change(changes.clone()),
        Asked::Take(carried) => Asked::Take(carried.clone()),
    }
}

fn shown(lines: impl Iterator<Item = String>) -> Outcome<()> {
    let mut out = io::stdout().lock();
    for line in lines {
        writeln!(out, "{line}")?;
    }
    Ok(())
}

fn line_of(chart: &Chart, used: ChartId) -> String {
    let owner = match chart.owner() {
        Owner::Provided => "provided",
        Owner::Here => "of this ledger",
        Owner::Elsewhere => "of another ledger",
    };
    let used = if chart.id() == used { "  (in use)" } else { "" };
    let id = Uuid::from_u128(chart.id().number());
    format!("{}  {id}  {owner}{used}", chart.name())
}

fn account_line(chart: &Chart, id: AccountId, account: &Account) -> String {
    let accounts = chart.accounts();
    let path: Vec<&str> = accounts.path(id).iter().map(|name| name.as_str()).collect();
    let state = match account.state() {
        State::Active => String::new(),
        State::Retired => "(retired)".to_string(),
        State::MergedInto(into) => {
            let into = accounts.account(into).map(|into| into.name().as_str());
            format!("(merged into {})", into.unwrap_or("?"))
        }
    };
    let what = account.description().map(|text| text.to_string());
    let parts = [
        path.join(" > "),
        spaced(account.tags().iter()),
        what.unwrap_or_default(),
        state,
    ];
    let said: Vec<String> = parts.into_iter().filter(|part| !part.is_empty()).collect();
    said.join("  ")
}

/// The chart of this id, or the only one of this name.
fn chosen(charts: &[Chart], text: &str) -> Outcome<ChartId> {
    let id = Uuid::parse_str(text).ok().map(|id| id.as_u128());
    let is = |chart: &&Chart| Some(chart.id().number()) == id || chart.name().as_str() == text;
    let mut found = charts.iter().filter(is);
    match (found.next(), found.next()) {
        (Some(chart), None) => Ok(chart.id()),
        (None, _) => Err(format!("the ledger has no chart {text}; `chart all` lists them").into()),
        (Some(_), Some(_)) => {
            Err(format!("several charts are named {text}; `chart all` lists their ids").into())
        }
    }
}

fn change(chart: &Chart, action: OfAccount) -> Outcome<Change> {
    let account = |name: &str| chart.account_named(name);
    let under = |name: Option<String>| name.map(|name| account(&name)).transpose();
    let described = |text: Option<String>| text.map(|text| Description::new(&text)).transpose();
    Ok(match action {
        OfAccount::Add {
            name,
            under: parent,
            tags: texts,
            description,
        } => Change::Add {
            account: AccountId::of(NewIds.next()),
            name: AccountName::new(&name)?,
            parent: under(parent)?,
            tags: tags(&texts)?,
            description: described(description)?,
            origin: None,
        },
        OfAccount::Describe {
            account: name,
            description,
        } => Change::Describe {
            account: account(&name)?,
            description: described(description)?,
        },
        OfAccount::Rename {
            account: name,
            name: next,
        } => Change::Rename {
            account: account(&name)?,
            name: AccountName::new(&next)?,
        },
        OfAccount::Move {
            account: name,
            under: parent,
        } => Change::Move {
            account: account(&name)?,
            parent: under(parent)?,
        },
        OfAccount::Tags {
            account: name,
            tags: texts,
        } => Change::SetTags {
            account: account(&name)?,
            tags: tags(&texts)?,
        },
        OfAccount::Retire { account: name } => Change::Retire(account(&name)?),
        OfAccount::Restore { account: name } => Change::Restore(account(&name)?),
        OfAccount::Merge { from, into } => Change::Merge {
            from: account(&from)?,
            into: account(&into)?,
        },
    })
}
