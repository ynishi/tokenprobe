//! The settings file of Claude Code: where it is, what is in it, and how it is changed.
//!
//! ```text
//! read   the file a link leads to ─> JSON ─> the shape of `env`, of `hooks` and of `permissions`
//! write  edits on the text read ─> the file still as read? ─> a copy beside it ─> a new file
//!        beside it ─> renamed over it
//! ```
//!
//! Only what an edit names is rewritten: the other members, their order and their indentation stay.
//! A file that is not JSON, or in which one of these has another shape or stands twice, is refused
//! and left: mend it, or set by hand what `tokenprobe setup` writes.

use std::collections::BTreeSet;
use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process;

use jsonc_parser::ParseOptions;
use jsonc_parser::cst::{CstInputValue, CstNode, CstObject, CstRootNode};
use serde_json::{Map, Value};

use super::wanted::{Handler, WantedHook, event};

/// How many links are followed to the file.
const LINKS: usize = 40;

/// Why the settings cannot be read or changed.
#[derive(Debug, thiserror::Error)]
pub enum SettingsError {
    /// Neither variable says where the file is.
    #[error("neither CLAUDE_CONFIG_DIR nor the home directory says where the settings are")]
    NoPlace,
    /// The operating system refused.
    #[error("{doing} {path} failed: {source}")]
    Io {
        /// What was done.
        doing: &'static str,
        /// The file.
        path: PathBuf,
        /// Why it was refused.
        source: io::Error,
    },
    /// The file is not what can be changed.
    #[error("{path} is left as it is: {why}")]
    Form {
        /// The file.
        path: PathBuf,
        /// What is wrong with it.
        why: String,
    },
    /// Something else wrote the file after it was read.
    #[error("{0} was changed meanwhile and is left as it is; run the command again")]
    Changed(PathBuf),
}

