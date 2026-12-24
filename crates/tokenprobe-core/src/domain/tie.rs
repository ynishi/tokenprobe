//! The records of a tool call and of the start of a subagent's run: what the hook
//! keeps before a tool call, what the transcript import keeps of the line that
//! holds a tool call's `tool_use`, and what a subagent transcript's metadata says
//! of the tool call that started its run (REQ-9).
//!
//! ```text
//! hook before a tool call ──> ToolCallTie        (session, tool call id)  run, tool, prompt
//! transcript tool_use line ─> TranscriptToolUse  (session, tool call id, run of the file)
//!                                                tool, the prompt (main run) or the
//!                                                instruction the line answers (a subagent)
//! subagent metadata ────────> RunStart           (session, agent id)      started by
//!
//! Kept<K, T>   the values of one kind by their key, and the keys a second,
//!              different value was received for (a dispute)
//!   read(key)  ─> Kept(&T) | Disputed | NotSeen
//! ToolCallRecords = ties + tool uses     RunStarts = starts
//! ```
//!
//! Invariants:
//!
//! - Each value holds ids and words, and nothing of a prompt, a tool's input or a
//!   path.
//! - A key that has a dispute is read as [`Read::Disputed`], whatever value was
//!   kept first under it: no record is chosen over another (ADR-43).
//! - Nothing here compares times or the order of lines: a record is found by the
//!   equality of its key.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

use crate::domain::ids::{AgentId, PromptId, SessionId, ToolCallId};
use crate::domain::instruction::Answers;
use crate::domain::link::sighting::CallKey;
use crate::domain::observation::{Parent, SeenPlace};
use crate::domain::prompt::PromptRef;
use crate::domain::work::WorktreeRef;

/// What a record of a tool call says of the prompt the call was made in.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CarriedPrompt {
    /// The record carried this prompt id.
    Carried(PromptId),
    /// The record carried no prompt id.
    NotCarried,
    /// The hook's input held a `prompt_id` that is not an id.
    Unreadable,
}

impl CarriedPrompt {
    /// The prompt id carried, if any.
    pub fn prompt(&self) -> Option<&PromptId> {
        match self {
            Self::Carried(prompt) => Some(prompt),
            Self::NotCarried | Self::Unreadable => None,
        }
    }
}

/// The tools tokenprobe keeps a record of before their calls. One table of the
/// adapter of the agent maps the agent's names of tools to these.
///
/// `W` is what the record says of the worktree of a call of a marking tool: a
/// hook's tie holds a [`CallWorktree`], and a transcript's tool use, which
/// names none, holds [`NoWorktree`] ([`UsedTool`]). So a tie that names no
/// worktree cannot be made.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TiedCall<W = CallWorktree> {
    /// The tool that runs a shell command.
    Bash,
    /// The tool that starts a subagent.
    SubagentStart,
    /// A message to a running agent: the agent the record names as its addressee.
    SubagentMessage {
        /// The addressee.
        to: Addressee,
    },
    /// One of tokenprobe's tools that mark work (ADR-112): which one, and what
    /// the record says of the worktree of the call's working directory.
    WorkMark {
        /// The tool: start, continue or stop.
        tool: MarkTool,
        /// The worktree the record names.
        worktree: W,
    },
    /// A tool earlier versions had, which stated work done or dropped: no
    /// record of it is made any more, and the ones a ledger holds are read.
    WorkSay,
}

/// The tool of a transcript's tool use: a transcript names no worktree.
pub type UsedTool = TiedCall<NoWorktree>;

/// That a record names no worktree: a transcript's tool use of a marking tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NoWorktree;

/// Which of tokenprobe's tools that mark work a call is of (ADR-112).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MarkTool {
    /// The tool that starts a piece of work.
    Start,
    /// The tool that continues a piece of work.
    Continue,
    /// The tool that stops the work open.
    Stop,
}

/// The worktree a hook's tie of a call of one of tokenprobe's marking tools
/// names.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CallWorktree {
    /// The worktree of the call's working directory, named as a stamp names it.
    In(WorktreeRef),
    /// The directory is in no worktree.
    NotInWorktree,
    /// The hook's input held no directory, or git could not be asked.
    Unreadable,
}

