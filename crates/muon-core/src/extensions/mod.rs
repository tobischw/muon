//! Extensions (docs/extensions-design.md): the package contract lives in
//! muon-extensions; this is its name in core, plus what needs Muon's store
//! and settings: the [`Registry`] of everything installed (replaced whole on
//! any change), the marketplace and settings migration.

pub use muon_extensions::*;

pub mod marketplace;
pub mod migration;
mod registry;
mod summary;

pub use registry::Registry;
