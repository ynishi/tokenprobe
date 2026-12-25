//! What `chart` and `account` print, and a chart with its accounts as the header
//! of the sorted entries has it (REQ-41, REQ-42, REQ-61; ADR-147).
//!
//! ```text
//! Charts        ──> ChartsOutput    each chart, which one is used, those not read
//! Chart         ──> AccountsOutput  the chart with its accounts, a parent before
//!                                   what is under it
//! Chart, Account──> AccountOutput   one account, the path to it, what it is read as
//! Chart, ChartVersions ──> ChartOutput   the chart and versions of it: those written,
//!                                   tried or held
//! ```
//!
//! A version is written as a file of a chart has it
//! ([`tokenprobe::infra::chart_file::WrittenVersion`]), its accounts by id; the
//! text names them as they were named when the version was made.

use std::collections::BTreeMap;

use serde::Serialize;
use tokenprobe::app::charts::Charts;
use tokenprobe::domain::chart::{
    Account, AccountId, AccountReading, AccountState, Change, Chart, ChartId, Owner, Revision,
    TagName,
};
use tokenprobe::infra::chart_file::WrittenVersion;
use tokenprobe::infra::wire_names;

use super::{Location, Moment, TimeConvention, VERSION, ledger_line};
use crate::cli::error::chain;

/// Who a chart belongs to, as a file of a chart writes it.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum OwnerOutput {
    System,
    Workspace(String),
}

/// The chart and the version a copy was made from.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct OriginOutput {
    chart: String,
    version: String,
}

/// What names a chart and its last version, and says whose it is.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct ChartHeld {
    id: String,
    name: String,
    /// The last version.
    version: String,
    owner: OwnerOutput,
    origin: Option<OriginOutput>,
}

impl ChartHeld {
    fn of(chart: &Chart) -> Self {
        let opening = chart.opening();
        Self {
            id: opening.id.to_string(),
            name: opening.name.as_str().to_owned(),
            version: chart.last().to_string(),
            owner: match opening.owner {
                Owner::System => OwnerOutput::System,
                Owner::Workspace(id) => OwnerOutput::Workspace(id.to_string()),
            },
            origin: opening.origin.map(|origin| OriginOutput {
                chart: origin.chart.to_string(),
                version: origin.revision.to_string(),
            }),
        }
    }

    /// `mine (<id>), a copy of <id>`.
    fn words(&self) -> String {
        let mut words = format!("{} ({})", self.name, self.id);
        if self.owner == OwnerOutput::System {
            words.push_str(", provided by tokenprobe");
        }
        if let Some(origin) = &self.origin {
            words.push_str(&format!(", a copy of {}", origin.chart));
        }
        words
    }
}

/// An account as the last version of its chart has it.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct AccountHeld {
    id: String,
    name: String,
    description: Option<String>,
    parent: Option<String>,
    tags: Vec<String>,
    state: &'static str,
    /// The account it is read as, one merge further.
    merged_into: Option<String>,
    /// The account of the chart's origin it is a copy of.
    origin: Option<String>,
}

impl AccountHeld {
    fn of(account: &Account) -> Self {
        Self {
            id: account.id().to_string(),
            name: account.name().as_str().to_owned(),
            description: account.description().map(|text| text.as_str().to_owned()),
            parent: account.parent().map(|id| id.to_string()),
            tags: account
                .tags()
                .iter()
                .map(|tag| tag.as_str().to_owned())
                .collect(),
            state: wire_names::account_state(account.state()),
            merged_into: match account.state() {
                AccountState::MergedInto(id) => Some(id.to_string()),
                AccountState::Active | AccountState::Retired => None,
            },
            origin: account.origin().map(|id| id.to_string()),
        }
    }
}

