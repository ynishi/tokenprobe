//! The chain of lines of one file: the prompt a response was made in, and the instruction a response
//! of a subagent answers (ADR-44, ADR-149). By ids and the shape of lines, never by their order or
//! their time.
//!
//! The prompt is the first `promptId` met from the response up its `parentUuid`.
//!
//! For the instruction two sets of lines are told before any walk. The copy: the lines that hold a
//! `tool_use` of the id that started the subagent, and every line their parents lead to. The openings:
//! in a file that holds a copy, the user lines with the `tool_result` of that id; in another, the user
//! lines that are no compact summary and whose parents are `attachment` lines alone, up to a line with
//! no parent (ADR-113). The walk goes up from the first line of the response and stops at the first
//! line, its own included, that is:
//!
//! ```text
//! a line of the copy ────────────────────────────────> Copied
//! an opening, in a file with a line that may be one ─> unusable
//! an opening, the only one of the file ──────────────> Opening
//! an opening, one of more ───────────────────────────> Untold
//! user, isMeta, origin.kind coordinator ─────────────> Later(its promptId)
//! user, isMeta, origin.kind peer ────────────────────> OtherAgent(origin.from)
//! any other origin.kind but task-notification ───────> Untold
//! no parent, not a line that marks a compaction ─────> Untold
//! a parent not in the file, or one the walk came by ─> Untold
//! a member the walk needs that cannot be used ───────> unusable: Untold, and counted (ADR-161)
//! ```
//!
//! A compaction is marked by a line of `type` `system` and `subtype` `compact_boundary`. When it has no
//! parent, the walk goes on from the line it names as the last one before it (ADR-160): the `tailUuid`
//! of its preserved segment, or, when that is not there or not in the file, its `logicalParentUuid`.
//!
//! - When the line that holds the starting `tool_use` has an id of its own that cannot be used, the copy
//!   cannot be told from the lines of the subagent: no response of the file is walked from (ADR-161).
//! - The record of a subagent of the type that begins with a copy is written with the copy first. While
//!   it holds no line with the starting `tool_use`, or its meta file does not name that yet, a line of
//!   the copy would pass for the opening: what its calls answer is not told, and counts as nothing that
//!   could not be used (ADR-182).
//! - A line whose `uuid` or `parentUuid` is there and is no text, or is blank, makes the links of the file
//!   unreadable: a walk that then ends on a parent the file does not hold cannot be used.

use std::collections::{HashMap, HashSet};

use tokenprobe_core::domain::call::Answers;
use tokenprobe_core::domain::words::{AgentId, PromptId, ToolCallId};

use super::line::{Block, Head};
use super::skill::{Load, load_of};
use crate::adapters::claude_code::json::{Member, Obj};

/// The id of a line, as the line itself or another one gives it. A blank one names no line, so it
/// cannot be used, as one that is not text cannot.
pub(super) fn line_id(member: Member<String>) -> Member<String> {
    match member {
        Member::Is(text) if text.trim().is_empty() => Member::Wrong,
        other => other,
    }
}

/// What a line says about where it sits in a chain of lines.
#[derive(Clone, PartialEq)]
pub(super) struct Link {
    pub(super) prompt: Member<String>,
    pub(super) parent: Member<String>,
    pub(super) shape: LineShape,
}

/// A line's own id and its place in the chain. For a response, that of its first line.
pub(super) struct Start {
    pub(super) uuid: Member<String>,
    pub(super) link: Link,
}

/// What of a line tells an instruction, a compaction and a tool call that loads a skill. Ids and
/// words only.
#[derive(Clone, Default, PartialEq)]
pub(super) struct LineShape {
    kind: Member<String>,
    is_meta: Member<bool>,
    is_compact_summary: Member<bool>,
    /// `Wrong` when `origin` is there and is not an object.
    origin_kind: Member<String>,
    origin_from: Member<String>,
    /// The ids, that are texts, of the `tool_use` blocks.
    tool_uses: Vec<String>,
    /// The ids, that are texts, the `tool_result` blocks answer.
    tool_results: Vec<String>,
    /// The tool calls that load a skill (ADR-167).
    pub(super) loads: Vec<Load>,
    /// Of a line that marks a compaction only.
    compaction: Option<Compaction>,
}

