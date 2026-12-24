//! The ports charts of accounts go through: where they are kept, and where
//! their ids come from (REQ-41; ADR-147).
//!
//! ```text
//! app::charts ──put_revision, chart, chart_ids──> ChartStore   the versions of each chart
//!             ──put_use, uses───────────────────>              which chart is used
//!             ──workspace, keep_workspace───────>              whose the charts made here are
//!             ──new_id──────────────────────────> ChartIds     a new UUID
//! ```
//!
//! A store never compares and never decides: whether versions make one chart is
//! [`crate::domain::chart::Chart::new`]'s, and whether one is accepted
//! [`crate::domain::chart::Chart::revised`]'s. A service that serves charts would
//! be another adapter of [`ChartStore`]; there is none now.
//!
//! Unlike a fact, a file of a chart that cannot be read is an error and not a
//! damaged file told beside the rest: a chart read without one of its versions
//! would give accounts another name, or give a merged one.

use uuid::Uuid;

use crate::app::ports::{AdapterId, PutOutcome, StoreError};
use crate::domain::chart::{ChartId, ChartOpening, ChartUse, Revision, WorkspaceId};

/// What is kept of one chart: what was said when it was opened, and every
/// version, in no order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptChart {
    /// What was said when it was opened.
    pub opening: ChartOpening,
    /// Its versions.
    pub revisions: Vec<Revision>,
}

/// The keeper of charts of accounts, of the choice of the one that is used, and
/// of the workspace the charts made here belong to. Each is written once and
/// never changed (ADR-38).
pub trait ChartStore {
    /// Keeps `revision` of the chart `opening` opens, under the name of the
    /// chart and the version it follows; when the name is taken, returns the one
    /// kept there and leaves it as it is.
    fn put_revision(
        &self,
        opening: &ChartOpening,
        revision: &Revision,
        adapter: &AdapterId,
    ) -> Result<PutOutcome<Revision>, StoreError>;

    /// The chart `id`, or none when no version of it is kept. A file of it that
    /// cannot be read fails the read.
    fn chart(&self, id: ChartId) -> Result<Option<KeptChart>, StoreError>;

    /// The ids of the charts kept, in their order.
    fn chart_ids(&self) -> Result<Vec<ChartId>, StoreError>;

    /// Keeps the choice of a chart under the name of the choice it follows; when
    /// the name is taken, returns the one kept there.
    fn put_use(
        &self,
        chosen: &ChartUse,
        adapter: &AdapterId,
    ) -> Result<PutOutcome<ChartUse>, StoreError>;

    /// Every choice kept, in no order.
    fn uses(&self) -> Result<Vec<ChartUse>, StoreError>;

    /// The workspace the charts made here belong to, none until one is made.
    fn workspace(&self) -> Result<Option<WorkspaceId>, StoreError>;

    /// Keeps `id` as the workspace unless there is one, and returns the one
    /// that is kept.
    fn keep_workspace(
        &self,
        id: WorkspaceId,
        adapter: &AdapterId,
    ) -> Result<WorkspaceId, StoreError>;
}

/// The maker of the ids of charts, versions, accounts, choices and workspaces.
pub trait ChartIds {
    /// A new id, different from every id given before.
    fn new_id(&self) -> Uuid;
}
