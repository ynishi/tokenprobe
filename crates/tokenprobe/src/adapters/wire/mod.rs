//! The forms what the adapters read is written in: JSON, and the log export in the OTLP JSON
//! encoding. They are read here once for every adapter that reads them. Nothing here names an agent,
//! an event or an attribute: what a member or an attribute means, its adapter says.
//!
//! ```text
//! a body ─> otlp ─> its resources, each record as it was written ─> the adapter that reads them
//! ```
//!
//! | module | holds |
//! |---|---|
//! | [`json`] | a structure read from an object only, and a member checked for its type |
//! | [`otlp`] | the envelope of a body, the time of a record, and its attributes |
//! | [`unread`] | an input that cannot be read, as it is kept |

pub(crate) mod json;
pub(crate) mod otlp;
pub(crate) mod unread;