/// The kind and the subtype of the line that marks a compaction.
const SYSTEM: &str = "system";
const COMPACT_BOUNDARY: &str = "compact_boundary";

/// The lines a line that marks a compaction names as the last one before it.
#[derive(Clone, PartialEq)]
struct Compaction {
    /// `Wrong` when it is blank, or it or an object above it is not of its type.
    tail: Member<String>,
    logical_parent: Member<String>,
}

impl Compaction {
    /// None when the line marks no compaction.
    fn of(head: &Head) -> Option<Compaction> {
        let marks = head.kind.value().is_some_and(|kind| kind == SYSTEM)
            && head
                .subtype
                .value()
                .is_some_and(|subtype| subtype == COMPACT_BOUNDARY);
        if !marks {
            return None;
        }
        let tail = match &head.compact_metadata {
            Member::Is(Obj(metadata)) => match &metadata.preserved_segment {
                Member::Is(Obj(segment)) => segment.tail_uuid.clone(),
                Member::Missing => Member::Missing,
                Member::Wrong => Member::Wrong,
            },
            Member::Missing => Member::Missing,
            Member::Wrong => Member::Wrong,
        };
        let logical_parent = line_id(head.logical_parent_uuid.clone());
        Some(Compaction {
            tail: line_id(tail),
            logical_parent,
        })
    }
}

impl LineShape {
    pub(super) fn of(head: &Head) -> LineShape {
        let (origin_kind, origin_from) = match &head.origin {
            Member::Is(Obj(origin)) => (origin.kind.clone(), origin.from.clone()),
            Member::Missing => (Member::Missing, Member::Missing),
            Member::Wrong => (Member::Wrong, Member::Missing),
        };
        let mut shape = LineShape {
            kind: head.kind.clone(),
            is_meta: head.is_meta.clone(),
            is_compact_summary: head.is_compact_summary.clone(),
            origin_kind,
            origin_from,
            compaction: Compaction::of(head),
            ..LineShape::default()
        };
        let blocks = head
            .message
            .value()
            .and_then(|Obj(message)| message.content.value());
        for block in blocks.into_iter().flatten() {
            if let Member::Is(Obj(block)) = block {
                shape.add(block);
            }
        }
        shape
    }

    fn add(&mut self, block: &Block) {
        match (&block.kind, &block.id, &block.tool_use_id) {
            (Member::Is(kind), Member::Is(id), _) if kind == "tool_use" => {
                self.tool_uses.push(id.clone());
                self.loads.extend(load_of(id, block));
            }
            (Member::Is(kind), _, Member::Is(id)) if kind == "tool_result" => {
                self.tool_results.push(id.clone());
            }
            _ => {}
        }
    }

    fn is_of(&self, kind: &str) -> bool {
        self.kind.value().is_some_and(|own| own == kind)
    }
}

/// The lines of one file, as they are put together before any is walked from.
#[derive(Default)]
pub(super) struct Chain {
    index: HashMap<String, Link>,
    /// The lines whose own id cannot be used, which no walk comes to.
    unplaced: Vec<Link>,
    /// A line whose own id or parent cannot be used may be a link a walk needs.
    is_unreadable: bool,
}

/// Where a line leads.
enum Next<'a> {
    /// To this line, which the file holds.
    To(&'a str),
    /// The line it names is not in the file.
    NotHeld,
    /// It names none.
    None,
    /// A member that names it cannot be used.
    Wrong,
}

