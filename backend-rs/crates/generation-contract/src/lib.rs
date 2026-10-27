//! Stable generation contracts and pure JSON projections.
//!
//! This crate intentionally has no ORM, HTTP, task runtime, or provider dependency.
//! Keep serialization/digest rules here so ordinary server edits can reuse them.

mod adapter_owner;
mod canonical_owner;
mod schema_owner;
mod snapshot_owner;

pub use adapter_owner::*;
pub use canonical_owner::*;
pub use schema_owner::*;
pub use snapshot_owner::*;

#[cfg(test)]
mod tests;
