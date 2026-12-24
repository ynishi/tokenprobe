//! The chart of accounts: the accounts calls are labelled with, in a tree, as
//! an aggregate of its own apart from the rules that give them (REQ-41, REQ-42;
//! ADR-137, ADR-147).
//!
//! ```text
//! Chart
//!   ChartOpening { id, name, owner, origin }      what never changes
//!   Revision { id, after, writer, received_at, changes }   one version, written once
//!     first ─after─> next ─after─> … last         one chain
//!   Account { id, name, description, parent, tags, origin, state }
//!     state: Active | Retired | MergedInto(account)
//!
//! Chart::new(opening, revisions)     the chain, every version applied in its order
//!   two versions follow the same one        -> BrokenChart (Branch)
//!   a version the chain does not reach      -> BrokenChart (Unreached)
//!   a version that cannot be applied        -> BrokenChart (Refused)
//! Chart::revised(by, revision)       the chart with one version more, or ChartRefused
//! Chart::at(revision)                the chart as that version left it
//! Chart::read(account)               what a label that names the account is read as
//! Chart::copied(new_id)              the changes that open a copy of the chart
//! Chart::copy_of(source, account)    the copy of an account of the chart copied from
//! Chart::names()                     every name an account has had, and whose it is
//! Chart::draft()                     changes tried one by one before a version
//! Chart::lacking(other)              the versions another place has after these
//!
//! Lineage::of(chart, held)           a chart with the charts it was copied from
//! Lineage::account(chart, account)   an account of one of them, in the chart
//!
//! ChartUse { id, after, chart, .. }  the chart a ledger uses: a chain of choices
//!   last_use(uses)                   the choice that holds
//! ```
//!
//! An account, a chart, a version and a workspace are each named by a UUID that
//! is handed in: nothing here makes one or reads anything out of one. Which
//! version comes after which is what each says it follows, never the order of
//! their ids or of the times they were received.
//!
//! Invariants:
//!
//! - Whether a version may follow the last is [`Chart::revised`] alone, and
//!   [`Chart::new`] goes through the same rules, so a chart read back holds what
//!   a chart being changed holds.
//! - Every change of a version applies or none does.
//! - The parents of accounts make no cycle, and the parent of an active account
//!   is active.
//! - No two accounts of one version have one name, whatever their state, and
//!   none has the name of a place that is not an account (ADR-137).
//! - An account is never taken out of a chart: it is retired or merged. Its id
//!   is never given to another.
//! - An account is merged into an active one, and an active one is merged into
//!   nothing, so following merges always ends.
//! - An account names the one it is a copy of only in a chart that is a copy, and
//!   no two accounts of a chart name the same one.
//! - Only the owner changes a chart. Who else may read it is not known here.
//!
//! # Errors
//!
//! - [`ChartRefused`]: a version is not accepted; nothing of it is applied, and
//!   each variant's message says what to do.
//! - [`BrokenChart`]: the versions kept do not make one chart.

use std::collections::{BTreeMap, BTreeSet};

use uuid::Uuid;

use crate::domain::ids::{WriterName, id_newtype};
use crate::domain::time::Timestamp;

/// Defines an id that is a UUID made outside the domain.
macro_rules! uuid_id {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(Uuid);

        impl $name {
            /// Wraps an id that was made outside the domain.
            pub const fn from_uuid(uuid: Uuid) -> Self {
                Self(uuid)
            }

            /// The wrapped id, for the layers that store and write it.
            pub const fn as_uuid(&self) -> Uuid {
                self.0
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                self.0.fmt(f)
            }
        }
    };
}

uuid_id!(
    /// The id of a chart across its versions.
    ChartId
);
uuid_id!(
    /// The id of one version of a chart.
    RevisionId
);
uuid_id!(
    /// The id of an account: the same through every rename, and never given to
    /// another account.
    AccountId
);
uuid_id!(
    /// The id of a workspace, which owns the charts made in it.
    WorkspaceId
);
uuid_id!(
    /// The id of a choice of the chart a ledger uses.
    ChartUseId
);
id_newtype!(
    /// The name of a chart, for people to choose it by.
    ChartName
);
id_newtype!(
    /// The name of an account, for people to read; it can change.
    AccountName
);
id_newtype!(
    /// A tag of an account, a word the chart's owner chose. Nothing turns on
    /// what it says (REQ-42).
    TagName
);
id_newtype!(
    /// What belongs to an account, in one line, for the person or the agent
    /// that labels.
    AccountDescription
);

/// Who a chart belongs to, and so who alone changes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Owner {
    /// tokenprobe itself: a chart it provides.
    System,
    /// A workspace.
    Workspace(WorkspaceId),
}

/// The chart, and the version of it, that a copy was made from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ChartOrigin {
    /// The chart copied.
    pub chart: ChartId,
    /// The version of it that was copied.
    pub revision: RevisionId,
}

/// What is said of a chart once, when it is opened, and never changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChartOpening {
    /// The id of the chart.
    pub id: ChartId,
    /// Its name.
    pub name: ChartName,
    /// Who it belongs to.
    pub owner: Owner,
    /// What it was copied from; none for a chart that is no copy.
    pub origin: Option<ChartOrigin>,
}

/// An account as it is added to a chart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewAccount {
    /// Its id, not used in the chart before.
    pub id: AccountId,
    /// Its name.
    pub name: AccountName,
    /// What belongs to it, when that was said.
    pub description: Option<AccountDescription>,
    /// The account it is under, none at the top.
    pub parent: Option<AccountId>,
    /// Its tags.
    pub tags: BTreeSet<TagName>,
    /// The account of the chart's origin it is a copy of, when it is one.
    pub origin: Option<AccountId>,
}

/// One change of a version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// An account is added, active.
    Add(NewAccount),
    /// An account has another name; its id stays.
    Rename {
        /// The account.
        account: AccountId,
        /// The name it has from now.
        name: AccountName,
    },
    /// What belongs to an account is said again, or no more.
    Describe {
        /// The account.
        account: AccountId,
        /// The description it has from now.
        description: Option<AccountDescription>,
    },
    /// An account goes under another, with what is under it.
    Move {
        /// The account.
        account: AccountId,
        /// The account it is under from now, none for the top.
        parent: Option<AccountId>,
    },
    /// The tags of an account are these from now.
    SetTags {
        /// The account.
        account: AccountId,
        /// All its tags.
        tags: BTreeSet<TagName>,
    },
    /// An account is read as another from now, and what is under it goes under
    /// that one.
    Merge {
        /// The account that is given no more.
        from: AccountId,
        /// The account it is read as.
        into: AccountId,
    },
    /// An account is given no more.
    Retire {
        /// The account.
        account: AccountId,
    },
    /// An account that was retired or merged is active again.
    Restore {
        /// The account.
        account: AccountId,
    },
}

