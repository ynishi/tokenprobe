//! Between the values of the core and those SQLite holds.

use std::collections::BTreeSet;
use std::fmt::Debug;

use rusqlite::Connection;
use rusqlite::types::Value;
use sha2::{Digest, Sha256};
use tokenprobe_core::domain::tag::Tag;
use tokenprobe_core::domain::words::NotAWord;

use crate::store::failed::Fault;

/// A value that is none of its kind.
pub(crate) fn no(what: &'static str) -> impl Fn(&dyn Debug) -> Fault {
    move |why| Fault::Value {
        what,
        why: format!("{why:?}"),
    }
}

/// A word as it was kept.
pub(crate) fn word<T>(
    text: impl AsRef<str>,
    made: impl Fn(&str) -> Result<T, NotAWord>,
) -> Result<T, Fault> {
    made(text.as_ref()).map_err(|why| no("word")(&why))
}

/// A word that may be absent.
pub(crate) fn maybe<T>(
    text: Option<impl AsRef<str>>,
    made: impl Fn(&str) -> Result<T, NotAWord>,
) -> Result<Option<T>, Fault> {
    text.map(|text| word(text, made)).transpose()
}

/// A tag as it was kept.
pub(crate) fn tag(text: &str) -> Result<Tag, Fault> {
    Tag::new(text).map_err(|why| no("tag")(&why))
}

/// Tags as they were kept.
pub(crate) fn tags(texts: &BTreeSet<String>) -> Result<BTreeSet<Tag>, Fault> {
    texts.iter().map(|text| tag(text)).collect()
}

/// The texts of tags.
pub(crate) fn texts(tags: &BTreeSet<Tag>) -> BTreeSet<String> {
    tags.iter().map(|tag| tag.as_str().to_string()).collect()
}

/// The bytes of an id: they sort as the numbers do.
pub(crate) type Id = [u8; 16];

/// The id, as it is kept.
pub(crate) fn id(number: u128) -> Id {
    number.to_be_bytes()
}

/// The number of an id that was kept.
pub(crate) fn number(id: Id) -> u128 {
    u128::from_be_bytes(id)
}

/// A set of texts as one parameter, which `json_each` takes apart.
pub(crate) fn list<'a>(texts: impl Iterator<Item = &'a str>) -> Result<String, Fault> {
    Ok(serde_json::to_string(&texts.collect::<Vec<_>>())?)
}

/// The columns of a row in their order, each by its name.
pub(crate) type Columns = Vec<(&'static str, Value)>;

/// Adds a row to a table that names its rows by `said`, the digest of what they say, when it is not
/// held.
pub(crate) fn keep_said(db: &Connection, table: &str, columns: Columns) -> Result<(), Fault> {
    let digest = ("said", Value::Blob(said(&columns)));
    insert(db, table, std::iter::once(digest).chain(columns).collect())
}

/// Adds a row to a table when it is not held.
pub(crate) fn insert(db: &Connection, table: &str, columns: Columns) -> Result<(), Fault> {
    let (names, values): (Vec<_>, Vec<_>) = columns.into_iter().unzip();
    let places = vec!["?"; names.len()].join(", ");
    let names = names.join(", ");
    let mut add = db.prepare_cached(&format!(
        "INSERT OR IGNORE INTO {table} ({names}) VALUES ({places})"
    ))?;
    add.execute(rusqlite::params_from_iter(values))?;
    Ok(())
}

/// The digest of the columns that have a value, each with its name: a column added later, and
/// empty, changes no digest that is held.
pub(crate) fn said(columns: &[(&'static str, Value)]) -> Vec<u8> {
    let mut said = Sha256::new();
    let mut put = |bytes: &[u8]| {
        said.update((bytes.len() as u64).to_be_bytes());
        said.update(bytes);
    };
    for (name, value) in columns {
        match value {
            Value::Null => continue,
            Value::Integer(number) => {
                put(name.as_bytes());
                put(&number.to_be_bytes());
            }
            Value::Real(number) => {
                put(name.as_bytes());
                put(&number.to_be_bytes());
            }
            Value::Text(text) => {
                put(name.as_bytes());
                put(text.as_bytes());
            }
            Value::Blob(bytes) => {
                put(name.as_bytes());
                put(bytes);
            }
        }
    }
    said.finalize().to_vec()
}

/// A text as a value.
pub(crate) fn text(text: impl ToString) -> Value {
    Value::Text(text.to_string())
}

/// A text that may be absent, as a value.
pub(crate) fn absent(text: Option<impl ToString>) -> Value {
    text.map_or(Value::Null, |text| Value::Text(text.to_string()))
}