/// Why a tie of a marking tool names no worktree: a [`CallWorktree`] other than
/// [`CallWorktree::In`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NoCallWorktree {
    /// The directory is in no worktree.
    NotInWorktree,
    /// The hook's input held no directory, or git could not be asked.
    Unreadable,
}

impl CallWorktree {
    /// The worktree named, or why none is.
    ///
    /// # Errors
    ///
    /// [`NoCallWorktree`]: the tie names no worktree, and why.
    pub fn worktree(&self) -> Result<WorktreeRef, NoCallWorktree> {
        match self {
            Self::In(worktree) => Ok(*worktree),
            Self::NotInWorktree => Err(NoCallWorktree::NotInWorktree),
            Self::Unreadable => Err(NoCallWorktree::Unreadable),
        }
    }
}

/// The session a call of one of tokenprobe's tools was made in, named by the
/// id of the call alone, written once by the hook before the call (ADR-112).
///
/// The server of tokenprobe's tools is given the id of the call and nothing
/// else: this record lets it find the call's tie, which is named by the session
/// and the id. A second record of the same id that names another session is a
/// dispute, and the tools write nothing for that id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkToolCall {
    call: ToolCallId,
    session: SessionId,
}

impl WorkToolCall {
    /// The record that the tool call `call` was made in `session`.
    pub fn new(call: ToolCallId, session: SessionId) -> Self {
        Self { call, session }
    }

    /// The id of the tool call.
    pub fn call(&self) -> &ToolCallId {
        &self.call
    }

    /// The session the call was made in.
    pub fn session(&self) -> &SessionId {
        &self.session
    }
}

/// The agent a message is addressed to, as a record says.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Addressee {
    /// This agent.
    Agent(AgentId),
    /// The record named no addressee.
    NotCarried,
    /// The record named an addressee that is not an id.
    Unreadable,
}

/// The facts of one tool call the hook kept before it, named by the session and
/// the id of the tool call (ADR-61), written once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolCallTie {
    key: CallKey,
    run: SeenPlace,
    tool: TiedCall,
    prompt: CarriedPrompt,
}

impl ToolCallTie {
    /// The tie of the tool call `key`, made in `run`, of `tool`, with what its
    /// input said of the prompt.
    pub fn new(key: CallKey, run: SeenPlace, tool: TiedCall, prompt: CarriedPrompt) -> Self {
        Self {
            key,
            run,
            tool,
            prompt,
        }
    }

    /// The session and the id of the tool call.
    pub fn key(&self) -> &CallKey {
        &self.key
    }

    /// The run the call was made in, as far as the hook's agent id tells it.
    pub fn run(&self) -> &SeenPlace {
        &self.run
    }

    /// The tool.
    pub fn tool(&self) -> &TiedCall {
        &self.tool
    }

    /// What the hook's input said of the prompt.
    pub fn prompt(&self) -> &CarriedPrompt {
        &self.prompt
    }
}

/// The run a transcript's line of a tool call was written in, and what the line
/// says of where the call stands in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolUseRun {
    /// In the main run's file: the prompt by ADR-44's rule. The reader never
    /// gives [`CarriedPrompt::Unreadable`] here: a prompt id that is not an id
    /// makes the line an unreadable input.
    Main {
        /// The prompt the line's parent links lead to.
        prompt: CarriedPrompt,
    },
    /// In a subagent's file: the instruction the line answers.
    Agent {
        /// The subagent.
        agent: AgentId,
        /// The instruction its parent links lead to.
        answers: Answers,
    },
}

impl ToolUseRun {
    /// The run of the file, as a place keys it.
    pub fn place(&self) -> SeenPlace {
        match self {
            Self::Main { .. } => SeenPlace::Main,
            Self::Agent { agent, .. } => SeenPlace::Agent(agent.clone()),
        }
    }
}

/// A tool call as a transcript wrote it: the line holding its `tool_use`, in the
/// file of one run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranscriptToolUse {
    key: CallKey,
    tool: UsedTool,
    run: ToolUseRun,
}