/// One version of a chart, written once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Revision {
    /// The id of the version.
    pub id: RevisionId,
    /// The version it follows; none for the first.
    pub after: Option<RevisionId>,
    /// Who made it (REQ-61).
    pub writer: WriterName,
    /// When it was received: data, by which nothing is ordered.
    pub received_at: Timestamp,
    /// What it changes, in order.
    pub changes: Vec<Change>,
}

/// Whether an account is given to calls.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AccountState {
    /// It is given.
    Active,
    /// It is given no more; a label that names it still means it.
    Retired,
    /// It is given no more, and a label that names it is read as this one.
    MergedInto(AccountId),
}

/// An account as a version of its chart has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    id: AccountId,
    name: AccountName,
    description: Option<AccountDescription>,
    parent: Option<AccountId>,
    tags: BTreeSet<TagName>,
    origin: Option<AccountId>,
    state: AccountState,
}

impl Account {
    /// Its id.
    pub fn id(&self) -> AccountId {
        self.id
    }

    /// Its name in this version.
    pub fn name(&self) -> &AccountName {
        &self.name
    }

    /// What belongs to it, when that was said.
    pub fn description(&self) -> Option<&AccountDescription> {
        self.description.as_ref()
    }

    /// The account it is under, none at the top.
    pub fn parent(&self) -> Option<AccountId> {
        self.parent
    }

    /// Its tags.
    pub fn tags(&self) -> &BTreeSet<TagName> {
        &self.tags
    }

    /// The account of the chart's origin it is a copy of, when it is one.
    pub fn origin(&self) -> Option<AccountId> {
        self.origin
    }

    /// Whether it is given to calls.
    pub fn state(&self) -> AccountState {
        self.state
    }

    /// Whether it is given to calls: the one state in which it is.
    pub fn is_active(&self) -> bool {
        self.state == AccountState::Active
    }
}

/// What a label that names an account is read as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountReading<'a> {
    /// The account itself, active or retired.
    Itself(&'a Account),
    /// The account it was merged into, at the end of every merge that followed.
    Merged {
        /// The account the label names.
        first: &'a Account,
        /// The account it is read as, active or retired.
        now: &'a Account,
    },
}

impl<'a> AccountReading<'a> {
    /// The account the label is read as.
    pub fn now(self) -> &'a Account {
        match self {
            Self::Itself(now) | Self::Merged { now, .. } => now,
        }
    }
}

/// A place of a call that is not an account: a call no row of the rules covers,
/// and a call a row could not be read against (ADR-137). Each has a name,
/// written where the names of the accounts are written, so no account may have
/// it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NotAnAccount {
    /// No row covers the call.
    Unclassified,
    /// What a row read was not observed (ADR-89).
    NotObserved,
}

impl NotAnAccount {
    /// Every place that is not an account.
    pub const ALL: [NotAnAccount; 2] = [Self::Unclassified, Self::NotObserved];

    /// The name of the place: the one place it is written.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Unclassified => "unclassified",
            Self::NotObserved => "not_observed",
        }
    }

    /// The place named `text`, none when no place that is not an account has
    /// that name.
    pub fn named(text: &str) -> Option<NotAnAccount> {
        Self::ALL.into_iter().find(|place| place.name() == text)
    }
}

/// Why a version is not accepted. Nothing of it is applied.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ChartRefused {
    /// The chart belongs to another.
    #[error("the chart belongs to another; make a copy of it and change the copy")]
    NotOwner,
    /// The version does not follow the last one.
    #[error("the chart was changed since the version this change follows; read it again")]
    Moved,
    /// The id of the version is one the chart has.
    #[error("the chart has a version {0} already")]
    RevisionTaken(RevisionId),
    /// A version after the first changes nothing.
    #[error("the version changes nothing")]
    NoChange,
    /// The id of an added account is one the chart has.
    #[error("the chart has an account {0} already; an id is never used again")]
    AccountTaken(AccountId),
    /// The chart has no account of this id.
    #[error("the chart has no account {0}")]
    UnknownAccount(AccountId),
    /// The account is not active, and the change needs one that is.
    #[error("the account \"{}\" is not active; restore it first", .0.as_str())]
    NotActive(AccountName),
    /// The account is active already.
    #[error("the account \"{}\" is active", .0.as_str())]
    AlreadyActive(AccountName),
    /// Another account of the chart has the name, whatever its state.
    #[error("the chart has an account named \"{}\"; rename that one or choose another name", .0.as_str())]
    NameTaken(AccountName),
    /// The name is written for a call that has no account (ADR-137).
    #[error("\"{}\" is written for what has no account; choose another name", .0.as_str())]
    ReservedName(AccountName),
    /// The account would be under itself.
    #[error("the account \"{}\" would be under itself", .0.as_str())]
    Cycle(AccountName),
    /// The account is to be merged into itself.
    #[error("the account \"{}\" cannot be merged into itself", .0.as_str())]
    IntoItself(AccountName),
    /// An account is said to be a copy, and the chart is none, or has another
    /// copy of the same account.
    #[error(
        "the account \"{}\" names an account it was copied from, which only a copied chart can have, and once each", .0.as_str()
    )]
    WrongOrigin(AccountName),
    /// Active accounts are under the account to be retired.
    #[error("the account \"{}\" has active accounts under it; move, merge or retire them first", .0.as_str())]
    HasChildren(AccountName),
}

