//! What the user wrote and gave a command: the price table, the outcome
//! definition and the rules of classification, read through one function before
//! the ledger is opened.
//!
//! ```text
//! Wanted { prices, definition, rules }
//!   read ──┬─ definition: --definition FILE | --template NAME ─> Definition
//!          ├─ rules:      --rules FILE | --template NAME (or --rules-template) ─> ClassRules
//!          └─ prices:     --prices FILE ─> PriceTable
//!        ─> Given { table, definition, rules }
//! ```
//!
//! Invariants:
//!
//! - It is the one entrance of every file the user wrote, for every command, and
//!   a command calls it before it opens the ledger, so a file that is wrong
//!   touches no ledger and is told whatever the ledger is.
//! - The files are read in one order, the definition, the rules, then the table,
//!   so the same wrong files give the same first error in every command.
//! - A command reads what it was given and nothing else: what it did not ask for
//!   is `None`.
//!
//! # Errors
//!
//! [`CliError::Definition`], [`CliError::Rules`] and [`CliError::PriceTable`]
//! each name the file and, for a member that is wrong, the member. The argument
//! parser refuses a choice of neither or both of a file and a template before
//! this runs; [`CliError::DefinitionChoice`] and [`CliError::RulesChoice`] are
//! what is left if one ever reaches it.

use std::path::Path;

use tokenprobe::domain::classify::ClassRules;
use tokenprobe::domain::outcome::Definition;
use tokenprobe::domain::price::{PriceTable, Pricing};
use tokenprobe::infra::classes::{self as classes_file, template as rules_template};
use tokenprobe::infra::definition::{self as definition_file, template as definition_template};
use tokenprobe::infra::prices as price_file;

use super::CliError;

/// The two options that name an outcome definition.
#[derive(Debug, Clone, Copy)]
pub(super) struct DefinitionAsked<'a> {
    /// `--definition`.
    pub(super) file: Option<&'a Path>,
    /// `--template`.
    pub(super) template: Option<&'a str>,
}

/// The two options that name rules of classification, and how they are called
/// where the command is, for the words of a refusal.
#[derive(Debug, Clone, Copy)]
pub(super) struct RulesAsked<'a> {
    /// `--rules`.
    pub(super) file: Option<&'a Path>,
    /// `--template` (`classes`) or `--rules-template` (`outcomes`).
    pub(super) template: Option<&'a str>,
    /// The option of a file, as it is written.
    pub(super) file_option: &'static str,
    /// The option of a template, as it is written.
    pub(super) template_option: &'static str,
    /// Whether the command cannot go on without rules.
    pub(super) required: bool,
}

/// What a command is to read, each when it takes it.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Wanted<'a> {
    /// `--prices`.
    pub(super) prices: Option<&'a Path>,
    /// `--definition` and `--template`.
    pub(super) definition: Option<DefinitionAsked<'a>>,
    /// The rules of classification.
    pub(super) rules: Option<RulesAsked<'a>>,
}

/// What was read.
#[derive(Debug)]
pub(super) struct Given {
    /// The price table, when `--prices` was given.
    pub(super) table: Option<PriceTable>,
    /// The definition, when the command asked for one.
    pub(super) definition: Option<Definition>,
    /// The rules, when the command asked for them and they were given.
    pub(super) rules: Option<ClassRules>,
}

impl Given {
    /// Whether a cost is computed in this run, and from which table: made once
    /// from the table that was read.
    pub(super) fn pricing(&self) -> Pricing<'_> {
        pricing_of(self.table.as_ref())
    }
}

/// Whether a cost is computed in this run, and from which table: the one place
/// a table that was read, or none, becomes a [`Pricing`].
pub(super) fn pricing_of(table: Option<&PriceTable>) -> Pricing<'_> {
    match table {
        None => Pricing::NoTable,
        Some(table) => Pricing::Table(table),
    }
}

/// Reads what `wanted` names: the one entrance of the user's files.
pub(super) fn read(wanted: &Wanted<'_>) -> Result<Given, CliError> {
    let definition = wanted
        .definition
        .map(|asked| definition_of(asked.file, asked.template))
        .transpose()?;
    let rules = match wanted.rules {
        None => None,
        Some(asked) => rules_of(&asked)?,
    };
    let table = wanted.prices.map(price_file::read).transpose()?;
    Ok(Given {
        table,
        definition,
        rules,
    })
}

/// The definition asked for: the file given to `--definition`, or the template
/// named by `--template`.
fn definition_of(file: Option<&Path>, template_name: Option<&str>) -> Result<Definition, CliError> {
    match (file, template_name) {
        (Some(path), None) => Ok(definition_file::read(path)?),
        (None, Some(name)) => {
            let text = definition_template(name).ok_or(CliError::DefinitionChoice)?;
            let label = format!("the template {name}");
            Ok(definition_file::definition_of(
                Path::new(&label),
                text.as_bytes(),
            )?)
        }
        _ => Err(CliError::DefinitionChoice),
    }
}

/// The rules asked for: the file, or the template named; none when neither is
/// given and they are not required.
fn rules_of(asked: &RulesAsked<'_>) -> Result<Option<ClassRules>, CliError> {
    let refused = || CliError::RulesChoice {
        file: asked.file_option,
        template: asked.template_option,
    };
    match (asked.file, asked.template) {
        (Some(path), None) => Ok(Some(classes_file::read(path)?)),
        (None, Some(name)) => {
            let text = rules_template(name).ok_or_else(refused)?;
            let label = format!("the template {name}");
            Ok(Some(classes_file::rules_of(
                Path::new(&label),
                text.as_bytes(),
            )?))
        }
        (None, None) if !asked.required => Ok(None),
        _ => Err(refused()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RULES: RulesAsked<'static> = RulesAsked {
        file: None,
        template: None,
        file_option: "--rules",
        template_option: "--template",
        required: true,
    };

    #[test]
    fn nothing_wanted_reads_nothing() {
        let given = read(&Wanted::default()).expect("read");
        assert!(given.table.is_none());
        assert!(given.definition.is_none());
        assert!(given.rules.is_none());
        assert!(matches!(given.pricing(), Pricing::NoTable));
    }

    #[test]
    fn a_template_is_read_as_a_definition_and_as_rules() {
        let wanted = Wanted {
            prices: None,
            definition: Some(DefinitionAsked {
                file: None,
                template: Some("default-branch"),
            }),
            rules: Some(RulesAsked {
                template: Some("conventional"),
                ..RULES
            }),
        };
        let given = read(&wanted).expect("read");
        assert!(given.definition.is_some());
        assert!(given.rules.is_some());
    }

    #[test]
    fn rules_that_are_required_and_not_given_are_refused_by_the_words_of_the_option() {
        let error = read(&Wanted {
            rules: Some(RULES),
            ..Wanted::default()
        })
        .expect_err("refused");
        assert_eq!(error.line(), "give one of --rules FILE and --template NAME");
        let optional = RulesAsked {
            required: false,
            ..RULES
        };
        let given = read(&Wanted {
            rules: Some(optional),
            ..Wanted::default()
        })
        .expect("read");
        assert!(given.rules.is_none());
    }

    #[test]
    fn a_file_that_is_not_there_is_named_before_any_ledger_is_in_question() {
        let missing = Path::new("/no/such/tokenprobe/table.json");
        let error = read(&Wanted {
            prices: Some(missing),
            ..Wanted::default()
        })
        .expect_err("refused");
        assert!(error.line().contains("table.json"), "{}", error.line());
    }
}
