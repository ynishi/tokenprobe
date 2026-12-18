//! Implementations of the ledger's storage ports.
//!
//! Storage sits behind the ports of [`crate::app::ports`], and files are the
//! implementation there is (ADR-38): [`files`] keeps each observation as one
//! JSON file in one local directory, keeps a record of each input that
//! could not be read as a fact (ADR-42), and keeps the marks and the commit
//! sightings of the hooks, and the submissions of the prompts. A database would
//! be another module here, implementing the same eight ports, and no use case
//! would change.

pub mod files;