/// Why the versions kept do not make one chart.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BrokenChart {
    /// No version is the first.
    #[error("the chart {0} has no first version")]
    NoFirst(ChartId),
    /// Two versions follow the same one.
    #[error("the chart {chart} has two versions that follow the same one: {first} and {second}")]
    Branch {
        /// The chart.
        chart: ChartId,
        /// One of the two.
        first: RevisionId,
        /// The other.
        second: RevisionId,
    },
    /// A version follows one the chain does not reach.
    #[error("the version {revision} of the chart {chart} follows one that is not kept")]
    Unreached {
        /// The chart.
        chart: ChartId,
        /// The version.
        revision: RevisionId,
    },
    /// A version cannot be applied to the one before it.
    #[error("the version {revision} of the chart {chart} cannot be read")]
    Refused {
        /// The chart.
        chart: ChartId,
        /// The version.
        revision: RevisionId,
        /// Why.
        #[source]
        why: ChartRefused,
    },
}

/// A chart of accounts with every version it went through.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chart {
    opening: ChartOpening,
    /// In the order of the chain; one or more.
    revisions: Vec<Revision>,
    last: RevisionId,
    /// As the last version has them.
    accounts: BTreeMap<AccountId, Account>,
}

impl Chart {
    /// The chart the versions kept make, in whatever order they are given.
    ///
    /// # Errors
    ///
    /// [`BrokenChart`]: they are not one chain, or one cannot be applied.
    pub fn new(opening: ChartOpening, revisions: Vec<Revision>) -> Result<Chart, BrokenChart> {
        let chart = opening.id;
        let mut next: BTreeMap<Option<RevisionId>, Revision> = BTreeMap::new();
        for revision in revisions {
            let second = revision.id;
            if let Some(first) = next.insert(revision.after, revision) {
                return Err(BrokenChart::Branch {
                    chart,
                    first: first.id,
                    second,
                });
            }
        }
        let first = next.remove(&None).ok_or(BrokenChart::NoFirst(chart))?;
        let mut built = Chart::opened(opening, first)?;
        while let Some(revision) = next.remove(&Some(built.last)) {
            let id = revision.id;
            built = built
                .followed_by(revision)
                .map_err(|why| BrokenChart::Refused {
                    chart,
                    revision: id,
                    why,
                })?;
        }
        match next.into_values().next() {
            Some(left) => Err(BrokenChart::Unreached {
                chart,
                revision: left.id,
            }),
            None => Ok(built),
        }
    }

    /// The chart its first version makes. The first may change nothing: a chart
    /// can be opened empty.
    fn opened(opening: ChartOpening, first: Revision) -> Result<Chart, BrokenChart> {
        let accounts = applied(&BTreeMap::new(), &first.changes)
            .and_then(|accounts| with_origins(&opening, accounts))
            .map_err(|why| BrokenChart::Refused {
                chart: opening.id,
                revision: first.id,
                why,
            })?;
        Ok(Chart {
            opening,
            last: first.id,
            revisions: vec![first],
            accounts,
        })
    }

    /// The chart with `revision` after its last version, asked for by `by`.
    ///
    /// # Errors
    ///
    /// [`ChartRefused`]: `by` is not the owner, the version does not follow the
    /// last, one of its changes does not apply, or they leave every account as it
    /// was.
    pub fn revised(&self, by: Owner, revision: Revision) -> Result<Chart, ChartRefused> {
        if by != self.opening.owner {
            return Err(ChartRefused::NotOwner);
        }
        let revised = self.followed_by(revision)?;
        // Asked of a new version only: one that is kept is read whatever it is.
        if revised.accounts == self.accounts {
            return Err(ChartRefused::NoChange);
        }
        Ok(revised)
    }

    fn followed_by(&self, revision: Revision) -> Result<Chart, ChartRefused> {
        if self.revisions.iter().any(|kept| kept.id == revision.id) {
            return Err(ChartRefused::RevisionTaken(revision.id));
        }
        if revision.after != Some(self.last) {
            return Err(ChartRefused::Moved);
        }
        if revision.changes.is_empty() {
            return Err(ChartRefused::NoChange);
        }
        let accounts = with_origins(&self.opening, applied(&self.accounts, &revision.changes)?)?;
        let mut revisions = self.revisions.clone();
        let last = revision.id;
        revisions.push(revision);
        Ok(Chart {
            opening: self.opening.clone(),
            revisions,
            last,
            accounts,
        })
    }

    /// The chart as it is now, to try changes on one by one before they are made
    /// a version.
    pub fn draft(&self) -> ChartDraft {
        ChartDraft {
            accounts: self.accounts.clone(),
            changes: Vec::new(),
        }
    }

