//! Core library for G920 Studio: JM03 HID transport, PMW3395 configuration,
//! and hardware-safe backup helpers. The GUI and `xstctl` both use this crate.
//!
//! Everything device-related lives in [`core`]; see `docs/core_api.md` for the
//! public API and the supported write boundary.
//!
//! ```no_run
//! use g920_studio::core::{DeviceSession, ConfigDraft, dry_run_draft};
//!
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let mut session = DeviceSession::open()?;
//! let snapshot = session.read_snapshot()?;
//! let draft = ConfigDraft::from_config(&snapshot.config);
//! let report = dry_run_draft(&snapshot.config, &draft)?;
//! assert!(report.patches.is_empty());
//! # Ok(())
//! # }
//! ```

pub mod core;

// Convenience re-exports so callers can write `g920_studio::DeviceSession`
// as well as `g920_studio::core::DeviceSession`.
pub use crate::core::*;
