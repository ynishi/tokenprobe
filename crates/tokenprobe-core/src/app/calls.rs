//! Calls: read the ledger and put the observations together into calls.
//!
//! Every figure the project reports starts from the calls of a range, so there
//! is one way in: [`calls`] reads every observation and every observation set
//! apart, gives each event observation the kind its event says, hands all of it
//! to [`Calls::from_evidence`], which alone decides what is one call and what it
//! rests on (REQ-2, ADR-40), and then chooses the range (ADR-57).
//!
//! ```text
//!           store.all() ──Received::new(obs, kinds.kind_of)─┐   every observation,
//!                                                           │   whatever the session
//!           differing.received() ───────────────────────────┴─> Calls::from_evidence
//!                                                                  ──> Calls (whole ledger)
//!                                                │                    │
//!                                          CallsError -> ReadError::Calls
//!                                                                     v
//! scope ──> Scope::All              ───────────────────────────────> Calls
//!           Scope::Session(id)      ──> Calls::of_session(&id) ─────> Calls
//!
//! kinds.source() ──> ReadCalls::kind_sources, beside the calls
//! the files the two reads could not read ──> ReadCalls::damaged, beside the calls
//! ```
//!
//! Invariants:
//!
//! - This is the one place the application builds [`Calls`]; a report, an
//!   export, a reconciliation and the classes take their calls from here, so
//!   they agree on what a call is. A use case that reads the observations for
//!   more than the calls (the classes read the agents' names their facts carry)
//!   reads them once and hands them to `calls_of`, the part of [`calls`] after
//!   the reads.
//! - A kind is read when the ledger is read, from what the ledger already keeps
//!   of an event, by the [`KindReader`] given: nothing about a kind is stored,
//!   and the list the kinds were read with is told beside the calls
//!   ([`ReadCalls::kind_sources`]). It is asked of event observations only.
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

use crate::app::ports::{DifferingLog, FactStore, KindReader, KindSource, Scope, StoreError};
use crate::domain::call::{Calls, CallsError, Received};
use crate::domain::observation::Observation;
use crate::domain::uncounted::Damaged;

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

/// The calls of a range, with what their kinds were read with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadCalls {
    calls: Calls,
    kind_sources: Vec<KindSource>,
    damaged: Damaged,
}

impl ReadCalls {
    /// The calls of the range.
    pub fn calls(&self) -> &Calls {
        &self.calls
    }

    /// What the kinds of the calls were read with: one for each list that was
    /// used (REQ-27).
    pub fn kind_sources(&self) -> &[KindSource] {
        &self.kind_sources
    }

    /// The files of the ledger that could not be read, whatever the range: each
    /// cost the observation it held, and which session that was cannot be told
    /// (ADR-85).
    pub fn damaged(&self) -> &Damaged {
        &self.damaged
    }

    /// The calls, without what their kinds were read with.
    pub fn into_calls(self) -> Calls {
        self.calls
    }

    /// The calls, what their kinds were read with and the files that could not
    /// be read, apart.
    pub(crate) fn into_parts(self) -> (Calls, Vec<KindSource>, Damaged) {
        (self.calls, self.kind_sources, self.damaged)
    }
}

/// The calls of `scope`: the stored observations and those set apart, joined by
/// request id and marked, kept to the calls of the session when one is asked
/// for, with the kind of each call's event as `kinds` reads it and the list the
/// kinds were read with.
pub fn calls(
    store: &dyn FactStore,
    differing: &dyn DifferingLog,
    kinds: &dyn KindReader,
    scope: &Scope,
) -> Result<ReadCalls, ReadError> {
    let (stored, mut damaged) = store.all()?.into_parts();
    let (set_apart, damaged_apart) = differing.received()?.into_parts();
    damaged.absorb(damaged_apart);
    Ok(calls_of(stored, set_apart, damaged, kinds, scope)?)
}

