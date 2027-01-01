//! `setup install` and `setup uninstall`: what is to change is worked out, shown and asked about,
//! and only then changed.
//!
//! ```text
//! install    wanted + the settings + the MCP server there + the record ─> plan ─> shown ─> asked
//!            ─> the MCP server ─> the settings ─> the record
//! uninstall  the record + the settings + the MCP server there ─> shown ─> asked ─> the settings
//!            ─> the MCP server ─> the record removed, and the marks an earlier version kept
//! ```
//!
//! The record, `tokenprobe-installed.json` in the directory of the settings file, holds what
//! `install` put in and nothing that was there before, so `uninstall` takes out no more. Without a
//! record that can be read, `uninstall` takes out the hooks that are tokenprobe's by their form,
//! and says what is left to do by hand. A variable or an MCP server that was changed since stays.
//! What an earlier version put in is gone on from: what it lacks is added, and its hooks are
//! replaced.
//!
//! - A permission that is there already is left as it is, and is not taken out later. One put in for
//!   another program or ledger goes when the one of now is put in.
//! - A variable or an MCP server of the name that is another's is not overwritten: nothing is
//!   changed. Take it out, or set by hand what `tokenprobe setup` writes. An MCP server that is
//!   tokenprobe's for the same ledger is left as it is, wherever its program is.
//! - `claude` not found when the MCP server is to change: `install` changes nothing; `uninstall`
//!   has taken out the rest and says what to run by hand.
//! - Claude Code did not keep the MCP server where it is read, or the settings could not be
//!   written: the MCP server is put back as it was. Where that fails too, what to run is said.
//! - The input is no terminal and `--yes` is not given: nothing is changed.

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fs;
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::adapters::claude_code::settings::client::{self, ClientError, Registered};
use crate::adapters::claude_code::settings::file::{self, Edit, Settings};
use crate::adapters::claude_code::settings::wanted::{
    self, Handler, Owner, Wanted, WantedHook, event, owner,
};
use crate::adapters::shared::shell::typed;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::labelling::SERVER;
use crate::listen::who;

/// The name of the record, beside the settings file.
const RECORD: &str = "tokenprobe-installed.json";

/// What `install` put in.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Record {
    /// The variables, with the values put in.
    env: BTreeMap<String, String>,
    /// The hooks that run a command.
    hooks: Vec<RecordedHook>,
    /// The hooks that send to an address. The record of an earlier version has none.
    #[serde(default)]
    http: Vec<RecordedHttp>,
    /// The rules of what may be used without asking. The record of an earlier version has none.
    #[serde(default)]
    permissions: BTreeSet<String>,
    /// The command of the MCP server that was added, a word each.
    mcp: Option<Vec<String>>,
    /// Which of `env`, `hooks`, `hooks.<event>`, `permissions` and `permissions.allow` were made for
    /// them.
    created: BTreeSet<String>,
}

#[derive(Clone, Serialize, Deserialize)]
struct RecordedHook {
    event: String,
    command: String,
}

#[derive(Clone, Serialize, Deserialize)]
struct RecordedHttp {
    event: String,
    url: String,
}

impl Record {
    /// The hooks put in, each with its event.
    fn put_hooks(&self) -> impl Iterator<Item = (&str, Handler)> {
        let commands = self.hooks.iter().map(|held| {
            let command = held.command.clone();
            (held.event.as_str(), Handler::Command { command })
        });
        let sent = self.http.iter().map(|held| {
            let url = held.url.clone();
            (held.event.as_str(), Handler::Http { url })
        });
        commands.chain(sent)
    }

    /// Takes this for the hook of its kind that was put in for an event.
    fn put_hook(&mut self, event: &str, handler: &Handler) {
        match handler {
            Handler::Command { command } => {
                self.hooks.retain(|held| held.event != event);
                self.hooks.push(RecordedHook {
                    event: event.to_string(),
                    command: command.clone(),
                });
            }
            Handler::Http { url } => {
                self.http.retain(|held| held.event != event);
                self.http.push(RecordedHttp {
                    event: event.to_string(),
                    url: url.clone(),
                });
            }
        }
    }
}

/// The record as it is found.
enum Found {
    None,
    /// A file that is not a record; it is taken for none.
    Unreadable,
    Held(Record),
}

