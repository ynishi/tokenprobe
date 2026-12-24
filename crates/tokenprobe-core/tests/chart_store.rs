//! Charts of accounts over a real directory: what is written and under which
//! name, what is read back, what is refused, and what a ledger written before is
//! read as.
//!
//! The expected names and bytes are written here from the rules of the format and
//! from the golden files in `tests/golden/`, never made with the code under test.

use std::fs;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use uuid::Uuid;

use tokenprobe_core::app::charts::{AccountRef, AskedChange, Changing, ChartError, ChartRef};
use tokenprobe_core::app::ports::chart::ChartStore;
use tokenprobe_core::app::ports::{AdapterId, PutOutcome, StoreError};
use tokenprobe_core::domain::chart::{
    AccountId, AccountName, Change, ChartId, ChartName, ChartOpening, ChartUse, ChartUseId,
    NewAccount, Owner, Revision, RevisionId, TagName, WorkspaceId,
};
use tokenprobe_core::domain::ids::WriterName;
use tokenprobe_core::domain::time::Timestamp;
use tokenprobe_core::infra::fact_store::files::FileLedger;
use tokenprobe_core::infra::ledger::{open, open_reading};

const FIRST: &str = include_str!("golden/chart-version-first-v1.json");
const AFTER: &str = include_str!("golden/chart-version-after-v1.json");
const USE: &str = include_str!("golden/chart-use-v1.json");
const WORKSPACE: &str = include_str!("golden/workspace-v1.json");
const MARKER_V1: &str = include_str!("golden/ledger-v1.json");
const MARKER_V3: &str = include_str!("golden/ledger-v3.json");

/// The id the golden files number `n`.
fn id(n: u128) -> Uuid {
    Uuid::from_u128(0x0189_0000_0000_7000_8000_0000_0000_0000 + n)
}

fn fresh_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("chart_store")
        .join(name);
    if dir.exists() {
        fs::remove_dir_all(&dir).expect("the old directory is removed");
    }
    fs::create_dir_all(&dir).expect("the directory is created");
    dir
}

fn adapter() -> AdapterId {
    AdapterId::new("tokenprobe-chart", "1.0.0").expect("a valid adapter")
}

fn writer() -> WriterName {
    WriterName::try_from("me").expect("valid")
}

fn name(text: &str) -> AccountName {
    AccountName::try_from(text).expect("valid")
}

fn at() -> Timestamp {
    Timestamp::from_unix_nanos(1_700_000_000_000_000_000)
}

fn opening() -> ChartOpening {
    ChartOpening {
        id: ChartId::from_uuid(id(1)),
        name: ChartName::try_from("mine").expect("valid"),
        owner: Owner::Workspace(WorkspaceId::from_uuid(id(4))),
        origin: None,
    }
}

fn first() -> Revision {
    Revision {
        id: RevisionId::from_uuid(id(2)),
        after: None,
        writer: writer(),
        received_at: at(),
        changes: vec![Change::Add(NewAccount {
            id: AccountId::from_uuid(id(5)),
            name: name("feat"),
            description: None,
            parent: None,
            tags: [TagName::try_from("direct").expect("valid")].into(),
            origin: None,
        })],
    }
}

fn after() -> Revision {
    Revision {
        id: RevisionId::from_uuid(id(3)),
        after: Some(RevisionId::from_uuid(id(2))),
        writer: writer(),
        received_at: at(),
        changes: vec![Change::Rename {
            account: AccountId::from_uuid(id(5)),
            name: name("feature"),
        }],
    }
}

fn chosen() -> ChartUse {
    ChartUse {
        id: ChartUseId::from_uuid(id(6)),
        after: None,
        chart: ChartId::from_uuid(id(1)),
        writer: writer(),
        received_at: at(),
    }
}

