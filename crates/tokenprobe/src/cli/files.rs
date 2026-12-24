//! The rules of classification the user wrote or named, read before the ledger
//! is opened.
//!
//! ```text
//! rules_of(--rules FILE | --template NAME) ─> ClassRules
//! ```
//!
//! A command calls it before it opens the ledger, so a file that is wrong
//! touches no ledger and is told whatever the ledger is.
//!
//! # Errors
//!
//! [`CliError::Rules`] names the file and, for a member that is wrong, the
//! member. The argument parser refuses a choice of neither or both of a file and
//! a template before this runs; [`CliError::RulesChoice`] is what is left if one
//! ever reaches it.

use std::path::Path;

use tokenprobe::domain::classify::ClassRules;
use tokenprobe::infra::classes::{self as classes_file, template as rules_template};

use super::CliError;

/// The rules asked for: the file given to `--rules`, or the template named by
/// `--template`.
pub(super) fn rules_of(
    file: Option<&Path>,
    template: Option<&str>,
) -> Result<ClassRules, CliError> {
    match (file, template) {
        (Some(path), None) => Ok(classes_file::read(path)?),
        (None, Some(name)) => {
            let text = rules_template(name).ok_or(CliError::RulesChoice)?;
            let label = format!("the template {name}");
            Ok(classes_file::rules_of(Path::new(&label), text.as_bytes())?)
        }
        _ => Err(CliError::RulesChoice),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_template_is_read_as_rules() {
        assert!(rules_of(None, Some("conventional")).is_ok());
    }

    #[test]
    fn neither_and_both_are_refused_by_the_words_of_the_options() {
        for (file, template) in [
            (None, None),
            (Some(Path::new("rules.json")), Some("conventional")),
        ] {
            let error = rules_of(file, template).expect_err("refused");
            assert_eq!(error.line(), "give one of --rules FILE and --template NAME");
        }
    }

    #[test]
    fn a_file_that_is_not_there_is_named() {
        let missing = Path::new("/no/such/tokenprobe/rules.json");
        let error = rules_of(Some(missing), None).expect_err("refused");
        assert!(error.line().contains("rules.json"), "{}", error.line());
    }
}