impl Found {
    fn record(&self) -> Option<&Record> {
        match self {
            Found::Held(record) => Some(record),
            Found::None | Found::Unreadable => None,
        }
    }
}

/// What becomes of a variable that is wanted.
pub enum EnvStep {
    /// It is not there.
    Add,
    /// It is there as wanted.
    There,
    /// It has this value, which tokenprobe put in.
    Replace(String),
    /// It has this value, which is not tokenprobe's.
    Conflict(String),
}

/// What becomes of a hook that is wanted.
pub enum HookStep {
    /// None of tokenprobe's is there.
    Add,
    /// It is there as wanted.
    There,
    /// Old ones of tokenprobe's are there, that do this.
    Replace(Vec<Handler>),
}

/// What becomes of a permission.
pub enum RuleStep {
    /// It is not there.
    Add,
    /// It is there as wanted.
    There,
    /// It is there, tokenprobe put it in, and it is wanted no more.
    Remove,
}

/// What becomes of the MCP server.
pub enum ServerStep {
    /// None of the name is there.
    Add,
    /// It is there with this command: the one wanted, or tokenprobe's for the same ledger.
    There(Vec<String>),
    /// It has this command, which tokenprobe put in.
    Replace(Vec<String>),
    /// It is this, and not tokenprobe's to change.
    Conflict(String),
}

/// What is to change.
pub struct Plan<'a> {
    env: Vec<(&'a str, &'a str, EnvStep)>,
    permissions: Vec<(&'a str, RuleStep)>,
    hooks: Vec<(&'a WantedHook, HookStep)>,
    server: ServerStep,
}

impl Plan<'_> {
    fn edits(&self) -> Vec<Edit<'_>> {
        let mut edits = Vec::new();
        for (name, value, step) in &self.env {
            match step {
                EnvStep::Add => edits.push(Edit::SetEnv(name, value)),
                EnvStep::Replace(_) => {
                    edits.push(Edit::RemoveEnv(name));
                    edits.push(Edit::SetEnv(name, value));
                }
                EnvStep::There | EnvStep::Conflict(_) => {}
            }
        }
        for (rule, step) in &self.permissions {
            match step {
                RuleStep::Add => edits.push(Edit::Allow(rule)),
                RuleStep::Remove => edits.push(Edit::RemoveAllow(rule)),
                RuleStep::There => {}
            }
        }
        for (hook, step) in &self.hooks {
            match step {
                HookStep::Add => edits.push(Edit::AddHook(hook)),
                HookStep::Replace(old) => {
                    edits.extend(old.iter().map(|handler| Edit::RemoveHook {
                        event: hook.event(),
                        handler,
                    }));
                    edits.push(Edit::AddHook(hook));
                }
                HookStep::There => {}
            }
        }
        edits
    }

    fn has_conflict(&self) -> bool {
        let mut env = self.env.iter();
        env.any(|(_, _, step)| matches!(step, EnvStep::Conflict(_)))
            || matches!(self.server, ServerStep::Conflict(_))
    }
}