    /// The versions `other` has after the ones this has, so that the same chart
    /// kept in two places can be brought up to date: none when `other` is no
    /// further.
    ///
    /// # Errors
    ///
    /// [`ChartsDiffer`]: they are not one chart, or one was changed in both
    /// places.
    pub fn lacking<'b>(&self, other: &'b Chart) -> Result<&'b [Revision], ChartsDiffer> {
        if self.opening != other.opening {
            return Err(ChartsDiffer::Opening(self.id()));
        }
        let parted = self
            .revisions
            .iter()
            .zip(&other.revisions)
            .find(|(one, another)| one != another);
        if let Some((_, another)) = parted {
            return Err(ChartsDiffer::Version {
                chart: self.id(),
                revision: another.id,
            });
        }
        Ok(other
            .revisions
            .get(self.revisions.len()..)
            .unwrap_or_default())
    }

    /// What was said of the chart when it was opened.
    pub fn opening(&self) -> &ChartOpening {
        &self.opening
    }

    /// The id of the chart.
    pub fn id(&self) -> ChartId {
        self.opening.id
    }

    /// The last version: the one a change follows and a label is given under.
    pub fn last(&self) -> RevisionId {
        self.last
    }

    /// Every version, first to last.
    pub fn revisions(&self) -> &[Revision] {
        &self.revisions
    }

    /// Every account, whatever its state, in the order of their ids.
    pub fn accounts(&self) -> impl Iterator<Item = &Account> {
        self.accounts.values()
    }

    /// The account `id`, whatever its state.
    pub fn account(&self, id: AccountId) -> Option<&Account> {
        self.accounts.get(&id)
    }

    /// The account named `name` now, whatever its state.
    pub fn named(&self, name: &AccountName) -> Option<&Account> {
        self.accounts.values().find(|account| &account.name == name)
    }

    /// Every name an account has had in this chart, with the account that had it
    /// last: a word written down under an old name still finds its account.
    pub fn names(&self) -> BTreeMap<&AccountName, AccountId> {
        self.revisions
            .iter()
            .flat_map(|revision| &revision.changes)
            .filter_map(|change| match change {
                Change::Add(new) => Some((&new.name, new.id)),
                Change::Rename { account, name } => Some((name, *account)),
                _ => None,
            })
            .collect()
    }

    /// The account of this chart that is the copy of what `account` was read as
    /// in `source` when this chart was copied from it; none when it was not
    /// copied, or `source` is not what this chart was copied from.
    pub fn copy_of(&self, source: &Chart, account: AccountId) -> Option<AccountId> {
        let origin = self.opening.origin?;
        if origin.chart != source.id() {
            return None;
        }
        let then = source.at(origin.revision)?;
        let copied = then.read(account)?.now().id;
        self.accounts
            .values()
            .find(|own| own.origin == Some(copied))
            .map(|own| own.id)
    }

    /// The accounts from `id` to the top, `id` first; empty when the chart has
    /// no such account.
    pub fn path(&self, id: AccountId) -> Vec<&Account> {
        path_in(&self.accounts, id)
    }

    /// What a label that names `id` is read as under the last version, whatever
    /// version it was given under; none when the chart never had the account.
    pub fn read(&self, id: AccountId) -> Option<AccountReading<'_>> {
        let first = self.accounts.get(&id)?;
        let mut now = first;
        while let AccountState::MergedInto(into) = now.state {
            now = self.accounts.get(&into)?;
        }
        Some(if now.id == first.id {
            AccountReading::Itself(first)
        } else {
            AccountReading::Merged { first, now }
        })
    }

    /// The chart as the version `revision` left it; none when the chart has no
    /// such version.
    pub fn at(&self, revision: RevisionId) -> Option<Chart> {
        let end = self.revisions.iter().position(|kept| kept.id == revision)?;
        Chart::new(self.opening.clone(), self.revisions[..=end].to_vec()).ok()
    }

    /// The changes that open a copy of the chart as it is now: each active
    /// account under an id of its own from `new_id`, naming the one it is a copy
    /// of, a parent before what is under it.
    pub fn copied(&self, mut new_id: impl FnMut() -> AccountId) -> Vec<Change> {
        let mut active: Vec<&Account> = self.accounts.values().filter(|a| a.is_active()).collect();
        active.sort_by_key(|account| self.path(account.id).len());
        let mut ids: BTreeMap<AccountId, AccountId> = BTreeMap::new();
        active
            .into_iter()
            .map(|account| {
                let id = new_id();
                ids.insert(account.id, id);
                Change::Add(NewAccount {
                    id,
                    name: account.name.clone(),
                    description: account.description.clone(),
                    parent: account.parent.and_then(|parent| ids.get(&parent).copied()),
                    tags: account.tags.clone(),
                    origin: Some(account.id),
                })
            })
            .collect()
    }
}

/// A chart with the charts it was copied from, one copy after another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lineage {
    chart: Chart,
    /// The chart it was copied from, then the one that was copied from, and on.
    sources: Vec<Chart>,
    cut: Option<ChartId>,
}

impl Lineage {
    /// The lineage of `chart`, `held` giving a chart by its id, none when it is
    /// not held.
    ///
    /// # Errors
    ///
    /// Those of `held`.
    pub fn of<E>(
        chart: Chart,
        mut held: impl FnMut(ChartId) -> Result<Option<Chart>, E>,
    ) -> Result<Lineage, E> {
        let mut seen = BTreeSet::from([chart.id()]);
        let mut sources: Vec<Chart> = Vec::new();
        let mut cut = None;
        while let Some(origin) = sources.last().unwrap_or(&chart).opening.origin {
            // What a file says of its origin can come back to a chart met before.
            let source = if seen.insert(origin.chart) {
                held(origin.chart)?.filter(|source| source.at(origin.revision).is_some())
            } else {
                None
            };
            match source {
                Some(source) => sources.push(source),
                None => {
                    cut = Some(origin.chart);
                    break;
                }
            }
        }
        Ok(Lineage {
            chart,
            sources,
            cut,
        })
    }

    /// The chart whose lineage it is.
    pub fn chart(&self) -> &Chart {
        &self.chart
    }

    /// The chart that the last one reached was copied from, when it is not held
    /// in the version that was copied: what comes before it is not known.
    pub fn cut(&self) -> Option<ChartId> {
        self.cut
    }

    /// The account of the chart that is `account` of the chart `of`: itself, or
    /// what was copied from it through each copy. None when a copy on the way
    /// does not have it, or `of` is not of the lineage.
    pub fn account(&self, of: ChartId, account: AccountId) -> Option<&Account> {
        let line: Vec<&Chart> = std::iter::once(&self.chart).chain(&self.sources).collect();
        let at = line.iter().position(|chart| chart.id() == of)?;
        let own = line[..=at]
            .windows(2)
            .rev()
            .try_fold(account, |account, pair| pair[0].copy_of(pair[1], account))?;
        self.chart.account(own)
    }
}

/// Changes being put together, each tried on the chart as those before it leave
/// it. It holds nothing [`Chart::revised`] does not check again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChartDraft {
    accounts: BTreeMap<AccountId, Account>,
    changes: Vec<Change>,
}

impl ChartDraft {
    /// Tries `change` after those before it.
    ///
    /// # Errors
    ///
    /// [`ChartRefused`]: it does not apply, and the draft is as it was.
    pub fn change(&mut self, change: Change) -> Result<(), ChartRefused> {
        self.accounts = applied(&self.accounts, std::slice::from_ref(&change))?;
        self.changes.push(change);
        Ok(())
    }

    /// The account `id`, as the changes leave it.
    pub fn account(&self, id: AccountId) -> Option<&Account> {
        self.accounts.get(&id)
    }

    /// The account named `name`, as the changes leave it, whatever its state.
    pub fn named(&self, name: &AccountName) -> Option<&Account> {
        self.accounts.values().find(|account| &account.name == name)
    }

    /// The changes, in order.
    pub fn into_changes(self) -> Vec<Change> {
        self.changes
    }
}

