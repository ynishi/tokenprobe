//! The registered price tables, one for each line: `price.db`.

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use tokenprobe_core::domain::price::{Price, PriceTable, Priced, Rates, Sound};
use tokenprobe_core::domain::unkept::Unkept;
use tokenprobe_core::domain::words::{Basis, LineId, Model, Moment, Writer};
use tokenprobe_core::ports::{PriceRepository, RepositoryFailed};

use crate::store::db::File;
use crate::store::failed::Fault;
use crate::store::value::{no, word};

/// The price tables of a store.
pub struct PriceStore(pub(crate) File);

/// The prices of a model for a time, as they are kept.
#[derive(Serialize, Deserialize)]
pub struct PricedDto {
    model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    from_unix_nanos: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    until_unix_nanos: Option<i64>,
    rates: RatesDto,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    over: Option<(u64, RatesDto)>,
}

/// USD for a million tokens, as text: a number of JSON would not hold it exactly.
#[derive(Serialize, Deserialize)]
struct RatesDto {
    input: String,
    output: String,
    cache_read: String,
    cache_write_five_minutes: String,
    cache_write_one_hour: String,
}

impl RatesDto {
    fn of(rates: &Rates) -> RatesDto {
        RatesDto {
            input: rates.input.to_string(),
            output: rates.output.to_string(),
            cache_read: rates.cache_read.to_string(),
            cache_write_five_minutes: rates.cache_write_five_minutes.to_string(),
            cache_write_one_hour: rates.cache_write_one_hour.to_string(),
        }
    }

    fn value(&self) -> Result<Rates, Fault> {
        let price = |text: &str| Price::new(text).map_err(|why| no("price")(&why));
        Ok(Rates {
            input: price(&self.input)?,
            output: price(&self.output)?,
            cache_read: price(&self.cache_read)?,
            cache_write_five_minutes: price(&self.cache_write_five_minutes)?,
            cache_write_one_hour: price(&self.cache_write_one_hour)?,
        })
    }
}

impl PricedDto {
    fn of(priced: &Priced) -> PricedDto {
        let over = priced.over.as_ref();
        PricedDto {
            model: priced.model.to_string(),
            from_unix_nanos: priced.from.map(Moment::nanos),
            until_unix_nanos: priced.until.map(Moment::nanos),
            rates: RatesDto::of(&priced.rates),
            over: over.map(|(limit, rates)| (*limit, RatesDto::of(rates))),
        }
    }

    fn value(self) -> Result<Priced, Fault> {
        let over = self.over.map(|(limit, rates)| Ok((limit, rates.value()?)));
        Ok(Priced {
            model: word(&self.model, Model::kept)?,
            from: self.from_unix_nanos.map(Moment::at),
            until: self.until_unix_nanos.map(Moment::at),
            rates: self.rates.value()?,
            over: over.transpose().map_err(|fault: Fault| fault)?,
        })
    }
}

/// A table that was kept. It is checked again: only a sound one has amounts.
pub(crate) fn table(
    (line, basis, by, at): (String, String, String, i64),
    prices: Vec<PricedDto>,
) -> Result<PriceTable<Sound>, Fault> {
    let prices = prices.into_iter().map(PricedDto::value);
    let draft = PriceTable::draft(
        word(line, LineId::kept)?,
        word(basis, Basis::kept)?,
        word(by, Writer::kept)?,
        Moment::at(at),
        prices.collect::<Result<_, _>>()?,
    );
    Ok(draft.check()?)
}

impl PriceRepository for PriceStore {
    fn all(&self) -> Result<Vec<PriceTable<Sound>>, RepositoryFailed> {
        let all = self.0.read(|db| {
            let mut read = db.prepare(
                "SELECT line, basis, writer, at_unix_nanos, prices FROM price_table ORDER BY line",
            )?;
            let mut rows = read.query([])?;
            let mut tables = Vec::new();
            while let Some(row) = rows.next()? {
                let said = (row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?);
                let prices = serde_json::from_str(&row.get::<_, String>(4)?)?;
                tables.push(table(said, prices)?);
            }
            Ok(tables)
        })?;
        Ok(all.unwrap_or_default())
    }

    fn put(&mut self, table: Unkept<PriceTable<Sound>>) -> Result<(), RepositoryFailed> {
        self.0.write(|db| put(db, &table.keep()))
    }
}

pub(crate) fn put(db: &Connection, table: &PriceTable<Sound>) -> Result<(), Fault> {
    let prices: Vec<PricedDto> = table.prices().iter().map(PricedDto::of).collect();
    db.execute(
        "INSERT OR REPLACE INTO price_table (line, basis, writer, at_unix_nanos, prices)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        (
            table.line().as_str(),
            table.basis().as_str(),
            table.by().as_str(),
            table.at().nanos(),
            serde_json::to_string(&prices)?,
        ),
    )?;
    Ok(())
}