/// The accounts of `chart` for which `wanted` holds, a parent before what is
/// under it, each with how many accounts are above it.
fn in_tree<'a>(chart: &'a Chart, wanted: impl Fn(&Account) -> bool) -> Vec<(usize, &'a Account)> {
    let mut under: BTreeMap<Option<AccountId>, Vec<&Account>> = BTreeMap::new();
    for account in chart.accounts() {
        under.entry(account.parent()).or_default().push(account);
    }
    let mut found = Vec::new();
    // The last of the list is the next one, so what is under it is put on it
    // last to first.
    let mut next: Vec<(usize, &Account)> = Vec::new();
    let mut open = |next: &mut Vec<(usize, &'a Account)>, depth, parent| {
        let children = under.remove(&parent).unwrap_or_default();
        next.extend(children.into_iter().rev().map(|account| (depth, account)));
    };
    open(&mut next, 0, None);
    while let Some((depth, account)) = next.pop() {
        if wanted(account) {
            found.push((depth, account));
        }
        open(&mut next, depth + 1, Some(account.id()));
    }
    found
}

/// A chart with every account it has, for the header of the sorted entries.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(super) struct ChartWithAccounts {
    #[serde(flatten)]
    chart: ChartHeld,
    accounts: Vec<AccountHeld>,
}

impl ChartWithAccounts {
    /// `chart`, the retired and the merged accounts included.
    pub(super) fn of(chart: &Chart) -> Self {
        Self::wanted(chart, |_| true)
    }

    fn wanted(chart: &Chart, wanted: impl Fn(&Account) -> bool) -> Self {
        Self {
            chart: ChartHeld::of(chart),
            accounts: in_tree(chart, wanted)
                .into_iter()
                .map(|(_, account)| AccountHeld::of(account))
                .collect(),
        }
    }
}

// ---- chart list ---------------------------------------------------------------

/// A chart of the list.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct ChartListed {
    #[serde(flatten)]
    chart: ChartHeld,
    used: bool,
}

/// A chart that cannot be read.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct ChartUnread {
    id: String,
    reason: String,
    used: bool,
}

/// The result of `chart list`.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct ChartsOutput {
    v: u8,
    ledger: Location,
    charts: Vec<ChartListed>,
    unread: Vec<ChartUnread>,
}

impl ChartsOutput {
    /// The charts found, of which the ledger uses `used`.
    pub(crate) fn new(location: Location, found: &Charts, used: ChartId) -> Self {
        Self {
            v: VERSION,
            ledger: location,
            charts: found
                .charts
                .iter()
                .map(|chart| ChartListed {
                    chart: ChartHeld::of(chart),
                    used: chart.id() == used,
                })
                .collect(),
            unread: found
                .unread
                .iter()
                .map(|(id, error)| ChartUnread {
                    id: id.to_string(),
                    reason: chain(error),
                    used: *id == used,
                })
                .collect(),
        }
    }

    /// The output as plain text, without a final line break.
    pub(crate) fn text(&self) -> String {
        let mut lines = vec![ledger_line(&self.ledger)];
        for listed in &self.charts {
            lines.push(format!(
                "{}{}",
                listed.chart.words(),
                used_words(listed.used)
            ));
        }
        for unread in &self.unread {
            lines.push(format!(
                "cannot be read: {}{}: {}",
                unread.id,
                used_words(unread.used),
                unread.reason
            ));
        }
        lines.join("\n")
    }
}

fn used_words(used: bool) -> &'static str {
    if used { ", used by the ledger" } else { "" }
}

// ---- account list -------------------------------------------------------------

/// The result of `account list`.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct AccountsOutput {
    v: u8,
    ledger: Location,
    chart: ChartWithAccounts,
    /// The lines of the text, a line for each account.
    #[serde(skip)]
    lines: Vec<String>,
}

impl AccountsOutput {
    /// The accounts of `chart`: the active ones, and with `all` the others too.
    pub(crate) fn new(location: Location, chart: &Chart, all: bool) -> Self {
        let wanted = |account: &Account| all || account.is_active();
        Self {
            v: VERSION,
            ledger: location,
            chart: ChartWithAccounts::wanted(chart, wanted),
            lines: in_tree(chart, wanted)
                .into_iter()
                .map(|(depth, account)| {
                    format!("{}{}", "  ".repeat(depth), account_words(chart, account))
                })
                .collect(),
        }
    }