/// One change of the settings.
pub enum Edit<'a> {
    /// A variable that is not there gets a value.
    SetEnv(&'a str, &'a str),
    /// A variable goes.
    RemoveEnv(&'a str),
    /// A group with this hook follows those of its event.
    AddHook(&'a WantedHook),
    /// The hooks that do this go, and the groups that are then empty.
    RemoveHook {
        /// The event they are of.
        event: &'a str,
        /// What they do.
        handler: &'a Handler,
    },
    /// A rule follows those of `permissions.allow`.
    Allow(&'a str),
    /// The rules of this text go from `permissions.allow`.
    RemoveAllow(&'a str),
    /// `env`, `hooks`, `permissions` or a member of one (`hooks.<event>`) goes when it is empty.
    DropIfEmpty(&'a str),
}

/// A hook that is in the settings.
pub struct HeldHook<'a> {
    /// The matcher of its group.
    pub matcher: Option<&'a str>,
    /// The hook itself.
    pub hook: &'a Value,
}

impl<'a> HeldHook<'a> {
    /// What it does, when it runs a command or sends to an address.
    pub fn handler(&self) -> Option<Handler> {
        let text = |name| self.hook.get(name).and_then(Value::as_str);
        match text("type") {
            Some("http") => text("url").map(|url| Handler::Http {
                url: url.to_string(),
            }),
            _ => text("command").map(|command| Handler::Command {
                command: command.to_string(),
            }),
        }
    }
}

/// The file the settings of the user are in.
pub fn place() -> Result<PathBuf, SettingsError> {
    Ok(directory()?.join("settings.json"))
}

/// The directory Claude Code keeps its settings and its session records in.
pub fn directory() -> Result<PathBuf, SettingsError> {
    match named_directory() {
        Some(named) => Ok(named),
        None => Ok(home()?.join(".claude")),
    }
}

/// The directory `CLAUDE_CONFIG_DIR` names for what Claude Code keeps.
pub(super) fn named_directory() -> Option<PathBuf> {
    let named = env::var_os("CLAUDE_CONFIG_DIR").filter(|named| !named.is_empty());
    named.map(PathBuf::from)
}

/// The home directory.
pub(super) fn home() -> Result<PathBuf, SettingsError> {
    env::home_dir()
        .filter(|home| !home.as_os_str().is_empty())
        .ok_or(SettingsError::NoPlace)
}

/// The settings as they were read.
pub struct Settings {
    /// The file itself, not a link to it.
    pub path: PathBuf,
    /// None when there is no file.
    text: Option<String>,
    value: Map<String, Value>,
}

impl Settings {
    /// Reads the file at a path, which need not be there.
    pub fn read(path: &Path) -> Result<Settings, SettingsError> {
        let path = resolved(path)?;
        let text = text_of(&path)?;
        let value = match &text {
            None => Map::new(),
            Some(text) => checked(text).map_err(|why| SettingsError::Form {
                path: path.clone(),
                why,
            })?,
        };
        Ok(Settings { path, text, value })
    }

    /// Whether there is a file.
    pub fn is_there(&self) -> bool {
        self.text.is_some()
    }

    /// The value of a variable.
    pub fn env(&self, name: &str) -> Option<&Value> {
        self.value.get("env")?.get(name)
    }

    /// Whether this rule is among those of what may be used without asking.
    pub fn allows(&self, rule: &str) -> bool {
        let allow = self
            .value
            .get("permissions")
            .and_then(|held| held.get("allow"));
        let mut rules = allow.and_then(Value::as_array).into_iter().flatten();
        rules.any(|held| held.as_str() == Some(rule))
    }

    /// The hooks of an event.
    pub fn hooks(&self, event: &str) -> Vec<HeldHook<'_>> {
        let groups = self.value.get("hooks").and_then(|hooks| hooks.get(event));
        let groups = groups.and_then(Value::as_array).into_iter().flatten();
        groups
            .flat_map(|group| {
                let matcher = group.get("matcher").and_then(Value::as_str);
                let hooks = group.get("hooks").and_then(Value::as_array);
                let hooks = hooks.into_iter().flatten();
                hooks.map(move |hook| HeldHook { matcher, hook })
            })
            .collect()
    }

    /// The text with the edits made, and which of the members [`Edit::DropIfEmpty`] takes were made for
    /// them.
    pub fn edited(&self, edits: &[Edit]) -> Result<(String, BTreeSet<String>), SettingsError> {
        let failed = |why: String| SettingsError::Form {
            path: self.path.clone(),
            why,
        };
        let text = self.text.as_deref().unwrap_or("{}\n");
        let root = CstRootNode::parse(text, &ParseOptions::default())
            .map_err(|error| failed(error.to_string()))?;
        let top = root
            .object_value()
            .ok_or_else(|| failed("it is not an object".to_string()))?;
        let mut created = BTreeSet::new();
        for edit in edits {
            made(&top, edit, &mut created)
                .ok_or_else(|| failed("a member to change has another shape".to_string()))?;
        }
        Ok((root.to_string(), created))
    }

    /// Where the copy of the file goes that is made at this time.
    pub fn copy_at(&self, millis: i64) -> PathBuf {
        beside(&self.path, &format!(".before-tokenprobe-{millis}"))
    }

    /// Puts a text in the place of what was read, after a copy of that at `copy`.
    pub fn write(&self, text: &str, copy: &Path) -> Result<(), SettingsError> {
        let io = |doing, path: &Path| {
            let path = path.to_path_buf();
            move |source| SettingsError::Io {
                doing,
                path,
                source,
            }
        };
        if text_of(&self.path)? != self.text {
            return Err(SettingsError::Changed(self.path.clone()));
        }
        let permissions = match &self.text {
            Some(held) => {
                let permissions = fs::metadata(&self.path)
                    .map_err(io("reading", &self.path))?
                    .permissions();
                written(copy, held, Some(&permissions)).map_err(io("writing", copy))?;
                Some(permissions)
            }
            None => {
                if let Some(above) = self.path.parent() {
                    fs::create_dir_all(above).map_err(io("making", above))?;
                }
                None
            }
        };
        let next = beside(&self.path, &format!(".tokenprobe-{}", process::id()));
        written(&next, text, permissions.as_ref()).map_err(io("writing", &next))?;
        fs::rename(&next, &self.path).map_err(|source| {
            // The reason it could not be renamed is the one to say.
            let _ = fs::remove_file(&next);
            io("replacing", &self.path)(source)
        })
    }
}

/// A file that was not there, with these permissions.
fn written(path: &Path, text: &str, permissions: Option<&fs::Permissions>) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    // No one else reads it before it has the permissions it is to have.
    #[cfg(unix)]
    if permissions.is_some() {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file: File = options.open(path)?;
    if let Some(permissions) = permissions {
        file.set_permissions(permissions.clone())?;
    }
    file.write_all(text.as_bytes())?;
    file.sync_all()
}

/// The path with more at the end of its name.
fn beside(path: &Path, more: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(more);
    path.with_file_name(name)
}

/// The file a path leads to over its links.
fn resolved(path: &Path) -> Result<PathBuf, SettingsError> {
    let io = |source| SettingsError::Io {
        doing: "reading",
        path: path.to_path_buf(),
        source,
    };
    let mut at = path.to_path_buf();
    for _ in 0..LINKS {
        match fs::symlink_metadata(&at) {
            Ok(found) if found.is_symlink() => {
                let to = fs::read_link(&at).map_err(io)?;
                at = at.parent().map_or(to.clone(), |above| above.join(&to));
            }
            Ok(_) => return Ok(at),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(at),
            Err(error) => return Err(io(error)),
        }
    }
    Err(SettingsError::Form {
        path: path.to_path_buf(),
        why: "its links lead to no file".to_string(),
    })
}

/// The text of the file; none when there is none.
pub(super) fn text_of(path: &Path) -> Result<Option<String>, SettingsError> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(SettingsError::Io {
            doing: "reading",
            path: path.to_path_buf(),
            source,
        }),
    }
}