impl Chain {
    pub(super) fn add(&mut self, start: &Start) {
        match &start.uuid {
            Member::Is(uuid) => {
                self.index
                    .entry(uuid.clone())
                    .or_insert_with(|| start.link.clone());
            }
            Member::Missing => {}
            Member::Wrong => {
                self.unplaced.push(start.link.clone());
                self.is_unreadable = true;
            }
        }
        self.is_unreadable |= start.link.parent == Member::Wrong;
    }

    pub(super) fn get(&self, uuid: &str) -> Option<&Link> {
        self.index.get(uuid)
    }

    /// Each line with an id, once.
    pub(super) fn links(&self) -> impl Iterator<Item = &Link> {
        self.index.values()
    }

    fn held(&self, uuid: &str) -> Option<&str> {
        self.index
            .get_key_value(uuid)
            .map(|(uuid, _)| uuid.as_str())
    }

    /// Where a member that names a line leads.
    fn to<'a>(&'a self, named: &Member<String>) -> Next<'a> {
        match named {
            Member::Is(uuid) => self.held(uuid).map_or(Next::NotHeld, Next::To),
            Member::Missing => Next::None,
            Member::Wrong => Next::Wrong,
        }
    }

    /// The line the walk to a prompt goes on to: the parent, and nothing past a compaction.
    fn parent<'a>(&'a self, link: &Link) -> Next<'a> {
        self.to(&link.parent)
    }

    /// The line the walk to an instruction goes on to: the parent, or past a compaction the line this
    /// names (ADR-160). The logical parent is not looked at when the tail is in the file.
    fn next<'a>(&'a self, link: &Link) -> Next<'a> {
        let compaction = match (self.parent(link), &link.shape.compaction) {
            (Next::None, Some(compaction)) => compaction,
            (parent, _) => return parent,
        };
        match (
            self.to(&compaction.tail),
            self.to(&compaction.logical_parent),
        ) {
            (Next::To(tail), _) => Next::To(tail),
            (Next::Wrong, _) => Next::Wrong,
            (by_tail, Next::None) => by_tail,
            (Next::NotHeld | Next::None, by_parent) => by_parent,
        }
    }

    /// The line the way to what loaded a skill goes on to; none where it ends.
    pub(super) fn above<'a>(&'a self, link: &Link) -> Option<&'a str> {
        match self.next(link) {
            Next::To(uuid) => Some(uuid),
            Next::NotHeld | Next::None | Next::Wrong => None,
        }
    }
}

/// The two sets of lines of a subagent's file a walk stops at.
pub(super) struct FileShape {
    pub(super) copy: HashSet<String>,
    openings: HashSet<String>,
    /// Whether a line that may be an opening, too, cannot be told to be one or not to: then none is
    /// chosen (ADR-161).
    openings_unsure: bool,
}

/// What can be told of which lines of a subagent's file are a copy, and which its opening.
pub(super) enum Shape {
    Is(FileShape),
    /// A line whose own id cannot be used holds the copy (ADR-161): one of its responses would pass for
    /// one of the subagent.
    Unusable,
    /// It begins with a copy, and the line that ends this is not in the file, or cannot be told
    /// because the tool call that started the subagent is not (ADR-182).
    NotWhole,
}

/// The kind of a line the provider writes beside the instructions, that can stand above the opening
/// one (ADR-113).
const ATTACHMENT: &str = "attachment";
const USER: &str = "user";