/// Why the same chart kept in two places cannot be brought together.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ChartsDiffer {
    /// What was said when the chart was opened is not the same.
    #[error("the chart {0} is there already with another name, owner or origin")]
    Opening(ChartId),
    /// The chart was changed in both places after the same version.
    #[error(
        "the chart {chart} was changed here and there after one version; the version {revision} is not one this one has"
    )]
    Version {
        /// The chart.
        chart: ChartId,
        /// The first version that is not the same.
        revision: RevisionId,
    },
}

/// A choice of the chart a ledger uses, kept as a fact that follows the last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChartUse {
    /// The id of the choice.
    pub id: ChartUseId,
    /// The choice it follows; none for the first.
    pub after: Option<ChartUseId>,
    /// The chart used from now.
    pub chart: ChartId,
    /// Who chose it (REQ-61).
    pub writer: WriterName,
    /// When it was received: data, by which nothing is ordered.
    pub received_at: Timestamp,
}

/// The choices kept do not make one chain.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the choices of a chart kept in the ledger are not one chain; the choice {0} is not in it")]
pub struct BrokenUses(pub ChartUseId);

/// The last of the choices `uses`, given in whatever order; none when no chart
/// was chosen.
///
/// # Errors
///
/// [`BrokenUses`]: two choices follow one, or one follows a choice that is not
/// kept.
pub fn last_use(uses: Vec<ChartUse>) -> Result<Option<ChartUse>, BrokenUses> {
    let mut next: BTreeMap<Option<ChartUseId>, ChartUse> = BTreeMap::new();
    for one in uses {
        let id = one.id;
        if next.insert(one.after, one).is_some() {
            return Err(BrokenUses(id));
        }
    }
    let mut last = next.remove(&None);
    while let Some(following) = last.as_ref().and_then(|one| next.remove(&Some(one.id))) {
        last = Some(following);
    }
    match next.into_values().next() {
        Some(left) => Err(BrokenUses(left.id)),
        None => Ok(last),
    }
}

/// The accounts from `id` to the top. The parents make no cycle, so it ends.
fn path_in(accounts: &BTreeMap<AccountId, Account>, id: AccountId) -> Vec<&Account> {
    let mut path = Vec::new();
    let mut at = accounts.get(&id);
    while let Some(account) = at {
        path.push(account);
        at = account.parent.and_then(|parent| accounts.get(&parent));
    }
    path
}

/// The accounts after `changes`, or why one of them does not apply.
fn applied(
    before: &BTreeMap<AccountId, Account>,
    changes: &[Change],
) -> Result<BTreeMap<AccountId, Account>, ChartRefused> {
    let mut accounts = before.clone();
    for change in changes {
        apply(&mut accounts, change)?;
    }
    Ok(accounts)
}

fn apply(accounts: &mut BTreeMap<AccountId, Account>, change: &Change) -> Result<(), ChartRefused> {
    match change {
        Change::Add(new) => {
            if accounts.contains_key(&new.id) {
                return Err(ChartRefused::AccountTaken(new.id));
            }
            free_name(accounts, &new.name, new.id)?;
            if let Some(parent) = new.parent {
                active(accounts, parent)?;
            }
            accounts.insert(
                new.id,
                Account {
                    id: new.id,
                    name: new.name.clone(),
                    description: new.description.clone(),
                    parent: new.parent,
                    tags: new.tags.clone(),
                    origin: new.origin,
                    state: AccountState::Active,
                },
            );
        }
        // An account that is given no more can be renamed, which frees its name.
        Change::Rename { account, name } => {
            free_name(accounts, name, *account)?;
            held(accounts, *account)?.name = name.clone();
        }
        Change::Describe {
            account,
            description,
        } => {
            active(accounts, *account)?;
            held(accounts, *account)?.description = description.clone();
        }
        Change::Move { account, parent } => {
            let name = active(accounts, *account)?.name.clone();
            if let Some(parent) = parent {
                active(accounts, *parent)?;
                if is_under(accounts, *parent, *account) {
                    return Err(ChartRefused::Cycle(name));
                }
            }
            held(accounts, *account)?.parent = *parent;
        }
        Change::SetTags { account, tags } => {
            active(accounts, *account)?;
            held(accounts, *account)?.tags = tags.clone();
        }
        Change::Merge { from, into } => {
            let name = active(accounts, *from)?.name.clone();
            active(accounts, *into)?;
            if from == into {
                return Err(ChartRefused::IntoItself(name));
            }
            // What is under `from` goes under `into`, which would then be under
            // itself.
            if is_under(accounts, *into, *from) {
                return Err(ChartRefused::Cycle(name));
            }
            for account in accounts.values_mut() {
                if account.parent == Some(*from) {
                    account.parent = Some(*into);
                }
            }
            held(accounts, *from)?.state = AccountState::MergedInto(*into);
        }
        Change::Retire { account } => {
            let name = active(accounts, *account)?.name.clone();
            if accounts
                .values()
                .any(|child| child.parent == Some(*account) && child.is_active())
            {
                return Err(ChartRefused::HasChildren(name));
            }
            held(accounts, *account)?.state = AccountState::Retired;
        }
        Change::Restore { account } => {
            let found = held(accounts, *account)?;
            if found.is_active() {
                return Err(ChartRefused::AlreadyActive(found.name.clone()));
            }
            if let Some(parent) = found.parent {
                active(accounts, parent)?;
            }
            held(accounts, *account)?.state = AccountState::Active;
        }
    }
    Ok(())
}

/// `accounts`, when what they say of the accounts they are copies of can be so
/// in a chart opened as `opening` says.
fn with_origins(
    opening: &ChartOpening,
    accounts: BTreeMap<AccountId, Account>,
) -> Result<BTreeMap<AccountId, Account>, ChartRefused> {
    let mut seen = BTreeSet::new();
    let wrong = accounts.values().find(|account| {
        account
            .origin
            .is_some_and(|origin| opening.origin.is_none() || !seen.insert(origin))
    });
    match wrong {
        Some(account) => Err(ChartRefused::WrongOrigin(account.name.clone())),
        None => Ok(accounts),
    }
}

/// The account `id`, to change it.
fn held(
    accounts: &mut BTreeMap<AccountId, Account>,
    id: AccountId,
) -> Result<&mut Account, ChartRefused> {
    accounts
        .get_mut(&id)
        .ok_or(ChartRefused::UnknownAccount(id))
}

