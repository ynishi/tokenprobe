//! Charts: open, copy, change, choose, import and read the charts of accounts of
//! a ledger, and read rules against the chart they name (REQ-41, REQ-42, REQ-50,
//! REQ-51; ADR-147).
//!
//! ```text
//! ChartRef (an id or a name) ─find─> the provided chart | Chart::new(store.chart(id))
//! no ChartRef                ─used─> the chart of last_use(store.uses()), else the provided
//!
//! open_chart    a new, empty chart of this workspace        ─┐
//! derive        a copy of a chart, with ids of its own       ├─> put_revision
//! change        AskedChange, one by one on a ChartDraft      │   (Exists ─> Moved)
//!                 AccountRef ─> AccountId; Chart::revised    │
//! import_chart  the versions this ledger lacks              ─┘
//! choose        a ChartUse after the last                   ──> put_use
//! rules_for     WrittenRules ─> the chart they name ─> ClassRules::of
//! lineage       a chart with those it was copied from        (domain::chart::Lineage)
//! ```
//!
//! Invariants:
//!
//! - Every judgement is the domain's: whether a version is accepted, whether the
//!   versions kept make one chart, which choice holds and what a chart kept in
//!   two places lacks.
//! - An account or a chart is named here by its id or its name; what is kept
//!   holds ids only.
//! - A chart tokenprobe provides is a value handed in, and is never written to a
//!   ledger.
//! - The workspace is made with the first chart made here, and never after.
//! - A change asked to be tried only ([`Changing::Try`]) writes nothing.
//!
//! # Errors
//!
//! [`ChartError`]; nothing is written when one is returned, but by
//! [`import_chart`], whose versions written before the failure stay, and which
//! can be run again, and by the first chart made here, which can leave the
//! workspace made for it.

use std::collections::BTreeSet;

use crate::app::ports::chart::{ChartIds, ChartStore, KeptChart};
use crate::app::ports::{AdapterId, Clock, ClockError, PutOutcome, StoreError};
use crate::domain::chart::{
    Account, AccountDescription, AccountId, AccountName, BrokenChart, BrokenUses, Change, Chart,
    ChartDraft, ChartId, ChartName, ChartOpening, ChartOrigin, ChartRefused, ChartUse, ChartUseId,
    ChartsDiffer, Lineage, NewAccount, Owner, Revision, RevisionId, TagName, WorkspaceId, last_use,
};
use crate::domain::classify::{ClassRules, ClassRulesError, WrittenRules};
use crate::domain::ids::WriterName;

/// The ports charts are kept through, the adapter they are kept as, and the
/// chart tokenprobe provides.
pub struct ChartPorts<'a> {
    /// The charts, the choices and the workspace.
    pub charts: &'a dyn ChartStore,
    /// The ids of what is made.
    pub ids: &'a dyn ChartIds,
    /// The time a version or a choice is received at.
    pub clock: &'a dyn Clock,
    /// The adapter they are kept as.
    pub adapter: &'a AdapterId,
    /// The chart tokenprobe provides.
    pub provided: &'a Chart,
}

/// A chart as a person names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChartRef {
    /// By its id.
    Id(ChartId),
    /// By its name, which more than one chart can have.
    Name(ChartName),
}

/// An account as a person names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AccountRef {
    /// By its id.
    Id(AccountId),
    /// By the name it has in the last version.
    Name(AccountName),
}

/// A change as a person asks for it: accounts by id or name, and no id for an
/// account that is added.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AskedChange {
    /// Add an account.
    Add {
        /// Its name.
        name: AccountName,
        /// What belongs to it.
        description: Option<AccountDescription>,
        /// The account it goes under.
        parent: Option<AccountRef>,
        /// Its tags.
        tags: BTreeSet<TagName>,
    },
    /// Give an account another name.
    Rename {
        /// The account.
        account: AccountRef,
        /// Its name from now.
        name: AccountName,
    },
    /// Say what belongs to an account, or no more.
    Describe {
        /// The account.
        account: AccountRef,
        /// The description from now.
        description: Option<AccountDescription>,
    },
    /// Put an account under another, or at the top.
    Move {
        /// The account.
        account: AccountRef,
        /// The account it goes under.
        parent: Option<AccountRef>,
    },
    /// Give an account tags, or take tags from it.
    Tag {
        /// The account.
        account: AccountRef,
        /// The tags it gets.
        add: BTreeSet<TagName>,
        /// The tags it loses.
        remove: BTreeSet<TagName>,
    },
    /// Read an account as another from now.
    Merge {
        /// The account given no more.
        from: AccountRef,
        /// The account it is read as.
        into: AccountRef,
    },
    /// Give an account no more.
    Retire {
        /// The account.
        account: AccountRef,
    },
    /// Give an account again.
    Restore {
        /// The account.
        account: AccountRef,
    },
}