impl FileShape {
    /// The sets of the file of a subagent this tool call started (none: that is not told).
    /// `begins_with_copy` says that its type is one whose record begins with a copy.
    pub(super) fn of(
        chain: &Chain,
        started_by: Option<&ToolCallId>,
        begins_with_copy: bool,
    ) -> Shape {
        let started_by = started_by.map(ToolCallId::as_str);
        let names = |ids: &[String]| ids.iter().any(|id| Some(id.as_str()) == started_by);
        if chain
            .unplaced
            .iter()
            .any(|link| names(&link.shape.tool_uses))
        {
            return Shape::Unusable;
        }
        let mut copy: HashSet<String> = HashSet::new();
        for (uuid, link) in &chain.index {
            if !names(&link.shape.tool_uses) {
                continue;
            }
            copy.insert(uuid.clone());
            let mut parent = &link.parent;
            while let Member::Is(up) = parent {
                if !copy.insert(up.clone()) {
                    break;
                }
                match chain.index.get(up) {
                    Some(next) => parent = &next.parent,
                    None => break,
                }
            }
        }
        let is_fork = !copy.is_empty();
        if begins_with_copy && !is_fork {
            return Shape::NotWhole;
        }
        let opens = |link: &Link| {
            link.shape.is_of(USER)
                && if is_fork {
                    // Whatever else the line says.
                    names(&link.shape.tool_results)
                } else {
                    link.shape.is_compact_summary != Member::Is(true)
                        && is_under_attachments_alone(link, chain)
                }
        };
        let openings: HashMap<&String, &Link> = chain
            .index
            .iter()
            .filter(|(uuid, link)| !copy.contains(*uuid) && opens(link))
            .collect();
        let may_be_summary = |link: &&Link| link.shape.is_compact_summary == Member::Wrong;
        let openings_unsure =
            chain.unplaced.iter().any(opens) || (!is_fork && openings.values().any(may_be_summary));
        let openings = openings.into_keys().cloned().collect();
        Shape::Is(FileShape {
            copy,
            openings,
            openings_unsure,
        })
    }
}

/// Whether the parents from `link` are attachment lines alone, up to a line with none (ADR-113). One
/// the file does not hold, one that cannot be used and a loop end it with no.
fn is_under_attachments_alone(link: &Link, chain: &Chain) -> bool {
    let mut visited: HashSet<&str> = HashSet::new();
    let mut parent = &link.parent;
    loop {
        let up = match parent {
            Member::Missing => return true,
            Member::Wrong => return false,
            Member::Is(up) => up.as_str(),
        };
        if !visited.insert(up) {
            return false;
        }
        match chain.index.get(up) {
            Some(next) if next.shape.is_of(ATTACHMENT) => parent = &next.parent,
            Some(_) | None => return false,
        }
    }
}

/// What a walk found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Found<T> {
    Is(T),
    /// It needs a member that is there and cannot be used.
    Unusable,
}

/// The walks up one file. What each found is kept for every line it passed, so that a line is walked
/// from once: without it, a long file takes a time that grows with the square of its length.
pub(super) struct Walks<'a, T> {
    chain: &'a Chain,
    found: HashMap<String, Found<T>>,
}