/// The members of the settings, or why they cannot be changed.
fn checked(text: &str) -> Result<Map<String, Value>, String> {
    let value: Value =
        serde_json::from_str(text).map_err(|error| format!("it is not JSON: {error}"))?;
    let Value::Object(members) = value else {
        return Err("it is not an object".to_string());
    };
    if members.get("env").is_some_and(|env| !env.is_object()) {
        return Err("`env` is not an object".to_string());
    }
    if let Some(hooks) = members.get("hooks") {
        let hooks = hooks.as_object().ok_or("`hooks` is not an object")?;
        for name in event::ALL {
            let Some(groups) = hooks.get(name) else {
                continue;
            };
            let is_group = |group: &Value| {
                let hooks = group.get("hooks").and_then(Value::as_array);
                hooks.is_some_and(|hooks| hooks.iter().all(Value::is_object))
            };
            if !groups
                .as_array()
                .is_some_and(|groups| groups.iter().all(is_group))
            {
                return Err(format!("`hooks.{name}` is not a list of groups of hooks"));
            }
        }
    }
    if let Some(permissions) = members.get("permissions") {
        let permissions = permissions
            .as_object()
            .ok_or("`permissions` is not an object")?;
        if permissions
            .get("allow")
            .is_some_and(|allow| !allow.is_array())
        {
            return Err("`permissions.allow` is not a list".to_string());
        }
    }
    // Of a name that stands twice, the one read and the one changed would differ.
    let root = CstRootNode::parse(text, &ParseOptions::default()).map_err(|e| e.to_string())?;
    if let Some(top) = root.object_value() {
        let inner = ["env", "hooks", "permissions"].map(|name| top.object_value(name));
        for object in [Some(top)].into_iter().chain(inner).flatten() {
            let mut names = BTreeSet::new();
            for property in object.properties() {
                if let Some(name) = property.decoded_name()
                    && !names.insert(name.clone())
                {
                    return Err(format!("`{name}` stands twice"));
                }
            }
        }
    }
    Ok(members)
}

/// The list `<outer>.<inner>`, made when it is not there, and then noted in `created`; none when one of
/// them has another shape.
fn list_of(
    top: &CstObject,
    outer: &str,
    inner: &str,
    created: &mut BTreeSet<String>,
) -> Option<jsonc_parser::cst::CstArray> {
    if top.get(outer).is_none() {
        created.insert(outer.to_string());
    }
    let object = top.object_value_or_create(outer)?;
    if object.get(inner).is_none() {
        created.insert(format!("{outer}.{inner}"));
    }
    object.array_value_or_create(inner)
}

/// Makes one edit; none when a member has another shape than the edit is of.
fn made(top: &CstObject, edit: &Edit, created: &mut BTreeSet<String>) -> Option<()> {
    match edit {
        Edit::SetEnv(name, value) => {
            if top.get("env").is_none() {
                created.insert("env".to_string());
            }
            let env = top.object_value_or_create("env")?;
            env.append(name, CstInputValue::String(value.to_string()));
        }
        Edit::RemoveEnv(name) => {
            if let Some(property) = top.object_value("env").and_then(|env| env.get(name)) {
                property.remove();
            }
        }
        Edit::AddHook(hook) => {
            list_of(top, "hooks", hook.event(), created)?.append(input(&hook.group()));
        }
        Edit::RemoveHook { event, handler } => {
            let (member, text) = handler.member();
            let groups = top
                .object_value("hooks")
                .and_then(|hooks| hooks.array_value(event));
            for group in groups.into_iter().flat_map(|groups| groups.elements()) {
                let hooks = group
                    .as_object()
                    .and_then(|group| group.array_value("hooks"));
                let Some(hooks) = hooks else {
                    continue;
                };
                let held = hooks.elements().into_iter();
                let doing_it: Vec<CstNode> = held
                    .filter(|hook| member_of(hook, member).as_deref() == Some(text))
                    .collect();
                if doing_it.is_empty() {
                    continue;
                }
                doing_it.into_iter().for_each(CstNode::remove);
                if hooks.elements().is_empty() {
                    group.remove();
                }
            }
        }
        Edit::Allow(rule) => {
            let allow = list_of(top, "permissions", "allow", created)?;
            allow.append(CstInputValue::String(rule.to_string()));
        }
        Edit::RemoveAllow(rule) => {
            let allow = top.object_value("permissions");
            let allow = allow.and_then(|permissions| permissions.array_value("allow"));
            let rules = allow.into_iter().flat_map(|allow| allow.elements());
            rules
                .filter(|held| text_in(held).as_deref() == Some(*rule))
                .for_each(CstNode::remove);
        }
        Edit::DropIfEmpty(member) => drop_if_empty(top, member),
    }
    Some(())
}

