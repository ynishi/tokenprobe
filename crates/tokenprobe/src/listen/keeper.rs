//! The one thread of `listen` that keeps what is received and has the counts of it. What answers the
//! requests hands it each delivery and each refusal over a channel, so nothing of either is shared.
//!
//! ```text
//! a delivery ─> waited too long? ─> read ─> the event log ─> counted ─> whether it is kept
//!                                              ├─ taker ─> the calls, the subagents
//!                                              └─ follower ─> the records of its session, as above
//! a place seen ─> the event log ─> counted ─> whether it is kept     as of a delivery
//! what a tool call ties of a subagent ─> the event log ─> counted ─> whether it is kept     the same
//! a refusal, a hook that cannot be read ──> counted, and said when it is the first of its reason
//! every sender is gone ─> what was handed over is finished ─> both threads end ─> the counts
//! ```
//!
//! - A delivery is kept once it is in the event log. What it tells is taken into the calls and the
//!   subagents after that, by a thread of its own (`taker`), so no delivery waits for a process that
//!   writes them.
//! - Which sessions a delivery or a place told of is handed to another thread (`follower`), which
//!   looks at their session records. No delivery waits for a record.
//! - The connection to the database of the event log stays open. Before each delivery it is looked
//!   whether that database is still the one in the store: so a store that is put in the place of
//!   another while this runs is the one that is written to, and none is written to that was taken
//!   away. What the other one had not taken in went away with it.
//! - While the clock of this machine cannot be read, no delivery of events is kept: each is sent
//!   again. A place is kept without a time, so it does not ask for one.

use std::collections::BTreeSet;
use std::error::Error;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Instant;

use crate::adapters::shared::read::{Decoded, Unused};
use crate::adapters::{Agent, decode_logs};
use crate::records::Records;
use crate::store::{Received, Store};
use axum::body::Bytes;
use tokenprobe_core::app::intake::Told;
use tokenprobe_core::domain::seen::{Say, Sighting};
use tokenprobe_core::domain::subagent::Subagent;
use tokenprobe_core::domain::words::Moment;
use tokenprobe_core::ports::Clock;

use super::follower::Signalled;
use super::{Refusal, follower, say, taker};
use crate::system::{LOCK_WAIT, SystemClock};
use crate::taking::{TakenIn, Taking};

/// What is handed to the thread.
pub(super) enum Message {
    /// The body of a request that passed the guard.
    Delivery {
        body: Bytes,
        /// When it was handed over.
        since: Instant,
        /// Where to say whether it is kept.
        kept: Sender<bool>,
    },
    /// What a hook said of a place.
    Place {
        /// Whose hook it is.
        from: Agent,
        sighting: Box<Sighting>,
        /// The names of a worktree in it that could not be used.
        unused: u64,
        /// Why no repository could be named.
        no_repos: Option<String>,
        /// When it was handed over.
        since: Instant,
        /// Where to say whether it is kept.
        kept: Sender<bool>,
    },
    /// What a hook said that a tool call ties of a subagent.
    Tie {
        /// Whose hook it is.
        from: Agent,
        subagent: Box<Subagent>,
        /// When it was handed over.
        since: Instant,
        /// Where to say whether it is kept.
        kept: Sender<bool>,
    },
    /// A hook that could not be read.
    UnreadHook,
    /// A request that was refused.
    Refused(Refusal),
}

/// What was received since the start.
#[derive(Default)]
pub(super) struct Tally {
    /// The calls that the deliveries told of, each once for each delivery.
    pub(super) calls: u64,
    /// The tool calls told with the call that asked for them, counted in the same way.
    pub(super) tool_calls: u64,
    /// The tool calls told with the run that asked for them, where no call is named, counted in the
    /// same way.
    pub(super) asked_by_runs: u64,
    pub(super) unreadable: u64,
    pub(super) without_id: u64,
    /// The tool results that did not say which call asked for their tool call.
    pub(super) untied: u64,
    pub(super) failed: u64,
    /// The values of the calls kept that could not be used.
    pub(super) unused: Unused,
    /// The requests refused, by reason.
    pub(super) refused: [u64; Refusal::ALL.len()],
    /// The places seen that are kept.
    pub(super) places: u64,
    /// What tool calls tie of subagents, as the hooks told it and it is kept.
    pub(super) ties: u64,
    /// The hooks that could not be read.
    pub(super) unread_hooks: u64,
    /// The places kept whose branch git could not be asked.
    pub(super) branches_unsaid: u64,
    /// The names of worktrees of places kept that could not be used.
    pub(super) unused_worktrees: u64,
}

/// What is counted from the start to the end.
pub(super) struct Counts {
    pub(super) received: Tally,
    /// What came of taking it in here.
    pub(super) taken: Taking,
    /// How that ended.
    pub(super) ended: TakenIn,
    /// What came of the session records.
    pub(super) followed: follower::Tally,
}