/// The calls of `scope` put together from observations already read: `stored`,
/// every observation of the store, and `set_apart`, every observation of the
/// differing log, with the `damaged` files the two reads met. A use case that
/// reads more of the same observations than [`calls`] does (the names their
/// facts carry, in [`crate::app::classes`]) reads the ledger once and builds its
/// calls here, the same way.
pub(crate) fn calls_of(
    stored: Vec<Observation>,
    set_apart: Vec<Observation>,
    damaged: Damaged,
    kinds: &dyn KindReader,
    scope: &Scope,
) -> Result<ReadCalls, CallsError> {
    let stored = stored
        .into_iter()
        .map(|observation| Received::new(observation, |fact| kinds.kind_of(fact)));
    let calls = Calls::from_evidence(stored, set_apart)?;
    let calls = match scope {
        Scope::All => calls,
        Scope::Session(session) => calls.of_session(session),
    };
    Ok(ReadCalls {
        calls,
        kind_sources: vec![kinds.source().clone()],
        damaged,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::fakes::{FakeDiffering, FakeKinds, FakeStore};
    use crate::app::ports::{AdapterId, Envelope, KindReader, ProviderVersion};
    use crate::domain::call::{Finding, FindingKind, ObservedBy, SameResponse, Standing};
    use crate::domain::ids::SessionId;
    use crate::domain::kind::{CallKind, EventKind, KindLabel};
    use crate::domain::measured::Measured;
    use crate::domain::nonempty::NonEmpty;
    use crate::domain::observation::FactField;
    use crate::domain::observation::fixtures::{FactSpec, request};
    use crate::domain::time::Timestamp;
    use crate::domain::tokens::TokenCounts;

    /// The calls of `scope`, read by a reader that says no event states a kind
    /// (the tests of kinds call `super::calls` with their own reader). It takes
    /// the place of the use case's name here so that a test that does not care
    /// about kinds does not name a reader.
    fn calls(
        store: &dyn FactStore,
        differing: &dyn DifferingLog,
        scope: &Scope,
    ) -> Result<Calls, ReadError> {
        super::calls(store, differing, &fake_kinds(), scope).map(ReadCalls::into_calls)
    }

    /// A reader of kinds that says no event states a kind until it is told one.
    fn fake_kinds() -> FakeKinds {
        FakeKinds::new(KindSource::new(
            AdapterId::new("fake-kinds", "1").expect("valid"),
            ProviderVersion::new("fake-provider 1").expect("valid"),
        ))
    }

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
        assert_eq!(call.observed_by(), ObservedBy::Both);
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
        assert_eq!(call.observed_by(), ObservedBy::Both);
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

    fn upkeep() -> EventKind {
        EventKind::Unrecorded(KindLabel::new("upkeep"))
    }

    #[test]
    fn each_event_has_the_kind_the_reader_says_and_a_call_with_no_event_has_none() {
        let store = FakeStore::default();
        put(&store, &FactSpec::event("r1"), 1);
        put(&store, &FactSpec::event("r2"), 2);
        put(&store, &FactSpec::transcript("m3", "r3"), 3);
        let kinds = fake_kinds().saying(request("r1"), upkeep());
        let read =
            super::calls(&store, &FakeDiffering::default(), &kinds, &Scope::All).expect("calls");
        let found: Vec<(String, CallKind)> = read
            .calls()
            .iter()
            .map(|call| (call.request_id().as_str().to_owned(), call.kind().clone()))
            .collect();
        assert_eq!(
            found,
            [
                ("r1".to_owned(), CallKind::Event(upkeep())),
                ("r2".to_owned(), CallKind::Event(EventKind::NotStated)),
                ("r3".to_owned(), CallKind::NoEvent),
            ]
        );
    }

    #[test]
    fn the_reader_is_asked_for_the_events_only() {
        let store = FakeStore::default();
        put(&store, &FactSpec::event("r1"), 1);
        put(&store, &FactSpec::transcript("m1", "r1"), 2);
        put(&store, &FactSpec::transcript("m2", "r2"), 3);
        let differing = FakeDiffering::default();
        set_apart(&differing, &FactSpec::event("r1").tokens(99, 5, 3, 2), 4, 1);
        let kinds = fake_kinds();
        super::calls(&store, &differing, &kinds, &Scope::All).expect("calls");
        assert_eq!(kinds.asked(), 1, "one event, not the records or the copy");
    }

    #[test]
    fn a_call_of_a_kind_outside_the_record_that_only_the_events_saw_stands_outside_it() {
        let store = FakeStore::default();
        put(&store, &FactSpec::event("r1"), 1);
        put(&store, &FactSpec::event("r2"), 2);
        let kinds = fake_kinds().saying(request("r1"), upkeep());
        let read =
            super::calls(&store, &FakeDiffering::default(), &kinds, &Scope::All).expect("calls");
        let standings: Vec<Standing> = read.calls().iter().map(|call| call.standing()).collect();
        assert_eq!(
            standings,
            [Standing::OutsideRecord, Standing::MissingFromRecord]
        );
    }

    #[test]
    fn the_range_does_not_change_the_kind_of_a_call() {
        let store = FakeStore::default();
        put(&store, &FactSpec::event("r1").session("s1"), 1);
        put(&store, &FactSpec::event("r2").session("s2"), 2);
        let kinds = fake_kinds().saying(request("r2"), upkeep());
        let whole =
            super::calls(&store, &FakeDiffering::default(), &kinds, &Scope::All).expect("calls");
        let in_range = super::calls(
            &store,
            &FakeDiffering::default(),
            &kinds,
            &Scope::Session(session("s2")),
        )
        .expect("calls");
        let call = in_range.calls().iter().next().expect("one call");
        assert_eq!(call.kind(), &CallKind::Event(upkeep()));
        assert!(whole.calls().iter().any(|candidate| candidate == call));
    }

    #[test]
    fn the_calls_come_with_what_their_kinds_were_read_with_whatever_the_range() {
        let store = FakeStore::default();
        put(&store, &FactSpec::event("r1").session("s1"), 1);
        let kinds = fake_kinds();
        for scope in [
            Scope::All,
            Scope::Session(session("s1")),
            Scope::Session(session("none")),
        ] {
            let read =
                super::calls(&store, &FakeDiffering::default(), &kinds, &scope).expect("calls");
            assert_eq!(
                read.kind_sources(),
                std::slice::from_ref(kinds.source()),
                "{scope:?}"
            );
        }
        assert_eq!(kinds.source().adapter().name(), "fake-kinds");
        assert_eq!(kinds.source().measured_with().as_str(), "fake-provider 1");
    }

    #[test]
    fn the_damaged_files_of_the_store_and_of_the_log_are_told_beside_the_calls() {
        let store = FakeStore::with_damaged(&["facts/v1/event/ab/ab.json"]);
        put(&store, &FactSpec::event("r1"), 1);
        let differing = FakeDiffering::with_damaged(&["differing/v1/event/cd/cd.json"]);
        let read = super::calls(&store, &differing, &fake_kinds(), &Scope::All).expect("calls");
        assert_eq!(read.calls().len(), 1);
        let located: Vec<&str> = read
            .damaged()
            .files()
            .iter()
            .map(|file| file.location())
            .collect();
        assert_eq!(
            located,
            ["facts/v1/event/ab/ab.json", "differing/v1/event/cd/cd.json"]
        );
        // The range does not change what could not be read.
        let one = super::calls(
            &store,
            &differing,
            &fake_kinds(),
            &Scope::Session(session("s1")),
        )
        .expect("calls");
        assert_eq!(one.damaged().count(), 2);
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
