//! The rows as they are written out. A row is whole when it comes here, so nothing here asks a
//! repository.
//!
//! ```text
//! a row ─┬─> rows ──> form ─┐
//!        └─> spans ─────────┴─> each value is written where `handed` hands over all its owners
//! ```

mod form;
pub mod handed;
pub mod rows;
pub mod spans;

#[cfg(test)]
mod tests;
