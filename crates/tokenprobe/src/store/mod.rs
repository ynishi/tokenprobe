//! Where tokenprobe keeps its aggregates: one SQLite file for each, behind the repositories of the
//! core.
//!
//! ```text
//! <ledger>.store/
//!   chart.db   rules.db   label.db   price.db   group.db   call.db   subagent.db
//!      └── giving a label opens these two alone ──┘          └───────┬───────┘
//!                                                      events.db ────┘ what was received, taken in
//!                                                                      a moment later
//!
//! <ledger>.jsonl    what tokenprobe kept before; read, and never changed
//! ```
//!
//! # Files
//!
//! Each file has a lock of its own, so a long import that writes the calls keeps no label waiting,
//! and a file that is damaged loses its aggregate and no other. A file is made at the first write;
//! until then nothing is held, and nothing is made. On unix the files and the directories made for
//! them are the owner's alone.
//!
//! # Several processes, several versions
//!
//! A write is one transaction: all of it is kept, or none. A process waits for the lock as long as
//! it says when it opens the [`Store`]. What two of them decided at once is told by the rules of the
//! repositories in [`tokenprobe_core::ports`]. A newer tokenprobe adds tables, and columns that may
//! be empty, and an older one goes on beside it; a file in a form it would misread it refuses, and
//! says so.
//!
//! What an older program would take for something else is in a table of its own. So the calls of a
//! client that is named are not among those told without one: a program that does not know the client
//! shows none of them, and says nothing wrong of them. Which of the two tables a call goes into is
//! decided at one place, by whether it names a client. What such a client tells of a run by a strand,
//! an id in all it tells of the run, is kept as it was told in `strand`, `made_on` and `asked_on`:
//! which session and run that is gets worked out when the rows are made, and is never kept.
//!
//! # The events
//!
//! `events.db` holds no aggregate. It is an append-only event log of what `listen` received, and it
//! holds each delivery until what it tells is in the calls and the subagents. Whoever reads those
//! takes in first what waits there: [`Store::received`] gives it, and says afterwards how far it was
//! taken in. What it tells is a set, so two that take in the same at once change nothing. When it is
//! damaged, what was not taken in yet is lost and no aggregate.
//!
//! # How far the session records were read
//!
//! `call.db` holds beside the calls how far `listen` read each session record: by the ids it is named
//! for, its size and its time, and never by its path. Of a client that can have several files for one
//! run it is by the name of the file, without its directory. What a record tells and how far it was
//! read are one write ([`Store::calls_with`], [`Store::calls_with_file`]). So where the second is held the first is too, also when a store
//! is put in the place of another, and a file of the calls that is gone has the records read again.
//!
//! # The ledger of JSON lines
//!
//! There is no command to move a ledger. Each file takes the entries of its own aggregate out of
//! `<ledger>.jsonl` when it is first asked for something, and from then on those an older program
//! still adds. The calls and the subagents are most of a ledger, so they come in by steps:
//! [`Migration::step`]. A row made before the last step can lack what is still to come.

#![warn(missing_docs)]

mod call;
mod chart;
mod db;
mod fact;
mod failed;
mod followed;
mod group;
mod label;
mod old;
mod place;
mod price;
mod received;
mod rules;
mod subagent;
mod value;

use std::path::Path;
use std::thread;
use std::time::Duration;

use tokenprobe_core::ports::{Aggregate, RepositoryFailed};

pub use call::CallStore;
pub use chart::ChartStore;
pub use chart::form::{NotAChart, file_of, of_file};
pub use failed::{Fault, StoreFailed};
pub use followed::{FileMark, Followed, Mark};
pub use group::GroupStore;
pub use label::LabelStore;
pub use old::{Damaged, PassedOver};
pub use price::PriceStore;
pub use received::{Batch, Position, Received, Waiting};
pub use rules::RulesStore;
pub use subagent::SubagentStore;

use db::{File, Kind};
use failed::Loss;
pub(crate) use followed::Marking;
use place::Place;