impl<'a, T: Clone> Walks<'a, T> {
    pub(super) fn new(chain: &'a Chain) -> Walks<'a, T> {
        Walks {
            chain,
            found: HashMap::new(),
        }
    }

    /// What the walk from `start` finds. `at` says what a line it comes to ends it with, none to go
    /// on; `ended` is what it finds where the links end.
    fn from(
        &mut self,
        start: &Start,
        at: impl Fn(Option<&str>, &Link) -> Option<Found<T>>,
        next: impl Fn(&'a Chain, &Link) -> Next<'a>,
        ended: T,
    ) -> Found<T> {
        let own = start.uuid.value().map(String::as_str);
        // Of two lines with one id the file holds the first: what a walk from the other finds is not
        // what one that comes to this id finds.
        let is_held = own
            .and_then(|own| self.chain.get(own))
            .is_none_or(|link| *link == start.link);
        let mut visited: HashSet<&str> = own.into_iter().collect();
        let mut passed: Vec<String> = own.map(str::to_owned).into_iter().collect();
        let mut uuid = own;
        let mut link = &start.link;
        let found = loop {
            if let Some(found) = at(uuid, link) {
                break found;
            }
            let above = match next(self.chain, link) {
                Next::To(above) => above,
                Next::NotHeld if self.chain.is_unreadable => break Found::Unusable,
                Next::Wrong => break Found::Unusable,
                Next::NotHeld | Next::None => break Found::Is(ended),
            };
            // A loop leads to nothing else.
            if !visited.insert(above) {
                break Found::Is(ended);
            }
            if let Some(found) = self.found.get(above).filter(|_| is_held) {
                break found.clone();
            }
            let Some(line) = self.chain.get(above) else {
                break Found::Is(ended);
            };
            passed.push(above.to_owned());
            uuid = Some(above);
            link = line;
        };
        if is_held {
            self.found
                .extend(passed.into_iter().map(|uuid| (uuid, found.clone())));
        }
        found
    }
}

impl Walks<'_, Option<PromptId>> {
    /// The prompt of the response that starts at `start`: none when the chain reaches none. It goes by
    /// parents alone, and not past a compaction.
    pub(super) fn prompt(&mut self, start: &Start) -> Found<Option<PromptId>> {
        let at = |_: Option<&str>, link: &Link| match &link.prompt {
            Member::Is(text) => {
                Some(PromptId::new(text).map_or(Found::Unusable, |id| Found::Is(Some(id))))
            }
            Member::Wrong => Some(Found::Unusable),
            Member::Missing => None,
        };
        self.from(start, at, Chain::parent, None)
    }
}

/// The origin of a meta line that is passed over: a notice of the harness, and no instruction.
pub(super) const NOTICE: &str = "task-notification";
/// The origin of a later instruction of the run that started the subagent.
const COORDINATOR: &str = "coordinator";
/// The origin of a message from another run.
const PEER: &str = "peer";

impl Walks<'_, Answers> {
    /// The instruction the response of a subagent that starts at `start` answers.
    pub(super) fn answer(&mut self, start: &Start, shape: &FileShape) -> Found<Answers> {
        let at = |uuid: Option<&str>, link: &Link| answer_at(uuid, link, shape);
        self.from(start, at, Chain::next, Answers::Untold)
    }
}

/// What this line ends the walk to an instruction with; none when the walk goes on.
fn answer_at(uuid: Option<&str>, link: &Link, shape: &FileShape) -> Option<Found<Answers>> {
    if uuid.is_some_and(|uuid| shape.copy.contains(uuid)) {
        return Some(Found::Is(Answers::Copied));
    }
    if uuid.is_some_and(|uuid| shape.openings.contains(uuid)) {
        return Some(match shape.openings.len() {
            _ if shape.openings_unsure => Found::Unusable,
            1 => Found::Is(Answers::Opening),
            _ => Found::Is(Answers::Untold),
        });
    }
    let line = &link.shape;
    if line.is_meta == Member::Wrong || line.origin_kind == Member::Wrong {
        return Some(Found::Unusable);
    }
    let is_instruction = line.is_of(USER) && line.is_meta == Member::Is(true);
    let origin = line.origin_kind.value().map(String::as_str);
    if is_instruction && origin == Some(COORDINATOR) {
        return Some(match &link.prompt {
            Member::Missing => Found::Is(Answers::Later(None)),
            Member::Is(text) => PromptId::new(text)
                .map_or(Found::Unusable, |id| Found::Is(Answers::Later(Some(id)))),
            Member::Wrong => Found::Unusable,
        });
    }
    if is_instruction && origin == Some(PEER) {
        return Some(match &line.origin_from {
            Member::Is(sender) => AgentId::new(sender)
                .map_or(Found::Unusable, |id| Found::Is(Answers::OtherAgent(id))),
            Member::Wrong => Found::Unusable,
            // One that is not there is not one that cannot be used.
            Member::Missing => Found::Is(Answers::Untold),
        });
    }
    if line.is_compact_summary == Member::Wrong {
        return Some(Found::Unusable);
    }
    // An origin of a kind that is not known, or that of an instruction on a line not of its shape:
    // passing over it would place the call, unsaid, under an instruction before it.
    origin
        .is_some_and(|origin| origin != NOTICE)
        .then_some(Found::Is(Answers::Untold))
}
