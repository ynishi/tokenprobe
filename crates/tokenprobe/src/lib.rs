//! Trace what agent work cost to what it produced, with every number carrying its evidence
//!
//! The umbrella crate: the one name users depend on, and the
//! `tokenprobe` command (`src/main.rs`, behind the default `cli`
//! feature). The code lives in `tokenprobe-core`; this crate re-exports
//! it. A library user writes `default-features = false` to leave out what only
//! the command needs. Its doc is the front page of the project's
//! documentation.
//!
//! tokenprobe keeps a ledger of what coding agents spent: every model call, with
//! the prompt, the run and the session it belongs to, and the things the work
//! left behind. It links the two by records taken while the work happens, not
//! by guesses made afterwards, and marks a guess as one where it has to make
//! it. What counts as an outcome is a definition the user writes; tokenprobe
//! applies it to the facts and reports each figure together with what it rests
//! on.
//!
//! # Specification
//!
//! What the project must do, what was decided and the words it gives a meaning
//! of its own are documents under `books/` (requirements, decisions and the
//! glossary), declared in `.whyshelf/books.toml`. This documentation describes
//! the code; it does not restate them.
//!
//! # Layers
//!
//! ```text
//! tokenprobe (lib, and the command with `cli`) ──> tokenprobe-core
//!
//! tokenprobe-core:   infra ──> app ──> domain
//! ```
//!
//! `domain` holds the ledger's types and the rules over them, `app` the use
//! cases and the ports they need, `infra` the ledger's file store, which keeps
//! the observations as files in one local directory, with the id source and the
//! clock it needs (`infra::ledger::open` opens it), and the adapter that reads
//! Claude Code's session records into it (`infra::claude_code`, used through
//! `infra::ledger::Ledger::import_transcripts`).
//!
//! # Security
//!
//! A transcript path given by the user can appear in an error message (naming
//! the file that could not be read) and is not stored: the ledger keeps what the
//! records say about calls, and for a line that cannot be read only its digest,
//! its size and why it was refused, never its bytes.
#![warn(missing_docs)]

pub use tokenprobe_core::*;
