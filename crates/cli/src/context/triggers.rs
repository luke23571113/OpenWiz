//! How many times each skill triggered in this project over the window (#4896, CW3).
//!
//! Stub: reads no session log, so every skill keeps its `unknown` (`not-read`)
//! count. CW3 applies the contract's detection rules ("Which skills triggered")
//! and reads skill names only.
use super::Context;
use super::report::AgentEntry;

/// Sets each skill item's `triggers` in place.
pub fn fill(_context: &Context, _agents: &mut [AgentEntry]) {}