/// The account `id`, when it is active.
fn active(
    accounts: &BTreeMap<AccountId, Account>,
    id: AccountId,
) -> Result<&Account, ChartRefused> {
    let account = accounts.get(&id).ok_or(ChartRefused::UnknownAccount(id))?;
    if account.is_active() {
        Ok(account)
    } else {
        Err(ChartRefused::NotActive(account.name.clone()))
    }
}

/// Whether `id` is `above` or under it.
fn is_under(accounts: &BTreeMap<AccountId, Account>, id: AccountId, above: AccountId) -> bool {
    path_in(accounts, id)
        .iter()
        .any(|account| account.id == above)
}

/// Whether `name` can be the name of the account `of`.
fn free_name(
    accounts: &BTreeMap<AccountId, Account>,
    name: &AccountName,
    of: AccountId,
) -> Result<(), ChartRefused> {
    if NotAnAccount::named(name.as_str()).is_some() {
        return Err(ChartRefused::ReservedName(name.clone()));
    }
    if accounts
        .values()
        .any(|account| &account.name == name && account.id != of)
    {
        return Err(ChartRefused::NameTaken(name.clone()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: Owner = Owner::Workspace(WorkspaceId::from_uuid(Uuid::from_u128(7)));

    fn id(n: u128) -> AccountId {
        AccountId::from_uuid(Uuid::from_u128(n))
    }

    fn revision_id(n: u128) -> RevisionId {
        RevisionId::from_uuid(Uuid::from_u128(n))
    }

    fn name(text: &str) -> AccountName {
        AccountName::try_from(text).expect("valid")
    }

    fn add(n: u128, text: &str, parent: Option<u128>) -> Change {
        Change::Add(NewAccount {
            id: id(n),
            name: name(text),
            description: None,
            parent: parent.map(id),
            tags: BTreeSet::new(),
            origin: None,
        })
    }

    fn rename(n: u128, text: &str) -> Change {
        Change::Rename {
            account: id(n),
            name: name(text),
        }
    }

    fn merge(from: u128, into: u128) -> Change {
        Change::Merge {
            from: id(from),
            into: id(into),
        }
    }

    fn move_to(n: u128, parent: Option<u128>) -> Change {
        Change::Move {
            account: id(n),
            parent: parent.map(id),
        }
    }

    fn retire(n: u128) -> Change {
        Change::Retire { account: id(n) }
    }

    fn restore(n: u128) -> Change {
        Change::Restore { account: id(n) }
    }

    fn revision(n: u128, after: Option<u128>, changes: Vec<Change>) -> Revision {
        Revision {
            id: revision_id(n),
            after: after.map(revision_id),
            writer: WriterName::try_from("tester").expect("valid"),
            // Later versions are given earlier times: no order is read from it.
            received_at: Timestamp::from_unix_nanos(1_000 - i64::try_from(n).expect("small")),
            changes,
        }
    }

    fn opening(owner: Owner) -> ChartOpening {
        ChartOpening {
            id: ChartId::from_uuid(Uuid::from_u128(100)),
            name: ChartName::try_from("mine").expect("valid"),
            owner,
            origin: None,
        }
    }

    /// work (1) > feat (2), fix (3); overhead (4).
    fn chart() -> Chart {
        Chart::new(
            opening(HOME),
            vec![revision(
                1,
                None,
                vec![
                    add(1, "work", None),
                    add(2, "feat", Some(1)),
                    add(3, "fix", Some(1)),
                    add(4, "overhead", None),
                ],
            )],
        )
        .expect("a chart")
    }

    /// `chart` with one version more, whose id is one more than how many it has.
    fn then(chart: &Chart, changes: Vec<Change>) -> Result<Chart, ChartRefused> {
        let n = u128::try_from(chart.revisions().len()).expect("small") + 1;
        chart.revised(HOME, revision(n, Some(n - 1), changes))
    }

    fn state(chart: &Chart, n: u128) -> AccountState {
        chart.account(id(n)).expect("the account").state()
    }

    #[test]
    fn a_rename_keeps_the_id_so_a_label_given_before_names_the_same_account() {
        let renamed = then(&chart(), vec![rename(3, "bugfix")]).expect("renamed");
        let Some(AccountReading::Itself(account)) = renamed.read(id(3)) else {
            panic!("the account itself");
        };
        assert_eq!(account.name(), &name("bugfix"));
        // The name it had when a label was given is read from that version.
        let before = renamed.at(revision_id(1)).expect("the first version");
        assert_eq!(before.account(id(3)).expect("there").name(), &name("fix"));
        assert_eq!(before, chart());
        assert!(renamed.at(revision_id(9)).is_none());
    }

    #[test]
    fn a_merged_account_is_read_as_the_end_of_the_merges_and_names_the_first() {
        let merged = then(&chart(), vec![merge(3, 2)]).expect("merged");
        let twice = then(&merged, vec![merge(2, 4)]).expect("merged again");
        let Some(AccountReading::Merged { first, now }) = twice.read(id(3)) else {
            panic!("a merged account");
        };
        assert_eq!((first.id(), now.id()), (id(3), id(4)));
        // The end of the merges can be retired later: it is still what is meant.
        let retired = then(&twice, vec![retire(4)]).expect("retired");
        let Some(AccountReading::Merged { now, .. }) = retired.read(id(3)) else {
            panic!("a merged account");
        };
        assert_eq!(now.state(), AccountState::Retired);
        assert!(twice.read(id(99)).is_none());
    }

    #[test]
    fn a_merge_takes_what_is_under_the_account_along_and_never_makes_a_cycle() {
        let merged = then(&chart(), vec![merge(1, 4)]).expect("merged");
        assert_eq!(merged.account(id(2)).expect("there").parent(), Some(id(4)));
        assert_eq!(
            then(&chart(), vec![merge(1, 2)]),
            Err(ChartRefused::Cycle(name("work")))
        );
        assert_eq!(
            then(&chart(), vec![merge(2, 2)]),
            Err(ChartRefused::IntoItself(name("feat")))
        );
        // What was merged away is not merged into.
        assert_eq!(
            then(&merged, vec![merge(4, 1)]),
            Err(ChartRefused::NotActive(name("work")))
        );
    }

    #[test]
    fn a_merge_undone_and_made_the_other_way_still_ends() {
        let there = then(&chart(), vec![merge(2, 3)]).expect("merged");
        let back = then(&there, vec![restore(2), merge(3, 2)]).expect("the other way");
        assert!(matches!(
            back.read(id(3)),
            Some(AccountReading::Merged { now, .. }) if now.id() == id(2)
        ));
        assert!(matches!(back.read(id(2)), Some(AccountReading::Itself(_))));
    }

    #[test]
    fn an_account_is_not_moved_under_itself_nor_under_one_that_is_not_active() {
        assert_eq!(
            then(&chart(), vec![move_to(1, Some(2))]),
            Err(ChartRefused::Cycle(name("work")))
        );
        assert_eq!(
            then(&chart(), vec![move_to(1, Some(1))]),
            Err(ChartRefused::Cycle(name("work")))
        );
        assert_eq!(
            then(&chart(), vec![retire(4), move_to(2, Some(4))]),
            Err(ChartRefused::NotActive(name("overhead")))
        );
        let top = then(&chart(), vec![move_to(2, None)]).expect("moved");
        assert_eq!(top.path(id(2)).len(), 1);
    }

    #[test]
    fn a_name_is_held_by_one_account_whatever_its_state_and_never_a_reserved_one() {
        let retired = then(&chart(), vec![retire(3)]).expect("retired");
        assert_eq!(
            then(&retired, vec![add(5, "fix", None)]),
            Err(ChartRefused::NameTaken(name("fix")))
        );
        // Renaming the one that has it frees the name.
        let freed = then(&retired, vec![rename(3, "fix-old"), add(5, "fix", None)]);
        assert_eq!(
            freed.expect("freed").named(&name("fix")).map(Account::id),
            Some(id(5))
        );
        assert_eq!(
            then(&chart(), vec![rename(2, "fix")]),
            Err(ChartRefused::NameTaken(name("fix")))
        );
        for reserved in ["unclassified", "not_observed"] {
            assert_eq!(
                then(&chart(), vec![add(5, reserved, None)]),
                Err(ChartRefused::ReservedName(name(reserved)))
            );
            assert_eq!(
                then(&chart(), vec![rename(2, reserved)]),
                Err(ChartRefused::ReservedName(name(reserved)))
            );
        }
    }

    #[test]
    fn an_account_with_active_accounts_under_it_is_not_retired_and_comes_back_under_an_active_one()
    {
        assert_eq!(
            then(&chart(), vec![retire(1)]),
            Err(ChartRefused::HasChildren(name("work")))
        );
        let gone = then(&chart(), vec![retire(2), retire(3), retire(1)]).expect("retired");
        assert_eq!(state(&gone, 1), AccountState::Retired);
        assert_eq!(
            then(&gone, vec![restore(2)]),
            Err(ChartRefused::NotActive(name("work")))
        );
        let back = then(&gone, vec![restore(1), restore(2)]).expect("restored");
        assert_eq!(state(&back, 2), AccountState::Active);
        assert_eq!(
            then(&back, vec![restore(2)]),
            Err(ChartRefused::AlreadyActive(name("feat")))
        );
    }

    #[test]
    fn a_version_applies_whole_or_not_at_all() {
        let before = chart();
        assert_eq!(
            then(&before, vec![rename(2, "feature"), retire(1)]),
            Err(ChartRefused::HasChildren(name("work")))
        );
        assert_eq!(before, chart());
        assert_eq!(then(&before, Vec::new()), Err(ChartRefused::NoChange));
        assert_eq!(
            then(&before, vec![add(2, "again", None)]),
            Err(ChartRefused::AccountTaken(id(2)))
        );
        assert_eq!(
            then(&before, vec![retire(99)]),
            Err(ChartRefused::UnknownAccount(id(99)))
        );
    }

    #[test]
    fn only_the_owner_changes_a_chart_and_only_after_its_last_version() {
        let chart = chart();
        let other = Owner::Workspace(WorkspaceId::from_uuid(Uuid::from_u128(8)));
        let change = || revision(2, Some(1), vec![retire(4)]);
        assert_eq!(chart.revised(other, change()), Err(ChartRefused::NotOwner));
        let provided = Chart::new(opening(Owner::System), chart.revisions().to_vec());
        assert_eq!(
            provided.expect("a chart").revised(HOME, change()),
            Err(ChartRefused::NotOwner)
        );
        let changed = chart.revised(HOME, change()).expect("changed");
        // A second writer who read the first version is told.
        assert_eq!(
            changed.revised(HOME, revision(3, Some(1), vec![retire(3)])),
            Err(ChartRefused::Moved)
        );
        assert_eq!(
            changed.revised(HOME, revision(1, Some(2), vec![retire(3)])),
            Err(ChartRefused::RevisionTaken(revision_id(1)))
        );
    }

    #[test]
    fn the_versions_kept_make_the_chart_in_whatever_order_they_are_read() {
        let changed = then(&chart(), vec![merge(3, 2)]).expect("merged");
        let changed = then(&changed, vec![rename(2, "feature")]).expect("renamed");
        let mut kept = changed.revisions().to_vec();
        kept.reverse();
        assert_eq!(Chart::new(opening(HOME), kept), Ok(changed));
    }

    #[test]
    fn versions_that_are_not_one_chain_are_told_and_never_passed_over() {
        let chart_id = opening(HOME).id;
        let first = || revision(1, None, vec![add(1, "work", None)]);
        assert_eq!(
            Chart::new(opening(HOME), Vec::new()),
            Err(BrokenChart::NoFirst(chart_id))
        );
        assert_eq!(
            Chart::new(
                opening(HOME),
                vec![
                    first(),
                    revision(2, Some(1), vec![rename(1, "a")]),
                    revision(3, Some(1), vec![rename(1, "b")]),
                ],
            ),
            Err(BrokenChart::Branch {
                chart: chart_id,
                first: revision_id(2),
                second: revision_id(3),
            })
        );
        assert_eq!(
            Chart::new(
                opening(HOME),
                vec![first(), revision(4, Some(3), vec![rename(1, "a")])],
            ),
            Err(BrokenChart::Unreached {
                chart: chart_id,
                revision: revision_id(4),
            })
        );
        assert_eq!(
            Chart::new(
                opening(HOME),
                vec![first(), revision(2, Some(1), vec![retire(9)])],
            ),
            Err(BrokenChart::Refused {
                chart: chart_id,
                revision: revision_id(2),
                why: ChartRefused::UnknownAccount(id(9)),
            })
        );
    }

    #[test]
    fn a_copy_has_ids_of_its_own_names_its_sources_and_leaves_out_what_is_not_active() {
        let source = then(&chart(), vec![retire(4)]).expect("retired");
        let mut next = 1_000;
        let changes = source.copied(|| {
            next += 1;
            id(next)
        });
        let copy = Chart::new(
            ChartOpening {
                id: ChartId::from_uuid(Uuid::from_u128(200)),
                origin: Some(ChartOrigin {
                    chart: source.id(),
                    revision: source.last(),
                }),
                ..opening(HOME)
            },
            vec![revision(50, None, changes)],
        )
        .expect("a copy");
        assert_eq!(copy.accounts().count(), 3);
        assert!(copy.named(&name("overhead")).is_none());
        for account in copy.accounts() {
            let from = source
                .account(account.origin().expect("a source"))
                .expect("there");
            assert_ne!(account.id(), from.id());
            assert_eq!(account.name(), from.name());
        }
        let fix = copy.named(&name("fix")).expect("fix");
        let names: Vec<&str> = copy
            .path(fix.id())
            .into_iter()
            .map(|account| account.name().as_str())
            .collect();
        assert_eq!(names, ["fix", "work"]);
        // A change of the source changes no copy.
        assert_eq!(source.read(fix.id()), None);
    }

    #[test]
    fn a_version_that_leaves_every_account_as_it_was_is_refused_and_one_kept_is_read() {
        let same = vec![rename(3, "fix")];
        assert_eq!(then(&chart(), same.clone()), Err(ChartRefused::NoChange));
        let mut kept = chart().revisions().to_vec();
        kept.push(revision(2, Some(1), same));
        assert!(Chart::new(opening(HOME), kept).is_ok());
    }

    #[test]
    fn an_account_is_a_copy_only_in_a_copied_chart_and_of_one_account_once() {
        let copy = |n: u128, text: &str| {
            Change::Add(NewAccount {
                id: id(n),
                name: name(text),
                description: None,
                parent: None,
                tags: BTreeSet::new(),
                origin: Some(id(50)),
            })
        };
        assert_eq!(
            then(&chart(), vec![copy(9, "design")]),
            Err(ChartRefused::WrongOrigin(name("design")))
        );
        let mut copied = opening(HOME);
        copied.origin = Some(ChartOrigin {
            chart: ChartId::from_uuid(Uuid::from_u128(200)),
            revision: revision_id(5),
        });
        let first = Chart::new(copied, vec![revision(1, None, vec![copy(9, "design")])]);
        assert_eq!(
            then(&first.expect("a copy"), vec![copy(10, "drawing")]),
            Err(ChartRefused::WrongOrigin(name("drawing")))
        );
    }

    #[test]
    fn a_chart_can_be_opened_empty() {
        let empty = Chart::new(opening(HOME), vec![revision(1, None, Vec::new())]);
        assert_eq!(empty.expect("a chart").accounts().count(), 0);
    }

    #[test]
    fn the_places_that_are_not_an_account_have_one_name_each_and_are_found_by_it() {
        assert_eq!(
            NotAnAccount::ALL.map(NotAnAccount::name),
            ["unclassified", "not_observed"]
        );
        for place in NotAnAccount::ALL {
            assert_eq!(NotAnAccount::named(place.name()), Some(place));
        }
        for text in ["feat", "Unclassified", "", "not_observed_yet"] {
            assert_eq!(NotAnAccount::named(text), None);
        }
    }

    #[test]
    fn a_draft_reads_each_change_after_those_before_it_and_keeps_none_that_is_refused() {
        let chart = chart();
        let mut draft = chart.draft();
        draft.change(add(5, "design", Some(1))).expect("added");
        assert_eq!(
            draft.change(add(6, "design", None)),
            Err(ChartRefused::NameTaken(name("design")))
        );
        draft.change(add(6, "sketch", Some(5))).expect("under it");
        assert_eq!(draft.named(&name("sketch")).map(Account::id), Some(id(6)));
        assert!(draft.account(id(5)).is_some());
        assert!(chart.account(id(5)).is_none());
        let changed = then(&chart, draft.into_changes()).expect("a version");
        assert_eq!(changed.path(id(6)).len(), 3);
    }

    #[test]
    fn a_chart_kept_in_two_places_lacks_the_later_versions_or_differs() {
        let here = chart();
        let there = then(&here, vec![retire(4)]).expect("changed");
        assert_eq!(here.lacking(&there), Ok(&there.revisions()[1..]));
        assert_eq!(there.lacking(&here), Ok(&[][..]));
        assert_eq!(there.lacking(&there), Ok(&[][..]));
        let otherwise = then(&here, vec![retire(3)]).expect("changed");
        assert_eq!(
            there.lacking(&otherwise),
            Err(ChartsDiffer::Version {
                chart: here.id(),
                revision: revision_id(2),
            })
        );
        let owned = Chart::new(opening(Owner::System), here.revisions().to_vec());
        assert_eq!(
            here.lacking(&owned.expect("a chart")),
            Err(ChartsDiffer::Opening(here.id()))
        );
    }

    #[test]
    fn the_last_choice_of_a_chart_holds_whatever_order_they_are_read_in() {
        let use_id = |n| ChartUseId::from_uuid(Uuid::from_u128(n));
        let one = |n: u128, after: Option<u128>| ChartUse {
            id: use_id(n),
            after: after.map(use_id),
            chart: ChartId::from_uuid(Uuid::from_u128(100 + n)),
            writer: WriterName::try_from("tester").expect("valid"),
            received_at: Timestamp::from_unix_nanos(1),
        };
        assert_eq!(last_use(Vec::new()), Ok(None));
        assert_eq!(
            last_use(vec![one(3, Some(2)), one(1, None), one(2, Some(1))]),
            Ok(Some(one(3, Some(2))))
        );
        assert_eq!(
            last_use(vec![one(1, None), one(2, Some(1)), one(3, Some(1))]),
            Err(BrokenUses(use_id(3)))
        );
        assert_eq!(
            last_use(vec![one(1, None), one(3, Some(2))]),
            Err(BrokenUses(use_id(3)))
        );
    }
}