    /// The output as plain text, without a final line break.
    pub(crate) fn text(&self) -> String {
        let mut lines = vec![
            ledger_line(&self.ledger),
            format!("chart: {}", self.chart.chart.words()),
        ];
        if self.lines.is_empty() {
            lines.push("no account".to_owned());
        }
        lines.extend(self.lines.iter().cloned());
        lines.join("\n")
    }
}

/// `fix (<id>) [direct], retired: what belongs to it`.
fn account_words(chart: &Chart, account: &Account) -> String {
    let mut words = format!("{} ({})", account.name().as_str(), account.id());
    if !account.tags().is_empty() {
        words.push_str(&format!(" [{}]", tag_words(account.tags())));
    }
    match account.state() {
        AccountState::Active => {}
        AccountState::Retired => words.push_str(", retired"),
        AccountState::MergedInto(id) => {
            words.push_str(", merged into ");
            words.push_str(&name_of(chart, id));
        }
    }
    if let Some(description) = account.description() {
        words.push_str(": ");
        words.push_str(description.as_str());
    }
    words
}

fn tag_words<'a>(tags: impl IntoIterator<Item = &'a TagName>) -> String {
    tags.into_iter()
        .map(TagName::as_str)
        .collect::<Vec<_>>()
        .join(", ")
}

/// The name of the account `id` of `chart`, or its id when the chart has none.
fn name_of(chart: &Chart, id: AccountId) -> String {
    chart.account(id).map_or_else(
        || id.to_string(),
        |account| account.name().as_str().to_owned(),
    )
}

// ---- account show -------------------------------------------------------------

/// The result of `account show`.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct AccountOutput {
    v: u8,
    ledger: Location,
    chart: ChartHeld,
    account: AccountHeld,
    /// The names from the top to the account.
    path: Vec<String>,
    /// What a label that names the account is read as: itself, or the account at
    /// the end of the merges.
    read_as: AccountHeld,
    /// The line of the account in the text.
    #[serde(skip)]
    line: String,
}

impl AccountOutput {
    /// `account` of `chart`.
    pub(crate) fn new(location: Location, chart: &Chart, account: &Account) -> Self {
        // An account of the chart is read as one: the other arm keeps it total.
        let now = chart
            .read(account.id())
            .map_or(account, AccountReading::now);
        Self {
            v: VERSION,
            ledger: location,
            chart: ChartHeld::of(chart),
            account: AccountHeld::of(account),
            path: chart
                .path(account.id())
                .into_iter()
                .rev()
                .map(|above| above.name().as_str().to_owned())
                .collect(),
            read_as: AccountHeld::of(now),
            line: account_words(chart, account),
        }
    }

    /// The output as plain text, without a final line break.
    pub(crate) fn text(&self) -> String {
        [
            ledger_line(&self.ledger),
            format!("chart: {}", self.chart.words()),
            format!("account: {}", self.line),
            format!("path: {}", self.path.join(" > ")),
            format!("read as: {} ({})", self.read_as.name, self.read_as.id),
        ]
        .join("\n")
    }
}

// ---- what a command did to a chart, and its versions ---------------------------

/// Which versions of a chart an output lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ChartVersions {
    /// The last so many, which the command wrote.
    Written(usize),
    /// The last so many, which the command would write.
    Tried(usize),
    /// Every one the ledger holds.
    Held,
}

impl ChartVersions {
    fn name(self) -> &'static str {
        match self {
            Self::Written(_) => "written",
            Self::Tried(_) => "tried",
            Self::Held => "held",
        }
    }
}

/// The result of a command that made, changed, chose or took in a chart, and of
/// `chart log`.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct ChartOutput {
    v: u8,
    ledger: Location,
    conventions: TimeConvention,
    chart: ChartHeld,
    /// Whether the ledger uses the chart, after the command.
    used: bool,
    /// What `versions` are: `written`, `tried` or `held`.
    says: &'static str,
    versions: Vec<WrittenVersion>,
    /// The lines of the versions in the text, and what the text says of them.
    #[serde(skip)]
    lines: Vec<String>,
}