/// Keeps what is handed over until no one can hand over more, and gives what was counted. `records`
/// are the session records of this machine, or why it cannot be told where they are.
pub(super) fn run(
    store: Store,
    records: Result<Records, String>,
    from: &Receiver<Message>,
) -> Counts {
    let mut keeper = Keeper::of(&store, now);
    let (came, received) = mpsc::channel();
    let (of_sessions, sessions) = mpsc::channel();
    let followed = store.clone();
    let taker = thread::spawn(move || taker::run(store, &received));
    let follower = thread::spawn(move || follower::run(followed, records, &sessions));
    // That another thread is gone is said at the end: what is received is kept.
    let tell = |sessions: BTreeSet<Signalled>| {
        let _ = came.send(());
        if !sessions.is_empty() {
            let _ = of_sessions.send(sessions);
        }
    };
    while let Ok(message) = from.recv() {
        match message {
            Message::Delivery { body, since, kept } => {
                let is_kept = keeper.take(&body, since);
                // The request can be gone; what was kept of it stays.
                let _ = kept.send(is_kept);
                if is_kept {
                    tell(std::mem::take(&mut keeper.came));
                }
            }
            // Its own name: `from` is the channel.
            Message::Place {
                from: agent,
                sighting,
                unused,
                no_repos,
                since,
                kept,
            } => {
                let is_kept = keeper.see(agent, *sighting, unused, no_repos, since);
                // As of a delivery.
                let _ = kept.send(is_kept);
                if is_kept {
                    tell(std::mem::take(&mut keeper.came));
                }
            }
            Message::Tie {
                from: agent,
                subagent,
                since,
                kept,
            } => {
                let is_kept = keeper.tie(agent, *subagent, since);
                let _ = kept.send(is_kept);
                if is_kept {
                    tell(std::mem::take(&mut keeper.came));
                }
            }
            Message::UnreadHook => keeper.unread_hook(),
            Message::Refused(why) => keeper.refuse(why),
        }
    }
    // Both end at the same time, so the stop waits for the longer of the two alone.
    drop(came);
    drop(of_sessions);
    let Keeper { events, tally, .. } = keeper;
    events.close();
    match (taker.join(), follower.join()) {
        (Ok(taker), Ok(follower)) => Counts {
            received: tally,
            taken: taker.taking,
            ended: taker.ended,
            followed: follower.tally,
        },
        (Err(panic), _) | (_, Err(panic)) => std::panic::resume_unwind(panic),
    }
}

/// The sessions something is told of by an agent: whose records are to be looked at. None of one
/// whose records are not read.
fn sessions_of(from: Agent, told: &Told) -> BTreeSet<Signalled> {
    let Some(from) = from.recorded() else {
        return BTreeSet::new();
    };
    let of_calls = told.calls.iter().flat_map(|call| call.statements());
    let of_calls = of_calls.map(|said| &said.session);
    let of_subagents = told.subagents.iter().map(|one| &one.key().session);
    let of_places = told.seen.iter().map(|one| &one.session);
    let all = of_calls.chain(of_subagents).chain(of_places);
    all.map(|session| (from, session.clone())).collect()
}

/// The time now, or why it cannot be told.
type Now = fn() -> Result<Moment, &'static str>;

fn now() -> Result<Moment, &'static str> {
    Ok(SystemClock::started()?.now())
}

struct Keeper {
    events: Received,
    clock: Now,
    tally: Tally,
    /// The sessions of what was kept and not handed on yet.
    came: BTreeSet<Signalled>,
    /// Why no repository could be named when the last place was seen.
    no_repos: Option<String>,
}

impl Keeper {
    /// One that has received nothing yet.
    fn of(store: &Store, clock: Now) -> Keeper {
        Keeper {
            events: store.received(),
            clock,
            tally: Tally::default(),
            came: BTreeSet::new(),
            no_repos: None,
        }
    }

    /// Keeps a place that was seen at `since`. Whether the event log took it. Why no repository
    /// could be named is said each time it is another reason than before.
    fn see(
        &mut self,
        from: Agent,
        sighting: Sighting,
        unused: u64,
        no_repos: Option<String>,
        since: Instant,
    ) -> bool {
        if no_repos != self.no_repos {
            if let Some(why) = &no_repos {
                say(&format!("no repository is named: {why}"));
            }
            self.no_repos = no_repos;
        }
        let branch_unsaid = sighting.stand.branch == Say::Unsaid;
        let told = Told {
            seen: BTreeSet::from([sighting]),
            ..Told::default()
        };
        let came = sessions_of(from, &told);
        match self.keep(&told, came, since) {
            Ok(()) => {
                self.tally.places += 1;
                self.tally.branches_unsaid += u64::from(branch_unsaid);
                self.tally.unused_worktrees += unused;
                true
            }
            Err(error) => self.not_kept(&error.to_string()),
        }
    }

    /// Keeps what a hook that came at `since` said a tool call ties of a subagent. Whether the event
    /// log took it.
    fn tie(&mut self, from: Agent, subagent: Subagent, since: Instant) -> bool {
        let told = Told {
            subagents: vec![subagent],
            ..Told::default()
        };
        let came = sessions_of(from, &told);
        match self.keep(&told, came, since) {
            Ok(()) => {
                self.tally.ties += 1;
                true
            }
            Err(error) => self.not_kept(&error.to_string()),
        }
    }