/// Whether a change is kept or only tried.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Changing {
    /// It is kept.
    Keep,
    /// It is tried, and nothing is written.
    Try,
}

/// Why something could not be done with a chart.
#[derive(Debug, thiserror::Error)]
pub enum ChartError {
    /// A store failed, a file of a chart that cannot be read included.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// The clock could not be read.
    #[error(transparent)]
    Clock(#[from] ClockError),
    /// The versions kept do not make one chart.
    #[error(transparent)]
    Broken(#[from] BrokenChart),
    /// The choices kept are not one chain.
    #[error(transparent)]
    BrokenUses(#[from] BrokenUses),
    /// The chart does not accept the change.
    #[error(transparent)]
    Refused(#[from] ChartRefused),
    /// The chart kept here and the one given cannot be brought together.
    #[error(transparent)]
    Differ(#[from] ChartsDiffer),
    /// The ledger has no chart of this id.
    #[error(
        "the ledger has no chart {0}; `tokenprobe chart list` shows those it has, and `tokenprobe chart import` takes one in"
    )]
    NoChart(ChartId),
    /// The ledger has no chart of this name.
    #[error("the ledger has no chart named \"{}\"; `tokenprobe chart list` shows those it has", .0.as_str())]
    NoChartNamed(ChartName),
    /// More than one chart has the name.
    #[error("the ledger has more than one chart named \"{}\"; name it by its id", .0.as_str())]
    SeveralCharts(ChartName),
    /// A chart cannot be read, so which one has the name cannot be told.
    #[error(
        "which chart is named \"{}\" cannot be told, since the chart {unread} cannot be read; name the chart by its id",
        .name.as_str()
    )]
    NameNotTold {
        /// The name.
        name: ChartName,
        /// The chart that cannot be read.
        unread: ChartId,
        /// Why.
        #[source]
        why: Box<ChartError>,
    },
    /// The chart has no account of this name.
    #[error("the chart has no account named \"{}\"; `tokenprobe account list` shows those it has", .0.as_str())]
    NoAccountNamed(AccountName),
    /// A chart that says tokenprobe provides it is not one this version does.
    #[error(
        "the chart {0} says that tokenprobe provides it, and this version does not provide it as it is written"
    )]
    NotProvided(ChartId),
    /// Another chart was chosen by another command at once.
    #[error(
        "another command chose a chart at once; look at `tokenprobe chart list` and run the command again"
    )]
    ChosenAtOnce,
}