/// What to change for what is wanted, given what is there and what was put in before.
pub fn plan<'a>(
    settings: &Settings,
    registered: Registered,
    wanted: &'a Wanted,
    record: Option<&'a Record>,
) -> Plan<'a> {
    let env = wanted.env.iter().map(|(name, value)| {
        let step = match settings.env(name) {
            None => EnvStep::Add,
            Some(held) if held.as_str() == Some(value.as_str()) => EnvStep::There,
            Some(held) => {
                let put = record.and_then(|record| record.env.get(*name));
                match put {
                    Some(put) if held.as_str() == Some(put.as_str()) => {
                        EnvStep::Replace(put.clone())
                    }
                    _ => EnvStep::Conflict(held.to_string()),
                }
            }
        };
        (*name, value.as_str(), step)
    });
    let recorded = record.into_iter().flat_map(|record| &record.permissions);
    let gone = recorded
        .filter(|rule| !wanted.permissions.contains(rule) && settings.allows(rule))
        .map(|rule| (rule.as_str(), RuleStep::Remove));
    let permissions = wanted.permissions.iter().map(|rule| {
        let step = if settings.allows(rule) {
            RuleStep::There
        } else {
            RuleStep::Add
        };
        (rule.as_str(), step)
    });
    let hooks = wanted.hooks.iter().map(|hook| {
        let held = settings.hooks(hook.event());
        // One event can have a hook of each kind, and each is planned by itself.
        let ours: Vec<_> = held
            .iter()
            .filter_map(|held| Some((held, held.handler()?)))
            .filter(|(_, handler)| {
                handler.member().0 == hook.handler.member().0
                    && owner(handler, wanted) == Owner::Ours
            })
            .collect();
        let step = match ours.as_slice() {
            [] => HookStep::Add,
            [(one, handler)]
                if *handler == hook.handler
                    && one.matcher == hook.matcher()
                    && one.hook.get("timeout").and_then(Value::as_u64) == Some(hook.timeout) =>
            {
                HookStep::There
            }
            old => {
                let handlers: BTreeSet<&Handler> = old.iter().map(|(_, handler)| handler).collect();
                HookStep::Replace(handlers.into_iter().cloned().collect())
            }
        };
        (hook, step)
    });
    let put = record.and_then(|record| record.mcp.as_ref());
    let server = match registered {
        Registered::Not => ServerStep::Add,
        Registered::Command(held) if held == wanted.server => ServerStep::There(held),
        Registered::Command(held) if Some(&held) == put => ServerStep::Replace(held),
        Registered::Command(held) if wanted.serves_the_ledger(&held) => ServerStep::There(held),
        Registered::Command(held) => ServerStep::Conflict(typed(&held)),
        Registered::Remote => ServerStep::Conflict("one that no command serves".to_string()),
    };
    Plan {
        env: env.collect(),
        permissions: gone.chain(permissions).collect(),
        hooks: hooks.collect(),
        server,
    }
}

/// Puts in what is wanted.
pub fn install(wanted: &Wanted, yes: bool) -> Result<(), Box<dyn Error>> {
    if cfg!(windows) {
        return Err(
            "hooks are not offered on Windows yet; set by hand what `tokenprobe setup` \
                    writes"
                .into(),
        );
    }
    let settings = Settings::read(&file::place()?)?;
    let at = settings.path.with_file_name(RECORD);
    let found = found(&at)?;
    let registered = client::registered(SERVER)?;
    let plan = plan(&settings, registered, wanted, found.record());
    let edits = plan.edits();
    // Worked out before anything is changed, so that a file that cannot be edited stops all of it.
    let (text, created) = settings.edited(&edits)?;
    let copy = settings.copy_at(now()?);
    if matches!(found, Found::Unreadable) {
        say_unreadable(&at)?;
    }
    let copied = (settings.is_there() && !edits.is_empty()).then_some(copy.as_path());
    show_plan(&plan, &settings, copied, wanted)?;
    if plan.has_conflict() {
        return Err(format!(
            "nothing was changed: what is in conflict is not tokenprobe's; take it out (a variable \
             in the settings, the MCP server with `{}`), or set by hand what `tokenprobe setup` \
             writes",
            typed(&remove())
        )
        .into());
    }
    let old = match &plan.server {
        ServerStep::Add => Some(None),
        ServerStep::Replace(old) => Some(Some(old.as_slice())),
        ServerStep::There(_) | ServerStep::Conflict(_) => None,
    };
    if edits.is_empty() && old.is_none() {
        writeln!(io::stdout(), "\nThere is nothing to change.")?;
        return Ok(());
    }
    confirm(yes)?;
    if let Some(old) = old {
        put_server(&wanted.server, old)?;
    }
    if !edits.is_empty()
        && let Err(why) = settings.write(&text, &copy)
    {
        return Err(match old {
            Some(old) => server_back(&why.to_string(), true, old).into(),
            None => why.into(),
        });
    }
    let mut record = match &found {
        Found::Held(record) => record.clone(),
        Found::None | Found::Unreadable => Record::default(),
    };
    for (name, value, step) in &plan.env {
        if matches!(step, EnvStep::Add | EnvStep::Replace(_)) {
            record.env.insert(name.to_string(), value.to_string());
        }
    }
    for (rule, step) in &plan.permissions {
        match step {
            RuleStep::Add => {
                record.permissions.insert(rule.to_string());
            }
            RuleStep::Remove => {
                record.permissions.remove(*rule);
            }
            RuleStep::There => {}
        }
    }
    for (hook, step) in &plan.hooks {
        if matches!(step, HookStep::Add | HookStep::Replace(_)) {
            record.put_hook(hook.event(), &hook.handler);
        }
    }
    if old.is_some() {
        record.mcp = Some(wanted.server.clone());
    }
    record.created.extend(created);
    keep(&at, &record).map_err(|why| {
        format!(
            "all was set, but the record of it could not be written to {}, so `setup uninstall` \
             does not know all of it: {why}",
            at.display()
        )
    })?;
    writeln!(
        io::stdout(),
        "\nDone. Claude Code has it from its next start."
    )?;
    Ok(())
}

