//! What a short hash may name: every object whose name begins with it, and what
//! type each is.

use std::path::Path;

use crate::app::ports::hook::{RepositoryError, RepositoryStep};
use crate::domain::commit::{
    Candidate, CommitHash, HashLookup, HashLookupError, ObjectHash, ShortHash,
};

use super::run::{Runner, unexpected};

/// The objects whose name begins with `short`, in the order git lists them, each
/// with its type as the object's own name has it (a replacement is not looked at).
///
/// Whether each begins with `short` is not compared here: the list goes through
/// the one rule of the domain, [`HashLookup::new`].
pub(super) fn candidates(
    runner: &Runner,
    dir: &Path,
    short: &ShortHash,
) -> Result<Vec<Candidate>, RepositoryError> {
    let step = RepositoryStep::Candidates;
    let asked = format!("--disambiguate={}", short.as_str());
    let ran = runner
        .run(step, dir, &["rev-parse", asked.as_str()])?
        .success(step)?;
    let names = ran
        .stdout_text(step)?
        .lines()
        .map(|line| {
            ObjectHash::try_from(line).map_err(|_| {
                unexpected(
                    step,
                    "git listed a name that is not 40 hexadecimal characters",
                )
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    if names.is_empty() {
        return Ok(Vec::new());
    }

    let mut input = names
        .iter()
        .map(ObjectHash::as_str)
        .collect::<Vec<_>>()
        .join("\n");
    input.push('\n');
    // A replacement would answer with the type of the object that replaces it.
    let ran = runner
        .run_with(
            step,
            dir,
            &[
                "--no-replace-objects",
                "cat-file",
                "--batch-check=%(objectname) %(objecttype)",
            ],
            &[("GIT_NO_REPLACE_OBJECTS", "1")],
            Some(input.as_bytes()),
        )?
        .success(step)?;
    let answers: Vec<&str> = ran.stdout_text(step)?.lines().collect();
    if answers.len() != names.len() {
        return Err(unexpected(
            step,
            "git did not give the type of every object it listed",
        ));
    }
    let mut listed = Vec::with_capacity(names.len());
    for (name, answer) in names.into_iter().zip(answers) {
        let Some((printed, kind)) = answer.split_once(' ') else {
            return Err(unexpected(
                step,
                "git gave a type in a form that is not understood",
            ));
        };
        if printed != name.as_str() {
            return Err(unexpected(
                step,
                "git gave the type of another object than it was asked",
            ));
        }
        listed.push(match kind {
            "commit" => Candidate::Commit(CommitHash::from_object(name)),
            "blob" | "tree" | "tag" => Candidate::Other(name),
            _ => {
                return Err(unexpected(
                    step,
                    "git named a type of object that is not known",
                ));
            }
        });
    }

    match HashLookup::new(short.clone(), listed) {
        Ok(lookup) => Ok(lookup.candidates().to_vec()),
        Err(HashLookupError::NotAPrefix) => Err(unexpected(
            step,
            "git listed an object that does not begin with the short hash asked",
        )),
    }
}