/// Why rules could not be read against the chart they name.
#[derive(Debug, thiserror::Error)]
pub enum RulesChartError {
    /// The chart cannot be read, or is not there.
    #[error(transparent)]
    Chart(#[from] ChartError),
    /// A row does not fit the chart.
    #[error(transparent)]
    Rules(#[from] ClassRulesError),
}

/// Every chart a ledger has, the provided one first, and those that cannot be
/// read, each with why.
#[derive(Debug)]
pub struct Charts {
    /// The charts read.
    pub charts: Vec<Chart>,
    /// The charts that could not be read.
    pub unread: Vec<(ChartId, ChartError)>,
}

/// What an import came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Imported {
    /// The chart as the ledger has it now.
    pub chart: Chart,
    /// How many versions were written, none when the ledger had them all.
    pub written: usize,
}

/// The chart `id`: the provided one, or one the ledger keeps.
fn chart_of(ports: &ChartPorts<'_>, id: ChartId) -> Result<Option<Chart>, ChartError> {
    if id == ports.provided.id() {
        return Ok(Some(ports.provided.clone()));
    }
    Ok(match ports.charts.chart(id)? {
        None => None,
        Some(KeptChart { opening, revisions }) => Some(Chart::new(opening, revisions)?),
    })
}

/// Every chart, the provided one first.
pub fn charts(ports: &ChartPorts<'_>) -> Result<Charts, ChartError> {
    let mut found = Charts {
        charts: vec![ports.provided.clone()],
        unread: Vec::new(),
    };
    for id in ports.charts.chart_ids()? {
        match chart_of(ports, id) {
            Ok(chart) => found.charts.extend(chart),
            Err(error) => found.unread.push((id, error)),
        }
    }
    Ok(found)
}

/// The chart `asked` names.
pub fn find(ports: &ChartPorts<'_>, asked: &ChartRef) -> Result<Chart, ChartError> {
    match asked {
        ChartRef::Id(id) => chart_of(ports, *id)?.ok_or(ChartError::NoChart(*id)),
        ChartRef::Name(name) => {
            let Charts { charts, unread } = charts(ports)?;
            let mut named = charts
                .into_iter()
                .filter(|chart| &chart.opening().name == name);
            match (named.next(), named.next(), unread.into_iter().next()) {
                (Some(_), Some(_), _) => Err(ChartError::SeveralCharts(name.clone())),
                // It could be the one with the name, or another with it.
                (_, _, Some((unread, why))) => Err(ChartError::NameNotTold {
                    name: name.clone(),
                    unread,
                    why: Box::new(why),
                }),
                (Some(chart), _, None) => Ok(chart),
                (None, _, None) => Err(ChartError::NoChartNamed(name.clone())),
            }
        }
    }
}

/// The chart used when `last` is the last choice: the provided one when none was
/// made.
fn chosen_id(ports: &ChartPorts<'_>, last: Option<&ChartUse>) -> ChartId {
    last.map_or(ports.provided.id(), |chosen| chosen.chart)
}

/// The chart the ledger uses, by its id. It is told of a chart that cannot be
/// read as well.
pub fn used_id(ports: &ChartPorts<'_>) -> Result<ChartId, ChartError> {
    Ok(chosen_id(ports, last_use(ports.charts.uses()?)?.as_ref()))
}

/// The chart the ledger uses.
pub fn used(ports: &ChartPorts<'_>) -> Result<Chart, ChartError> {
    find(ports, &ChartRef::Id(used_id(ports)?))
}

/// The chart `asked` names, or the one the ledger uses when it names none.
pub fn asked_or_used(
    ports: &ChartPorts<'_>,
    asked: Option<&ChartRef>,
) -> Result<Chart, ChartError> {
    asked.map_or_else(|| used(ports), |asked| find(ports, asked))
}

/// `chart` with the charts it was copied from, as far as the ledger has them.
pub fn lineage(ports: &ChartPorts<'_>, chart: Chart) -> Result<Lineage, ChartError> {
    Lineage::of(chart, |id| chart_of(ports, id))
}

/// The chart `id` is there: what is asked of a chart is not kept for one the
/// ledger does not have.
fn is_there(ports: &ChartPorts<'_>, id: ChartId) -> Result<(), ChartError> {
    match chart_of(ports, id)? {
        Some(_) => Ok(()),
        None => Err(ChartError::NoChart(id)),
    }
}

/// The workspace the charts made here belong to, made when there is none.
fn own_workspace(ports: &ChartPorts<'_>) -> Result<WorkspaceId, ChartError> {
    match ports.charts.workspace()? {
        Some(id) => Ok(id),
        None => Ok(ports
            .charts
            .keep_workspace(WorkspaceId::from_uuid(ports.ids.new_id()), ports.adapter)?),
    }
}

/// Keeps `revision`, or says that another command changed the chart at once.
fn keep(
    ports: &ChartPorts<'_>,
    opening: &ChartOpening,
    revision: &Revision,
) -> Result<(), ChartError> {
    match ports
        .charts
        .put_revision(opening, revision, ports.adapter)?
    {
        PutOutcome::Created => Ok(()),
        PutOutcome::Exists(found) | PutOutcome::Disputed(found) => {
            if &found == revision {
                Ok(())
            } else {
                Err(ChartRefused::Moved.into())
            }
        }
    }
}

/// Opens a chart of this workspace with `changes` as its first version.
fn opened(
    ports: &ChartPorts<'_>,
    name: ChartName,
    origin: Option<ChartOrigin>,
    changes: Vec<Change>,
    writer: WriterName,
) -> Result<Chart, ChartError> {
    let received_at = ports.clock.now()?;
    let revision = Revision {
        id: RevisionId::from_uuid(ports.ids.new_id()),
        after: None,
        writer,
        received_at,
        changes,
    };
    let opening = ChartOpening {
        id: ChartId::from_uuid(ports.ids.new_id()),
        name,
        owner: Owner::Workspace(own_workspace(ports)?),
        origin,
    };
    let chart = Chart::new(opening, vec![revision])?;
    for revision in chart.revisions() {
        keep(ports, chart.opening(), revision)?;
    }
    Ok(chart)
}

/// Opens an empty chart of this workspace.
pub fn open_chart(
    ports: &ChartPorts<'_>,
    name: ChartName,
    writer: WriterName,
) -> Result<Chart, ChartError> {
    opened(ports, name, None, Vec::new(), writer)
}

/// Copies `source` as it is now into a chart of this workspace: its active
/// accounts, with ids of their own, each naming the one it was copied from.
pub fn derive(
    ports: &ChartPorts<'_>,
    source: &Chart,
    name: ChartName,
    writer: WriterName,
) -> Result<Chart, ChartError> {
    let changes = source.copied(|| AccountId::from_uuid(ports.ids.new_id()));
    let origin = ChartOrigin {
        chart: source.id(),
        revision: source.last(),
    };
    opened(ports, name, Some(origin), changes, writer)
}

/// Makes the changes `asked` one version of `chart`, all or none, and returns
/// the chart with it.
pub fn change(
    ports: &ChartPorts<'_>,
    chart: &Chart,
    asked: Vec<AskedChange>,
    writer: WriterName,
    changing: Changing,
) -> Result<Chart, ChartError> {
    // Whose the chart is comes first: what else is wrong with a change of a
    // chart that is not ours is of no use.
    let by = match ports.charts.workspace()?.map(Owner::Workspace) {
        Some(owner) if owner == chart.opening().owner => owner,
        _ => return Err(ChartRefused::NotOwner.into()),
    };
    is_there(ports, chart.id())?;
    let mut draft = chart.draft();
    for one in asked {
        let change = resolved(ports, &draft, one)?;
        draft.change(change)?;
    }
    let revised = chart.revised(
        by,
        Revision {
            id: RevisionId::from_uuid(ports.ids.new_id()),
            after: Some(chart.last()),
            writer,
            received_at: ports.clock.now()?,
            changes: draft.into_changes(),
        },
    )?;
    if changing == Changing::Keep {
        for revision in chart.lacking(&revised)? {
            keep(ports, revised.opening(), revision)?;
        }
    }
    Ok(revised)
}

/// The account `asked` names in `draft`. Whether an id is one the chart has is
/// the domain's to say.
fn account_in(draft: &ChartDraft, asked: AccountRef) -> Result<AccountId, ChartError> {
    match asked {
        AccountRef::Id(id) => Ok(id),
        AccountRef::Name(name) => match draft.named(&name) {
            Some(account) => Ok(account.id()),
            None => Err(ChartError::NoAccountNamed(name)),
        },
    }
}

/// The account of `chart` that `asked` names, as a change of the chart finds it.
pub fn account(chart: &Chart, asked: AccountRef) -> Result<&Account, ChartError> {
    let id = account_in(&chart.draft(), asked)?;
    chart
        .account(id)
        .ok_or(ChartRefused::UnknownAccount(id).into())
}

/// `asked` with its accounts as ids, read in `draft`.
fn resolved(
    ports: &ChartPorts<'_>,
    draft: &ChartDraft,
    asked: AskedChange,
) -> Result<Change, ChartError> {
    let parent_in =
        |parent: Option<AccountRef>| parent.map(|parent| account_in(draft, parent)).transpose();
    Ok(match asked {
        AskedChange::Add {
            name,
            description,
            parent,
            tags,
        } => Change::Add(NewAccount {
            id: AccountId::from_uuid(ports.ids.new_id()),
            name,
            description,
            parent: parent_in(parent)?,
            tags,
            origin: None,
        }),
        AskedChange::Rename { account, name } => Change::Rename {
            account: account_in(draft, account)?,
            name,
        },
        AskedChange::Describe {
            account,
            description,
        } => Change::Describe {
            account: account_in(draft, account)?,
            description,
        },
        AskedChange::Move { account, parent } => Change::Move {
            account: account_in(draft, account)?,
            parent: parent_in(parent)?,
        },
        AskedChange::Tag {
            account,
            add,
            remove,
        } => {
            let account = account_in(draft, account)?;
            let held = draft
                .account(account)
                .ok_or(ChartRefused::UnknownAccount(account))?;
            let tags = held.tags().union(&add).cloned().collect::<BTreeSet<_>>();
            Change::SetTags {
                account,
                tags: tags.difference(&remove).cloned().collect(),
            }
        }
        AskedChange::Merge { from, into } => Change::Merge {
            from: account_in(draft, from)?,
            into: account_in(draft, into)?,
        },
        AskedChange::Retire { account } => Change::Retire {
            account: account_in(draft, account)?,
        },
        AskedChange::Restore { account } => Change::Restore {
            account: account_in(draft, account)?,
        },
    })
}

/// Chooses `chart` as the one the ledger uses. Choosing the one it uses already
/// writes nothing.
pub fn choose(ports: &ChartPorts<'_>, chart: &Chart, writer: WriterName) -> Result<(), ChartError> {
    let last = last_use(ports.charts.uses()?)?;
    if chosen_id(ports, last.as_ref()) == chart.id() {
        return Ok(());
    }
    is_there(ports, chart.id())?;
    let chosen = ChartUse {
        id: ChartUseId::from_uuid(ports.ids.new_id()),
        after: last.map(|chosen| chosen.id),
        chart: chart.id(),
        writer,
        received_at: ports.clock.now()?,
    };
    match ports.charts.put_use(&chosen, ports.adapter)? {
        PutOutcome::Created => Ok(()),
        PutOutcome::Exists(_) | PutOutcome::Disputed(_) => Err(ChartError::ChosenAtOnce),
    }
}

/// Takes `chart`, read from a file, into the ledger with its ids: the versions
/// the ledger lacks are written, and a chart it has whole changes nothing.
pub fn import_chart(ports: &ChartPorts<'_>, chart: Chart) -> Result<Imported, ChartError> {
    let id = chart.id();
    if id == ports.provided.id() {
        return if ports.provided.lacking(&chart)?.is_empty() {
            Ok(Imported {
                chart: ports.provided.clone(),
                written: 0,
            })
        } else {
            Err(ChartError::NotProvided(id))
        };
    }
    if chart.opening().owner == Owner::System {
        return Err(ChartError::NotProvided(id));
    }
    let kept = chart_of(ports, id)?;
    let lacking = match &kept {
        None => chart.revisions(),
        Some(kept) => kept.lacking(&chart)?,
    };
    for revision in lacking {
        keep(ports, chart.opening(), revision)?;
    }
    let written = lacking.len();
    let chart = match kept {
        // The one kept can be further than the one given.
        Some(kept) if written == 0 => kept,
        _ => chart,
    };
    Ok(Imported { chart, written })
}

/// The rules `written`, read against the chart they name.
pub fn rules_for(
    ports: &ChartPorts<'_>,
    written: WrittenRules,
) -> Result<ClassRules, RulesChartError> {
    let chart = find(ports, &ChartRef::Id(written.chart))?;
    Ok(ClassRules::of(written, chart)?)
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use uuid::Uuid;

    use super::*;
    use crate::app::fakes::FixedClock;
    use crate::domain::chart::{AccountReading, AccountState};
    use crate::domain::classify::fixtures::chart_of as provided_of;
    use crate::domain::time::Timestamp;

    /// Charts in memory, under the names the port gives them.
    #[derive(Default)]
    struct FakeCharts {
        revisions: RefCell<Vec<(ChartOpening, Revision)>>,
        uses: RefCell<Vec<ChartUse>>,
        workspace: Cell<Option<WorkspaceId>>,
        /// Kept by another command just before the next version is put.
        ahead: RefCell<Option<Revision>>,
    }

    impl ChartStore for FakeCharts {
        fn put_revision(
            &self,
            opening: &ChartOpening,
            revision: &Revision,
            _: &AdapterId,
        ) -> Result<PutOutcome<Revision>, StoreError> {
            let mut kept = self.revisions.borrow_mut();
            if let Some(ahead) = self.ahead.borrow_mut().take() {
                kept.push((opening.clone(), ahead));
            }
            let taken = kept
                .iter()
                .find(|(of, held)| of.id == opening.id && held.after == revision.after);
            if let Some((_, held)) = taken {
                return Ok(PutOutcome::Exists(held.clone()));
            }
            kept.push((opening.clone(), revision.clone()));
            Ok(PutOutcome::Created)
        }

        fn chart(&self, id: ChartId) -> Result<Option<KeptChart>, StoreError> {
            let kept = self.revisions.borrow();
            let mut of = kept.iter().filter(|(opening, _)| opening.id == id);
            Ok(of.next().map(|(opening, first)| KeptChart {
                opening: opening.clone(),
                revisions: std::iter::once(first.clone())
                    .chain(of.map(|(_, revision)| revision.clone()))
                    .collect(),
            }))
        }

        fn chart_ids(&self) -> Result<Vec<ChartId>, StoreError> {
            let ids: BTreeSet<ChartId> = self
                .revisions
                .borrow()
                .iter()
                .map(|(opening, _)| opening.id)
                .collect();
            Ok(ids.into_iter().collect())
        }

        fn put_use(
            &self,
            chosen: &ChartUse,
            _: &AdapterId,
        ) -> Result<PutOutcome<ChartUse>, StoreError> {
            self.uses.borrow_mut().push(chosen.clone());
            Ok(PutOutcome::Created)
        }

        fn uses(&self) -> Result<Vec<ChartUse>, StoreError> {
            Ok(self.uses.borrow().clone())
        }

        fn workspace(&self) -> Result<Option<WorkspaceId>, StoreError> {
            Ok(self.workspace.get())
        }

        fn keep_workspace(
            &self,
            id: WorkspaceId,
            _: &AdapterId,
        ) -> Result<WorkspaceId, StoreError> {
            let kept = self.workspace.get().unwrap_or(id);
            self.workspace.set(Some(kept));
            Ok(kept)
        }
    }

    /// Ids counted from a number, so that two ledgers of a test share none.
    struct Counted(Cell<u128>);

    impl ChartIds for Counted {
        fn new_id(&self) -> Uuid {
            self.0.set(self.0.get() + 1);
            Uuid::from_u128(self.0.get())
        }
    }

    struct Fixture {
        store: FakeCharts,
        ids: Counted,
        clock: FixedClock,
        adapter: AdapterId,
        provided: Chart,
    }

    impl Fixture {
        fn new(from: u128) -> Self {
            Self {
                store: FakeCharts::default(),
                ids: Counted(Cell::new(from)),
                clock: FixedClock(Ok(Timestamp::from_unix_nanos(5))),
                adapter: AdapterId::new("tokenprobe-chart", "1.0.0").expect("valid"),
                provided: provided_of(&["feat", "fix"]),
            }
        }

        fn ports(&self) -> ChartPorts<'_> {
            ChartPorts {
                charts: &self.store,
                ids: &self.ids,
                clock: &self.clock,
                adapter: &self.adapter,
                provided: &self.provided,
            }
        }

        /// A copy of the provided chart, chosen.
        fn copied(&self) -> Chart {
            let ports = self.ports();
            let copy =
                derive(&ports, &self.provided, chart_name("mine"), writer()).expect("copied");
            choose(&ports, &copy, writer()).expect("chosen");
            copy
        }

        fn change(&self, asked: Vec<AskedChange>) -> Result<Chart, ChartError> {
            let ports = self.ports();
            let chart = used(&ports)?;
            change(&ports, &chart, asked, writer(), Changing::Keep)
        }
    }