/// Says after an install what to run, when nothing receives the events for this store.
pub fn say_listen(wanted: &Wanted, port: u16, store: &Path) -> Result<(), Box<dyn Error>> {
    if let Some(text) = who::notice(who::awaited(port, store), port, &wanted.line) {
        writeln!(io::stdout(), "\nOne thing is left to do: {text}")?;
    }
    Ok(())
}

/// The command of Claude Code that adds the MCP server under the name of tokenprobe.
fn add(server: &[String]) -> Vec<String> {
    wanted::add(SERVER, server)
}

/// The command of Claude Code that removes it.
fn remove() -> Vec<String> {
    wanted::remove(SERVER)
}

/// Has Claude Code serve this MCP server, in the place of the old one when there is one. When it
/// fails, what was there is there again, or the error says what to run.
fn put_server(server: &[String], old: Option<&[String]>) -> Result<(), String> {
    let by_hand = |why: ClientError| match why {
        ClientError::NotFound => format!(
            "the settings were not changed: {why}; set by hand what `tokenprobe setup` writes"
        ),
        ClientError::NotRun(_) | ClientError::Refused(_) => {
            format!("the settings were not changed: {why}")
        }
    };
    if old.is_some() {
        client::ran(&remove()).map_err(by_hand)?;
    }
    client::ran(&add(server)).map_err(|why| server_back(&by_hand(why), false, old))?;
    let why = match client::registered(SERVER) {
        Ok(Registered::Command(held)) if held == server => return Ok(()),
        Ok(_) => "the settings were not changed: Claude Code put the MCP server elsewhere than \
                  where those of the user are read"
            .to_string(),
        Err(why) => format!("the settings were not changed: {why}"),
    };
    Err(server_back(&why, true, old))
}

/// Puts the MCP server back as it was, after what is said in `why`: the new one removed when it was
/// `added`, and the old one there. Gives `why`, with what to run by hand when this fails.
fn server_back(why: &str, added: bool, old: Option<&[String]>) -> String {
    let steps: Vec<Vec<String>> = added.then(remove).into_iter().chain(old.map(add)).collect();
    for (at, step) in steps.iter().enumerate() {
        if let Err(also) = client::ran(step) {
            let left: Vec<String> = steps[at..].iter().map(|step| typed(step)).collect();
            return format!(
                "{why}; the MCP server could not be put back as it was ({also}): run `{}`",
                left.join(" && ")
            );
        }
    }
    why.to_string()
}

