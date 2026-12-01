//! Turn-off-for-project recommendations (#4898, CW4).
use std::collections::BTreeSet;

use super::Context;
use super::report::{AgentEntry, Recommendation};

/// Stub: recommends nothing. CW4 applies the contract's rule, ids and order
/// ("Recommendations"); a skill with an unknown count is never recommended.
pub fn recommend(
    _context: &Context,
    _agents: &[AgentEntry],
    _words: Option<&BTreeSet<String>>,
) -> Vec<Recommendation> {
    Vec::new()
}
