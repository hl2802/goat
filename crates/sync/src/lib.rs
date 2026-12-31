//! Cross-product Rust types shared by the GPL shell workspace and the MIT Island crate.
//! Keep this crate OS-free so both sides stay on one source of truth without ABI coupling.

pub mod capability;

pub use capability::{
    CapabilityMatrix, CapabilityProbe, CapabilityStatus, ControlKind, LOCATION_SETTINGS_URI,
};