//! The form the prices of a line are kept in.

use serde::{Deserialize, Serialize};
use tokenprobe_core::domain::price::{Price, PriceTable, Priced, Rates};
use tokenprobe_core::domain::words::{Basis, LineId, Model, Moment, Writer};

use super::dto::NotAnEntry;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PriceTableDto {
    line: String,
    basis: String,
    by: String,
    at_unix_nanos: i64,
    prices: Vec<PricedDto>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PricedDto {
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
#[serde(deny_unknown_fields)]
struct RatesDto {
    input: String,
    output: String,
    cache_read: String,
    cache_write_five_minutes: String,
    cache_write_one_hour: String,
}

impl From<PriceTable> for PriceTableDto {
    fn from(table: PriceTable) -> PriceTableDto {
        let prices = table.prices.into_iter().map(|priced| PricedDto {
            model: priced.model.to_string(),
            from_unix_nanos: priced.from.map(|from| from.0),
            until_unix_nanos: priced.until.map(|until| until.0),
            rates: priced.rates.into(),
            over: priced.over.map(|(limit, rates)| (limit, rates.into())),
        });
        PriceTableDto {
            line: table.line.to_string(),
            basis: table.basis.to_string(),
            by: table.by.to_string(),
            at_unix_nanos: table.at.0,
            prices: prices.collect(),
        }
    }
}

impl TryFrom<PriceTableDto> for PriceTable {
    type Error = NotAnEntry;

    fn try_from(dto: PriceTableDto) -> Result<PriceTable, NotAnEntry> {
        let prices = dto.prices.into_iter().map(|priced| {
            let over = priced
                .over
                .map(|(limit, rates)| Ok::<_, NotAnEntry>((limit, rates.try_into()?)));
            Ok(Priced {
                model: Model::new(&priced.model)?,
                from: priced.from_unix_nanos.map(Moment),
                until: priced.until_unix_nanos.map(Moment),
                rates: priced.rates.try_into()?,
                over: over.transpose()?,
            })
        });
        Ok(PriceTable {
            line: LineId::kept(&dto.line)?,
            basis: Basis::new(&dto.basis)?,
            by: Writer::new(&dto.by)?,
            at: Moment(dto.at_unix_nanos),
            prices: prices.collect::<Result<_, NotAnEntry>>()?,
        })
    }
}

impl From<Rates> for RatesDto {
    fn from(rates: Rates) -> RatesDto {
        RatesDto {
            input: rates.input.to_string(),
            output: rates.output.to_string(),
            cache_read: rates.cache_read.to_string(),
            cache_write_five_minutes: rates.cache_write_five_minutes.to_string(),
            cache_write_one_hour: rates.cache_write_one_hour.to_string(),
        }
    }
}

impl TryFrom<RatesDto> for Rates {
    type Error = NotAnEntry;

    fn try_from(dto: RatesDto) -> Result<Rates, NotAnEntry> {
        Ok(Rates {
            input: Price::new(&dto.input)?,
            output: Price::new(&dto.output)?,
            cache_read: Price::new(&dto.cache_read)?,
            cache_write_five_minutes: Price::new(&dto.cache_write_five_minutes)?,
            cache_write_one_hour: Price::new(&dto.cache_write_one_hour)?,
        })
    }
}