    fn writer() -> WriterName {
        WriterName::try_from("tester").expect("valid")
    }

    fn chart_name(text: &str) -> ChartName {
        ChartName::try_from(text).expect("valid")
    }

    fn name(text: &str) -> AccountName {
        AccountName::try_from(text).expect("valid")
    }

    fn by_name(text: &str) -> AccountRef {
        AccountRef::Name(name(text))
    }

    fn add(text: &str, parent: Option<&str>) -> AskedChange {
        AskedChange::Add {
            name: name(text),
            description: None,
            parent: parent.map(by_name),
            tags: BTreeSet::new(),
        }
    }

    fn id_of(chart: &Chart, text: &str) -> AccountId {
        chart.named(&name(text)).map(Account::id).expect("there")
    }

    #[test]
    fn a_ledger_that_chose_no_chart_uses_the_provided_one_which_no_command_changes() {
        let ledger = Fixture::new(1_000);
        assert_eq!(used(&ledger.ports()).expect("used"), ledger.provided);
        let refused = ledger.change(vec![add("design", None)]);
        assert!(
            matches!(refused, Err(ChartError::Refused(ChartRefused::NotOwner))),
            "{refused:?}"
        );
        // Not even once the ledger has a workspace of its own.
        ledger.copied();
        choose(&ledger.ports(), &ledger.provided, writer()).expect("chosen");
        assert!(ledger.change(vec![add("design", None)]).is_err());
    }