/// Takes out what `install` put in.
pub fn uninstall(ledger: &Path, wanted: &Wanted, yes: bool) -> Result<(), Box<dyn Error>> {
    let settings = Settings::read(&file::place()?)?;
    let at = settings.path.with_file_name(RECORD);
    let found = found(&at)?;
    let ours: BTreeSet<(&str, Handler)> = event::ALL
        .into_iter()
        .flat_map(|event| {
            let held = settings.hooks(event);
            let ours = held.iter().filter_map(|held| held.handler());
            let ours = ours.filter(|handler| owner(handler, wanted) == Owner::Ours);
            ours.map(|handler| (event, handler)).collect::<Vec<_>>()
        })
        .collect();
    let recorded_hooks: Vec<(&str, Handler)> = found
        .record()
        .into_iter()
        .flat_map(Record::put_hooks)
        .collect();
    let mut removals = Vec::new();
    let mut shown = Vec::new();
    let mut drops = Vec::new();
    let mut server = false;
    if let Some(record) = found.record() {
        for (name, put) in &record.env {
            match settings.env(name) {
                Some(held) if held.as_str() == Some(put.as_str()) => {
                    shown.push(format!("  env {name}={put}: take out"));
                    removals.push(Edit::RemoveEnv(name));
                }
                Some(_) => shown.push(format!("  env {name}: changed since, so it stays")),
                None => {}
            }
        }
        for rule in &record.permissions {
            if settings.allows(rule) {
                shown.push(format!("  permission {rule}: take out"));
                removals.push(Edit::RemoveAllow(rule));
            }
        }
        for (event, handler) in &recorded_hooks {
            let held = settings.hooks(event);
            if held
                .iter()
                .any(|held| held.handler().as_ref() == Some(handler))
            {
                let (_, does) = handler.member();
                shown.push(format!("  hook {event}: take out {does}"));
                removals.push(Edit::RemoveHook { event, handler });
            }
        }
        for one in &ours {
            if !recorded_hooks.contains(one) {
                let (event, (_, does)) = (one.0, one.1.member());
                shown.push(format!(
                    "  hook {event}: changed or put in by hand since, so it stays: {does}"
                ));
            }
        }
        // From the last name to the first: a member of `hooks` or `permissions` goes before that.
        drops.extend(
            record
                .created
                .iter()
                .rev()
                .map(|name| Edit::DropIfEmpty(name)),
        );
        if let Some(put) = &record.mcp {
            let becomes = match client::registered(SERVER)? {
                Registered::Command(held) if held == *put => {
                    server = true;
                    format!("take out\n    {}", typed(&remove()))
                }
                Registered::Not => "gone already".to_string(),
                Registered::Command(held) => {
                    format!("changed since, so it stays: {}", typed(&held))
                }
                Registered::Remote => "changed since, so it stays".to_string(),
            };
            shown.push(format!("MCP server {SERVER}: {becomes}"));
        }
    } else {
        for (event, handler) in &ours {
            let (_, does) = handler.member();
            shown.push(format!("  hook {event}: take out {does}"));
            removals.push(Edit::RemoveHook { event, handler });
        }
    }

    let recorded = found.record().is_some();
    let marks = marks_of(ledger);
    let marked = marks.try_exists()?;
    let mut out = io::stdout().lock();
    match found {
        Found::Held(_) => {}
        Found::None => writeln!(out, "There is no record of an install at {}.", at.display())?,
        Found::Unreadable => say_unreadable(&at)?,
    }
    if !recorded {
        let names: Vec<&str> = wanted.env.iter().map(|(name, _)| *name).collect();
        writeln!(
            out,
            "The variables, the permissions and the MCP server stay. By hand: take {} out of `env` \
             and {} out of `permissions.allow` in {}, and run\n{}",
            names.join(", "),
            wanted.permissions.join(", "),
            settings.path.display(),
            typed(&remove())
        )?;
    }
    if removals.is_empty() && !recorded && !marked {
        writeln!(out, "There is nothing to take out.")?;
        return Ok(());
    }
    writeln!(out, "The settings file: {}", settings.path.display())?;
    for line in &shown {
        writeln!(out, "{line}")?;
    }
    if recorded {
        writeln!(out, "The record {} is removed.", at.display())?;
    }
    if marked {
        writeln!(
            out,
            "The marks that the hooks of an earlier version kept in {} are removed.",
            marks.display()
        )?;
    }
    let changes = !removals.is_empty();
    let copy = settings.copy_at(now()?);
    if changes {
        say_copy(&mut out, &copy)?;
    }
    drop(out);
    removals.extend(drops);
    let (text, _) = settings.edited(&removals)?;
    confirm(yes)?;
    if changes {
        settings.write(&text, &copy)?;
    }
    if server {
        client::ran(&remove()).map_err(|why| {
            format!(
                "the settings are as shown, but the MCP server is still there: {why}; take it out \
                 by hand with `{}`, and run `tokenprobe setup uninstall` again for the rest",
                typed(&remove())
            )
        })?;
    }
    if recorded {
        fs::remove_file(&at).map_err(|why| format!("removing {} failed: {why}", at.display()))?;
    }
    if marked {
        fs::remove_dir_all(&marks)
            .map_err(|why| format!("removing {} failed: {why}", marks.display()))?;
    }
    writeln!(io::stdout(), "\nDone.")?;
    Ok(())
}

/// The directory the hooks of an earlier version kept marks in: `<name of the ledger>.hook`.
fn marks_of(ledger: &Path) -> PathBuf {
    let mut name = ledger.file_name().unwrap_or_default().to_os_string();
    name.push(".hook");
    ledger.with_file_name(name)
}

