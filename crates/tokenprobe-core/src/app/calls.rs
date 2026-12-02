//! Calls: read the ledger and put the observations together into calls.
//!
//! Every figure the project reports starts from the calls of a range, so there
//! is one way in: [`calls`] reads the observations and the keys with a
//! differing observation and hands both to [`Calls::from_observations`], which
//! alone decides what is one call and what it rests on (REQ-2, ADR-40).
//!
//! ```text
//! scope ──> store.all(scope) ─────────────┐
//!           differing.keys()  (every key) ─┴─> Calls::from_observations ──> Calls
//!                                                  │
//!                                            CallsError -> ReadError::Calls
//! ```
//!
//! Invariants:
//!
//! - This is the one place the application builds [`Calls`]; a report and a
//!   reconciliation take their calls from here, so they agree on what a call is.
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

use std::collections::BTreeSet;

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

/// The calls of `scope`: the stored observations, joined by request id, marked
/// where a differing observation was received.
pub fn calls(
    store: &dyn FactStore,
    differing: &dyn DifferingLog,
    scope: &Scope,
) -> Result<Calls, ReadError> {
    let observations = store.all(scope)?;
    // Every key, whatever the scope: a differing observation can differ in the
    // session itself, and keys of calls outside the range are ignored.
    let keys: BTreeSet<_> = differing.keys()?;
    Ok(Calls::from_observations(observations, &keys)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::fakes::{FakeDiffering, FakeStore};
    use crate::app::ports::{AdapterId, Envelope};
    use crate::domain::call::{FindingKind, Presence};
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
    fn a_key_with_a_differing_observation_marks_its_call_and_keeps_the_first_values() {
        let store = FakeStore::default();
        let differing = FakeDiffering::default();
        let spec = FactSpec::event("r1");
        put(&store, &spec, 1);
        let received = spec.clone().tokens(99, 5, 3, 2);
        differing
            .record(
                &received.observation(2),
                &envelope(),
                *spec.observation(1).id(),
                &NonEmpty::new(vec![FactField::Tokens]).expect("one field"),
            )
            .expect("recorded");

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
    fn the_mark_does_not_depend_on_the_scope_when_the_differing_fact_differs_in_the_session() {
        let store = FakeStore::default();
        let differing = FakeDiffering::default();
        let spec = FactSpec::event("r1").session("s1");
        put(&store, &spec, 1);
        let received = spec.clone().session("s2");
        differing
            .record(
                &received.observation(2),
                &envelope(),
                *spec.observation(1).id(),
                &NonEmpty::new(vec![FactField::Session]).expect("one field"),
            )
            .expect("recorded");

        let stored_session = spec.build().session().clone();
        let calls = calls(&store, &differing, &Scope::Session(stored_session)).expect("calls");
        let call = calls.iter().next().expect("one call");
        assert!(call.findings().has(FindingKind::DifferingReceived));
    }

    #[test]
    fn a_session_scope_reads_only_that_sessions_calls() {
        let store = FakeStore::default();
        put(&store, &FactSpec::event("r1").session("s1"), 1);
        put(&store, &FactSpec::event("r2").session("s2"), 2);
        let session = FactSpec::event("x").session("s2").build().session().clone();
        let calls =
            calls(&store, &FakeDiffering::default(), &Scope::Session(session)).expect("calls");
        let ids: Vec<_> = calls.iter().map(|call| call.request_id().clone()).collect();
        assert_eq!(ids, vec![request("r2")]);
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