    /// Counts a hook that could not be read, and says it when it first comes.
    fn unread_hook(&mut self) {
        self.tally.unread_hooks += 1;
        if self.tally.unread_hooks == 1 {
            say("a hook could not be read");
        }
    }

    /// Counts a refused request, and says the reason when it first comes.
    fn refuse(&mut self, why: Refusal) {
        let count = &mut self.tally.refused[why as usize];
        *count += 1;
        if *count == 1 {
            say(&format!("a request was refused: {}", why.why()));
        }
    }

    /// Keeps what a delivery that came at `since` tells, all its parts as one or none. Whether the
    /// event log took it.
    fn take(&mut self, body: &[u8], since: Instant) -> bool {
        // Without the time, what cannot be read would be kept as received at a time that is not so.
        let at = match (self.clock)() {
            Ok(at) => at,
            Err(why) => return self.not_kept(why),
        };
        let mut told = Told::default();
        let mut came = BTreeSet::new();
        let mut unused = Unused::default();
        for (from, part) in decode_logs(body, at) {
            let Decoded {
                told: of_part,
                unused: left_out,
                without_id,
                untied,
            } = part;
            for input in &of_part.unread {
                say(&format!("a record could not be read: {}", input.why));
            }
            self.tally.unreadable += of_part.unread.len() as u64;
            self.tally.without_id += without_id;
            self.tally.untied += untied;
            unused.add(left_out);
            came.extend(sessions_of(from, &of_part));
            told.join(of_part);
        }
        match self.keep(&told, came, since) {
            Ok(()) => {
                let calls = told.calls.iter();
                self.tally.calls += calls.clone().filter(|call| call.is_told()).count() as u64;
                self.tally.tool_calls += calls
                    .map(|call| call.tool_calls().len() as u64)
                    .sum::<u64>();
                let asked = told.unasked.tool_calls().values();
                let by_runs = asked.filter(|tool| tool.every_strand().each().next().is_some());
                self.tally.asked_by_runs += by_runs.count() as u64;
                self.tally.unused.add(unused);
                true
            }
            Err(error) => self.not_kept(&error.to_string()),
        }
    }

    /// Says and counts a delivery of events, or a place, that is not kept. The one who sent it is
    /// answered so. Events are then sent again; a hook is not, and its place is left to the record.
    fn not_kept(&mut self, why: &str) -> bool {
        say(&format!("a delivery was not kept: {why}"));
        self.tally.failed += 1;
        false
    }

    /// Puts what a delivery tells into the event log; `came` are the sessions of it whose records
    /// are then to be looked at.
    fn keep(
        &mut self,
        told: &Told,
        came: BTreeSet<Signalled>,
        since: Instant,
    ) -> Result<(), Box<dyn Error>> {
        if told.is_empty() {
            return Ok(());
        }
        // Else each one in line would wait for the lock in its turn, and the stop with them.
        if since.elapsed() >= LOCK_WAIT {
            return Err("it waited too long behind other deliveries".into());
        }
        self.events.append(told)?;
        self.came.extend(came);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    /// A keeper of a store of this test, and the place of that store, where nothing is yet.
    fn keeper(test: &str) -> (Keeper, PathBuf) {
        let name = format!("tokenprobe_keeper_{test}_{}", std::process::id());
        let directory = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("a directory");
        let store = Store::of(&directory.join("ledger.jsonl"), LOCK_WAIT);
        (Keeper::of(&store, now), store.path().to_path_buf())
    }

    fn done(store: &std::path::Path) {
        let directory = store.parent().expect("a directory");
        let _ = std::fs::remove_dir_all(directory);
    }

    #[test]
    fn a_delivery_that_waited_too_long_is_not_kept() {
        let (mut keeper, store) = keeper("late");
        let Some(since) = Instant::now().checked_sub(LOCK_WAIT) else {
            return;
        };
        assert!(!keeper.take(b"no json", since));
        assert_eq!(keeper.tally.failed, 1);
        assert!(!store.exists());
        assert!(keeper.take(b"no json", Instant::now()));
        assert_eq!((keeper.tally.failed, keeper.tally.unreadable), (1, 2));
        done(&store);
    }

    /// Nothing is kept as received at a time that is not so.
    #[test]
    fn a_delivery_is_not_kept_while_the_clock_cannot_be_read() {
        let (mut keeper, store) = keeper("clock");
        keeper.clock = || Err("the clock cannot be read");
        assert!(!keeper.take(b"no json", Instant::now()));
        assert_eq!((keeper.tally.failed, keeper.tally.unreadable), (1, 0));
        assert!(!store.exists());
        keeper.clock = now;
        assert!(keeper.take(b"no json", Instant::now()));
        assert_eq!((keeper.tally.failed, keeper.tally.unreadable), (1, 1));
        done(&store);
    }
}
