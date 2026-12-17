//! `correct`: records that a run made a commit, or that it did not, as a
//! correction of what `links` says (REQ-14; ADR-9, ADR-65, ADR-78, ADR-79).
//!
//! ```text
//! made | not-made  HASH --session ID [--agent ID]
//!   ObjectHash::try_from(HASH)         ┐ found before the ledger is opened
//!   SessionId, AgentId, SeenPlace::from_agent ┘
//!   ─> Proposal { object, run, says }
//!   the directory opened to read (a directory that is not a ledger is refused
//!     and nothing is made in it), then to write
//!   Ledger::correct(proposal) ─> KeepOutcome<KeptCorrection> ─> CorrectOutput ─> text | JSON
//! ```
//!
//! What this module adds to the rules of [`super`]:
//!
//! - It decides nothing: whether the ledger knows the commit and the run,
//!   whether there is a link to remove, which correction this one follows and
//!   whether another command recorded the same one first are the core's
//!   (`Ledger::correct`). Only the form of the words given is checked here, with
//!   the core's constructors, and before the ledger is opened, so that an id or a
//!   hash that is wrong touches no ledger.
//! - Whether the run is the main run or an agent's is the core's
//!   (`SeenPlace::from_agent`): an agent id that is absent says the main run.
//! - A correction the ledger does not accept is an error with exit code 2 and
//!   writes nothing; one it accepts, or finds already kept, is exit code 0.
//!
//! # Errors
//!
//! `Commit`, `Agent` and `Session` for the words given, `Correct` for what the
//! ledger did not accept or could not do before it wrote the correction, and
//! `Recorded` for a correction that was written and could not be read back: see
//! [`super::error`]. The last is told apart because the other says that nothing
//! was recorded, and running the command again after it adds the same
//! correction once more. Both exit with 2.

use tokenprobe::domain::commit::ObjectHash;
use tokenprobe::domain::ids::{AgentId, SessionId};
use tokenprobe::domain::link::correction::{Proposal, Says};
use tokenprobe::domain::observation::{SeenPlace, SeenRun};
use tokenprobe::infra::ledger::Ledger;

use super::args::CorrectSays;
use super::location::Location;
use super::output::CorrectOutput;
use super::{CliError, Finished, render};

/// The correction `says` asks for, from the words given: the hash, the session
/// and the agent, each checked by the core's constructor.
pub(super) fn proposal_of(says: &CorrectSays) -> Result<Proposal, CliError> {
    let given = says.args();
    let object = ObjectHash::try_from(given.hash.as_str()).map_err(CliError::Commit)?;
    let session = SessionId::try_from(given.session.as_str()).map_err(CliError::Session)?;
    let agent = given
        .agent
        .as_deref()
        .map(AgentId::try_from)
        .transpose()
        .map_err(CliError::Agent)?;
    let run = SeenRun::new(session, SeenPlace::from_agent(agent));
    let says = match says {
        CorrectSays::Made(_) => Says::Made,
        CorrectSays::NotMade(_) => Says::NotMade,
    };
    Ok(Proposal::new(object, run, says))
}

/// Records `proposal` in `ledger` and writes what came of it.
pub(super) fn run(
    json: bool,
    ledger: &Ledger,
    location: Location,
    proposal: Proposal,
) -> Result<Finished, CliError> {
    let outcome = ledger.correct(proposal).map_err(|source| {
        // A correction that was written is not told as one that was not.
        if source.was_written() {
            CliError::Recorded(source)
        } else {
            CliError::Correct(source)
        }
    })?;
    let output = CorrectOutput::new(location, &outcome);
    render(json, &output, CorrectOutput::text).map(Finished::done)
}

#[cfg(test)]
mod tests {
    use super::super::args::CorrectArgs;
    use super::*;

    fn made(hash: &str, session: &str, agent: Option<&str>) -> CorrectSays {
        CorrectSays::Made(CorrectArgs {
            hash: hash.to_owned(),
            session: session.to_owned(),
            agent: agent.map(str::to_owned),
        })
    }

    #[test]
    fn the_words_given_make_a_proposal_that_names_the_main_run_when_there_is_no_agent() {
        let hash = "a".repeat(40);
        let proposal = proposal_of(&made(&hash, "s1", None)).expect("a proposal");
        assert_eq!(proposal.object().as_str(), hash);
        assert_eq!(proposal.says(), Says::Made);
        assert_eq!(proposal.run().place(), &SeenPlace::Main);
        let proposal = proposal_of(&made(&hash, "s1", Some("a1"))).expect("a proposal");
        let agent = AgentId::try_from("a1").expect("a valid agent id");
        assert_eq!(proposal.run().place(), &SeenPlace::Agent(agent));
        let args = CorrectArgs {
            hash,
            session: "s1".to_owned(),
            agent: None,
        };
        let proposal = proposal_of(&CorrectSays::NotMade(args)).expect("a proposal");
        assert_eq!(proposal.says(), Says::NotMade);
    }

    #[test]
    fn a_hash_a_session_or_an_agent_that_is_not_valid_is_refused_by_the_word_that_is_wrong() {
        let hash = "a".repeat(40);
        let short = "a".repeat(7);
        let upper = "A".repeat(40);
        assert!(matches!(
            proposal_of(&made(&short, "s1", None)),
            Err(CliError::Commit(_))
        ));
        assert!(matches!(
            proposal_of(&made(&upper, "s1", None)),
            Err(CliError::Commit(_))
        ));
        assert!(matches!(
            proposal_of(&made(&hash, "", None)),
            Err(CliError::Session(_))
        ));
        assert!(matches!(
            proposal_of(&made(&hash, "s1", Some(""))),
            Err(CliError::Agent(_))
        ));
    }
}
