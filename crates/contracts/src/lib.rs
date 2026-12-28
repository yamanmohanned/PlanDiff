//! Authoritative data contracts for PlanDiff.
//!
//! Every engine (import, registration, raster diff, reporting, desktop UI)
//! exchanges data through the types defined here. Changing a serialized
//! field is a schema change: bump [`SCHEMA_VERSION`] and record it in
//! `docs/DECISIONS.md`.

mod geometry;
mod records;

pub use geometry::*;
pub use records::*;

/// Version of the serialized comparison result schema.
pub const SCHEMA_VERSION: u32 = 2;

/// Version of the comparison engine that produced a result.
pub const ENGINE_VERSION: &str = env!("CARGO_PKG_VERSION");