impl TranscriptToolUse {
    /// The line of the tool call `key`, of `tool`, in the file of `run`.
    pub fn new(key: CallKey, tool: UsedTool, run: ToolUseRun) -> Self {
        Self { key, tool, run }
    }

    /// The session and the id of the tool call.
    pub fn key(&self) -> &CallKey {
        &self.key
    }

    /// The tool.
    pub fn tool(&self) -> &UsedTool {
        &self.tool
    }

    /// The run of the file and what the line says in it.
    pub fn run(&self) -> &ToolUseRun {
        &self.run
    }

    /// The key it is kept and found by: its tool call and the run of its file.
    pub fn kept_key(&self) -> (CallKey, SeenPlace) {
        (self.key.clone(), self.run.place())
    }
}

/// What a read of one key of the records finds.
#[derive(Debug, PartialEq, Eq)]
pub enum Read<'a, T> {
    /// One value, and no other value was received for the key.
    Kept(&'a T),
    /// Values that differ were received for the key: none is chosen.
    Disputed,
    /// Nothing was received for the key.
    NotSeen,
}

/// The values of one kind of record by their key, and the keys a second value
/// that differs was received for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kept<K: Ord, T> {
    kept: BTreeMap<K, T>,
    disputed: BTreeSet<K>,
}

impl<K: Ord, T> Default for Kept<K, T> {
    fn default() -> Self {
        Self {
            kept: BTreeMap::new(),
            disputed: BTreeSet::new(),
        }
    }
}

impl<K: Ord + Clone, T> Kept<K, T> {
    /// The values `kept` by their key, and the keys `disputed`. A key given twice
    /// in `kept` keeps the first value given and is disputed, as a store's
    /// second, different value of one key is.
    pub fn new(
        kept: impl IntoIterator<Item = (K, T)>,
        disputed: impl IntoIterator<Item = K>,
    ) -> Self {
        let mut held = BTreeMap::new();
        let mut twice = BTreeSet::new();
        for (key, value) in kept {
            match held.entry(key) {
                Entry::Occupied(first) => {
                    twice.insert(first.key().clone());
                }
                Entry::Vacant(free) => {
                    free.insert(value);
                }
            }
        }
        twice.extend(disputed);
        Self {
            kept: held,
            disputed: twice,
        }
    }

    /// What is known under `key`.
    pub fn read(&self, key: &K) -> Read<'_, T> {
        if self.disputed.contains(key) {
            return Read::Disputed;
        }
        match self.kept.get(key) {
            Some(value) => Read::Kept(value),
            None => Read::NotSeen,
        }
    }

    /// Every key with no dispute and its value, in the order of the keys.
    pub fn undisputed(&self) -> impl Iterator<Item = (&K, &T)> {
        self.kept
            .iter()
            .filter(|(key, _)| !self.disputed.contains(*key))
    }

    /// Every key that has a value or a dispute, in the order of the keys, each
    /// once.
    pub fn keys(&self) -> impl Iterator<Item = &K> {
        let all: BTreeSet<&K> = self.kept.keys().chain(self.disputed.iter()).collect();
        all.into_iter()
    }
}

impl<'a, T> Read<'a, T> {
    /// The same read, of the part `part` gives of a value kept.
    fn map<U>(self, part: impl FnOnce(&'a T) -> &'a U) -> Read<'a, U> {
        match self {
            Self::Kept(value) => Read::Kept(part(value)),
            Self::Disputed => Read::Disputed,
            Self::NotSeen => Read::NotSeen,
        }
    }
}

/// A tool use of the main run's file, whole, and the prompt it holds.
#[derive(Debug, Clone, PartialEq, Eq)]
struct MainUse {
    used: TranscriptToolUse,
    prompt: CarriedPrompt,
}

/// A tool use of a subagent's file, whole, and the instruction it answers.
#[derive(Debug, Clone, PartialEq, Eq)]
struct AgentUse {
    used: TranscriptToolUse,
    answers: Answers,
}

/// A tool use filed by the run its own value names: the key it is kept under
/// is made from it and nothing else.
enum Filed {
    Main(CallKey, MainUse),
    Agent((CallKey, AgentId), AgentUse),
}

