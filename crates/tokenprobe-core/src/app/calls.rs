//! Calls: read the ledger and put the observations together into calls.
//!
//! Every figure the project reports starts from the calls of a range, so there
//! is one way in: [`calls`] reads every observation and every observation set
//! apart, hands both to [`Calls::from_evidence`], which alone decides what is
//! one call and what it rests on (REQ-2, ADR-40), and then chooses the range
//! (ADR-57).
//!
//! ```text
//!           store.all() ───────────────┐   every observation, whatever the session
//!           differing.received() ──────┴─> Calls::from_evidence ──> Calls (whole ledger)
//!                                                │                    │
//!                                          CallsError -> ReadError::Calls
//!                                                                     v
//! scope ──> Scope::All              ───────────────────────────────> Calls
//!           Scope::Session(id)      ──> Calls::of_session(&id) ─────> Calls
//! ```
//!
//! Invariants:
//!
//! - This is the one place the application builds [`Calls`]; a report, an
//!   export and a reconciliation take their calls from here, so they agree on
//!   what a call is.
//! - A range is chosen after the calls are put together, by the session of each
//!   call and not by the session of each observation (ADR-57): the same call,
//!   with the same marks, is in the whole ledger and in the range of its
//!   session. For a call with an event, a response copied into several sessions
//!   is read the same whatever order the records were received in (ADR-56); the
//!   limits are in [`crate::domain::call`]. The store and the log know no scope.
//! - A call whose key has a differing observation carries that in what it rests
//!   on, and its values are those of the observation received first (ADR-40,
//!   ADR-43).
//! - Nothing is written, and nothing is worked out here beyond what the domain
//!   does: the calls can be rebuilt from the observations at any time (ADR-38).
//!
//! # Errors
//!
//! [`ReadError::Store`] wraps a [`StoreError`]; the `Errors` section of
//! [`super::ports`] says how to fix each kind. [`ReadError::Calls`]
//! wraps a [`CallsError`]: the observations read are not a consistent set (two
//! with one key, or more transcript observations for one request than can be
//! counted), which means the ledger holds files that do not belong to it.

use crate::app::ports::{DifferingLog, FactStore, Scope, StoreError};
use crate::domain::call::{Calls, CallsError};