/// The value in the form an edit puts in.
fn input(value: &Value) -> CstInputValue {
    match value {
        Value::Null => CstInputValue::Null,
        Value::Bool(value) => CstInputValue::Bool(*value),
        Value::Number(value) => CstInputValue::Number(value.to_string()),
        Value::String(value) => CstInputValue::String(value.clone()),
        Value::Array(values) => CstInputValue::Array(values.iter().map(input).collect()),
        Value::Object(members) => {
            let members = members.iter();
            let members = members.map(|(name, value)| (name.clone(), input(value)));
            CstInputValue::Object(members.collect())
        }
    }
}

fn text_in(node: &CstNode) -> Option<String> {
    node.as_string_lit()?.decoded_value().ok()
}

fn member_of(hook: &CstNode, member: &str) -> Option<String> {
    text_in(&hook.as_object()?.get(member)?.value()?)
}

fn drop_if_empty(top: &CstObject, member: &str) {
    let property = match member.split_once('.') {
        Some((outer, inner)) => top.object_value(outer).and_then(|outer| outer.get(inner)),
        None => top.get(member),
    };
    let Some(property) = property else {
        return;
    };
    let is_empty = property
        .object_value()
        .map(|object| object.properties().is_empty())
        .or_else(|| {
            property
                .array_value()
                .map(|array| array.elements().is_empty())
        });
    if is_empty == Some(true) {
        property.remove();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(text: Option<&str>) -> Settings {
        let value = text.map_or_else(Map::new, |text| checked(text).expect("settings"));
        Settings {
            path: PathBuf::from("settings.json"),
            text: text.map(String::from),
            value,
        }
    }

    /// The text after these edits, and what was made for them.
    fn edited(text: Option<&str>, edits: &[Edit]) -> (String, Vec<String>) {
        let (text, created) = settings(text).edited(edits).expect("edited");
        (text, created.into_iter().collect())
    }

    #[test]
    fn a_rule_is_added_after_those_of_the_user_and_taken_out_alone() {
        let users =
            "{\n  \"permissions\": {\n    \"allow\": [\"Bash(ls:*)\"],\n    \"deny\": []\n  }\n}\n";
        let (with, created) = edited(Some(users), &[Edit::Allow("mcp__tokenprobe__label")]);
        assert!(created.is_empty());
        let held = settings(Some(&with));
        assert!(held.allows("mcp__tokenprobe__label") && held.allows("Bash(ls:*)"));
        assert!(!settings(Some(users)).allows("mcp__tokenprobe__label"));

        let (without, _) = edited(
            Some(&with),
            &[
                Edit::RemoveAllow("mcp__tokenprobe__label"),
                Edit::DropIfEmpty("permissions.allow"),
                Edit::DropIfEmpty("permissions"),
            ],
        );
        let value = |text: &str| serde_json::from_str::<Value>(text).expect("JSON");
        assert_eq!(value(&without), value(users));
    }

    #[test]
    fn what_was_made_for_a_rule_goes_with_it() {
        for text in [None, Some("{}"), Some("{\"model\": \"m\"}")] {
            let (with, created) = edited(text, &[Edit::Allow("a"), Edit::Allow("b")]);
            assert_eq!(created, ["permissions", "permissions.allow"]);
            let drops = created.iter().rev().map(|name| Edit::DropIfEmpty(name));
            let edits: Vec<Edit> = [Edit::RemoveAllow("a"), Edit::RemoveAllow("b")]
                .into_iter()
                .chain(drops)
                .collect();
            let (without, _) = edited(Some(&with), &edits);
            assert_eq!(
                checked(&without),
                checked(text.unwrap_or("{}")),
                "{without}"
            );
        }
    }

    #[test]
    fn a_member_of_another_shape_is_refused() {
        for (text, why) in [
            (r#"{"permissions":[]}"#, "`permissions` is not an object"),
            (
                r#"{"permissions":{"allow":"a"}}"#,
                "`permissions.allow` is not a list",
            ),
            (
                r#"{"permissions":{"allow":[],"allow":[]}}"#,
                "`allow` stands twice",
            ),
            (
                r#"{"hooks":{"Stop":{}}}"#,
                "`hooks.Stop` is not a list of groups of hooks",
            ),
            (r#"{"env":[]}"#, "`env` is not an object"),
        ] {
            assert_eq!(checked(text), Err(why.to_string()), "{text}");
        }
    }
}