    #[test]
    fn a_copy_is_changed_by_names_and_is_read_back_as_it_was_left() {
        let ledger = Fixture::new(1_000);
        let copy = ledger.copied();
        let changed = ledger
            .change(vec![
                add("work", None),
                add("design", Some("work")),
                AskedChange::Move {
                    account: by_name("fix"),
                    parent: Some(by_name("work")),
                },
                AskedChange::Rename {
                    account: by_name("feat"),
                    name: name("feature"),
                },
            ])
            .expect("changed");
        // One command is one version.
        assert_eq!(changed.revisions().len(), 2);
        assert_eq!(id_of(&changed, "feature"), id_of(&copy, "feat"));
        assert_eq!(changed.path(id_of(&changed, "design")).len(), 2);
        let ports = ledger.ports();
        assert_eq!(used(&ports).expect("used"), changed);
        assert_eq!(
            find(&ports, &ChartRef::Name(chart_name("mine"))).expect("found"),
            changed
        );
        assert!(matches!(
            ledger.change(vec![AskedChange::Retire {
                account: by_name("feat")
            }]),
            Err(ChartError::NoAccountNamed(_))
        ));
    }

    #[test]
    fn a_change_that_is_tried_writes_nothing() {
        let ledger = Fixture::new(1_000);
        let copy = ledger.copied();
        let ports = ledger.ports();
        let tried = change(
            &ports,
            &copy,
            vec![AskedChange::Merge {
                from: by_name("fix"),
                into: by_name("feat"),
            }],
            writer(),
            Changing::Try,
        )
        .expect("tried");
        assert!(matches!(
            tried.read(id_of(&copy, "fix")),
            Some(AccountReading::Merged { .. })
        ));
        assert_eq!(used(&ports).expect("used"), copy);
    }