/// Why the calls of a range could not be read.
#[derive(Debug, thiserror::Error)]
pub enum ReadError {
    /// The store or the differing log failed.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// The observations read cannot be put together into calls.
    #[error(transparent)]
    Calls(#[from] CallsError),
}

/// The calls of `scope`: the stored observations and those set apart, joined by
/// request id and marked, kept to the calls of the session when one is asked
/// for.
pub fn calls(
    store: &dyn FactStore,
    differing: &dyn DifferingLog,
    scope: &Scope,
) -> Result<Calls, ReadError> {
    let stored = store.all()?;
    let set_apart = differing.received()?;
    let calls = Calls::from_evidence(stored, set_apart)?;
    Ok(match scope {
        Scope::All => calls,
        Scope::Session(session) => calls.of_session(session),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::fakes::{FakeDiffering, FakeStore};
    use crate::app::ports::{AdapterId, Envelope};
    use crate::domain::call::{Finding, FindingKind, Presence, SameResponse, Standing};
    use crate::domain::ids::SessionId;
    use crate::domain::measured::Measured;
    use crate::domain::nonempty::NonEmpty;
    use crate::domain::observation::FactField;
    use crate::domain::observation::fixtures::{FactSpec, request};
    use crate::domain::time::Timestamp;
    use crate::domain::tokens::TokenCounts;

    fn envelope() -> Envelope {
        Envelope::new(
            Timestamp::from_unix_nanos(1),
            AdapterId::new("test-adapter", "1").expect("valid"),
        )
    }

    fn put(store: &FakeStore, spec: &FactSpec, n: u128) {
        store.insert(spec.observation(n), envelope());
    }

    /// Sets `received` apart as ingest does, as a difference from the observation
    /// stored as number `stored`, in `fields`.
    fn set_apart(differing: &FakeDiffering, received: &FactSpec, n: u128, stored: u128) {
        differing
            .record(
                &received.observation(n),
                &envelope(),
                *FactSpec::event("x").observation(stored).id(),
                &NonEmpty::new(vec![FactField::Tokens]).expect("one field"),
            )
            .expect("recorded");
    }

    fn session(text: &str) -> SessionId {
        SessionId::try_from(text).expect("valid session id")
    }

    #[test]
    fn observations_of_one_request_are_one_call_present_on_both_paths() {
        let store = FakeStore::default();
        put(&store, &FactSpec::event("r1"), 1);
        put(&store, &FactSpec::transcript("m1", "r1"), 2);
        let calls = calls(&store, &FakeDiffering::default(), &Scope::All).expect("calls");
        assert_eq!(calls.len(), 1);
        let call = calls.iter().next().expect("one call");
        assert_eq!(call.request_id(), &request("r1"));
        assert_eq!(call.presence(), Presence::Both);
    }

    #[test]
    fn a_different_observation_set_apart_marks_its_call_and_keeps_the_first_values() {
        let store = FakeStore::default();
        let differing = FakeDiffering::default();
        let spec = FactSpec::event("r1");
        put(&store, &spec, 1);
        set_apart(&differing, &spec.clone().tokens(99, 5, 3, 2), 2, 1);

        let calls = calls(&store, &differing, &Scope::All).expect("calls");
        let call = calls.iter().next().expect("one call");
        assert!(call.findings().has(FindingKind::DifferingReceived));
        assert_eq!(
            call.tokens(),
            &Measured::Present(TokenCounts::new(10, 5, 3, 2))
        );
    }

    #[test]
    fn a_call_without_a_differing_observation_has_no_such_mark() {
        let store = FakeStore::default();
        put(&store, &FactSpec::event("r1"), 1);
        let calls = calls(&store, &FakeDiffering::default(), &Scope::All).expect("calls");
        let call = calls.iter().next().expect("one call");
        assert!(!call.findings().has(FindingKind::DifferingReceived));
    }

    #[test]
    fn the_mark_does_not_depend_on_the_scope_when_the_differing_event_differs_in_the_session() {
        let store = FakeStore::default();
        let differing = FakeDiffering::default();
        let spec = FactSpec::event("r1").session("s1");
        put(&store, &spec, 1);
        set_apart(&differing, &spec.clone().session("s2"), 2, 1);

        let whole = calls(&store, &differing, &Scope::All).expect("calls");
        let in_range = calls(&store, &differing, &Scope::Session(session("s1"))).expect("calls");
        let call = in_range.iter().next().expect("one call");
        assert!(call.findings().has(FindingKind::DifferingReceived));
        assert_eq!(whole, in_range);
    }

    #[test]
    fn a_session_scope_reads_only_that_sessions_calls() {
        let store = FakeStore::default();
        put(&store, &FactSpec::event("r1").session("s1"), 1);
        put(&store, &FactSpec::event("r2").session("s2"), 2);
        let calls = calls(
            &store,
            &FakeDiffering::default(),
            &Scope::Session(session("s2")),
        )
        .expect("calls");
        let ids: Vec<_> = calls.iter().map(|call| call.request_id().clone()).collect();
        assert_eq!(ids, vec![request("r2")]);
    }

    #[test]
    fn a_call_whose_paths_name_two_sessions_is_in_the_range_of_the_events_only() {
        // ADR-57: the call is the event's session's, with its mark, and in the
        // range of the other session's it is not a call of one path.
        let store = FakeStore::default();
        put(&store, &FactSpec::event("r1").session("sa"), 1);
        put(&store, &FactSpec::transcript("m1", "r1").session("sb"), 2);
        let differing = FakeDiffering::default();

        let in_a = calls(&store, &differing, &Scope::Session(session("sa"))).expect("calls");
        let call = in_a.iter().next().expect("the call");
        assert_eq!(call.presence(), Presence::Both);
        assert!(call.findings().has(FindingKind::FieldsDiffer));
        let in_b = calls(&store, &differing, &Scope::Session(session("sb"))).expect("calls");
        assert!(in_b.is_empty());
        let whole = calls(&store, &differing, &Scope::All).expect("calls");
        assert_eq!(whole, in_a);
    }

    /// A ledger of a response made in `sa`, with its event in `sa`, and the
    /// fork's copy of it in `sb`; whichever record was received first is
    /// stored and the other is set apart.
    fn forked_ledger(copy_first: bool) -> (FakeStore, FakeDiffering) {
        let store = FakeStore::default();
        let differing = FakeDiffering::default();
        let event = FactSpec::event("r1").session("sa").prompt("pa");
        let original = FactSpec::transcript("m1", "r1").session("sa").prompt("pa");
        let copy = FactSpec::transcript("m1", "r1").session("sb").prompt("pb");
        put(&store, &event, 1);
        if copy_first {
            put(&store, &copy, 2);
            set_apart(&differing, &original, 3, 2);
        } else {
            put(&store, &original, 2);
            set_apart(&differing, &copy, 3, 2);
        }
        (store, differing)
    }

    #[test]
    fn a_copy_gives_the_same_calls_whichever_record_was_received_first_for_every_range() {
        let ranges = [
            Scope::All,
            Scope::Session(session("sa")),
            Scope::Session(session("sb")),
        ];
        for scope in ranges {
            let (store, differing) = forked_ledger(false);
            let original_first = calls(&store, &differing, &scope).expect("calls");
            let (store, differing) = forked_ledger(true);
            let copy_first = calls(&store, &differing, &scope).expect("calls");
            assert_eq!(original_first, copy_first, "{scope:?}");
        }
    }

    #[test]
    fn a_copy_is_one_agreeing_call_with_a_mark_in_the_range_of_the_session_it_came_from() {
        for copy_first in [false, true] {
            let (store, differing) = forked_ledger(copy_first);
            let in_a = calls(&store, &differing, &Scope::Session(session("sa"))).expect("calls");
            assert_eq!(in_a.len(), 1, "copy first: {copy_first}");
            let call = in_a.iter().next().expect("the call");
            assert_eq!(call.standing(), Standing::AgreesMarked);
            let expected = Finding::Copied(SameResponse::CopiedInto(
                NonEmpty::new(vec![session("sb")]).expect("one session"),
            ));
            assert_eq!(
                call.findings().iter().cloned().collect::<Vec<_>>(),
                [expected]
            );
            let in_b = calls(&store, &differing, &Scope::Session(session("sb"))).expect("calls");
            assert!(in_b.is_empty(), "copy first: {copy_first}");
        }
    }

    #[test]
    fn a_store_error_is_returned() {
        let result = calls(
            &FakeStore::failing_on_all(),
            &FakeDiffering::default(),
            &Scope::All,
        );
        assert!(matches!(result, Err(ReadError::Store(_))));
    }
}
