//! `prices`: the prices the lines of cost are worked out from, in a file as a user writes them.

use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::adapters::claude_code::time::{parse_time, time_text};
use crate::store::Store;
use clap::{Args, Subcommand};
use serde::{Deserialize, Serialize};
use tokenprobe_core::app;
use tokenprobe_core::domain::price::{Price, PriceTable, Priced, Rates, Sound};
use tokenprobe_core::domain::words::{Basis, LineId, Model, Moment, Writer};
use tokenprobe_core::ports::Clock;

use crate::Outcome;
use crate::system::{self, SystemClock};
use crate::view::rows::by_line;

#[derive(Args)]
pub struct PricesArgs {
    #[command(subcommand)]
    action: Action,
}

#[derive(Subcommand)]
enum Action {
    /// Write the lines that have a table, each with where its prices are from.
    List,
    /// Write the prices of a line in the form `set` reads. `list` is the one of the public list
    /// prices tokenprobe provides.
    Show { line: String },
    /// Register the prices of a JSON file as a line of cost of their own, in place of those the
    /// line had: `{"basis": "..", "prices": [{"model": "..", "from": "..",
    /// "until": "..", "input": "..", "output": "..", "cache_read": "..",
    /// "cache_write_five_minutes": "..", "cache_write_one_hour": ".."}]}`, the prices in USD for a
    /// million tokens and the times as `show list` writes them. Without `from` or `until` they
    /// hold from ever or for ever. `over` can give a call with a longer prompt others: `{"prompt_tokens": .., "input": "..", ..}`.
    Set {
        /// The name of the line.
        line: String,
        file: PathBuf,
        /// Who registers them.
        #[arg(long, value_name = "WRITER", default_value = "owner")]
        by: String,
    },
}

impl PricesArgs {
    /// Whether it does nothing but write out.
    pub fn only_writes_out(&self) -> bool {
        match self.action {
            Action::List | Action::Show { .. } => true,
            Action::Set { .. } => false,
        }
    }
}

/// A table as the user writes it.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Written {
    basis: String,
    prices: Vec<WrittenPrices>,
}

// `flatten` and `deny_unknown_fields` do not go together, so the five prices are written twice.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenPrices {
    model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    from: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    until: Option<String>,
    input: String,
    output: String,
    cache_read: String,
    cache_write_five_minutes: String,
    cache_write_one_hour: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    over: Option<WrittenOver>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenOver {
    prompt_tokens: u64,
    input: String,
    output: String,
    cache_read: String,
    cache_write_five_minutes: String,
    cache_write_one_hour: String,
}

pub fn run(ledger: &Path, args: PricesArgs) -> Outcome<()> {
    let store = system::store(ledger);
    match args.action {
        Action::List => {
            let mut out = io::stdout().lock();
            let tables = app::price::all(&store.prices())?;
            for table in by_line(&tables) {
                writeln!(out, "{}: {}", table.line(), table.basis())?;
            }
            Ok(())
        }
        Action::Show { line } => {
            let id = LineId::new(&line)?;
            let tables = app::price::all(&store.prices())?;
            let table = tables.iter().find(|table| *table.line() == id);
            let table = table.ok_or_else(|| format!("no line {line} has prices"))?;
            let text = serde_json::to_string_pretty(&written(table))?;
            writeln!(io::stdout(), "{text}")?;
            Ok(())
        }
        Action::Set { line, file, by } => set(&store, &line, &file, &by),
    }
}

fn set(store: &Store, line: &str, file: &Path, by: &str) -> Outcome<()> {
    let failed = |why: String| format!("{}: {why}", file.display());
    let text = std::fs::read_to_string(file).map_err(|error| failed(error.to_string()))?;
    let written: Written =
        serde_json::from_str(&text).map_err(|error| failed(error.to_string()))?;
    let line = LineId::new(line).map_err(|why| format!("the name of the line: {why}"))?;
    let basis = Basis::new(&written.basis).map_err(|why| failed(format!("basis: {why}")))?;
    let prices = written.prices.into_iter().map(|prices| {
        let model = prices.model.clone();
        priced(prices).map_err(|why| failed(format!("the prices of {model}: {why}")))
    });
    let prices = prices.collect::<Result<Vec<Priced>, String>>()?;
    let by = Writer::new(by)?;
    let at = SystemClock::started()?.now();
    let draft = PriceTable::draft(line, basis, by, at, prices);
    app::price::register(draft, &mut store.prices())?;
    Ok(())
}

/// The five prices of a kind of row, in the order the core has them.
fn rates(texts: [&str; 5]) -> Outcome<Rates> {
    let [input, output, cache_read, five_minutes, one_hour] = texts;
    Ok(Rates {
        input: Price::new(input)?,
        output: Price::new(output)?,
        cache_read: Price::new(cache_read)?,
        cache_write_five_minutes: Price::new(five_minutes)?,
        cache_write_one_hour: Price::new(one_hour)?,
    })
}

fn priced(written: WrittenPrices) -> Outcome<Priced> {
    let moment = |name: &str, text: Option<&String>| -> Outcome<Option<Moment>> {
        let time = text.map(|text| parse_time(text)).transpose();
        Ok(time.map_err(|why| format!("`{name}` {why}"))?)
    };
    let over = written.over.as_ref().map(|over| -> Outcome<(u64, Rates)> {
        let rates = rates([
            &over.input,
            &over.output,
            &over.cache_read,
            &over.cache_write_five_minutes,
            &over.cache_write_one_hour,
        ]);
        Ok((over.prompt_tokens, rates?))
    });
    Ok(Priced {
        model: Model::new(&written.model)?,
        from: moment("from", written.from.as_ref())?,
        until: moment("until", written.until.as_ref())?,
        rates: rates([
            &written.input,
            &written.output,
            &written.cache_read,
            &written.cache_write_five_minutes,
            &written.cache_write_one_hour,
        ])?,
        over: over.transpose()?,
    })
}

fn written(table: &PriceTable<Sound>) -> Written {
    let prices = table.prices().iter().map(|priced| WrittenPrices {
        model: priced.model.to_string(),
        from: priced.from.map(time_text),
        until: priced.until.map(time_text),
        input: priced.rates.input.to_string(),
        output: priced.rates.output.to_string(),
        cache_read: priced.rates.cache_read.to_string(),
        cache_write_five_minutes: priced.rates.cache_write_five_minutes.to_string(),
        cache_write_one_hour: priced.rates.cache_write_one_hour.to_string(),
        over: priced.over.map(|(limit, rates)| WrittenOver {
            prompt_tokens: limit,
            input: rates.input.to_string(),
            output: rates.output.to_string(),
            cache_read: rates.cache_read.to_string(),
            cache_write_five_minutes: rates.cache_write_five_minutes.to_string(),
            cache_write_one_hour: rates.cache_write_one_hour.to_string(),
        }),
    });
    Written {
        basis: table.basis().to_string(),
        prices: prices.collect(),
    }
}
