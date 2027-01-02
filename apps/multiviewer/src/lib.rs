//! Editable layouts and supporting logic for OMT Multiviewer.

/// Layout, geometry and history are kept in a UI-independent crate so the
/// same logic can be property-tested and fuzzed without a graphics stack.
pub mod layout {
    pub use multiviewer_core::*;
}
