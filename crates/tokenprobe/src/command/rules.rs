//! `rules`: what gives an account where no label does. A rule names it by its name in the chart in
//! use.

use std::io::{self, Write};
use std::path::{Path, PathBuf};

use clap::{Args, Subcommand};
use serde::{Deserialize, Serialize};
use tokenprobe_core::app;
use tokenprobe_core::domain::chart::Chart;
use tokenprobe_core::domain::reading::Reading;
use tokenprobe_core::domain::rules::{Rule, Wanted, When};
use tokenprobe_core::domain::words::{AgentName, ChartId, Model, Purpose, RuleName, Writer};

use crate::Outcome;
use crate::system::{self, NewIds, SystemClock, tried};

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

impl RulesArgs {
    /// Whether it does nothing but write out.
    pub fn only_writes_out(&self) -> bool {
        match self.action {
            Action::List => true,
            Action::Set { .. } => false,
        }
    }
}

/// The type the events give every agent a user defined.
const NO_TYPE: &str = "custom";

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

pub fn run(ledger: &Path, args: RulesArgs) -> Outcome<()> {
    let store = system::store(ledger);
    match args.action {
        Action::List => {
            let (ruling, reading) = app::rules::in_force(&store.charts(), &store.rules())?;
            let chart = ruling.placed().chart();
            let written: Vec<Written> = ruling
                .in_force()
                .iter()
                .map(|one| written(&one.rule, chart, &reading))
                .collect::<Outcome<_>>()?;
            writeln!(io::stdout(), "{}", serde_json::to_string_pretty(&written)?)?;
        }
        Action::Set { file } => {
            let failed = |why: String| format!("{}: {why}", file.display());
            let text = std::fs::read_to_string(&file).map_err(|error| failed(error.to_string()))?;
            let written: Vec<Written> =
                serde_json::from_str(&text).map_err(|error| failed(error.to_string()))?;
            let chart = app::reading::used(&store.charts())?;
            let rules = written.into_iter().map(|written| wanted(written, &chart));
            let rules = rules.collect::<Outcome<Vec<Wanted>>>()?;
            let clock = SystemClock::started()?;
            let by = Writer::new(&args.by)?;
            tried(|| {
                app::rules::put(
                    rules.clone(),
                    by.clone(),
                    &clock,
                    &store.charts(),
                    &mut NewIds,
                    &mut store.rules(),
                )
            })?;
        }
    }
    Ok(())
}

fn wanted(written: Written, chart: &Chart) -> Outcome<Wanted> {
    let refused = |why: String| format!("the rule {}: {why}", written.name);
    if written.agent.as_deref() == Some(NO_TYPE) {
        let why = format!(
            "`{NO_TYPE}` is what the events say of every agent of a user's own, not the name of a type"
        );
        return Err(refused(why).into());
    }
    let when = When::new(
        written.model.as_deref().map(Model::new).transpose()?,
        written.agent.as_deref().map(AgentName::new).transpose()?,
        written.purpose.as_deref().map(Purpose::new).transpose()?,
    );
    Ok(Wanted {
        name: RuleName::new(&written.name)?,
        when: when.map_err(|error| refused(error.to_string()))?,
        account: chart.account_named(&written.account)?,
    })
}

/// The rule with its account as the chart in use reads it. One whose account is given no more is
/// in force all the same, and is written with it.
fn written(rule: &Rule, placed: ChartId, reading: &Reading) -> Outcome<Written> {
    let chart = reading.used();
    let account = reading.read(placed, rule.account());
    let account = account.and_then(|id| chart.accounts().account(id));
    let account = account.ok_or_else(|| {
        let (rule, chart) = (rule.name(), chart.name());
        format!("the rule {rule} gives an account the chart {chart} has none for")
    })?;
    let when = rule.when();
    Ok(Written {
        name: rule.name().to_string(),
        model: when.model().map(|model| model.to_string()),
        agent: when.agent().map(|agent| agent.to_string()),
        purpose: when.purpose().map(|purpose| purpose.to_string()),
        account: account.name().to_string(),
    })
}