    #[test]
    fn a_chart_changed_by_another_command_at_once_is_not_changed_by_this_one() {
        let ledger = Fixture::new(1_000);
        let copy = ledger.copied();
        *ledger.store.ahead.borrow_mut() = Some(Revision {
            id: RevisionId::from_uuid(Uuid::from_u128(9)),
            after: Some(copy.last()),
            writer: writer(),
            received_at: Timestamp::from_unix_nanos(4),
            changes: vec![Change::Retire {
                account: id_of(&copy, "fix"),
            }],
        });
        let refused = ledger.change(vec![add("design", None)]);
        assert!(
            matches!(refused, Err(ChartError::Refused(ChartRefused::Moved))),
            "{refused:?}"
        );
        let now = used(&ledger.ports()).expect("used");
        assert_eq!(now.revisions().len(), 2);
        assert!(now.named(&name("design")).is_none());
    }

    #[test]
    fn tags_are_added_and_taken_and_the_others_stay() {
        let ledger = Fixture::new(1_000);
        ledger.copied();
        let tags = |words: &[&str]| -> BTreeSet<TagName> {
            words
                .iter()
                .map(|word| TagName::try_from(*word).expect("valid"))
                .collect()
        };
        let tag = |add: &[&str], remove: &[&str]| {
            ledger
                .change(vec![AskedChange::Tag {
                    account: by_name("fix"),
                    add: tags(add),
                    remove: tags(remove),
                }])
                .expect("tagged")
        };
        tag(&["direct", "billable"], &[]);
        let after = tag(&["urgent"], &["direct"]);
        assert_eq!(
            after.named(&name("fix")).expect("there").tags(),
            &tags(&["billable", "urgent"])
        );
    }