impl ChartOutput {
    /// The versions of `chart` that `versions` says.
    pub(crate) fn new(
        location: Location,
        chart: &Chart,
        used: bool,
        versions: ChartVersions,
    ) -> Self {
        let all = chart.revisions();
        let shown = match versions {
            ChartVersions::Written(count) | ChartVersions::Tried(count) => count,
            ChartVersions::Held => all.len(),
        };
        let first = all.len().saturating_sub(shown);
        let mut held = ChartHeld::of(chart);
        // What was only tried is not a version of the chart.
        if let (ChartVersions::Tried(_), Some(last)) = (versions, all[..first].last()) {
            held.version = last.id.to_string();
        }
        let mut names = Names::default();
        let mut lines = Vec::new();
        for (index, revision) in all.iter().enumerate() {
            let said = names.said(revision);
            if index >= first {
                lines.push(format!(
                    "version {}, {} by {} at {}",
                    revision.id,
                    versions.name(),
                    revision.writer.as_str(),
                    Moment::of(revision.received_at)
                ));
                if said.is_empty() {
                    lines.push("  no account".to_owned());
                }
                lines.extend(said.into_iter().map(|line| format!("  {line}")));
            }
        }
        match versions {
            ChartVersions::Written(0) => lines.push("no version was written".to_owned()),
            ChartVersions::Tried(_) => lines
                .push("nothing was written, and the ids above are made anew when it is".to_owned()),
            ChartVersions::Written(_) | ChartVersions::Held => {}
        }
        Self {
            v: VERSION,
            ledger: location,
            conventions: TimeConvention::new(),
            chart: held,
            used,
            says: versions.name(),
            versions: all.iter().skip(first).map(WrittenVersion::of).collect(),
            lines,
        }
    }

    /// The output as plain text, without a final line break.
    pub(crate) fn text(&self) -> String {
        let mut lines = vec![
            ledger_line(&self.ledger),
            format!(
                "chart: {}{}",
                self.chart.words(),
                if self.used {
                    used_words(true)
                } else {
                    ", not used by the ledger"
                }
            ),
        ];
        lines.extend(self.lines.iter().cloned());
        lines.join("\n")
    }
}

/// The names of the accounts as each version met them, first to last.
#[derive(Debug, Default)]
struct Names(BTreeMap<AccountId, String>);

impl Names {
    fn of(&self, id: AccountId) -> String {
        self.0.get(&id).cloned().unwrap_or_else(|| id.to_string())
    }

    /// The changes of `revision`, a line each, and the names after it.
    fn said(&mut self, revision: &Revision) -> Vec<String> {
        revision
            .changes
            .iter()
            .map(|change| self.change(change))
            .collect()
    }

    fn change(&mut self, change: &Change) -> String {
        match change {
            Change::Add(new) => {
                let mut line = format!("add {} ({})", new.name.as_str(), new.id);
                if let Some(parent) = new.parent {
                    line.push_str(&format!(" under {}", self.of(parent)));
                }
                if !new.tags.is_empty() {
                    line.push_str(&format!(" [{}]", tag_words(&new.tags)));
                }
                if let Some(description) = &new.description {
                    line.push_str(&format!(": {}", description.as_str()));
                }
                self.0.insert(new.id, new.name.as_str().to_owned());
                line
            }
            Change::Rename { account, name } => {
                let line = format!("rename {} to {}", self.of(*account), name.as_str());
                self.0.insert(*account, name.as_str().to_owned());
                line
            }
            Change::Describe {
                account,
                description,
            } => match description {
                Some(text) => format!("describe {}: {}", self.of(*account), text.as_str()),
                None => format!("describe {} no more", self.of(*account)),
            },
            Change::Move { account, parent } => match parent {
                Some(parent) => format!("move {} under {}", self.of(*account), self.of(*parent)),
                None => format!("move {} to the top", self.of(*account)),
            },
            Change::SetTags { account, tags } => {
                format!("tags of {}: [{}]", self.of(*account), tag_words(tags))
            }
            Change::Merge { from, into } => {
                format!("merge {} into {}", self.of(*from), self.of(*into))
            }
            Change::Retire { account } => format!("retire {}", self.of(*account)),
            Change::Restore { account } => format!("restore {}", self.of(*account)),
        }
    }
}