impl Filed {
    fn of(used: TranscriptToolUse) -> Self {
        let key = used.key.clone();
        match &used.run {
            ToolUseRun::Main { prompt } => {
                let prompt = prompt.clone();
                Self::Main(key, MainUse { used, prompt })
            }
            ToolUseRun::Agent { agent, answers } => {
                let key = (key, agent.clone());
                let answers = answers.clone();
                Self::Agent(key, AgentUse { used, answers })
            }
        }
    }
}

/// The records of tool calls of a ledger: the hook's ties and the transcripts'
/// tool uses.
///
/// Every record is kept under the key made from its own value, so a record
/// found under a key is of that tool call and of that run: a tool use of the
/// main run's file is read with its prompt and one of a subagent's file with
/// its instruction, and neither can be found under the other's run.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ToolCallRecords {
    ties: Kept<CallKey, ToolCallTie>,
    main_uses: Kept<CallKey, MainUse>,
    agent_uses: Kept<(CallKey, AgentId), AgentUse>,
}

impl ToolCallRecords {
    /// The ties and the tool uses kept, and those received again and set apart
    /// as disputes of their keys; each key is made from the record.
    pub fn new(
        ties: impl IntoIterator<Item = ToolCallTie>,
        tie_disputes: impl IntoIterator<Item = ToolCallTie>,
        uses: impl IntoIterator<Item = TranscriptToolUse>,
        use_disputes: impl IntoIterator<Item = TranscriptToolUse>,
    ) -> Self {
        let ties = Kept::new(
            ties.into_iter().map(|tie| (tie.key.clone(), tie)),
            tie_disputes.into_iter().map(|tie| tie.key),
        );
        let (mut main, mut agent) = (Vec::new(), Vec::new());
        for used in uses {
            match Filed::of(used) {
                Filed::Main(key, used) => main.push((key, used)),
                Filed::Agent(key, used) => agent.push((key, used)),
            }
        }
        let (mut main_disputed, mut agent_disputed) = (Vec::new(), Vec::new());
        for used in use_disputes {
            match Filed::of(used) {
                Filed::Main(key, _) => main_disputed.push(key),
                Filed::Agent(key, _) => agent_disputed.push(key),
            }
        }
        Self {
            ties,
            main_uses: Kept::new(main, main_disputed),
            agent_uses: Kept::new(agent, agent_disputed),
        }
    }