    #[test]
    fn a_chart_taken_in_twice_is_there_once_with_its_ids_and_is_its_owner_s_to_change() {
        let home = Fixture::new(1_000);
        let copy = home.copied();
        let away = Fixture::new(9_000);
        let ports = away.ports();
        let first = import_chart(&ports, copy.clone()).expect("taken in");
        assert_eq!((first.chart, first.written), (copy.clone(), 1));
        let again = import_chart(&ports, copy.clone()).expect("taken in");
        assert_eq!((again.chart, again.written), (copy.clone(), 0));
        assert_eq!(charts(&ports).expect("read").charts.len(), 2);

        // A version made at home later is the only one written, and an older
        // file takes nothing back.
        let later = home.change(vec![add("design", None)]).expect("changed");
        let next = import_chart(&ports, later.clone()).expect("taken in");
        assert_eq!((next.chart, next.written), (later.clone(), 1));
        let older = import_chart(&ports, copy).expect("taken in");
        assert_eq!((older.chart, older.written), (later.clone(), 0));

        // It is used here, and only its owner changes it; a copy of it is ours.
        choose(&ports, &later, writer()).expect("chosen");
        assert!(matches!(
            away.change(vec![add("mine", None)]),
            Err(ChartError::Refused(ChartRefused::NotOwner))
        ));
        let ours = derive(&ports, &later, chart_name("ours"), writer()).expect("copied");
        choose(&ports, &ours, writer()).expect("chosen");
        away.change(vec![add("mine", None)]).expect("changed");
        // The provided chart has one id wherever tokenprobe runs.
        let line = lineage(&ports, ours.clone()).expect("read");
        assert_eq!(line.cut(), None);
        let fix = id_of(&away.provided, "fix");
        assert_eq!(
            line.account(away.provided.id(), fix).map(Account::id),
            Some(id_of(&ours, "fix"))
        );

        // Where the chart it was copied from is not held, that is told.
        let third = Fixture::new(50_000);
        let ports = third.ports();
        import_chart(&ports, ours.clone()).expect("taken in");
        let line = lineage(&ports, ours).expect("read");
        assert_eq!(line.cut(), Some(later.id()));
        assert_eq!(line.account(third.provided.id(), fix), None);
    }

