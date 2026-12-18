//! Keeping a label or a correction once: it was written now, or the same record
//! was already kept by another command after the same one (ADR-27, ADR-78,
//! ADR-94).
//!
//! ```text
//! put (store) ─ PutOutcome::Created ──> read_back() ─> the record read back
//!             │                                         ─> KeepOutcome::of(Kept::New, record)
//!             └ PutOutcome::Exists(found) ─ same(&found) (domain)
//!                                             Ok  ─> KeepOutcome::of(Kept::Already, found)
//!                                             Err ─> the use case's refusal
//! ```
//!
//! Where this result belongs. It is a result of the use cases that keep such
//! records ([`super::label::label`], [`super::correction::correct`]): what a use
//! case makes of a port's answer and a judgement of the domain.
//!
//! - It is not the store's. [`super::ports::PutOutcome::Exists`] says only that
//!   the name is taken. A store never compares (the `LabelStore` and
//!   `CorrectionStore` docs in [`super::ports`]): it gives back what it finds
//!   under the name, so a taken name is not yet the same record.
//! - It is not the domain's. That the record was written now is the store's
//!   answer, and the domain knows nothing of a write. The domain's share is
//!   `against` (`AdmittedLabel::against`, `AdmittedCorrection::against`), which
//!   compares what a record says and never its time (ADR-78, and ADR-94 for
//!   labels).
//! - It names nothing. The names `new` and `already` are written by
//!   `crate::infra::wire_names::kept`, and the sentence a person reads by the
//!   command's output. Nothing here is a word.
//! - One branch, no trait. `keep_once` holds only the `match` on `PutOutcome`.
//!   Each use case passes its own read-back and its own `against`, because each
//!   kind reads back its own chain (corrections by commit, labels by session)
//!   and the domain type behind `against` differs. One generic procedure over a
//!   trait that each kind implements was not taken: the trait would be larger
//!   than what it shares.
//!
//! Invariants:
//!
//! - `keep_once` is the only `match` on `PutOutcome` for these records, and the
//!   only place where new or already is decided.
//! - `same` is the domain's `against`; a record that is not the same is the use
//!   case's error, never a third result.
//! - For `Already`, the record is the first one, with its own key and time.
//!
//! The record of a differing observation is not this. It is named by the
//! received fact, so a taken name is the same fact and nothing is compared; its
//! answer is the port's ([`super::ports::RecordOutcome`]). Nor is the receipt of
//! a mark or a sighting ([`super::hook::Receipt`]): a differing one there is
//! set apart, not refused.

use crate::app::ports::PutOutcome;

/// How a record was kept: the value of the member `kept` of `label` and
/// `correct`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kept {
    /// The record was written now, as the next of its chain.
    New,
    /// Another command kept the same record after the same one first: that one is
    /// the record, and nothing was written.
    Already,
}

/// What keeping a record once came to: the record, and how it was kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeepOutcome<T> {
    kept: Kept,
    record: T,
}

impl<T> KeepOutcome<T> {
    /// The record `record`, kept as `kept` says.
    pub fn of(kept: Kept, record: T) -> Self {
        Self { kept, record }
    }

    /// How it was kept.
    pub fn kept(&self) -> Kept {
        self.kept
    }

    /// The record as the ledger holds it: for `Already`, the first one, with its
    /// own key and time.
    pub fn record(&self) -> &T {
        &self.record
    }

    /// The record, owned.
    pub fn into_record(self) -> T {
        self.record
    }
}

/// What a put of a record of a chain came to.
///
/// `read_back` finds the record the store just wrote; `same` is the domain's
/// judgement of the one found under the name.
pub(crate) fn keep_once<T, E>(
    put: PutOutcome<T>,
    read_back: impl FnOnce() -> Result<T, E>,
    same: impl FnOnce(&T) -> Result<(), E>,
) -> Result<KeepOutcome<T>, E> {
    match put {
        PutOutcome::Created => read_back().map(|record| KeepOutcome::of(Kept::New, record)),
        // The stores of chains never answer `Disputed`; were one to, the domain
        // still judges the record found, as for `Exists`.
        PutOutcome::Exists(found) | PutOutcome::Disputed(found) => {
            same(&found)?;
            Ok(KeepOutcome::of(Kept::Already, found))
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    #[test]
    fn a_name_that_was_free_is_read_back_and_kept_new() {
        let same_called = Cell::new(false);
        let kept = keep_once(
            PutOutcome::Created,
            || Ok::<_, &str>(7),
            |_| {
                same_called.set(true);
                Ok(())
            },
        )
        .expect("kept");
        assert_eq!(kept, KeepOutcome::of(Kept::New, 7));
        assert_eq!(kept.kept(), Kept::New);
        assert!(!same_called.get());
    }

    #[test]
    fn a_name_taken_by_the_same_record_is_already_kept_and_nothing_is_read_back() {
        let read_back_called = Cell::new(false);
        let kept = keep_once(
            PutOutcome::Exists(5),
            || {
                read_back_called.set(true);
                Ok::<_, &str>(0)
            },
            |found| {
                assert_eq!(*found, 5);
                Ok(())
            },
        )
        .expect("already");
        assert_eq!(kept, KeepOutcome::of(Kept::Already, 5));
        assert_eq!(kept.kept(), Kept::Already);
        assert_eq!(kept.record(), &5);
        assert_eq!(kept.into_record(), 5);
        assert!(!read_back_called.get());
    }

    #[test]
    fn a_name_taken_by_another_record_is_the_error_of_the_judgement_and_nothing_is_read_back() {
        let read_back_called = Cell::new(false);
        let refused = keep_once(
            PutOutcome::Exists(5),
            || {
                read_back_called.set(true);
                Ok(0)
            },
            |_| Err("another"),
        );
        assert_eq!(refused, Err("another"));
        assert!(!read_back_called.get());
    }
}