    /// Every prompt a record with no dispute carries, of the hook's ties and of
    /// the tool uses of the main run's file, each with the session of its tool
    /// call: the prompts a route can reach through a tool call. A prompt may
    /// come more than once.
    pub fn prompts(&self) -> impl Iterator<Item = PromptRef> + '_ {
        let tied = self
            .ties
            .undisputed()
            .filter_map(|(key, tie)| Some((key, tie.prompt().prompt()?)));
        let used = self
            .main_uses
            .undisputed()
            .filter_map(|(key, used)| Some((key, used.prompt.prompt()?)));
        tied.chain(used)
            .map(|(key, prompt)| PromptRef::new(key.session().clone(), prompt.clone()))
    }

    /// The hook's tie of the tool call `key`.
    pub fn tie(&self, key: &CallKey) -> Read<'_, ToolCallTie> {
        self.ties.read(key)
    }

    /// The tool use of the tool call `key` in the file of `run`, and only there:
    /// a line of the same tool call in another run's file is another record.
    pub fn transcript_use(&self, key: &CallKey, run: &SeenPlace) -> Read<'_, TranscriptToolUse> {
        match run {
            SeenPlace::Main => self.main_uses.read(key).map(|kept| &kept.used),
            SeenPlace::Agent(agent) => self
                .agent_uses
                .read(&(key.clone(), agent.clone()))
                .map(|kept| &kept.used),
        }
    }

    /// What the tool use of the tool call `key` in the main run's file says of
    /// the prompt.
    pub fn main_use_prompt(&self, key: &CallKey) -> Read<'_, CarriedPrompt> {
        self.main_uses.read(key).map(|kept| &kept.prompt)
    }

    /// The instruction the tool use of the tool call `key` in the file of
    /// `agent` answers.
    pub fn agent_use_answers(&self, key: &CallKey, agent: &AgentId) -> Read<'_, Answers> {
        self.agent_uses
            .read(&(key.clone(), agent.clone()))
            .map(|kept| &kept.answers)
    }

    /// The tool calls of the main run of `session` that sent a message to
    /// `agent`, by either record, in the order of their ids, each once.
    ///
    /// A tool call counts when at least one of its records is kept, none is
    /// disputed, and every record kept says it is a message to `agent` made in
    /// the main run. A tool call whose records name different addressees, or
    /// whose tie says it was made in another run, counts for no addressee.
    pub fn messages_to<'a>(
        &'a self,
        session: &SessionId,
        agent: &AgentId,
    ) -> impl Iterator<Item = &'a ToolCallId> + use<'a> {
        let mut calls: BTreeSet<&CallKey> = BTreeSet::new();
        calls.extend(self.ties.keys().filter(|key| key.session() == session));
        calls.extend(self.main_uses.keys().filter(|key| key.session() == session));
        calls
            .into_iter()
            .filter(|key| self.sends_to(key, agent))
            .map(CallKey::call)
            .collect::<Vec<_>>()
            .into_iter()
    }

    /// Whether the records of the tool call `key` say, without a dispute and
    /// with one voice, that the main run sent it as a message to `agent`.
    fn sends_to(&self, key: &CallKey, agent: &AgentId) -> bool {
        fn to_agent<W>(tool: &TiedCall<W>, agent: &AgentId) -> bool {
            matches!(tool, TiedCall::SubagentMessage { to: Addressee::Agent(to) } if to == agent)
        }
        let tie = match self.tie(key) {
            Read::Disputed => return false,
            Read::NotSeen => None,
            Read::Kept(tie) => Some(tie.run() == &SeenPlace::Main && to_agent(tie.tool(), agent)),
        };
        let used = match self.transcript_use(key, &SeenPlace::Main) {
            Read::Disputed => return false,
            Read::NotSeen => None,
            Read::Kept(used) => Some(to_agent(used.tool(), agent)),
        };
        match (tie, used) {
            (None, None) => false,
            (Some(says), None) | (None, Some(says)) => says,
            (Some(tie), Some(used)) => tie && used,
        }
    }

    /// The ties of Bash tool calls with no dispute, in the order of their keys.
    pub fn bash_ties(&self) -> impl Iterator<Item = &ToolCallTie> {
        self.ties
            .undisputed()
            .map(|(_, tie)| tie)
            .filter(|tie| tie.tool() == &TiedCall::Bash)
    }
}

/// What a subagent transcript's metadata says of the tool call that started the
/// run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartedBy {
    /// The tool call `toolUseId` names, made in the run `parentAgentId` names
    /// (the main run when the metadata names none: the metadata says so of a run
    /// the main run started).
    ToolCall {
        /// The tool call that started the run.
        tool_call: ToolCallId,
        /// The run it was made in.
        parent: Parent,
    },
    /// The metadata named no tool call.
    NotCarried,
}

/// That a subagent's run was started, from its transcript's metadata (REQ-9),
/// named by the session and the agent id, written once.
///
/// It is not held by a run's place ([`RunRef`](crate::domain::observation::RunRef)):
/// a run is compared and keyed by its place, and a start read later would make two
/// runs of one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunStart {
    session: SessionId,
    agent: AgentId,
    by: StartedBy,
}

impl RunStart {
    /// The start of the run of `agent` in `session`.
    pub fn new(session: SessionId, agent: AgentId, by: StartedBy) -> Self {
        Self { session, agent, by }
    }

    /// The session.
    pub fn session(&self) -> &SessionId {
        &self.session
    }

    /// The agent whose run was started.
    pub fn agent(&self) -> &AgentId {
        &self.agent
    }

    /// What started it.
    pub fn by(&self) -> &StartedBy {
        &self.by
    }

    /// The key it is kept and found by.
    pub fn kept_key(&self) -> (SessionId, AgentId) {
        (self.session.clone(), self.agent.clone())
    }
}