/// How long one step of a [`Migration`] reads. Writing what was read takes longer than that, and how
/// long is for the disk to say.
const STEP: Duration = Duration::from_millis(100);
/// How long [`Migration::finish`] leaves the file to others after a step. A process that waits for
/// a lock asks again within this time.
const PAUSE: Duration = Duration::from_millis(100);

/// The step every file starts with.
const OLD: &str = include_str!("../../migrations/old/0001.sql");
/// How to come by what a session record tells again.
const IMPORT: &str = "run `import` again: the session records tell it once more. What only events \
                      told is lost";
/// What to do where nothing tells it again.
const COPY: &str = "put a copy of it there, or go on without what it held. What an older ledger of \
                    JSON lines beside the store holds is taken in again";

static CHART: Kind = Kind {
    of: Aggregate::Chart,
    file: "chart.db",
    steps: &[OLD, include_str!("../../migrations/chart/0001.sql")],
    old: old::CHART,
    loss: Loss {
        holds: "the charts of accounts",
        back: COPY,
    },
};
static RULES: Kind = Kind {
    of: Aggregate::Rules,
    file: "rules.db",
    steps: &[OLD, include_str!("../../migrations/rules/0001.sql")],
    old: old::RULES,
    loss: Loss {
        holds: "the rules",
        back: COPY,
    },
};
static LABEL: Kind = Kind {
    of: Aggregate::Label,
    file: "label.db",
    steps: &[
        OLD,
        include_str!("../../migrations/label/0001.sql"),
        include_str!("../../migrations/label/0002.sql"),
        include_str!("../../migrations/label/0003.sql"),
    ],
    old: old::LABEL,
    loss: Loss {
        holds: "the labels",
        back: COPY,
    },
};
static CALL: Kind = Kind {
    of: Aggregate::Call,
    file: "call.db",
    steps: &[
        OLD,
        include_str!("../../migrations/call/0001.sql"),
        include_str!("../../migrations/call/0002.sql"),
        include_str!("../../migrations/call/0003.sql"),
        include_str!("../../migrations/call/0004.sql"),
        include_str!("../../migrations/call/0005.sql"),
        include_str!("../../migrations/call/0006.sql"),
        include_str!("../../migrations/call/0007.sql"),
    ],
    old: old::CALL,
    loss: Loss {
        holds: "the calls",
        back: IMPORT,
    },
};
static SUBAGENT: Kind = Kind {
    of: Aggregate::Subagent,
    file: "subagent.db",
    steps: &[
        OLD,
        include_str!("../../migrations/subagent/0001.sql"),
        include_str!("../../migrations/subagent/0002.sql"),
        include_str!("../../migrations/subagent/0003.sql"),
        include_str!("../../migrations/subagent/0004.sql"),
    ],
    old: old::SUBAGENT,
    loss: Loss {
        holds: "how subagents were started",
        back: IMPORT,
    },
};
static PRICE: Kind = Kind {
    of: Aggregate::Price,
    file: "price.db",
    steps: &[OLD, include_str!("../../migrations/price/0001.sql")],
    old: old::PRICE,
    loss: Loss {
        holds: "the registered prices",
        back: COPY,
    },
};
static GROUP: Kind = Kind {
    of: Aggregate::Group,
    file: "group.db",
    steps: &[OLD, include_str!("../../migrations/group/0001.sql")],
    old: old::GROUP,
    loss: Loss {
        holds: "the groups",
        back: COPY,
    },
};

/// The files of one ledger. Each repository it gives opens its own file, when it is first asked
/// for something.
#[derive(Clone, Debug)]
pub struct Store {
    place: Place,
    wait: Duration,
}

impl Store {
    /// The store of the ledger named by a path. That of a file of JSON lines names the store
    /// beside it, so what was set up with one goes on to work. A process waits for the lock of a
    /// file no longer than `wait`.
    pub fn of(ledger: &Path, wait: Duration) -> Store {
        Store {
            place: Place::of(ledger),
            wait,
        }
    }

    /// The same store, for one who waits for a lock no longer than this.
    pub(crate) fn waiting(&self, wait: Duration) -> Store {
        Store {
            place: self.place.clone(),
            wait,
        }
    }