fn sha256_hex(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Where the version of the chart that follows `follows` goes, by the format.
fn version_path(dir: &Path, follows: &str) -> PathBuf {
    let chart = id(1).to_string();
    let key = sha256_hex(&format!("chart version\n{chart}\n{follows}"));
    dir.join("charts")
        .join("v1")
        .join(chart)
        .join(format!("{key}.json"))
}

fn use_path(dir: &Path) -> PathBuf {
    let key = sha256_hex("chart use\nfirst");
    dir.join("chart_uses")
        .join("v1")
        .join(format!("{key}.json"))
}

fn text_of(path: &Path) -> String {
    fs::read_to_string(path).expect("the file is readable text")
}

/// A ledger that keeps the chart of the golden files.
fn kept(name: &str) -> (PathBuf, FileLedger) {
    let dir = fresh_dir(name);
    let ledger = FileLedger::open(&dir).expect("opened");
    for revision in [first(), after()] {
        let put = ledger
            .put_revision(&opening(), &revision, &adapter())
            .expect("kept");
        assert_eq!(put, PutOutcome::Created);
    }
    (dir, ledger)
}

#[test]
fn a_chart_a_choice_and_the_workspace_are_written_as_the_format_says_and_read_back() {
    let (dir, ledger) = kept("golden");
    ledger.put_use(&chosen(), &adapter()).expect("kept");
    let workspace = WorkspaceId::from_uuid(id(4));
    assert_eq!(ledger.workspace().expect("read"), None);
    assert_eq!(
        ledger.keep_workspace(workspace, &adapter()).expect("kept"),
        workspace
    );
    // Another workspace is not made: the one that is kept is returned.
    let other = WorkspaceId::from_uuid(id(9));
    assert_eq!(
        ledger.keep_workspace(other, &adapter()).expect("kept"),
        workspace
    );

    let follows = id(2).to_string();
    let workspace_path = dir.join("workspace").join("v1").join("workspace.json");
    for (path, golden) in [
        (version_path(&dir, "first"), FIRST),
        (version_path(&dir, &follows), AFTER),
        (use_path(&dir), USE),
        (workspace_path, WORKSPACE),
        (dir.join("ledger.json"), MARKER_V3),
    ] {
        assert_eq!(text_of(&path), golden, "{}", path.display());
    }

    let ledger = FileLedger::open_reading(&dir).expect("opened");
    assert_eq!(ledger.chart_ids().expect("read"), [opening().id]);
    let mut chart = ledger.chart(opening().id).expect("read").expect("there");
    chart.revisions.sort_by_key(|revision| revision.id);
    assert_eq!(chart.opening, opening());
    assert_eq!(chart.revisions, [first(), after()]);
    assert_eq!(ledger.uses().expect("read"), [chosen()]);
    assert_eq!(ledger.workspace().expect("read"), Some(workspace));
}

#[test]
fn of_two_versions_that_follow_one_the_first_is_kept_and_returned() {
    let (_, ledger) = kept("two_versions");
    let mut other = after();
    other.id = RevisionId::from_uuid(id(8));
    let put = ledger
        .put_revision(&opening(), &other, &adapter())
        .expect("read");
    assert_eq!(put, PutOutcome::Exists(after()));
}

#[test]
fn a_chart_with_a_file_that_cannot_be_read_is_an_error_and_never_an_older_version() {
    let follows = id(2).to_string();
    let broken = |name: &str, change: &dyn Fn(&Path)| {
        let (dir, ledger) = kept(name);
        change(&dir);
        match ledger.chart(opening().id) {
            Err(StoreError::Unreadable { reason, .. }) => reason,
            other => panic!("{name}: {other:?}"),
        }
    };
    broken("cut", &|dir| {
        fs::write(version_path(dir, &follows), &AFTER[..40]).expect("written");
    });
    let renamed = broken("another_name", &|dir| {
        let path = version_path(dir, &follows);
        fs::rename(
            &path,
            path.with_file_name(format!("{}.json", "0".repeat(64))),
        )
        .expect("moved");
    });
    assert!(renamed.contains("not under the name"), "{renamed}");
    let no_first = broken("no_first", &|dir| {
        fs::remove_file(version_path(dir, "first")).expect("removed");
    });
    assert!(no_first.contains("first version"), "{no_first}");
    let not_said = broken("opening", &|dir| {
        let path = version_path(dir, "first");
        let text = FIRST.replacen(
            &FIRST[FIRST.find("{\"id\"").expect("there")
                ..FIRST.find(",\"version\":{").expect("there")],
            "null",
            1,
        );
        fs::write(path, text).expect("written");
    });
    assert!(not_said.contains("`opening`"), "{not_said}");
}

#[test]
fn a_ledger_written_before_uses_the_provided_chart_and_reading_it_writes_nothing() {
    let dir = fresh_dir("before");
    fs::write(dir.join("ledger.json"), MARKER_V1).expect("written");
    let ledger = open_reading(&dir).expect("opened");
    let used = ledger.chart(None).expect("read");
    assert_eq!(&used, ledger.provided_chart());
    assert_eq!(ledger.charts().expect("read").charts, [used]);
    ledger
        .rules_template("conventional")
        .expect("read")
        .expect("a template");
    assert_eq!(text_of(&dir.join("ledger.json")), MARKER_V1);
    assert_eq!(fs::read_dir(&dir).expect("listed").count(), 1);
}

#[test]
fn a_chart_is_copied_changed_and_shared_between_ledgers_and_one_broken_chart_hides_no_other() {
    let home = open(&fresh_dir("home")).expect("opened");
    let mine = ChartName::try_from("mine").expect("valid");
    let copy = home
        .derive_chart(home.provided_chart(), mine, writer())
        .expect("copied");
    home.use_chart(&copy, writer()).expect("chosen");
    let changed = home
        .change_chart(
            &copy,
            vec![AskedChange::Rename {
                account: AccountRef::Name(name("feat")),
                name: name("feature"),
            }],
            writer(),
            Changing::Keep,
        )
        .expect("changed");
    assert_eq!(home.chart(None).expect("read"), changed);

    let dir = fresh_dir("away");
    let away = open(&dir).expect("opened");
    for written in [2, 0] {
        let imported = away.import_chart(changed.clone()).expect("taken in");
        assert_eq!((imported.written, &imported.chart), (written, &changed));
    }
    assert_eq!(away.charts().expect("read").charts.len(), 2);

    // A chart that cannot be read is listed with why, and stops only itself.
    let broken = dir.join("charts").join("v1").join(id(1).to_string());
    fs::create_dir_all(&broken).expect("made");
    fs::write(broken.join(format!("{}.json", "0".repeat(64))), "{").expect("written");
    let charts = away.charts().expect("read");
    assert_eq!((charts.charts.len(), charts.unread.len()), (2, 1));
    let asked = ChartRef::Id(ChartId::from_uuid(id(1)));
    assert!(matches!(
        away.chart(Some(&asked)),
        Err(ChartError::Store(StoreError::Unreadable { .. }))
    ));
    assert_eq!(away.chart(None).expect("read"), *away.provided_chart());
}