/// The starts of the subagents' runs of a ledger.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunStarts(Kept<(SessionId, AgentId), StartedBy>);

impl RunStarts {
    /// The starts kept, by session and agent id.
    pub fn new(kept: Kept<(SessionId, AgentId), StartedBy>) -> Self {
        Self(kept)
    }

    /// What started the run of `agent` in `session`.
    pub fn of(&self, session: &SessionId, agent: &AgentId) -> Read<'_, StartedBy> {
        self.0.read(&(session.clone(), agent.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(text: &str) -> SessionId {
        SessionId::try_from(text).expect("valid")
    }

    fn agent(text: &str) -> AgentId {
        AgentId::try_from(text).expect("valid")
    }

    fn call(text: &str) -> ToolCallId {
        ToolCallId::try_from(text).expect("valid")
    }

    fn prompt(text: &str) -> PromptId {
        PromptId::try_from(text).expect("valid")
    }

    fn key(text: &str) -> CallKey {
        CallKey::new(session("s1"), call(text))
    }

    fn message_to<W>(to: &str) -> TiedCall<W> {
        TiedCall::SubagentMessage {
            to: Addressee::Agent(agent(to)),
        }
    }

    fn tie(id: &str, run: SeenPlace, tool: TiedCall) -> ToolCallTie {
        ToolCallTie::new(key(id), run, tool, CarriedPrompt::Carried(prompt("p1")))
    }

    fn main_use(id: &str, tool: UsedTool) -> TranscriptToolUse {
        TranscriptToolUse::new(
            key(id),
            tool,
            ToolUseRun::Main {
                prompt: CarriedPrompt::Carried(prompt("p1")),
            },
        )
    }

    fn records(ties: Vec<ToolCallTie>, uses: Vec<TranscriptToolUse>) -> ToolCallRecords {
        ToolCallRecords::new(ties, [], uses, [])
    }

    #[test]
    fn a_key_reads_its_value_or_its_dispute_or_nothing() {
        let kept: Kept<u8, &str> = Kept::new([(1, "one"), (2, "two")], [2, 3]);
        assert_eq!(kept.read(&1), Read::Kept(&"one"));
        assert_eq!(kept.read(&2), Read::Disputed, "a kept value is not chosen");
        assert_eq!(
            kept.read(&3),
            Read::Disputed,
            "a dispute with no value kept"
        );
        assert_eq!(kept.read(&4), Read::NotSeen);
        assert_eq!(kept.keys().copied().collect::<Vec<_>>(), [1, 2, 3]);
        assert_eq!(kept.undisputed().map(|(k, _)| *k).collect::<Vec<_>>(), [1]);
    }

    #[test]
    fn a_key_given_twice_is_disputed() {
        let kept: Kept<u8, &str> = Kept::new([(1, "one"), (1, "other")], []);
        assert_eq!(kept.read(&1), Read::Disputed);
    }

    #[test]
    fn a_tool_use_is_found_only_in_the_file_of_its_run() {
        let copied = TranscriptToolUse::new(
            key("t1"),
            TiedCall::SubagentStart,
            ToolUseRun::Agent {
                agent: agent("a1"),
                answers: Answers::Copied,
            },
        );
        let found = records(vec![], vec![copied.clone()]);
        assert_eq!(
            found.transcript_use(&key("t1"), &SeenPlace::Agent(agent("a1"))),
            Read::Kept(&copied)
        );
        assert_eq!(
            found.agent_use_answers(&key("t1"), &agent("a1")),
            Read::Kept(&Answers::Copied)
        );
        assert_eq!(
            found.transcript_use(&key("t1"), &SeenPlace::Main),
            Read::NotSeen
        );
        assert_eq!(found.main_use_prompt(&key("t1")), Read::NotSeen);
        assert_eq!(
            found.agent_use_answers(&key("t1"), &agent("a2")),
            Read::NotSeen
        );
    }

    #[test]
    fn a_tool_use_is_kept_under_the_run_its_value_names_and_so_is_its_dispute() {
        let in_main = main_use("t1", TiedCall::Bash);
        let other = main_use("t1", TiedCall::SubagentStart);
        let found = ToolCallRecords::new([], [], [in_main.clone()], []);
        assert_eq!(
            found.main_use_prompt(&key("t1")),
            Read::Kept(&CarriedPrompt::Carried(prompt("p1")))
        );
        assert_eq!(
            found.transcript_use(&key("t1"), &SeenPlace::Main),
            Read::Kept(&in_main)
        );
        let disputed = ToolCallRecords::new([], [], [in_main], [other]);
        assert_eq!(disputed.main_use_prompt(&key("t1")), Read::Disputed);
        assert_eq!(
            disputed.transcript_use(&key("t1"), &SeenPlace::Main),
            Read::Disputed
        );
    }

    #[test]
    fn a_message_counts_when_every_record_kept_names_the_agent() {
        let found = records(
            vec![
                tie("t1", SeenPlace::Main, message_to("a1")),
                tie("t2", SeenPlace::Main, message_to("a1")),
                tie("t3", SeenPlace::Main, message_to("a2")),
                tie("t4", SeenPlace::Agent(agent("a9")), message_to("a1")),
                tie("t6", SeenPlace::Main, TiedCall::SubagentStart),
            ],
            vec![
                // The two records of t2 name different addressees.
                main_use("t2", message_to("a2")),
                main_use("t5", message_to("a1")),
            ],
        );
        let sent: Vec<&str> = found
            .messages_to(&session("s1"), &agent("a1"))
            .map(ToolCallId::as_str)
            .collect();
        assert_eq!(sent, ["t1", "t5"]);
        let to_other: Vec<&str> = found
            .messages_to(&session("s1"), &agent("a2"))
            .map(ToolCallId::as_str)
            .collect();
        assert_eq!(to_other, ["t3"]);
        assert_eq!(found.messages_to(&session("s2"), &agent("a1")).count(), 0);
    }

    #[test]
    fn a_disputed_record_sends_no_message() {
        let found = ToolCallRecords::new(
            [tie("t1", SeenPlace::Main, message_to("a1"))],
            [tie("t1", SeenPlace::Main, message_to("a2"))],
            [],
            [],
        );
        assert_eq!(found.messages_to(&session("s1"), &agent("a1")).count(), 0);
        assert_eq!(found.tie(&key("t1")), Read::Disputed);
    }

    #[test]
    fn the_bash_ties_are_those_of_bash_with_no_dispute() {
        let found = ToolCallRecords::new(
            [
                tie("t1", SeenPlace::Main, TiedCall::Bash),
                tie("t2", SeenPlace::Main, TiedCall::Bash),
                tie("t3", SeenPlace::Main, TiedCall::SubagentStart),
            ],
            [tie("t2", SeenPlace::Agent(agent("a1")), TiedCall::Bash)],
            [],
            [],
        );
        let bash: Vec<&str> = found
            .bash_ties()
            .map(|tie| tie.key().call().as_str())
            .collect();
        assert_eq!(bash, ["t1"]);
    }

    #[test]
    fn a_start_is_found_by_its_session_and_agent() {
        let start = RunStart::new(
            session("s1"),
            agent("a1"),
            StartedBy::ToolCall {
                tool_call: call("t1"),
                parent: Parent::Main,
            },
        );
        let starts = RunStarts::new(Kept::new(
            [(start.kept_key(), start.by().clone())],
            [(session("s1"), agent("a2"))],
        ));
        assert_eq!(
            starts.of(&session("s1"), &agent("a1")),
            Read::Kept(start.by())
        );
        assert_eq!(starts.of(&session("s1"), &agent("a2")), Read::Disputed);
        assert_eq!(starts.of(&session("s2"), &agent("a1")), Read::NotSeen);
    }

    #[test]
    fn a_carried_prompt_gives_its_id_only_when_carried() {
        assert_eq!(
            CarriedPrompt::Carried(prompt("p1")).prompt(),
            Some(&prompt("p1"))
        );
        assert_eq!(CarriedPrompt::NotCarried.prompt(), None);
        assert_eq!(CarriedPrompt::Unreadable.prompt(), None);
    }
}