    /// The directory of the files, whether or not it is there.
    pub fn path(&self) -> &Path {
        &self.place.store
    }

    /// The ledger of JSON lines the store goes on from, whether or not it is there.
    pub fn old(&self) -> &Path {
        &self.place.old
    }

    /// The charts.
    pub fn charts(&self) -> ChartStore {
        ChartStore(self.file(&CHART))
    }

    /// The rules.
    pub fn rules(&self) -> RulesStore {
        RulesStore(self.file(&RULES))
    }

    /// The labels.
    pub fn labels(&self) -> LabelStore {
        LabelStore(self.file(&LABEL))
    }

    /// The calls.
    pub fn calls(&self) -> CallStore {
        CallStore(self.file(&CALL), None)
    }

    /// The calls, for what a session record tells: `take` keeps it and the mark in one write.
    pub fn calls_with(&self, mark: Mark) -> CallStore {
        CallStore(self.file(&CALL), Some(Marking::Run(mark)))
    }

    /// The same, for a record that is known by the name of its file.
    pub fn calls_with_file(&self, mark: FileMark) -> CallStore {
        CallStore(self.file(&CALL), Some(Marking::File(mark)))
    }

    /// The same, with either of the two marks.
    pub(crate) fn calls_marking(&self, mark: Marking) -> CallStore {
        CallStore(self.file(&CALL), Some(mark))
    }

    /// How far the session records were read.
    pub fn followed(&self) -> Followed {
        Followed(self.file(&CALL))
    }

    /// The subagents.
    pub fn subagents(&self) -> SubagentStore {
        SubagentStore(self.file(&SUBAGENT))
    }

    /// The registered price tables.
    pub fn prices(&self) -> PriceStore {
        PriceStore(self.file(&PRICE))
    }

    /// The groups.
    pub fn groups(&self) -> GroupStore {
        GroupStore(self.file(&GROUP))
    }

    /// What `listen` received and is not yet in the calls and the subagents.
    pub fn received(&self) -> Received {
        Received::of(&self.place.store, self.wait)
    }

    /// The way of the calls and the subagents out of the ledger of JSON lines.
    pub fn migration(&self) -> Migration {
        Migration {
            subagents: self.file(&SUBAGENT),
            calls: self.file(&CALL),
        }
    }

    /// What the file of an aggregate passed over of the ledger of JSON lines so far.
    pub fn passed_over(&self, of: Aggregate) -> Result<PassedOver, RepositoryFailed> {
        let kind = match of {
            Aggregate::Chart => &CHART,
            Aggregate::Rules => &RULES,
            Aggregate::Label => &LABEL,
            Aggregate::Call => &CALL,
            Aggregate::Subagent => &SUBAGENT,
            Aggregate::Price => &PRICE,
            Aggregate::Group => &GROUP,
        };
        let passed = self.file(kind).read(old::passed_over)?;
        Ok(passed.unwrap_or_default())
    }

    fn file(&self, kind: &'static Kind) -> File {
        File::of(kind, &self.place, self.wait)
    }
}

/// What a step of a migration came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// There is more to take in.
    More,
    /// Nothing is left, until an older program writes to the ledger again.
    Done,
}

/// Takes the calls and the subagents of the ledger of JSON lines in, a step at a time. What was
/// taken in stays when a step fails or the process ends, and the next one goes on from there. Two
/// processes can do it at once.
pub struct Migration {
    subagents: File,
    calls: File,
}

impl Migration {
    /// One step. It is short enough to be done between two deliveries of events.
    pub fn step(&self) -> Result<Step, RepositoryFailed> {
        // The subagents first: a call of one then never stands without what is told of its start.
        let done = self.subagents.follow(STEP, old::settle_subagents)?
            && self.calls.follow(STEP, old::settle_calls)?;
        Ok(if done { Step::Done } else { Step::More })
    }

    /// Every step that is left, for one who is about to read all there is.
    pub fn finish(&self) -> Result<(), RepositoryFailed> {
        while self.step()? == Step::More {
            thread::sleep(PAUSE);
        }
        Ok(())
    }
}