/// Shows what is to change. `copy` is where the settings file as it is goes, when it is changed.
fn show_plan(
    plan: &Plan,
    settings: &Settings,
    copy: Option<&Path>,
    wanted: &Wanted,
) -> io::Result<()> {
    let mut out = io::stdout().lock();
    let made = if settings.is_there() {
        ""
    } else {
        " (it is not there, and is made)"
    };
    writeln!(out, "The settings file: {}{made}", settings.path.display())?;
    for (name, value, step) in &plan.env {
        let step = match step {
            EnvStep::Add => "add".to_string(),
            EnvStep::There => "there".to_string(),
            EnvStep::Replace(old) => format!("replace {old}"),
            EnvStep::Conflict(held) => format!("conflict, it is {held}"),
        };
        writeln!(out, "  env {name}={value}: {step}")?;
    }
    for (rule, step) in &plan.permissions {
        let step = match step {
            RuleStep::Add => "add",
            RuleStep::There => "there",
            RuleStep::Remove => "take out",
        };
        writeln!(out, "  permission {rule}: {step}")?;
    }
    for (hook, step) in &plan.hooks {
        let step = match step {
            HookStep::Add => "add".to_string(),
            HookStep::There => "there".to_string(),
            HookStep::Replace(old) => {
                let old: Vec<&str> = old.iter().map(|handler| handler.member().1).collect();
                format!("replace {}", old.join(", "))
            }
        };
        let matcher = hook.matcher().map(|matcher| format!(" of {matcher}"));
        writeln!(
            out,
            "  hook {}{}: {step}\n    {} (timeout {})",
            hook.event(),
            matcher.unwrap_or_default(),
            hook.handler.member().1,
            hook.timeout
        )?;
    }
    let step = match &plan.server {
        ServerStep::Add => format!("add\n    {}", typed(&add(&wanted.server))),
        ServerStep::There(held) => format!("there, and left as it is\n    {}", typed(held)),
        ServerStep::Replace(old) => format!(
            "replace {}\n    {}\n    {}",
            typed(old),
            typed(&remove()),
            typed(&add(&wanted.server))
        ),
        ServerStep::Conflict(held) => format!("conflict, it is {held}"),
    };
    writeln!(out, "MCP server {SERVER}: {step}")?;
    if let Some(copy) = copy {
        say_copy(&mut out, copy)?;
    }
    writeln!(out, "To undo it: {} setup uninstall", wanted.line)
}

fn say_copy(out: &mut impl Write, copy: &Path) -> io::Result<()> {
    writeln!(
        out,
        "A copy of the file as it is goes to {}",
        copy.display()
    )
}

fn confirm(yes: bool) -> Result<(), Box<dyn Error>> {
    if yes {
        return Ok(());
    }
    if !io::stdin().is_terminal() {
        return Err(
            "nothing was changed: the input is no terminal, so no one can be asked; \
                    `--yes` does not ask"
                .into(),
        );
    }
    let mut out = io::stdout().lock();
    write!(out, "\nMake these changes? [y/N] ")?;
    out.flush()?;
    let mut said = String::new();
    io::stdin().read_line(&mut said)?;
    if matches!(said.trim(), "y" | "Y" | "yes") {
        Ok(())
    } else {
        Err("nothing was changed".into())
    }
}

/// The time now in milliseconds, for the name of a copy.
fn now() -> Result<i64, Box<dyn Error>> {
    let since = SystemTime::now().duration_since(UNIX_EPOCH)?;
    Ok(i64::try_from(since.as_millis())?)
}

fn found(at: &Path) -> Result<Found, Box<dyn Error>> {
    match fs::read(at) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes).map_or(Found::Unreadable, Found::Held)),
        Err(why) if why.kind() == io::ErrorKind::NotFound => Ok(Found::None),
        Err(why) => Err(format!("reading {} failed: {why}", at.display()).into()),
    }
}

fn say_unreadable(at: &Path) -> io::Result<()> {
    writeln!(
        io::stdout(),
        "{} cannot be read as a record of an install, and is taken for none.",
        at.display()
    )
}

/// Writes the record in the place of the one before.
fn keep(at: &Path, record: &Record) -> Result<(), Box<dyn Error>> {
    let mut text = serde_json::to_string_pretty(record)?;
    text.push('\n');
    let next = at.with_file_name(format!("{RECORD}.{}", process::id()));
    fs::write(&next, text)?;
    fs::rename(&next, at)?;
    Ok(())
}
