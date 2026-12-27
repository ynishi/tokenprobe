//! The commands of the rules, which name an account by its name in the chart in use.

use std::io::{self, Write};
use std::path::PathBuf;

use clap::{Args, Subcommand};
use serde::{Deserialize, Serialize};
use tokenprobe_core::app;
use tokenprobe_core::domain::book::Book;
use tokenprobe_core::domain::chart::Chart;
use tokenprobe_core::domain::rules::{Rule, When};
use tokenprobe_core::domain::words::{AgentName, Model, Purpose, RuleName, Writer};

use crate::Outcome;
use crate::labelling::named;
use crate::ledger::LedgerFile;
use crate::system::{NewIds, StartedAt, tried};

#[derive(Args)]
pub struct RulesArgs {
    /// Who puts them in place; the rows they label name it.
    #[arg(long, value_name = "WRITER", default_value = "owner", global = true)]
    by: String,
    #[command(subcommand)]
    action: Action,
}

#[derive(Subcommand)]
enum Action {
    /// Write the rules in force, in the form `set` reads.
    List,
    /// Put the rules of a JSON file in place of those before:
    /// `[{"name": "..", "model": "..", "agent": "..", "purpose": "..", "account": ".."}]`.
    /// The first that holds gives the account; what a rule leaves out it does not ask.
    Set { file: PathBuf },
}

/// A rule as the user writes it.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Written {
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    purpose: Option<String>,
    account: String,
}

pub fn run(ledger: &LedgerFile, args: RulesArgs) -> Outcome<()> {
    let (book, _) = app::book(ledger)?;
    match args.action {
        Action::List => {
            let asked = book.rules().rules.iter().filter(|rule| book.enforces(rule));
            let written: Vec<Written> = asked
                .map(|rule| written(rule, &book))
                .collect::<Outcome<_>>()?;
            writeln!(io::stdout(), "{}", serde_json::to_string_pretty(&written)?)?;
            Ok(())
        }
        Action::Set { file } => {
            let failed = |why: String| format!("{}: {why}", file.display());
            let text = std::fs::read_to_string(&file).map_err(|error| failed(error.to_string()))?;
            let written: Vec<Written> =
                serde_json::from_str(&text).map_err(|error| failed(error.to_string()))?;
            let chart = book.charts().used();
            let rules = written.into_iter().map(|written| rule(written, chart));
            let rules = rules.collect::<Outcome<Vec<Rule>>>()?;
            let clock = StartedAt::read().ok_or("the clock of this machine cannot be read")?;
            let by = Writer::new(&args.by)?;
            tried(|| {
                app::rules(
                    chart.id(),
                    rules.clone(),
                    by.clone(),
                    &clock,
                    &mut NewIds,
                    ledger,
                    &mut ledger.clone(),
                )
            })?;
            Ok(())
        }
    }
}

fn rule(written: Written, chart: &Chart) -> Outcome<Rule> {
    Ok(Rule {
        name: RuleName::new(&written.name)?,
        when: When {
            model: written.model.as_deref().map(Model::new).transpose()?,
            agent: written.agent.as_deref().map(AgentName::new).transpose()?,
            purpose: written.purpose.as_deref().map(Purpose::new).transpose()?,
        },
        account: named(chart, &written.account)?,
    })
}

fn written(rule: &Rule, book: &Book) -> Outcome<Written> {
    let charts = book.charts();
    let account = charts.read(book.rules().chart, rule.account);
    let account = account.and_then(|id| charts.used().accounts().account(id));
    let account = account.ok_or_else(|| {
        let (rule, chart) = (&rule.name, charts.used().name());
        format!("the rule {rule} gives an account the chart {chart} has none for")
    })?;
    Ok(Written {
        name: rule.name.to_string(),
        model: rule.when.model.as_ref().map(|model| model.to_string()),
        agent: rule.when.agent.as_ref().map(|agent| agent.to_string()),
        purpose: rule
            .when
            .purpose
            .as_ref()
            .map(|purpose| purpose.to_string()),
        account: account.name().to_string(),
    })
}
