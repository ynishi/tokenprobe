//! Labels as they are asked for by name, from the command line or by an agent, given to the ledger.

use std::collections::BTreeSet;
use std::error::Error;

use tokenprobe_core::app::{self, Giving, Labelled, Unseen};
use tokenprobe_core::domain::chart::{AccountAt, Chart, Charts};
use tokenprobe_core::domain::label::{Says, Strength, Subject};
use tokenprobe_core::domain::rules::Rules;
use tokenprobe_core::domain::tag::Tag;
use tokenprobe_core::domain::tree::Account;
use tokenprobe_core::domain::words::{AccountId, Writer};

use crate::facts::is_never_recorded;
use crate::ledger::LedgerFile;
use crate::system::{NewIds, StartedAt, tried};

/// What to say of the subjects.
#[derive(Default)]
pub struct Asked {
    /// The account, by its name.
    pub account: Option<String>,
    /// Take back the account.
    pub no_account: bool,
    /// The tags to give.
    pub tags: Vec<String>,
    /// The tags to take back.
    pub no_tags: Vec<String>,
}

/// Gives all of what is asked to every subject, or none of it.
pub fn give(
    ledger: &LedgerFile,
    subjects: &[Subject],
    asked: &Asked,
    by: &Writer,
    strength: Strength,
    unseen: Unseen,
) -> Result<Labelled, Box<dyn Error>> {
    let mut says = Vec::new();
    if let Some(name) = &asked.account {
        let (book, _) = app::book(ledger)?;
        says.push(Says::Account(given_now(book.charts().used(), name)?));
    }
    if asked.no_account {
        says.push(Says::NoAccount);
    }
    says.extend(tags(&asked.tags)?.into_iter().map(Says::Tag));
    says.extend(tags(&asked.no_tags)?.into_iter().map(Says::NoTag));
    if subjects.is_empty() || says.is_empty() {
        return Err("nothing to label, or nothing to label it with".into());
    }
    let batch: Vec<(Subject, Says)> = subjects
        .iter()
        .flat_map(|subject| says.iter().map(|says| (subject.clone(), says.clone())))
        .collect();
    let clock = StartedAt::read().ok_or("the clock of this machine cannot be read")?;
    let giving = Giving {
        by: by.clone(),
        strength,
        unseen,
    };
    let given = tried(|| {
        app::label(
            batch.clone(),
            giving.clone(),
            &clock,
            &mut NewIds,
            ledger,
            &mut ledger.clone(),
        )
    });
    Ok(given?)
}

/// The account of this name, as a label given now names it.
fn given_now(chart: &Chart, name: &str) -> Result<AccountAt, Box<dyn Error>> {
    let at = chart.named_now(named(chart, name)?);
    at.ok_or_else(|| format!("the chart {} has no version yet", chart.name()).into())
}

/// The account of this name.
pub fn named(chart: &Chart, name: &str) -> Result<AccountId, Box<dyn Error>> {
    chart.accounts().named(name).ok_or_else(|| {
        let known: Vec<&str> = active(chart)
            .map(|account| account.name().as_str())
            .collect();
        let (chart, known) = (chart.name(), known.join(", "));
        format!("the chart {chart} has no account named {name}; it has: {known}").into()
    })
}

/// The accounts that can be given.
pub fn active(chart: &Chart) -> impl Iterator<Item = &Account> {
    let accounts = chart.accounts().accounts().map(|(_, account)| account);
    accounts.filter(|account| account.can_be_given())
}

/// The accounts an agent is offered to label its work with, of the chart in use: those that can be
/// given and have none under them that can, without those `rules` give the calls the client makes
/// around the work. All that can be given when that leaves none. A label takes any that can be
/// given, offered or not.
pub fn offered<'a>(charts: &'a Charts, rules: &Rules) -> Vec<&'a Account> {
    let chart = charts.used();
    let parents: BTreeSet<AccountId> = active(chart).filter_map(Account::parent).collect();
    let around: BTreeSet<AccountId> = rules
        .rules
        .iter()
        .filter(|rule| rule.when.purpose().is_some_and(is_never_recorded))
        .filter_map(|rule| charts.read(rules.chart, rule.account))
        .collect();
    let offered: Vec<&Account> = chart
        .accounts()
        .accounts()
        .filter(|(id, account)| {
            account.can_be_given() && !parents.contains(id) && !around.contains(id)
        })
        .map(|(_, account)| account)
        .collect();
    if offered.is_empty() {
        active(chart).collect()
    } else {
        offered
    }
}

/// An account as an agent reads it: its name, and what belongs to it.
pub fn said(account: &Account) -> String {
    match account.description() {
        Some(what) => format!("{} ({what})", account.name()),
        None => account.name().to_string(),
    }
}

/// The texts as tags.
pub fn tags(texts: &[String]) -> Result<BTreeSet<Tag>, Box<dyn Error>> {
    let tags: Result<_, _> = texts.iter().map(|text| Tag::new(text)).collect();
    Ok(tags?)
}
