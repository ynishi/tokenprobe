//! What the tests of the store share: a directory for each test, and values of the core.

#![allow(dead_code)]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use tokenprobe::store::Store;
use tokenprobe_core::domain::call::{Call, Run, Source, Statement, Tokens, Unasked};
use tokenprobe_core::domain::chart::{Change, Chart, Signed};
use tokenprobe_core::domain::evidence::{Evidence, Strength};
use tokenprobe_core::domain::label::{Asked, Batch, LabelSet, Subject};
use tokenprobe_core::domain::tag::Tag;
use tokenprobe_core::domain::unkept::Unkept;
use tokenprobe_core::domain::words::{
    AccountId, AccountName, AgentId, AgentKey, CallId, ChartId, ChartName, LabelId, Moment,
    PromptId, SessionId, ToolCallId, VersionId, Writer,
};
use tokenprobe_core::ports::CallRepository;

pub const WAIT: Duration = Duration::from_secs(20);

/// The path of the ledger of a test. Nothing is there yet.
pub fn ledger(test: &str) -> PathBuf {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("store-{test}"));
    let _ = std::fs::remove_dir_all(&root);
    root.join("ledger.jsonl")
}

pub fn store(ledger: &Path) -> Store {
    Store::of(ledger, WAIT)
}

/// Takes these calls in, and nothing else.
pub fn take(store: &Store, calls: Vec<Call>) {
    let mut held = store.calls();
    held.take(
        calls,
        Unasked::default(),
        Vec::new(),
        Vec::new(),
        BTreeSet::new(),
        BTreeSet::new(),
    )
    .unwrap();
}

pub fn call(id: &str) -> CallId {
    CallId::new(id).unwrap()
}

pub fn session(id: &str) -> SessionId {
    SessionId::new(id).unwrap()
}

pub fn prompt(id: &str) -> PromptId {
    PromptId::new(id).unwrap()
}

pub fn tool(id: &str) -> ToolCallId {
    ToolCallId::new(id).unwrap()
}

pub fn agent(id: &str) -> AgentId {
    AgentId::new(id).unwrap()
}

pub fn key(in_session: &str, of: &str) -> AgentKey {
    AgentKey {
        session: session(in_session),
        agent: agent(of),
    }
}

pub fn me() -> Writer {
    Writer::new("me").unwrap()
}

pub fn tag(text: &str) -> Tag {
    Tag::new(text).unwrap()
}

/// What a record says of a call that a session made, with nothing that can be absent.
pub fn says(in_session: &str) -> Statement {
    Statement {
        from: Source::Record,
        session: session(in_session),
        run: Run::Main,
        prompt: None,
        model: None,
        at: None,
        tokens: Tokens {
            input: 1,
            output: 2,
            cache_read: 3,
            cache_write: 4,
            cache_write_split: None,
        },
        client: None,
    }
}

pub fn signed(id: u128) -> Signed {
    Signed {
        id: VersionId::of(id),
        by: me(),
        at: Moment::at(7),
    }
}

pub fn add(id: u128, name: &str) -> Change {
    Change::Add {
        account: AccountId::of(id),
        name: AccountName::new(name).unwrap(),
        parent: None,
        tags: BTreeSet::from([tag("#a")]),
        description: None,
        origin: None,
    }
}

/// A chart of this ledger with one version, which has the account `fix`.
pub fn chart(id: u128) -> Unkept<Chart> {
    let opened = Chart::open(ChartId::of(id), ChartName::new("own").unwrap()).keep();
    let changed = opened.change(signed(id + 1), vec![add(id + 2, "fix")]);
    changed.unwrap()
}

pub fn evidence() -> Evidence {
    Evidence {
        by: me(),
        at: Moment::at(5),
        strength: Strength::Record,
        corrects: false,
    }
}

/// Whether a label that holds in the set gives an account.
pub fn gives_account(set: &LabelSet) -> bool {
    set.holding().any(|label| label.account().is_some())
}

/// These tags on each of these sets, with ids from `first` on.
pub fn batch(sets: Vec<LabelSet>, tags: &[&str], first: u128) -> Unkept<Batch> {
    let asked: Vec<Asked> = tags.iter().map(|text| Asked::Tag(tag(text))).collect();
    let ids = (first..).take(sets.len() * asked.len()).map(LabelId::of);
    Batch::give(sets, &asked, ids.collect(), &evidence()).unwrap()
}

pub fn on(subjects: &[Subject]) -> BTreeSet<Subject> {
    subjects.iter().cloned().collect()
}
