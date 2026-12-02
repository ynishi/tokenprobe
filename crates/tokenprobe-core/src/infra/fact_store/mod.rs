//! Implementations of the ledger's storage ports.
//!
//! Storage sits behind the ports of [`crate::app::ports`], and files are the
//! implementation there is (ADR-38): [`files`] keeps each observation as one
//! JSON file in one local directory, and keeps a record of each input that
//! could not be read as a fact (ADR-42). A database would be another module
//! here, implementing the same three ports, and no use case would change.

pub mod files;
