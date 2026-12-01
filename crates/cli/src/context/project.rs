//! The project's languages, frameworks and file types (#4898, CW4).
use std::collections::BTreeSet;

use super::Context;

/// Stub: `None` means not read, and nothing may be recommended without it.
/// CW4 returns the contract's project words ("Recommendations").
pub fn words(_context: &Context) -> Option<BTreeSet<String>> {
    None
}