    #[test]
    fn a_name_is_not_told_while_a_chart_cannot_be_read() {
        let ledger = Fixture::new(1_000);
        let copy = ledger.copied();
        // Another chart of the name lost the version its second follows.
        let mut broken = copy.opening().clone();
        broken.id = ChartId::from_uuid(Uuid::from_u128(77));
        let mut version = copy.revisions()[0].clone();
        version.after = Some(RevisionId::from_uuid(Uuid::from_u128(78)));
        ledger.store.revisions.borrow_mut().push((broken, version));
        let ports = ledger.ports();
        for text in ["mine", "none"] {
            assert!(matches!(
                find(&ports, &ChartRef::Name(chart_name(text))),
                Err(ChartError::NameNotTold { .. })
            ));
        }
        assert_eq!(find(&ports, &ChartRef::Id(copy.id())).expect("found"), copy);
    }

    #[test]
    fn a_chart_the_ledger_does_not_have_is_neither_chosen_nor_changed() {
        let copy = Fixture::new(1_000).copied();
        let away = Fixture::new(9_000);
        let ports = away.ports();
        assert!(matches!(
            choose(&ports, &copy, writer()),
            Err(ChartError::NoChart(_))
        ));
        away.store.workspace.set(match copy.opening().owner {
            Owner::Workspace(id) => Some(id),
            Owner::System => None,
        });
        let asked = vec![add("design", None)];
        assert!(matches!(
            change(&ports, &copy, asked, writer(), Changing::Keep),
            Err(ChartError::NoChart(_))
        ));
        assert!(away.store.revisions.borrow().is_empty());
    }

    #[test]
    fn a_file_that_says_tokenprobe_provides_its_chart_is_taken_only_as_it_is_provided() {
        let ledger = Fixture::new(1_000);
        let ports = ledger.ports();
        let same = import_chart(&ports, ledger.provided.clone()).expect("the same");
        assert_eq!(same.written, 0);
        assert!(ledger.store.revisions.borrow().is_empty());
        let mut opening = ledger.provided.opening().clone();
        opening.id = ChartId::from_uuid(Uuid::from_u128(77));
        let claimed = Chart::new(opening, ledger.provided.revisions().to_vec()).expect("a chart");
        assert!(matches!(
            import_chart(&ports, claimed),
            Err(ChartError::NotProvided(_))
        ));
    }

    #[test]
    fn two_charts_of_one_name_are_told_apart_by_their_ids() {
        let ledger = Fixture::new(1_000);
        let ports = ledger.ports();
        let one = open_chart(&ports, chart_name("mine"), writer()).expect("opened");
        open_chart(&ports, chart_name("mine"), writer()).expect("opened");
        assert!(matches!(
            find(&ports, &ChartRef::Name(chart_name("mine"))),
            Err(ChartError::SeveralCharts(_))
        ));
        assert_eq!(find(&ports, &ChartRef::Id(one.id())).expect("found"), one);
        assert!(matches!(
            find(&ports, &ChartRef::Name(chart_name("none"))),
            Err(ChartError::NoChartNamed(_))
        ));
    }

    #[test]
    fn an_account_of_the_copy_is_retired_and_restored_by_its_id() {
        let ledger = Fixture::new(1_000);
        let copy = ledger.copied();
        let fix = AccountRef::Id(id_of(&copy, "fix"));
        let state = |chart: &Chart| {
            chart
                .account(id_of(&copy, "fix"))
                .map(Account::state)
                .expect("there")
        };
        let gone = ledger
            .change(vec![AskedChange::Retire {
                account: fix.clone(),
            }])
            .expect("retired");
        assert_eq!(state(&gone), AccountState::Retired);
        let back = ledger
            .change(vec![AskedChange::Restore { account: fix }])
            .expect("restored");
        assert_eq!(state(&back), AccountState::Active);
    }
}
